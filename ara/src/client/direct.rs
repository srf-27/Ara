use std::{net::Ipv4Addr, sync::Arc};

use anyhow::{Context, Result};
use tokio::sync::{mpsc, oneshot};

use super::{load_or_create_secret, UiEvent};
use crate::config::ResolvedConfig;
use crate::engine::{bind_udp, Command, Engine};
use crate::proto::PeerInfo;

/// Offline direct mode: no server, no room; one manually configured peer.
pub async fn run_direct(
    cfg: ResolvedConfig,
    ip_out: mpsc::Receiver<Vec<u8>>,
    ip_in: mpsc::Sender<Vec<u8>>,
    assigned: oneshot::Sender<Ipv4Addr>,
    events: Option<mpsc::UnboundedSender<UiEvent>>,
) -> Result<()> {
    let vip = cfg.direct_vip.context("missing own VIP for direct mode")?;
    let peer_addr = cfg.direct_peer_addr.context("missing --peer address")?;
    let peer_vip = cfg.direct_peer_vip.context("missing --peer-vip")?;
    if cfg.direct_peer_key.is_empty() {
        anyhow::bail!("missing --peer-key (peer public key)");
    }
    let socket = Arc::new(bind_udp(cfg.local_port).context("bind local UDP")?);
    let local_port = socket.local_addr()?.port();
    if let Some(tx) = &events {
        let _ = tx.send(UiEvent::DirectBound(local_port));
    }
    tracing::info!(
        "Offline UDP listening on local port {local_port}; share a reachable IP and this port"
    );
    crate::engine::decode_key(&cfg.direct_peer_key)?;
    let secret = load_or_create_secret(cfg.identity_path.as_deref());
    let (cmd_tx, cmd_rx) = mpsc::channel(256);
    let (relay_tx, mut relay_rx) = mpsc::channel::<Vec<u8>>(256);
    let (peer_status, mut status) = tokio::sync::watch::channel(false);
    let engine = Engine::new(
        socket,
        secret,
        ip_out,
        ip_in,
        relay_tx,
        cmd_rx,
        cmd_tx.clone(),
    )
    .observe_direct_peer(peer_status);
    cmd_tx
        .send(Command::AddPeer(PeerInfo {
            public_key: cfg.direct_peer_key.clone(),
            virtual_ip: peer_vip,
            candidates: vec![peer_addr],
            tcp: vec![],
            symmetric: false,
            nickname: String::new(),
        }))
        .await?;
    let _ = assigned.send(vip);
    if let Some(tx) = &events {
        let _ = tx.send(UiEvent::Welcome {
            virtual_ip: vip,
            room_code: String::new(),
        });
    }
    tracing::info!("direct mode: {vip} <-> {peer_vip} at {peer_addr}");
    tokio::select! {
        result = engine.run() => result,
        _ = async {
            loop {
                tokio::select! {
                    _ = relay_rx.recv() => {}
                    Ok(()) = status.changed() => {
                        if let Some(tx) = &events {
                            let _ = tx.send(UiEvent::DirectPeer(*status.borrow_and_update()));
                        }
                    }
                }
            }
        } => Ok(()),
    }
}
