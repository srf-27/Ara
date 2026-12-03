use std::time::Duration;

use boringtun::noise::TunnResult;
use tokio::sync::mpsc;

use super::{action, apply, Command, Engine, BUF};

impl Engine {
    /// Wire a TCP stream as a transport: reader feeds TcpIn, writer drains a channel.
    pub(super) async fn attach_tcp(
        &mut self,
        key: &str,
        stream: tokio::net::TcpStream,
        outbound: bool,
    ) {
        let _ = stream.set_nodelay(true);
        let conn = self.next_conn;
        self.next_conn += 1;
        tracing::debug!("attach tcp conn {conn} outbound={outbound} key={key}");
        let (mut rd, mut wr) = stream.into_split();
        let (tx, mut rx) = mpsc::channel::<Vec<u8>>(256);
        let cmd_tx = self.cmd_sender();
        let cmd_tx_wr = cmd_tx.clone();
        let hint = if outbound {
            Some(key.to_string())
        } else {
            None
        };
        tokio::spawn(async move {
            use tokio::io::AsyncReadExt;
            let mut lenbuf = [0u8; 2];
            loop {
                // Idle timeout reaps a black-holed read half (healthy peers
                // send WG keepalives well within 60s).
                match tokio::time::timeout(Duration::from_secs(60), rd.read_exact(&mut lenbuf))
                    .await
                {
                    Ok(Ok(_)) => {}
                    _ => {
                        tracing::debug!("tcp reader conn {conn}: read len eof/err/idle");
                        break;
                    }
                }
                let n = u16::from_be_bytes(lenbuf) as usize;
                if n == 0 || n > BUF {
                    tracing::debug!("tcp reader conn {conn}: bad len {n}");
                    break;
                }
                let mut data = vec![0u8; n];
                if rd.read_exact(&mut data).await.is_err() {
                    tracing::debug!("tcp reader conn {conn}: read body eof/err");
                    break;
                }
                if cmd_tx
                    .send(Command::TcpIn {
                        conn,
                        key: hint.clone(),
                        data,
                    })
                    .await
                    .is_err()
                {
                    break;
                }
            }
            let _ = cmd_tx.send(Command::TcpClosed(conn)).await;
        });
        tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            while let Some(data) = rx.recv().await {
                let len = (data.len() as u16).to_be_bytes();
                // A black-holed TCP (NAT SYN proxy) never errors but stalls
                // write_all forever once the kernel buffer fills; bound it so
                // the task exits, closes the socket and triggers relay fallback.
                let res = tokio::time::timeout(Duration::from_secs(5), async {
                    wr.write_all(&len).await?;
                    wr.write_all(&data).await
                })
                .await;
                if !matches!(res, Ok(Ok(()))) {
                    tracing::debug!("tcp writer conn {conn}: write err/stalled, exiting");
                    break;
                }
            }
            // Notify the engine promptly so a dead sender is cleared and the
            // peer falls back to relay without waiting for the reader's EOF.
            let _ = cmd_tx_wr.send(Command::TcpClosed(conn)).await;
        });
        if outbound {
            if let Some(p) = self.peers.get_mut(key) {
                p.tcp_tx = Some(tx);
                // Keep relay active until TCP is proven by a received packet.
                tracing::debug!("peer {} outbound TCP attached (probing)", p.virtual_ip);
            }
        } else {
            self.tcp_writers.insert(conn, tx);
        }
    }

    fn cmd_sender(&self) -> mpsc::Sender<Command> {
        self.cmd_tx.clone()
    }

    pub(super) async fn ingest_tcp(&mut self, data: &[u8], hint: Option<String>, conn: u64) {
        let keys: Vec<String> = match hint {
            Some(k) => vec![k],
            None => self.peers.keys().cloned().collect(),
        };
        for key in keys {
            let act = {
                let Some(peer) = self.peers.get_mut(&key) else {
                    continue;
                };
                let mut dst_buf = [0u8; BUF];
                let res = peer.tunn.decapsulate(None, data, &mut dst_buf);
                match res {
                    TunnResult::Err(_) => continue,
                    other => action(other),
                }
            };
            if let Some(peer) = self.peers.get_mut(&key) {
                // A valid WG packet over TCP proves this direct path works; only
                // now disable the relay fallback.
                if !peer.tcp_proven {
                    tracing::info!("peer {} direct TCP proven", peer.virtual_ip);
                }
                peer.tcp_proven = true;
                peer.set_server_relay(false, "authenticated TCP packet");
                if peer.tcp_tx.as_ref().is_none_or(|tx| tx.is_closed()) {
                    if let Some(tx) = self.tcp_writers.remove(&conn) {
                        peer.tcp_tx = Some(tx);
                        tracing::info!("peer {} direct TCP (inbound) established", peer.virtual_ip);
                    }
                }
                apply(&self.socket, &self.ip_in, &self.relay_out, peer, act).await;
            }
            self.drain(&key).await;
            return;
        }
    }
}
