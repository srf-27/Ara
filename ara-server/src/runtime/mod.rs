mod connection;

use std::{collections::HashMap, sync::Arc, time::Duration};

use anyhow::{Context, Result};
use ara::{
    proto::{self, Message},
    stun,
};
use boringtun::x25519::StaticSecret;
use tokio::{
    net::{TcpListener, UdpSocket},
    sync::{broadcast, Mutex},
};

use crate::{
    snapshot::{save_state, write_snapshot},
    Alloc, State,
};
use connection::serve_ws;

#[derive(serde::Deserialize, serde::Serialize)]
pub struct KickRequest {
    pub room: Option<String>,
    pub id: Option<String>,
}

type Bcast = broadcast::Sender<(String, String)>;
type KickTx = broadcast::Sender<(String, String)>;

/// Run the control plane on an already-bound TCP listener and optional UDP
/// socket (None disables local STUN; signaling and relay still use WebSocket).
/// `state_path` records current room allocations; `access.json` and
/// `kick.json` live next to it.
pub async fn serve(
    listener: TcpListener,
    udp: Option<Arc<UdpSocket>>,
    state_path: Option<std::path::PathBuf>,
    tls: Option<tokio_rustls::TlsAcceptor>,
) -> Result<()> {
    let state = Arc::new(Mutex::new(State::new()));
    if let Some(path) = &state_path {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let _: Vec<Alloc> = serde_json::from_str(&text)
                    .with_context(|| format!("read room snapshot {}", path.display()))?;
                write_snapshot(path, &[])
                    .with_context(|| format!("clear old rooms in {}", path.display()))?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).with_context(|| format!("read {}", path.display())),
        }
        let access = path.with_file_name("access.json");
        state.lock().await.load_tokens(&access);
    }
    let (bcast, _) = broadcast::channel::<(String, String)>(256);
    let (kick_tx, _) = broadcast::channel::<(String, String)>(64);
    let registry: Registry = Arc::new(Mutex::new(HashMap::new()));
    let server_key = Arc::new(match &state_path {
        Some(path) => ara::engine::load_or_create_server_key(&path.with_file_name("server.key")),
        None => StaticSecret::random_from_rng(rand::rngs::OsRng),
    });

    if let Some(udp) = udp {
        tokio::spawn(async move {
            let mut buf = [0u8; 2048];
            loop {
                match udp.recv_from(&mut buf).await {
                    Ok((n, src)) => {
                        if let Some(txid) = stun::parse_request(&buf[..n]) {
                            tracing::debug!("stun request from {src}");
                            let resp = stun::encode_response(&txid, src);
                            let _ = udp.send_to(&resp, src).await;
                        }
                    }
                    Err(e) => {
                        tracing::warn!("stun recv: {e}");
                        break;
                    }
                }
            }
        });
    }

    {
        let state = state.clone();
        let bcast = bcast.clone();
        let kick_tx = kick_tx.clone();
        let state_path = state_path.clone();
        let registry = registry.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(5));
            loop {
                tick.tick().await;
                let swept = {
                    let mut state = state.lock().await;
                    let swept = state.sweep();
                    if !swept.is_empty() {
                        let mut registry = registry.lock().await;
                        for code in &swept {
                            if let Some(sessions) = registry.get_mut(code) {
                                sessions.retain(|key, _| state.has_peer(code, key));
                                if sessions.is_empty() {
                                    registry.remove(code);
                                }
                            }
                        }
                    }
                    swept
                };
                if !swept.is_empty() {
                    save_state(&state, &state_path).await;
                }
                for room in swept {
                    broadcast_peers(&state, &bcast, &room).await;
                }
                if let Some(path) = &state_path {
                    let kick_path = path.with_file_name("kick.json");
                    if let Ok(text) = std::fs::read_to_string(&kick_path) {
                        if let Ok(req) = serde_json::from_str::<KickRequest>(&text) {
                            let mut st = state.lock().await;
                            let mut hit = Vec::new();
                            if let Some(room) = req.room {
                                hit.extend(st.kick_room(&room));
                            }
                            if let Some(id) = req.id {
                                hit.extend(st.kick_peer(&id));
                            }
                            drop(st);
                            save_state(&state, &state_path).await;
                            for key in hit {
                                let _ = kick_tx.send((key, "kicked by server".into()));
                            }
                            let _ = std::fs::remove_file(&kick_path);
                        }
                    }
                }
            }
        });
    }

    loop {
        let (stream, addr) = listener.accept().await?;
        let _ = stream.set_nodelay(true);
        let ctx = ConnCtx {
            state: state.clone(),
            bcast: bcast.clone(),
            kick_tx: kick_tx.clone(),
            registry: registry.clone(),
            state_path: state_path.clone(),
            server_key: server_key.clone(),
        };
        let tls = tls.clone();
        tokio::spawn(async move {
            match tls {
                Some(acceptor) => match acceptor.accept(stream).await {
                    Ok(s) => match tokio_tungstenite::accept_async(s).await {
                        Ok(ws) => serve_ws(ws, ctx, addr).await,
                        Err(e) => tracing::debug!("ws handshake {addr}: {e}"),
                    },
                    Err(e) => tracing::debug!("tls accept {addr}: {e}"),
                },
                None => match tokio_tungstenite::accept_async(stream).await {
                    Ok(ws) => serve_ws(ws, ctx, addr).await,
                    Err(e) => tracing::debug!("ws handshake {addr}: {e}"),
                },
            }
        });
    }
}

type Registry = Arc<Mutex<HashMap<String, HashMap<String, Relay>>>>;

struct Relay {
    owner: Arc<()>,
    tx: tokio::sync::mpsc::UnboundedSender<Vec<u8>>,
}

#[derive(Clone)]
struct ConnCtx {
    state: Arc<Mutex<State>>,
    bcast: Bcast,
    kick_tx: KickTx,
    registry: Registry,
    state_path: Option<std::path::PathBuf>,
    server_key: Arc<StaticSecret>,
}

async fn broadcast_peers(state: &Arc<Mutex<State>>, bcast: &Bcast, code: &str) {
    let peers = state.lock().await.peers(code);
    let msg = proto::encode(&Message::Peers { peers });
    let _ = bcast.send((code.to_string(), msg));
}
