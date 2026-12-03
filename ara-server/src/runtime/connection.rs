use std::time::Duration;
use std::{net::SocketAddr, sync::Arc};

use anyhow::{Context, Result};
use ara::proto::{self, Message};
use futures_util::{SinkExt, StreamExt};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::{broadcast, mpsc},
};
use tokio_tungstenite::{tungstenite::Message as WsMessage, WebSocketStream};

use super::{broadcast_peers, ConnCtx, Relay};
use crate::snapshot::save_state;

pub(super) async fn serve_ws<S>(ws: WebSocketStream<S>, ctx: ConnCtx, addr: SocketAddr)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    if let Err(e) = handle_conn(ws, ctx).await {
        tracing::debug!("conn {addr} ended: {e}");
    }
}

async fn handle_conn<S>(ws: WebSocketStream<S>, ctx: ConnCtx) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let ConnCtx {
        state,
        bcast,
        kick_tx,
        registry,
        state_path,
        server_key,
    } = ctx;
    let (mut sink, mut stream) = ws.split();

    let first = stream
        .next()
        .await
        .context("closed before register")?
        .context("ws read")?;
    let WsMessage::Text(text) = first else {
        anyhow::bail!("expected text register");
    };
    let Message::Register {
        network,
        secret,
        public_key,
        candidates,
        tcp,
        symmetric,
        room_code,
        room_password,
        access_token,
        nickname,
        create_room,
    } = proto::decode(&text)?
    else {
        let _ = sink
            .send(WsMessage::Text(proto::encode(&Message::Error {
                reason: "expected register".into(),
            })))
            .await;
        anyhow::bail!("expected register");
    };

    if !state.lock().await.verify_token(&access_token) {
        let _ = sink
            .send(WsMessage::Text(proto::encode(&Message::Error {
                reason: "invalid access token".into(),
            })))
            .await;
        anyhow::bail!("invalid access token");
    }

    // Access-enabled servers require proof of possession of the device key.
    if state.lock().await.access_enabled() {
        let nonce = format!(
            "{:016x}{:016x}",
            rand::random::<u64>(),
            rand::random::<u64>()
        );
        sink.send(WsMessage::Text(proto::encode(&Message::Challenge {
            nonce: nonce.clone(),
        })))
        .await?;
        let reply = tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .context("challenge timeout")?
            .context("closed during challenge")?
            .context("ws read during challenge")?;
        let WsMessage::Text(text) = reply else {
            anyhow::bail!("expected challenge reply");
        };
        let Message::ChallengeReply { proof } = proto::decode(&text)? else {
            anyhow::bail!("expected challenge reply");
        };
        let client_pub = ara::engine::decode_key(&public_key).context("client public key")?;
        if ara::engine::dh_proof(&server_key, &client_pub, &nonce) != proof {
            let _ = sink
                .send(WsMessage::Text(proto::encode(&Message::Error {
                    reason: "bad challenge proof".into(),
                })))
                .await;
            anyhow::bail!("bad challenge proof");
        }
    }

    let legacy = room_code.is_empty() && !create_room && !network.is_empty();
    if !legacy && room_code.is_empty() && !create_room {
        let rooms = state.lock().await.room_list();
        sink.send(WsMessage::Text(proto::encode(&Message::RoomList { rooms })))
            .await?;
        return Ok(());
    }

    let (relay_tx, mut relay_rx) = mpsc::unbounded_channel();
    let owner = Arc::new(());
    let joined = {
        let mut state = state.lock().await;
        let joined = (|| {
            let (code, password, nickname) = if legacy {
                // Legacy M1/M2 clients: network/secret map onto room code/password.
                (network, secret, String::new())
            } else if create_room {
                let code = state.create_room(&room_password, &public_key, &nickname)?;
                (code, room_password, nickname)
            } else {
                (room_code, room_password, nickname)
            };
            let virtual_ip = if legacy {
                state.join_room(
                    &code,
                    &password,
                    &public_key,
                    &nickname,
                    candidates,
                    tcp,
                    symmetric,
                )?
            } else {
                state.join_existing_room(
                    &code,
                    &password,
                    &public_key,
                    &nickname,
                    candidates,
                    tcp,
                    symmetric,
                )?
            };
            Ok::<_, String>((code, virtual_ip))
        })();
        if let Ok((code, _)) = &joined {
            registry
                .lock()
                .await
                .entry(code.clone())
                .or_default()
                .insert(
                    public_key.clone(),
                    Relay {
                        owner: owner.clone(),
                        tx: relay_tx,
                    },
                );
        }
        joined
    };
    let (code, vip) = match joined {
        Ok(joined) => joined,
        Err(reason) => {
            sink.send(WsMessage::Text(proto::encode(&Message::Error { reason })))
                .await?;
            return Ok(());
        }
    };

    let mut rx = bcast.subscribe();
    let mut kick_rx = kick_tx.subscribe();
    let prefix = state.lock().await.prefix();
    let welcome = sink
        .send(WsMessage::Text(proto::encode(&Message::Welcome {
            virtual_ip: vip,
            prefix,
            room_code: code.clone(),
        })))
        .await;
    if welcome.is_ok() {
        broadcast_peers(&state, &bcast, &code).await;
        save_state(&state, &state_path).await;
    }
    tracing::info!("peer {public_key} joined room {code} as {vip}");

    let result = async {
        welcome?;
        loop {
        tokio::select! {
            msg = stream.next() => {
                match msg {
                    Some(Ok(WsMessage::Text(text))) => match proto::decode(&text) {
                        Ok(Message::Candidates { candidates, tcp, symmetric }) => {
                            let mut state_guard = state.lock().await;
                            if owns_session(registry.lock().await.get(&code), &public_key, &owner) {
                                state_guard.update_candidates(&code, &public_key, candidates, tcp, symmetric);
                                drop(state_guard);
                                broadcast_peers(&state, &bcast, &code).await;
                            } else {
                                break Ok(());
                            }
                        }
                        Ok(Message::Heartbeat) => {
                            let mut state = state.lock().await;
                            if !owns_session(registry.lock().await.get(&code), &public_key, &owner) {
                                break Ok(());
                            }
                            state.heartbeat(&code, &public_key);
                        }
                        _ => {}
                    },
                    Some(Ok(WsMessage::Binary(b))) => {
                        if b.len() > 32 {
                            use base64::Engine as _;
                            let dest = base64::engine::general_purpose::STANDARD.encode(&b[..32]);
                            let reg = registry.lock().await;
                            let room = reg.get(&code);
                            if !owns_session(room, &public_key, &owner) {
                                break Ok(());
                            }
                            if let Some(relay) = room.and_then(|room| room.get(&dest)) {
                                let _ = relay.tx.send(b[32..].to_vec());
                            }
                        }
                    }
                    Some(Ok(WsMessage::Ping(p))) => { let _ = sink.send(WsMessage::Pong(p)).await; }
                    Some(Ok(_)) => {}
                    Some(Err(e)) => break Err(anyhow::anyhow!(e)),
                    None => break Ok(()),
                }
            }
            relay = relay_rx.recv() => {
                let Some(bytes) = relay else { break Ok(()) };
                if sink.send(WsMessage::Binary(bytes)).await.is_err() { break Ok(()); }
            }
            b = rx.recv() => {
                match b {
                    Ok((room, text)) if room == code => {
                        if sink.send(WsMessage::Text(text)).await.is_err() { break Ok(()); }
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => break Ok(()),
                }
            }
            k = kick_rx.recv() => {
                match k {
                    Ok((key, reason)) if key == public_key => {
                        let _ = sink.send(WsMessage::Text(proto::encode(&Message::Kicked { reason }))).await;
                        break Ok(());
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => break Ok(()),
                }
            }
        }
        }
    }.await;

    let removed = {
        let mut state = state.lock().await;
        let mut registry = registry.lock().await;
        let room = registry.get_mut(&code);
        if owns_session(room.as_deref(), &public_key, &owner) {
            if let Some(room) = room {
                room.remove(&public_key);
                if room.is_empty() {
                    registry.remove(&code);
                }
            }
            state.remove(&code, &public_key);
            true
        } else {
            false
        }
    };
    if removed {
        broadcast_peers(&state, &bcast, &code).await;
        save_state(&state, &state_path).await;
        tracing::info!("peer {public_key} left room {code}");
    }
    result
}

fn owns_session(
    room: Option<&std::collections::HashMap<String, Relay>>,
    public_key: &str,
    owner: &Arc<()>,
) -> bool {
    room.and_then(|room| room.get(public_key))
        .is_some_and(|relay| Arc::ptr_eq(&relay.owner, owner))
}

#[cfg(test)]
mod tests {
    use futures_util::{SinkExt, StreamExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio_tungstenite::{
        connect_async, tungstenite::Message as WsMessage, MaybeTlsStream, WebSocketStream,
    };

    use super::*;

    async fn register(
        url: &str,
        network: &str,
        room_code: &str,
        create_room: bool,
    ) -> (WebSocketStream<MaybeTlsStream<TcpStream>>, Message) {
        let (mut client, _) = connect_async(url).await.unwrap();
        client
            .send(WsMessage::Text(proto::encode(&Message::Register {
                network: network.into(),
                secret: String::new(),
                public_key: "same-device".into(),
                candidates: vec![],
                tcp: vec![],
                symmetric: false,
                room_code: room_code.into(),
                room_password: String::new(),
                access_token: String::new(),
                nickname: String::new(),
                create_room,
            })))
            .await
            .unwrap();
        let first = client.next().await.unwrap().unwrap().into_text().unwrap();
        (client, proto::decode(&first).unwrap())
    }

    #[tokio::test]
    async fn old_socket_cannot_remove_the_reconnected_member() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(crate::serve(listener, None, None, None));

        tokio::time::timeout(Duration::from_secs(5), async {
            let (mut old, first) = register(&url, "example", "", false).await;
            let (_current, second) = register(&url, "example", "", false).await;
            assert!(matches!(first, Message::Welcome { .. }));
            assert_eq!(first, second);
            while matches!(old.next().await, Some(Ok(WsMessage::Text(_)))) {}
            let (_, rooms) = register(&url, "", "", false).await;
            let Message::RoomList { rooms } = rooms else {
                panic!("expected room list")
            };
            assert_eq!(rooms.len(), 1);
            assert_eq!(rooms[0].members, 1);
        })
        .await
        .unwrap();
        server.abort();
    }

    #[tokio::test]
    async fn room_codes_and_snapshots_are_cleared_on_start_and_last_disconnect() {
        let dir = std::env::temp_dir().join(format!("ara-rooms-{}", crate::state::random_hex(8)));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("state.json");
        std::fs::write(
            &path,
            r#"[{"network":"OLD234","public_key":"old","virtual_ip":"10.99.0.1"},{"network":"OLD235","public_key":"old","virtual_ip":"10.99.0.1","expires_at":{"secs_since_epoch":4102444800,"nanos_since_epoch":0}}]"#,
        )
        .unwrap();
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(crate::serve(listener, None, Some(path.clone()), None));

        tokio::time::timeout(Duration::from_secs(5), async {
            let missing = Message::Error {
                reason: "room does not exist".into(),
            };
            for old in ["OLD234", "OLD235"] {
                assert_eq!(register(&url, "", old, false).await.1, missing);
            }
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "[]");
            let (creator, welcome) = register(&url, "", "", true).await;
            let Message::Welcome { room_code, .. } = welcome else {
                panic!("expected a new room")
            };
            while !std::fs::read_to_string(&path).unwrap().contains(&room_code) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            drop(creator);
            while std::fs::read_to_string(&path).unwrap() != "[]" {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            assert_eq!(register(&url, "", &room_code, false).await.1, missing);
        })
        .await
        .unwrap();
        server.abort();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
