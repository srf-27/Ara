mod args;
mod tunnel;

use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use ara::config::{ClientConfig, ResolvedConfig};
use clap::Parser;
use tokio::sync::{mpsc, oneshot};

use args::{Cli, Command};
use tunnel::run_tun;

pub(crate) async fn run() -> Result<()> {
    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_target(false)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,wintun::log=off".into()),
        )
        .init();
    let cli = Cli::parse();
    match cli.command {
        Command::Rooms { access } => return list_rooms(&access).await,
        Command::Id => {
            println!("{}", ara::client::own_public_key(None));
            Ok(())
        }
        Command::Send { to, file } => {
            let addr: SocketAddr = to
                .parse()
                .or_else(|_| format!("{to}:{}", ara::transfer::TRANSFER_PORT).parse())?;
            ara::transfer::send(addr, file).await
        }
        Command::Recv {
            dir,
            port,
            auto_accept,
        } => {
            ara::transfer::serve(dir, port, auto_accept).await
        }
        Command::IpConnect {
            peer,
            peer_key,
            peer_vip,
            vip,
            port,
            nickname,
        } => {
            let peer_addr: SocketAddr = peer.parse().context("--peer must be IP:port")?;
            let own_vip: Ipv4Addr = vip.parse().context("invalid --virtual-ip")?;
            let peer_ip: Ipv4Addr = peer_vip.parse().context("invalid --peer-virtual-ip")?;
            let cfg = ResolvedConfig {
                network: String::new(),
                secret: String::new(),
                server_host: String::new(),
                server_port: 0,
                local_port: port,
                tcp_port: 0,
                identity_path: None,
                room_code: String::new(),
                room_password: String::new(),
                access_token: String::new(),
                server_pub: String::new(),
                server_cert_pem: String::new(),
                nickname: nickname.unwrap_or_default(),
                create_room: false,
                direct_peer_addr: Some(peer_addr),
                direct_peer_key: peer_key,
                direct_peer_vip: Some(peer_ip),
                direct_vip: Some(own_vip),
            };
            let (from_tun_tx, from_tun_rx) = mpsc::channel::<Vec<u8>>(256);
            let (to_tun_tx, to_tun_rx) = mpsc::channel::<Vec<u8>>(256);
            let (assigned_tx, assigned_rx) = oneshot::channel();
            let client = tokio::spawn(ara::client::run_direct(
                cfg,
                from_tun_rx,
                to_tun_tx,
                assigned_tx,
                None,
            ));
            let vip = assigned_rx.await.context("direct mode failed to start")?;
            let result = run_tun(vip, from_tun_tx, to_tun_rx).await;
            client.abort();
            result
        }
        Command::Up {
            config,
            network,
            secret,
            server,
            port,
            tcp_port,
            identity,
            room,
            password,
            nickname,
            create,
            access,
        } => {
            let file_cfg = match config {
                Some(path) => ClientConfig::from_file(&path)?,
                None => {
                    let default = PathBuf::from("ara.toml");
                    if default.exists() {
                        ClientConfig::from_file(&default)?
                    } else {
                        ClientConfig::default()
                    }
                }
            };
            let cfg = file_cfg
                .merge_cli(
                    network, secret, server, port, tcp_port, identity, room, password, nickname,
                    create, access,
                )
                .validate()?;
            let (from_tun_tx, from_tun_rx) = mpsc::channel::<Vec<u8>>(256);
            let (to_tun_tx, to_tun_rx) = mpsc::channel::<Vec<u8>>(256);
            let (assigned_tx, assigned_rx) = oneshot::channel();
            let client = tokio::spawn(async move {
                if let Err(e) =
                    ara::client::run(cfg, from_tun_rx, to_tun_tx, assigned_tx, None).await
                {
                    eprintln!("client stopped: {e:#}");
                }
            });
            let vip = assigned_rx.await.context(
                "failed to join room (wrong password/full room, or client exited; see logs)",
            )?;
            let result = run_tun(vip, from_tun_tx, to_tun_rx).await;
            client.abort();
            result
        }
    }
}

async fn list_rooms(access: &Path) -> Result<()> {
    let af: ara::config::AccessFile = serde_json::from_str(
        &std::fs::read_to_string(access)
            .with_context(|| format!("read access file {}", access.display()))?,
    )
    .context("parse access file")?;
    let rooms =
        ara::client::fetch_rooms(&af.server, &af.cert_pem, &af.token, &af.server_pub).await?;
    for r in rooms {
        println!(
            "{}  creator={}  {}/{}",
            r.code, r.creator, r.members, r.limit
        );
    }
    Ok(())
}
