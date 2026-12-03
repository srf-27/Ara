use std::path::PathBuf;

use ara::DEFAULT_PORT;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "ara-server",
    about = "Ara control-plane server (signaling + STUN + rooms)"
)]
pub(crate) struct Args {
    #[command(subcommand)]
    pub(crate) cmd: Option<Cmd>,
    /// TCP (WebSocket signaling) and UDP (STUN) port.
    #[arg(long, default_value_t = DEFAULT_PORT)]
    pub(crate) port: u16,
    /// Skip the UDP STUN responder. WebSocket signaling and relay stay available.
    #[arg(long)]
    pub(crate) no_stun: bool,
    /// Snapshot of current room allocations, cleared when the server starts.
    #[arg(long, default_value = "ara-server-state.json")]
    pub(crate) state: PathBuf,
    /// Directory for rotating server logs (default: alongside the state file).
    #[arg(long)]
    pub(crate) log_dir: Option<PathBuf>,
    /// Serve wss with the generated self-signed certificate.
    #[arg(long)]
    pub(crate) tls: bool,
    /// Hostname/IP embedded in the certificate SAN.
    #[arg(long, default_value = "localhost")]
    pub(crate) tls_host: String,
}

#[derive(Subcommand)]
pub(crate) enum Cmd {
    /// Generate an access token; writes access.json and prints the validation file.
    GenAccess {
        /// Address clients should dial, e.g. vpn.example.com:23947.
        #[arg(long, default_value = "127.0.0.1:23947")]
        server: String,
        #[arg(long)]
        name: Option<String>,
    },
    /// Kick a room or a peer id at runtime (server applies it within 5s).
    Kick {
        #[arg(long)]
        room: Option<String>,
        #[arg(long)]
        id: Option<String>,
    },
    /// Print saved room allocations from disk. Use ara rooms for the live list.
    List,
}
