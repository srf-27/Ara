mod admin;
mod args;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use ara::engine::bind_udp;
use clap::Parser;
use tokio::net::TcpListener;

use args::Args;

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let log_dir = args.log_dir.clone().unwrap_or_else(|| {
        args.state
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."))
    });
    std::fs::create_dir_all(&log_dir).ok();
    let file_appender = tracing_appender::rolling::daily(&log_dir, "ara-server.log");
    let (non_blocking, _guard) = tracing_appender::non_blocking(file_appender);
    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_target(false)
        .with_writer(non_blocking)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    match args.cmd {
        Some(command) => admin::dispatch(command, &args.state),
        None => {
            let udp = if args.no_stun {
                None
            } else {
                Some(Arc::new(bind_udp(args.port).context("bind STUN UDP")?))
            };
            let listener = TcpListener::bind(("0.0.0.0", args.port))
                .await
                .context("bind signaling TCP")?;
            tracing::info!(
                "ara-server listening on port {} (stun: {}, log: {})",
                args.port,
                !args.no_stun,
                log_dir.display()
            );
            eprintln!(
                "ara-server listening on {} (stun: {}); log: {}",
                args.port,
                !args.no_stun,
                log_dir.display()
            );
            let tls = if args.tls {
                let (cert, key) = ara_server::tls::ensure_cert(
                    &args.state.with_file_name("server.crt"),
                    &args.state.with_file_name("server.key.pem"),
                    &args.tls_host,
                )?;
                Some(ara_server::tls::acceptor(&cert, &key)?)
            } else {
                None
            };
            ara_server::serve(listener, udp, Some(args.state), tls).await
        }
    }
}
