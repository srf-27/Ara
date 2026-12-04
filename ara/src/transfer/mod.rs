//! File transfer over the room's virtual network: one TCP connection per file,
//! request/accept handshake, 64 KiB chunks with offsets, resumable via
//! per-file checkpoints, SHA-256 verified end to end.

mod queue;
mod receive;
mod send;
mod wire;

use std::time::Duration;

pub use queue::{Inbox, InboxAction};
pub use receive::{
    serve, serve_listener, serve_listener_events, serve_listener_with, serve_queued, serve_with,
    Acceptor, Incoming, Notify, ReceiveEvent, ReceiveNotify,
};
pub use send::{send, send_with, SendStage};

pub const TRANSFER_PORT: u16 = 43001;
const CHUNK: usize = 64 * 1024;

const IO_TIMEOUT: Duration = Duration::from_secs(60);
const KEEP_ALIVE: Duration = Duration::from_secs(2);
const KEEP_ALIVE_TIMEOUT: Duration = Duration::from_secs(8);
