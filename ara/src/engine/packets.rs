use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use base64::Engine as _;
use boringtun::noise::TunnResult;
use tokio::{net::UdpSocket, sync::mpsc, time::Instant};

use super::{Peer, BUF, PEER_RELAY_HEADER, PEER_RELAY_MAGIC, PREDICT_SPAN};

pub(super) enum Action {
    Send(Vec<u8>),
    ToTun(Vec<u8>),
    None,
}

pub(super) fn action(res: TunnResult<'_>) -> Action {
    match res {
        TunnResult::WriteToNetwork(b) => Action::Send(b.to_vec()),
        TunnResult::WriteToTunnelV4(b, _) | TunnResult::WriteToTunnelV6(b, _) => {
            Action::ToTun(b.to_vec())
        }
        _ => Action::None,
    }
}

/// Our socket is dual-stack IPv6; Windows requires IPv4 targets to be
/// v4-mapped or sendto fails with WSAEFAULT.
pub(super) fn target(addr: SocketAddr) -> SocketAddr {
    match addr {
        SocketAddr::V4(v4) => SocketAddr::new(IpAddr::V6(v4.ip().to_ipv6_mapped()), v4.port()),
        v6 => v6,
    }
}

pub(super) fn predict_ports(candidates: &[SocketAddr], span: u16) -> Vec<SocketAddr> {
    let mut out = Vec::new();
    for c in candidates.iter().filter(|c| c.is_ipv4()) {
        for d in 1..=span {
            let Some(port) = c.port().checked_add(d) else {
                break;
            };
            let mut p = *c;
            p.set_port(port);
            out.push(p);
        }
    }
    out.sort();
    out.dedup();
    out
}

pub(super) fn peer_relay_frame(dest: &[u8; 32], wg: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(PEER_RELAY_HEADER + wg.len());
    frame.extend_from_slice(PEER_RELAY_MAGIC);
    frame.extend_from_slice(dest);
    frame.extend_from_slice(wg);
    frame
}

pub(super) fn peer_key(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Non-blocking TCP send. The engine is a single loop; awaiting a TCP writer
/// that stalls on a black-holed connection (NAT SYN proxy) would freeze it.
/// Returns true if the sender accepted the bytes. A dead sender is dropped and
/// the peer reverts to relay; a merely full (busy/stalled) sender is kept — the
/// writer's write timeout reaps it if it never drains.
fn send_tcp(peer: &mut Peer, bytes: &[u8]) -> bool {
    let Some(tx) = &peer.tcp_tx else { return false };
    match tx.try_send(bytes.to_vec()) {
        Ok(()) => true,
        Err(mpsc::error::TrySendError::Closed(_)) => {
            peer.tcp_tx = None;
            peer.tcp_proven = false;
            peer.set_server_relay(true, "TCP writer closed");
            false
        }
        Err(mpsc::error::TrySendError::Full(_)) => false,
    }
}

pub(super) async fn apply(
    socket: &UdpSocket,
    ip_in: &mpsc::Sender<Vec<u8>>,
    relay_out: &mpsc::Sender<Vec<u8>>,
    peer: &mut Peer,
    act: Action,
) {
    match act {
        Action::Send(bytes) => {
            // WG type 1 = handshake initiation; spray only while punching so
            // relay/TCP fallback and established paths stay untouched.
            if peer.symmetric
                && peer.endpoint.is_none()
                && !peer.tcp_proven
                && !peer.use_peer_relay
                && bytes.first() == Some(&1)
            {
                for t in predict_ports(&peer.candidates, PREDICT_SPAN) {
                    let _ = socket.send_to(&bytes, target(t)).await;
                }
            }
            if peer.endpoint.is_none() && !peer.tcp_proven {
                if let Some(via) = peer.via_endpoint {
                    let frame = peer_relay_frame(&peer.key_bytes, &bytes);
                    let _ = socket.send_to(&frame, target(via)).await;
                    if peer.use_peer_relay {
                        return;
                    }
                }
            }
            let direct_recent =
                Instant::now().duration_since(peer.last_direct) < Duration::from_secs(10);
            if !direct_recent {
                let tcp_ok = send_tcp(peer, &bytes);
                if tcp_ok && peer.tcp_proven {
                    return;
                }
                if peer.use_relay {
                    let mut frame = peer.key_bytes.to_vec();
                    frame.extend_from_slice(&bytes);
                    // Non-blocking: a saturated relay must not stall the loop
                    // (it still needs to drain inbound ACKs). Drop on full.
                    let _ = relay_out.try_send(frame);
                    return;
                }
            }
            let targets: Vec<SocketAddr> = match peer.endpoint {
                Some(ep) => vec![ep],
                None => peer.candidates.clone(),
            };
            for t in targets {
                let _ = socket.send_to(&bytes, target(t)).await;
            }
        }
        Action::ToTun(bytes) => {
            let _ = ip_in.try_send(bytes);
        }
        Action::None => {}
    }
}

pub(super) async fn punch(socket: &UdpSocket, relay_out: &mpsc::Sender<Vec<u8>>, peer: &mut Peer) {
    peer.last_punch = Instant::now();
    let mut dst_buf = [0u8; BUF];
    let res = peer.tunn.format_handshake_initiation(&mut dst_buf, false);
    if let TunnResult::WriteToNetwork(bytes) = res {
        send_tcp(peer, bytes);
        if peer.use_relay {
            let mut frame = peer.key_bytes.to_vec();
            frame.extend_from_slice(bytes);
            let _ = relay_out.try_send(frame);
        }
        for c in &peer.candidates {
            let _ = socket.send_to(bytes, target(*c)).await;
        }
    }
}
