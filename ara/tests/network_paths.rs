use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use ara::{
    engine::{bind_udp, public_key_b64, Command, Engine},
    proto::PeerInfo,
};
use boringtun::x25519::StaticSecret;
use tokio::{
    net::{TcpListener, UdpSocket},
    sync::mpsc,
    task::JoinHandle,
    time::{interval, timeout},
};

struct Node {
    vip: Ipv4Addr,
    key: String,
    port: u16,
    commands: mpsc::Sender<Command>,
    outgoing: mpsc::Sender<Vec<u8>>,
    incoming: mpsc::Receiver<Vec<u8>>,
    relay: mpsc::Receiver<Vec<u8>>,
    engine: JoinHandle<anyhow::Result<()>>,
}

impl Node {
    fn start(host: u8) -> Self {
        let socket = Arc::new(bind_udp(0).unwrap());
        let secret = StaticSecret::random_from_rng(rand::rngs::OsRng);
        let key = public_key_b64(&secret);
        let port = socket.local_addr().unwrap().port();
        let (outgoing, ip_out) = mpsc::channel(32);
        let (ip_in, incoming) = mpsc::channel(32);
        let (commands, cmd_rx) = mpsc::channel(32);
        let (relay_tx, relay) = mpsc::channel(1);
        let engine = tokio::spawn(
            Engine::new(
                socket,
                secret,
                ip_out,
                ip_in,
                relay_tx,
                cmd_rx,
                commands.clone(),
            )
            .run(),
        );
        Self {
            vip: Ipv4Addr::new(10, 99, 0, host),
            key,
            port,
            commands,
            outgoing,
            incoming,
            relay,
            engine,
        }
    }

    fn address(&self, ip: impl Into<IpAddr>) -> SocketAddr {
        SocketAddr::new(ip.into(), self.port)
    }

    async fn add_peer(
        &self,
        peer: &Self,
        udp: Vec<SocketAddr>,
        tcp: Vec<SocketAddr>,
        symmetric: bool,
    ) {
        self.commands
            .send(Command::AddPeer(PeerInfo {
                public_key: peer.key.clone(),
                virtual_ip: peer.vip,
                candidates: udp,
                tcp,
                symmetric,
                nickname: String::new(),
            }))
            .await
            .unwrap();
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        self.engine.abort();
    }
}

fn packet(from: Ipv4Addr, to: Ipv4Addr) -> Vec<u8> {
    let mut packet = vec![0; 60];
    packet[0] = 0x45;
    packet[2..4].copy_from_slice(&60u16.to_be_bytes());
    packet[8] = 64;
    packet[9] = 17;
    packet[12..16].copy_from_slice(&from.octets());
    packet[16..20].copy_from_slice(&to.octets());
    packet[20..26].copy_from_slice(&[0x80, 1, 0x80, 2, 0, 40]);
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut packet[28..]);
    packet
}

async fn deliver(source: &Node, target: &mut Node) {
    let expected = packet(source.vip, target.vip);
    timeout(Duration::from_secs(18), async {
        let mut retry = interval(Duration::from_millis(250));
        loop {
            tokio::select! {
                _ = retry.tick() => source.outgoing.send(expected.clone()).await.unwrap(),
                received = target.incoming.recv() => {
                    if received.expect("engine stopped") == expected {
                        return;
                    }
                }
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{} could not deliver to {}", source.vip, target.vip));
}

async fn udp_pair(ip: IpAddr) {
    let mut a = Node::start(1);
    let mut b = Node::start(2);
    a.add_peer(&b, vec![b.address(ip)], vec![], false).await;
    b.add_peer(&a, vec![a.address(ip)], vec![], false).await;
    deliver(&a, &mut b).await;
    deliver(&b, &mut a).await;
}

#[tokio::test]
async fn udp_ipv4_without_signaling_or_relay() {
    udp_pair(Ipv4Addr::LOCALHOST.into()).await;
}

#[tokio::test]
async fn udp_ipv6_without_signaling_or_relay() {
    udp_pair(Ipv6Addr::LOCALHOST.into()).await;
}

#[tokio::test]
async fn tcp_when_no_udp_candidate_exists() {
    let mut a = Node::start(1);
    let mut b = Node::start(2);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    a.add_peer(&b, vec![], vec![listener.local_addr().unwrap()], false)
        .await;
    b.add_peer(&a, vec![], vec![], false).await;
    let (stream, _) = timeout(Duration::from_secs(15), listener.accept())
        .await
        .unwrap()
        .unwrap();
    b.commands.send(Command::TcpAccepted(stream)).await.unwrap();
    deliver(&a, &mut b).await;
    deliver(&b, &mut a).await;
}

#[tokio::test]
async fn peer_relay_with_only_two_udp_edges() {
    let mut a = Node::start(1);
    let mut b = Node::start(2);
    let mut c = Node::start(3);
    let ip = Ipv4Addr::LOCALHOST;
    a.add_peer(&b, vec![b.address(ip)], vec![], false).await;
    b.add_peer(&a, vec![a.address(ip)], vec![], false).await;
    b.add_peer(&c, vec![c.address(ip)], vec![], false).await;
    c.add_peer(&b, vec![b.address(ip)], vec![], false).await;
    deliver(&a, &mut b).await;
    deliver(&c, &mut b).await;
    a.add_peer(&c, vec![], vec![], false).await;
    c.add_peer(&a, vec![], vec![], false).await;
    deliver(&a, &mut c).await;
    deliver(&c, &mut a).await;
}

#[tokio::test]
async fn symmetric_candidate_probe_reaches_adjacent_port() {
    let a = Node::start(1);
    let b = Node::start(2);
    let listener = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let actual = listener.local_addr().unwrap();
    let advertised = SocketAddr::new(actual.ip(), actual.port() - 1);
    a.add_peer(&b, vec![advertised], vec![], true).await;
    let mut bytes = [0; 256];
    let (len, from) = timeout(Duration::from_secs(18), async {
        let mut retry = interval(Duration::from_millis(250));
        loop {
            tokio::select! {
                _ = retry.tick() => a.outgoing.send(packet(a.vip, b.vip)).await.unwrap(),
                received = listener.recv_from(&mut bytes) => return received.unwrap(),
            }
        }
    })
    .await
    .expect("adjacent port did not receive a probe");
    assert_eq!((from.port(), len, bytes[0]), (a.port, 148, 1));
}

#[tokio::test]
async fn full_relay_queue_does_not_stall_direct_traffic() {
    let mut a = Node::start(1);
    let mut b = Node::start(2);
    let unreachable = Node::start(3);
    a.add_peer(&unreachable, vec![], vec![], false).await;
    timeout(Duration::from_secs(18), async {
        let mut retry = interval(Duration::from_millis(100));
        while a.relay.is_empty() {
            retry.tick().await;
            a.outgoing
                .send(packet(a.vip, unreachable.vip))
                .await
                .unwrap();
        }
    })
    .await
    .expect("server relay was not selected");
    for _ in 0..4 {
        a.outgoing
            .send(packet(a.vip, unreachable.vip))
            .await
            .unwrap();
    }
    let ip = Ipv4Addr::LOCALHOST;
    a.add_peer(&b, vec![b.address(ip)], vec![], false).await;
    b.add_peer(&a, vec![a.address(ip)], vec![], false).await;
    deliver(&b, &mut a).await;
    deliver(&a, &mut b).await;
    assert_eq!(a.relay.len(), 1);
}
