//! Client control plane and network session lifecycle.

mod direct;
mod identity;
mod signaling;
#[cfg(test)]
mod tests;

pub use direct::run_direct;
pub use identity::own_public_key;
pub use signaling::fetch_rooms;

use std::{net::Ipv4Addr, sync::Arc, time::Duration};

use anyhow::{Context, Result};
use boringtun::x25519::PublicKey;
use tokio::sync::{mpsc, oneshot};

use crate::config::ResolvedConfig;
use crate::engine::{bind_udp, encode_key, Command, Engine};
use crate::proto::PeerInfo;
use crate::room_state::RoomSnapshot;
use identity::load_or_create_secret;

#[derive(Debug)]
struct FatalAuth(String);
impl std::fmt::Display for FatalAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for FatalAuth {}

#[derive(Debug)]
struct FatalKicked(String);
impl std::fmt::Display for FatalKicked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "kicked: {}", self.0)
    }
}
impl std::error::Error for FatalKicked {}

/// Events surfaced to the GUI; the CLI ignores them.
#[derive(Debug, Clone)]
pub enum UiEvent {
    Welcome {
        virtual_ip: Ipv4Addr,
        room_code: String,
    },
    Peers(Vec<PeerInfo>),
    Kicked(String),
    DirectBound(u16),
    DirectPeer(bool),
}

/// Run the client forever (reconnecting), until a fatal error.
pub async fn run(
    mut cfg: ResolvedConfig,
    ip_out: mpsc::Receiver<Vec<u8>>,
    ip_in: mpsc::Sender<Vec<u8>>,
    assigned: oneshot::Sender<Ipv4Addr>,
    events: Option<mpsc::UnboundedSender<UiEvent>>,
) -> Result<()> {
    let socket = Arc::new(bind_udp(cfg.local_port).context("bind local UDP")?);
    let local_port = socket.local_addr()?.port();
    let secret = load_or_create_secret(cfg.identity_path.as_deref());
    let public_key = encode_key(&PublicKey::from(&secret));
    let (cmd_tx, cmd_rx) = mpsc::channel(256);
    let (relay_tx, mut relay_rx) = mpsc::channel::<Vec<u8>>(256);
    let engine = Engine::new(
        socket.clone(),
        secret.clone(),
        ip_out,
        ip_in,
        relay_tx,
        cmd_rx,
        cmd_tx.clone(),
    );
    tokio::spawn(async move {
        if let Err(e) = engine.run().await {
            tracing::error!("data plane stopped: {e}");
        }
    });

    // Direct-TCP fallback listener.
    let tcp_port = cfg.tcp_port;
    match tokio::net::TcpListener::bind(("0.0.0.0", tcp_port)).await {
        Ok(listener) => {
            let tx = cmd_tx.clone();
            tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    if tx.send(Command::TcpAccepted(stream)).await.is_err() {
                        break;
                    }
                }
            });
        }
        Err(e) => tracing::warn!("TCP fallback listener on {tcp_port}: {e}"),
    }

    let mut assigned = Some(assigned);
    let mut snapshot = crate::room_state::load().unwrap_or_default();
    let mut backoff = Duration::from_secs(1);
    loop {
        let outcome = signaling::session(
            &cfg,
            local_port,
            tcp_port,
            &public_key,
            &secret,
            &cmd_tx,
            &mut relay_rx,
            &mut assigned,
            &mut snapshot,
            &events,
        )
        .await;
        reuse_created_room(&mut cfg, &assigned, &snapshot);
        // Persist the last known room/VIP/member table on every disconnect or
        // explicit exit, before the reconnect backoff.
        let _ = crate::room_state::save(&snapshot);
        match outcome {
            Ok(()) => tracing::info!("signaling closed, reconnecting"),
            Err(e) if e.is::<FatalAuth>() => {
                tracing::error!("{e}");
                return Err(e);
            }
            Err(e) if e.is::<FatalKicked>() => {
                tracing::error!("{e}");
                return Err(e);
            }
            Err(e) => tracing::warn!("signaling error: {e}"),
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(30));
    }
}

fn reuse_created_room(
    cfg: &mut ResolvedConfig,
    assigned: &Option<oneshot::Sender<Ipv4Addr>>,
    snapshot: &RoomSnapshot,
) {
    if cfg.create_room && assigned.is_none() && !snapshot.room_code.is_empty() {
        cfg.create_room = false;
        cfg.room_code = snapshot.room_code.clone();
    }
}
