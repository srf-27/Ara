//! Data plane: one async task owning the shared STUN/WG UDP socket and one
//! boringtun tunnel per peer. IP packets flow to/from the TUN via channels.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use boringtun::noise::{Tunn, TunnResult};
use boringtun::x25519::{PublicKey, StaticSecret};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use crate::proto::PeerInfo;
use crate::{stun, KEEPALIVE_SECS};

const BUF: usize = 2048;
/// Direct-TCP transport: used once proven by a received WG packet; relay stays
/// active until then so a black-holed TCP connect never cuts connectivity.
const TCP_DIRECT: bool = true;
const TICK: Duration = Duration::from_millis(250);
const PUNCH_INTERVAL: Duration = Duration::from_secs(2);
const STUN_TIMEOUT: Duration = Duration::from_secs(3);
// shortcut: sequential +1..16 only; widen or randomize if real symmetric NATs use larger deltas.
const PREDICT_SPAN: u16 = 16;
// shortcut: single-hop UDP relay via one direct peer; upgrade when meshes need multi-hop.
const PEER_RELAY_MAGIC: &[u8; 4] = b"ARPR";
const PEER_RELAY_HEADER: usize = 4 + 32;
const PEER_RELAY_TIMEOUT: Duration = Duration::from_secs(10);

mod keys;
mod packets;
mod tcp;

pub use keys::{decode_key, dh_proof, encode_key, load_or_create_server_key, public_key_b64};
use packets::{action, apply, peer_key, punch, target};

pub enum Command {
    AddPeer(PeerInfo),
    /// Reconcile the peer table to exactly this list (drops stale peers).
    SetPeers(Vec<PeerInfo>),
    RemovePeer(String),
    Stun {
        server: SocketAddr,
        reply: oneshot::Sender<Option<SocketAddr>>,
    },
    /// WG datagram arrived via the server relay (TCP), not UDP.
    RelayIn(Vec<u8>),
    /// Outbound peer TCP connection established.
    TcpUp {
        key: String,
        stream: tokio::net::TcpStream,
    },
    /// Inbound peer TCP connection accepted (peer identified on first packet).
    TcpAccepted(tokio::net::TcpStream),
    /// WG datagram arrived over a peer TCP connection (conn id for writer matching).
    TcpIn {
        conn: u64,
        key: Option<String>,
        data: Vec<u8>,
    },
    /// A peer TCP connection closed.
    TcpClosed(u64),
}

/// Owned copy of a TunnResult so we can release the peer borrow before doing IO.
struct Peer {
    tunn: Tunn,
    key_bytes: [u8; 32],
    virtual_ip: Ipv4Addr,
    candidates: Vec<SocketAddr>,
    tcp: Vec<SocketAddr>,
    tcp_tx: Option<mpsc::Sender<Vec<u8>>>,
    /// True only after a WG packet was successfully received over TCP. Until
    /// then the relay stays active so a black-holed TCP connect (NAT SYN proxy)
    /// never cuts connectivity.
    tcp_proven: bool,
    last_tcp_try: Instant,
    endpoint: Option<SocketAddr>,
    last_punch: Instant,
    created: Instant,
    last_direct: Instant,
    use_relay: bool,
    relay_changed: Instant,
    symmetric: bool,
    via_endpoint: Option<SocketAddr>,
    use_peer_relay: bool,
    last_peer_relay: Instant,
}

impl Peer {
    fn set_server_relay(&mut self, enabled: bool, reason: &str) {
        if self.use_relay != enabled {
            let now = Instant::now();
            tracing::info!(
                peer = %self.virtual_ip,
                server_relay = enabled,
                previous_duration_ms = now.duration_since(self.relay_changed).as_millis() as u64,
                reason,
                "server relay state changed"
            );
            self.relay_changed = now;
            self.use_relay = enabled;
        }
    }
}

pub struct Engine {
    socket: Arc<UdpSocket>,
    secret: StaticSecret,
    self_key: String,
    peers: HashMap<String, Peer>,
    vip_to_key: HashMap<Ipv4Addr, String>,
    ip_out: mpsc::Receiver<Vec<u8>>,
    ip_in: mpsc::Sender<Vec<u8>>,
    relay_out: mpsc::Sender<Vec<u8>>,
    cmd: mpsc::Receiver<Command>,
    cmd_tx: mpsc::Sender<Command>,
    tcp_writers: HashMap<u64, mpsc::Sender<Vec<u8>>>,
    next_conn: u64,
    next_index: u32,
    direct_peer: Option<tokio::sync::watch::Sender<bool>>,
    pending_stun: Option<([u8; 12], Instant, oneshot::Sender<Option<SocketAddr>>)>,
}

impl Engine {
    pub fn new(
        socket: Arc<UdpSocket>,
        secret: StaticSecret,
        ip_out: mpsc::Receiver<Vec<u8>>,
        ip_in: mpsc::Sender<Vec<u8>>,
        relay_out: mpsc::Sender<Vec<u8>>,
        cmd: mpsc::Receiver<Command>,
        cmd_tx: mpsc::Sender<Command>,
    ) -> Self {
        let self_key = encode_key(&PublicKey::from(&secret));
        Self {
            socket,
            secret,
            self_key,
            peers: HashMap::new(),
            vip_to_key: HashMap::new(),
            ip_out,
            ip_in,
            relay_out,
            cmd,
            cmd_tx,
            tcp_writers: HashMap::new(),
            next_conn: 1,
            next_index: 1,
            direct_peer: None,
            pending_stun: None,
        }
    }

    pub(crate) fn observe_direct_peer(mut self, status: tokio::sync::watch::Sender<bool>) -> Self {
        self.direct_peer = Some(status);
        self
    }

    pub async fn run(mut self) -> Result<()> {
        let mut udp_buf = vec![0u8; BUF];
        let mut tick = tokio::time::interval(TICK);
        loop {
            tokio::select! {
                r = self.socket.recv_from(&mut udp_buf) => {
                    match r {
                        Ok((n, src)) => self.on_udp(&udp_buf[..n], src).await,
                        // Windows surfaces ICMP port-unreachable as a recv error
                        // (WSAECONNRESET); normal during punching, not fatal.
                        // Do NOT sleep here: it would stall the whole event loop.
                        Err(e) => {
                            tracing::debug!("udp recv: {e}");
                        }
                    }
                }
                Some(packet) = self.ip_out.recv() => {
                    self.on_ip_out(&packet).await;
                }
                Some(cmd) = self.cmd.recv() => {
                    self.on_command(cmd).await;
                }
                _ = tick.tick() => {
                    self.on_tick().await;
                }
            }
        }
    }

    async fn on_command(&mut self, cmd: Command) {
        match cmd {
            Command::AddPeer(info) => {
                self.upsert_peer(info).await;
            }
            Command::SetPeers(list) => {
                let keep: std::collections::HashSet<String> =
                    list.iter().map(|p| p.public_key.clone()).collect();
                let stale: Vec<String> = self
                    .peers
                    .keys()
                    .filter(|k| !keep.contains(*k))
                    .cloned()
                    .collect();
                for k in stale {
                    if let Some(p) = self.peers.remove(&k) {
                        self.vip_to_key.remove(&p.virtual_ip);
                    }
                }
                for info in list {
                    self.upsert_peer(info).await;
                }
            }
            Command::RemovePeer(key) => {
                if let Some(p) = self.peers.remove(&key) {
                    self.vip_to_key.remove(&p.virtual_ip);
                }
            }
            Command::Stun { server, reply } => {
                let mut txid = [0u8; 12];
                rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut txid);
                let req = stun::encode_request(&txid);
                tracing::debug!("stun request to {server}");
                if self.socket.send_to(&req, target(server)).await.is_ok() {
                    self.pending_stun = Some((txid, Instant::now(), reply));
                } else {
                    let _ = reply.send(None);
                }
            }
            Command::RelayIn(data) => {
                self.ingest(&data, None, None).await;
            }
            Command::TcpUp { key, stream } => {
                self.attach_tcp(&key, stream, true).await;
            }
            Command::TcpAccepted(stream) => {
                self.attach_tcp("", stream, false).await;
            }
            Command::TcpIn { conn, key, data } => {
                self.ingest_tcp(&data, key, conn).await;
            }
            Command::TcpClosed(conn) => {
                tracing::debug!("tcp conn {conn} closed");
                self.tcp_writers.remove(&conn);
                for p in self.peers.values_mut() {
                    if p.tcp_tx.as_ref().is_some_and(|tx| tx.is_closed()) {
                        p.tcp_tx = None;
                        p.tcp_proven = false;
                        p.set_server_relay(true, "TCP connection closed");
                    }
                }
            }
        }
    }

    async fn upsert_peer(&mut self, info: PeerInfo) {
        if self.peers.contains_key(&info.public_key) {
            self.update_candidates(&info.public_key, info.candidates, info.tcp, info.symmetric);
            return;
        }
        let Ok(key) = decode_key(&info.public_key) else {
            tracing::warn!("bad peer key {}", info.public_key);
            return;
        };
        let tunn = match Tunn::new(
            self.secret.clone(),
            key,
            None,
            Some(KEEPALIVE_SECS),
            self.next_index,
            None,
        ) {
            Ok(t) => t,
            Err(e) => {
                tracing::warn!("tunnel init: {e}");
                return;
            }
        };
        self.next_index += 1;
        self.vip_to_key
            .insert(info.virtual_ip, info.public_key.clone());
        tracing::debug!(
            "add peer {} vip {} candidates {:?}",
            info.public_key,
            info.virtual_ip,
            info.candidates
        );
        let mut peer = Peer {
            tunn,
            key_bytes: *key.as_bytes(),
            virtual_ip: info.virtual_ip,
            candidates: info.candidates,
            tcp: info.tcp,
            tcp_tx: None,
            tcp_proven: false,
            last_tcp_try: Instant::now() - Duration::from_secs(10),
            endpoint: None,
            last_punch: Instant::now() - PUNCH_INTERVAL,
            created: Instant::now(),
            last_direct: Instant::now() - Duration::from_secs(10),
            use_relay: false,
            relay_changed: Instant::now(),
            symmetric: info.symmetric,
            via_endpoint: None,
            use_peer_relay: false,
            last_peer_relay: Instant::now(),
        };
        punch(&self.socket, &self.relay_out, &mut peer).await;
        self.peers.insert(info.public_key, peer);
    }

    fn update_candidates(
        &mut self,
        key: &str,
        candidates: Vec<SocketAddr>,
        tcp: Vec<SocketAddr>,
        symmetric: bool,
    ) {
        if let Some(p) = self.peers.get_mut(key) {
            p.candidates = candidates;
            p.tcp = tcp;
            p.symmetric = symmetric;
            p.last_punch = Instant::now() - PUNCH_INTERVAL;
        }
    }

    async fn on_ip_out(&mut self, packet: &[u8]) {
        let Some(dst) = Tunn::dst_address(packet) else {
            return;
        };
        let IpAddr::V4(dst4) = dst else { return };
        let Some(key) = self.vip_to_key.get(&dst4).cloned() else {
            return;
        };
        let act = {
            let Some(peer) = self.peers.get_mut(&key) else {
                return;
            };
            let mut dst_buf = [0u8; BUF];
            let res = peer.tunn.encapsulate(packet, &mut dst_buf);
            action(res)
        };
        if let Some(peer) = self.peers.get_mut(&key) {
            apply(&self.socket, &self.ip_in, &self.relay_out, peer, act).await;
        }
    }

    async fn on_udp(&mut self, datagram: &[u8], src: SocketAddr) {
        if let Some((txid, _, _)) = &self.pending_stun {
            if datagram.len() >= 20 && datagram[8..20] == *txid {
                if let Some(addr) = stun::parse_response(datagram) {
                    tracing::debug!("stun reflexive {addr}");
                    if let Some((_, _, reply)) = self.pending_stun.take() {
                        let _ = reply.send(Some(addr));
                    }
                    return;
                }
            }
        }
        if datagram.starts_with(PEER_RELAY_MAGIC) {
            self.on_peer_relay(datagram, src).await;
            return;
        }
        self.ingest(datagram, Some(src), None).await;
    }

    /// One-hop peer relay: forward the encrypted WG packet to the destination
    /// peer we can reach directly, or decapsulate it when addressed to us.
    async fn on_peer_relay(&mut self, frame: &[u8], src: SocketAddr) {
        if frame.len() <= PEER_RELAY_HEADER {
            return;
        }
        let dest = peer_key(&frame[4..36]);
        if dest == self.self_key {
            self.ingest(&frame[PEER_RELAY_HEADER..], None, Some(src))
                .await;
            return;
        }
        let Some(ep) = self.peers.get(&dest).and_then(|p| p.endpoint) else {
            return;
        };
        let _ = self.socket.send_to(frame, target(ep)).await;
    }

    /// Feed a WG datagram (from UDP, server relay or peer relay) to whichever
    /// peer accepts it. `peer_relay_via` marks the reply path through a peer.
    async fn ingest(
        &mut self,
        datagram: &[u8],
        src: Option<SocketAddr>,
        peer_relay_via: Option<SocketAddr>,
    ) {
        let keys: Vec<String> = self.peers.keys().cloned().collect();
        for key in keys {
            let act = {
                let peer = self.peers.get_mut(&key).unwrap();
                let mut dst_buf = [0u8; BUF];
                let res = peer
                    .tunn
                    .decapsulate(src.map(|s| s.ip()), datagram, &mut dst_buf);
                match res {
                    TunnResult::Err(_) => continue,
                    other => action(other),
                }
            };
            if let Some(peer) = self.peers.get_mut(&key) {
                if let Some(via) = peer_relay_via {
                    peer.via_endpoint = Some(via);
                    peer.use_peer_relay = true;
                    peer.last_peer_relay = Instant::now();
                }
                if let Some(src) = src {
                    peer.endpoint = Some(src);
                    peer.last_direct = Instant::now();
                    peer.set_server_relay(false, "authenticated UDP packet");
                }
                apply(&self.socket, &self.ip_in, &self.relay_out, peer, act).await;
            }
            self.drain(&key).await;
            return;
        }
    }

    async fn drain(&mut self, key: &str) {
        loop {
            let act = {
                let peer = self.peers.get_mut(key).unwrap();
                let mut dst_buf = [0u8; BUF];
                let res = peer.tunn.decapsulate(None, &[], &mut dst_buf);
                match res {
                    TunnResult::Done | TunnResult::Err(_) => return,
                    other => action(other),
                }
            };
            if let Some(peer) = self.peers.get_mut(key) {
                apply(&self.socket, &self.ip_in, &self.relay_out, peer, act).await;
            }
        }
    }

    async fn on_tick(&mut self) {
        let now = Instant::now();
        if let Some((_, started, _)) = &self.pending_stun {
            if now.duration_since(*started) > STUN_TIMEOUT {
                if let Some((_, _, reply)) = self.pending_stun.take() {
                    let _ = reply.send(None);
                }
            }
        }
        let keys: Vec<String> = self.peers.keys().cloned().collect();
        let direct: Vec<SocketAddr> = self.peers.values().filter_map(|p| p.endpoint).collect();
        for key in keys {
            let (act, punch_due) = {
                let peer = self.peers.get_mut(&key).unwrap();
                if peer.use_peer_relay
                    && now.duration_since(peer.last_peer_relay) > PEER_RELAY_TIMEOUT
                {
                    peer.use_peer_relay = false;
                    peer.via_endpoint = None;
                }
                if peer.endpoint.is_none() && !peer.tcp_proven && !peer.use_peer_relay {
                    peer.via_endpoint = direct.first().copied();
                }
                // No proven direct path (UDP recent or TCP proven) for a while
                // -> activate relay. A still-probing TCP sender must not block
                // this, otherwise a black-holed TCP connect cuts connectivity.
                if !peer.use_relay
                    && !peer.tcp_proven
                    && !peer.use_peer_relay
                    && now.duration_since(peer.created) > Duration::from_secs(8)
                    && now.duration_since(peer.last_direct) > Duration::from_secs(10)
                {
                    peer.set_server_relay(true, "direct path idle");
                }
                // Attempt direct TCP when UDP is dead and we have TCP endpoints.
                if TCP_DIRECT
                    && peer.tcp_tx.is_none()
                    && !peer.tcp.is_empty()
                    && now.duration_since(peer.last_direct) > Duration::from_secs(5)
                    && now.duration_since(peer.last_tcp_try) > Duration::from_secs(5)
                {
                    peer.last_tcp_try = now;
                    let tcp = peer.tcp.clone();
                    let key = key.clone();
                    let tx = self.cmd_tx.clone();
                    tokio::spawn(async move {
                        for addr in tcp {
                            if let Ok(Ok(stream)) = tokio::time::timeout(
                                Duration::from_secs(3),
                                tokio::net::TcpStream::connect(addr),
                            )
                            .await
                            {
                                let _ = tx.send(Command::TcpUp { key, stream }).await;
                                return;
                            }
                        }
                    });
                }
                let mut dst_buf = [0u8; BUF];
                let res = peer.tunn.update_timers(&mut dst_buf);
                let stale = peer
                    .tunn
                    .time_since_last_handshake()
                    .is_none_or(|d| d > Duration::from_secs(30));
                if let Some(status) = &self.direct_peer {
                    let connected = !stale;
                    status
                        .send_if_modified(|ready| std::mem::replace(ready, connected) != connected);
                }
                (
                    action(res),
                    stale && now.duration_since(peer.last_punch) > PUNCH_INTERVAL,
                )
            };
            if let Some(peer) = self.peers.get_mut(&key) {
                apply(&self.socket, &self.ip_in, &self.relay_out, peer, act).await;
            }
            if punch_due {
                let peer = self.peers.get_mut(&key).unwrap();
                punch(&self.socket, &self.relay_out, peer).await;
            }
        }
    }
}

/// Bind the shared dual-stack UDP socket used for both STUN and WireGuard.
pub fn bind_udp(port: u16) -> Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let sock = Socket::new(Domain::IPV6, Type::DGRAM, Some(Protocol::UDP))?;
    sock.set_only_v6(false)?;
    sock.bind(&SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 0], port)).into())?;
    sock.set_nonblocking(true)?;
    UdpSocket::from_std(sock.into()).context("tokio udp")
}

#[cfg(test)]
mod tests;
