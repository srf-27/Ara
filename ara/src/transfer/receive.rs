use std::{
    net::SocketAddr,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use anyhow::{bail, Context, Result};
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

use super::{
    queue::{self, Inbox, State},
    wire::{hash_file, read_json, write_json, Final, Reply, ReplyStatus, Request},
    CHUNK, IO_TIMEOUT,
};

#[cfg(test)]
mod tests;

#[derive(Serialize, Deserialize)]
struct Checkpoint {
    size: u64,
    sha256: String,
    offset: u64,
    prefix: String,
}

const STAGING: &str = ".ara-transfers";
const CHECKPOINT_INTERVAL: u64 = 1024 * 1024;
fn sanitize(name: &str) -> Result<String> {
    let path = Path::new(name);
    if path.is_absolute() {
        bail!("absolute path rejected");
    }
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => bail!("unsafe file name rejected"),
        }
    }
    let base = out
        .file_name()
        .and_then(|s| s.to_str())
        .context("invalid file name")?
        .to_string();
    if base.eq_ignore_ascii_case(STAGING)
        || (cfg!(windows) && (base.ends_with(['.', ' ']) || base.contains(':')))
    {
        bail!("reserved file name");
    }
    Ok(base)
}

fn ask_accept(name: &str, size: u64) -> bool {
    println!("incoming file: {name} ({size} bytes). accept? [y/N]");
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    matches!(line.trim(), "y" | "Y" | "yes")
}

/// An incoming transfer request presented to the receiver for confirmation.
#[derive(Debug, Clone)]
pub struct Incoming {
    pub name: String,
    pub size: u64,
    pub source: SocketAddr,
    pub already_saved: bool,
}

/// Decides whether to accept a request; may await user interaction.
pub type Acceptor = Arc<
    dyn Fn(Incoming) -> BoxFuture<'static, std::result::Result<(), &'static str>> + Send + Sync,
>;
/// Progress lines for the receiver's UI or console.
pub enum ReceiveEvent {
    Saved(String),
    Rejected { name: String, reason: &'static str },
    Failed(String),
}

impl std::fmt::Display for ReceiveEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Saved(name) => write!(f, "接收完成：{name}（SHA-256 校验通过）"),
            Self::Rejected { name, reason } => write!(f, "未接收：{name}（{reason}）"),
            Self::Failed(error) => write!(f, "传输失败：{error}"),
        }
    }
}

pub type Notify = Arc<dyn Fn(String) + Send + Sync>;
pub type ReceiveNotify = Arc<dyn Fn(ReceiveEvent) + Send + Sync>;

fn cli_acceptor(auto_accept: bool) -> Acceptor {
    Arc::new(move |req| {
        if auto_accept {
            return Box::pin(async { Ok(()) });
        }
        Box::pin(async move {
            tokio::task::spawn_blocking(move || ask_accept(&req.name, req.size))
                .await
                .unwrap_or(false)
                .then_some(())
                .ok_or("rejected")
        })
    })
}

fn cli_notify() -> Notify {
    Arc::new(|s| println!("{s}"))
}

/// Serve incoming transfer requests; `auto_accept` skips the interactive prompt.
pub async fn serve(dir: PathBuf, port: u16, auto_accept: bool) -> Result<()> {
    serve_with(dir, port, cli_acceptor(auto_accept), cli_notify()).await
}

/// Serve with a custom accept decision (e.g. a GUI confirmation dialog) and
/// progress notifications.
pub async fn serve_with(dir: PathBuf, port: u16, accept: Acceptor, notify: Notify) -> Result<()> {
    let listener = TcpListener::bind(("0.0.0.0", port))
        .await
        .with_context(|| format!("bind transfer port {port}"))?;
    serve_listener_with(listener, dir, accept, notify).await
}

pub async fn serve_listener(listener: TcpListener, dir: PathBuf, auto_accept: bool) -> Result<()> {
    serve_listener_with(listener, dir, cli_acceptor(auto_accept), cli_notify()).await
}

pub async fn serve_listener_with(
    listener: TcpListener,
    dir: PathBuf,
    accept: Acceptor,
    notify: Notify,
) -> Result<()> {
    serve_listener_events(
        listener,
        dir,
        accept,
        Arc::new(move |event| notify(event.to_string())),
    )
    .await
}

pub async fn serve_listener_events(
    listener: TcpListener,
    dir: PathBuf,
    accept: Acceptor,
    notify: ReceiveNotify,
) -> Result<()> {
    serve_transfers(listener, dir, Receiver::Interactive(accept), notify).await
}

pub async fn serve_queued(
    listener: TcpListener,
    dir: PathBuf,
    inbox: Inbox,
    notify: ReceiveNotify,
) -> Result<()> {
    serve_transfers(listener, dir, Receiver::Queued(inbox), notify).await
}

#[derive(Clone)]
enum Receiver {
    Interactive(Acceptor),
    Queued(Inbox),
}

async fn serve_transfers(
    listener: TcpListener,
    dir: PathBuf,
    receiver: Receiver,
    notify: ReceiveNotify,
) -> Result<()> {
    let mut transfers = tokio::task::JoinSet::new();
    loop {
        let (stream, source) = tokio::select! {
            result = listener.accept() => result?,
            _ = transfers.join_next(), if !transfers.is_empty() => continue,
        };
        let dir = dir.clone();
        let receiver = receiver.clone();
        let notify = notify.clone();
        transfers.spawn(async move {
            if let Err(e) = handle(stream, source, dir, &receiver, &notify).await {
                notify(ReceiveEvent::Failed(format!("{e:#}")));
            }
        });
    }
}

pub(super) async fn reply(
    stream: &mut TcpStream,
    result: std::result::Result<u64, &str>,
    status: Option<ReplyStatus>,
) -> Result<()> {
    let response = match result {
        Ok(offset) => Reply {
            accept: true,
            offset,
            reason: String::new(),
            status,
        },
        Err(reason) => Reply {
            accept: false,
            offset: 0,
            reason: reason.into(),
            status,
        },
    };
    tokio::time::timeout(IO_TIMEOUT, write_json(stream, &response)).await?
}

async fn handle(
    mut stream: TcpStream,
    source: SocketAddr,
    dir: PathBuf,
    receiver: &Receiver,
    notify: &ReceiveNotify,
) -> Result<()> {
    let req: Request = tokio::time::timeout(IO_TIMEOUT, read_json(&mut stream)).await??;
    let name = sanitize(&req.name)?;
    if req.sha256.len() != 64 || !req.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return reply(&mut stream, Err("invalid SHA-256"), None).await;
    }
    let (mut ticket, dest) = match receiver {
        Receiver::Queued(inbox) => {
            let Some(mut ticket) = inbox.register(name.clone(), source.ip(), req.size, req.queue)
            else {
                return reply(
                    &mut stream,
                    Err("receiver busy; retry"),
                    req.queue.then_some(ReplyStatus::Busy),
                )
                .await;
            };
            if let Some(reason) = ticket.wait(&mut stream).await? {
                notify(ReceiveEvent::Rejected { name, reason });
                return Ok(());
            }
            (Some(ticket), None)
        }
        Receiver::Interactive(accept) => {
            let dest = match destination(&dir, &name, &req).await {
                Ok(dest) => dest,
                Err(error) => return preparation_failed(&mut stream, error).await,
            };
            if let Err(reason) = accept(Incoming {
                name: name.clone(),
                size: req.size,
                source,
                already_saved: dest.already_saved,
            })
            .await
            {
                notify(ReceiveEvent::Rejected { name, reason });
                return reply(&mut stream, Err(reason), None).await;
            }
            (None, Some(dest))
        }
    };
    let prepare = async {
        let dest = match dest {
            Some(dest) => dest,
            None => destination(&dir, &name, &req).await?,
        };
        let partial = prepare_payload(&dest, &req).await?;
        Ok((dest, partial))
    };
    let prepared = if ticket.is_some() && req.queue {
        queue::while_preparing(&mut stream, prepare).await
    } else {
        prepare.await
    };
    let result = match prepared {
        Ok((dest, Some(partial))) => {
            receive(&mut stream, &req, &dest, partial, notify, &name).await
        }
        Ok((_dest, None)) => {
            async {
                reply(&mut stream, Ok(req.size), None).await?;
                finish(&mut stream, &name, notify, Ok(())).await
            }
            .await
        }
        Err(error) => preparation_failed(&mut stream, error).await,
    };
    if let Some(ticket) = ticket.take() {
        match &result {
            Ok(()) => ticket.finish(State::Saved, None),
            Err(error) if disconnected(error) => ticket.finish(State::Disconnected, None),
            Err(error) => ticket.finish(State::Failed, Some(format!("{error:#}"))),
        }
    }
    result
}

fn disconnected(error: &anyhow::Error) -> bool {
    error.chain().any(|error| {
        error.is::<tokio::time::error::Elapsed>()
            || error.downcast_ref::<std::io::Error>().is_some_and(|error| {
                matches!(
                    error.kind(),
                    std::io::ErrorKind::UnexpectedEof
                        | std::io::ErrorKind::ConnectionReset
                        | std::io::ErrorKind::ConnectionAborted
                        | std::io::ErrorKind::BrokenPipe
                        | std::io::ErrorKind::NotConnected
                )
            })
    })
}

async fn preparation_failed(stream: &mut TcpStream, error: anyhow::Error) -> Result<()> {
    if !disconnected(&error) {
        reply(stream, Err(&format!("{error:#}")), None).await?;
    }
    Err(error)
}

struct Destination {
    path: PathBuf,
    staging: PathBuf,
    already_saved: bool,
    _lock: std::fs::File,
}

async fn destination(dir: &Path, name: &str, req: &Request) -> Result<Destination> {
    let path = dir.join(name);
    tokio::fs::create_dir_all(dir).await?;
    let root = dir.join(STAGING);
    create_staging_dir(&root).await?;
    let staging = root.join(name);
    create_staging_dir(&staging).await?;
    let lock = tokio::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(staging.join("lock"))
        .await?
        .into_std()
        .await;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            bail!("busy: destination is in use");
        }
        Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
    }

    let already_saved = match tokio::fs::symlink_metadata(&path).await {
        Ok(meta) if meta.is_file() && meta.len() == req.size => {
            if hash_file(&path).await? != req.sha256 {
                bail!("file already exists; rename and retry");
            }
            true
        }
        Ok(_) => bail!("file already exists; rename and retry"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(e.into()),
    };
    Ok(Destination {
        path,
        staging,
        already_saved,
        _lock: lock,
    })
}

async fn finish(
    stream: &mut (impl tokio::io::AsyncWrite + Unpin),
    name: &str,
    notify: &ReceiveNotify,
    result: Result<()>,
) -> Result<()> {
    let reason = match &result {
        Ok(()) => {
            notify(ReceiveEvent::Saved(name.to_owned()));
            String::new()
        }
        Err(e) => format!("{e:#}"),
    };
    let response = Final {
        ok: result.is_ok(),
        reason,
    };
    let ack = tokio::time::timeout(IO_TIMEOUT, write_json(stream, &response))
        .await
        .context("send completion timed out")
        .and_then(|result| result);
    result?;
    if let Err(error) = ack {
        tracing::warn!("file saved, but the final transfer acknowledgement failed: {error:#}");
    }
    Ok(())
}

async fn create_staging_dir(path: &Path) -> Result<()> {
    let result = tokio::fs::create_dir(path).await;
    if let Err(error) = result {
        if error.kind() != std::io::ErrorKind::AlreadyExists
            || !tokio::fs::symlink_metadata(path).await?.is_dir()
        {
            return Err(error)
                .with_context(|| format!("prepare staging directory {}", path.display()));
        }
    }
    Ok(())
}

struct Partial {
    file: tokio::fs::File,
    offset: u64,
    digest: Sha256,
}

async fn prepare_payload(dest: &Destination, req: &Request) -> Result<Option<Partial>> {
    if dest.already_saved {
        if hash_file(&dest.path).await? != req.sha256 {
            bail!("destination changed; rename and retry");
        }
        return Ok(None);
    }
    let partial = dest.staging.join("data.part");
    let state = dest.staging.join("checkpoint.json");
    let verified = dest.staging.join("verified");
    let mut buf = vec![0u8; CHUNK];
    // The verified name may also link to a previously published file. Never open it for writing.
    tokio::fs::remove_file(&verified)
        .await
        .or_else(ignore_missing)?;
    if tokio::fs::symlink_metadata(&partial)
        .await
        .is_ok_and(|meta| !meta.is_file())
    {
        bail!("invalid temporary file");
    }
    let mut file = tokio::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&partial)
        .await?;
    let (offset, digest) = resume(&mut file, &state, req, &mut buf).await?;
    file.set_len(offset).await?;
    file.seek(std::io::SeekFrom::Start(offset)).await?;
    Ok(Some(Partial {
        file,
        offset,
        digest,
    }))
}

async fn receive(
    stream: &mut TcpStream,
    req: &Request,
    dest: &Destination,
    Partial {
        mut file,
        mut offset,
        mut digest,
    }: Partial,
    notify: &ReceiveNotify,
    name: &str,
) -> Result<()> {
    let staging = &dest.staging;
    let partial = staging.join("data.part");
    let state = staging.join("checkpoint.json");
    let verified = staging.join("verified");
    let mut buf = vec![0u8; CHUNK];
    reply(stream, Ok(offset), None).await?;
    let result = async {
        let mut saved = offset;
        while offset < req.size {
            let len =
                tokio::time::timeout(IO_TIMEOUT, read_chunk(stream, offset, req.size, &mut buf))
                    .await
                    .context("receive timed out")??;
            file.write_all(&buf[..len]).await?;
            digest.update(&buf[..len]);
            offset += len as u64;
            if offset - saved >= CHECKPOINT_INTERVAL || offset == req.size {
                file.sync_data().await?;
                let record = Checkpoint {
                    size: req.size,
                    sha256: req.sha256.clone(),
                    offset,
                    prefix: format!("{:x}", digest.clone().finalize()),
                };
                let pending = staging.join("checkpoint.tmp");
                tokio::fs::remove_file(&pending)
                    .await
                    .or_else(ignore_missing)?;
                let mut checkpoint = tokio::fs::File::create_new(&pending).await?;
                checkpoint.write_all(&serde_json::to_vec(&record)?).await?;
                checkpoint.sync_all().await?;
                drop(checkpoint);
                tokio::fs::rename(&pending, &state).await?;
                saved = offset;
            }
        }
        file.sync_all().await?;
        drop(file);
        if hash_file(&partial).await? != req.sha256 {
            tokio::fs::remove_file(&state)
                .await
                .or_else(ignore_missing)?;
            bail!("checksum mismatch");
        }
        tokio::fs::rename(&partial, &verified).await?;
        if let Err(error) = tokio::fs::hard_link(&verified, &dest.path).await {
            tokio::fs::rename(&verified, &partial).await?;
            return Err(error).context("publish verified file without overwriting destination");
        }
        // Invalidate the checkpoint before unlinking the staging name.
        if let Err(e) = tokio::fs::remove_file(&state).await.or_else(ignore_missing) {
            tracing::warn!("remove checkpoint after publishing: {e}");
        }
        if let Err(e) = tokio::fs::remove_file(&verified).await {
            tracing::warn!("remove temporary link after publishing: {e}");
        }
        Ok(())
    }
    .await;
    finish(stream, name, notify, result).await
}

fn ignore_missing(error: std::io::Error) -> std::io::Result<()> {
    if error.kind() == std::io::ErrorKind::NotFound {
        Ok(())
    } else {
        Err(error)
    }
}

async fn resume(
    file: &mut tokio::fs::File,
    state: &Path,
    req: &Request,
    buf: &mut [u8],
) -> Result<(u64, Sha256)> {
    if let Ok(bytes) = tokio::fs::read(state).await {
        if let Ok(record) = serde_json::from_slice::<Checkpoint>(&bytes) {
            if record.size == req.size
                && record.sha256 == req.sha256
                && record.offset <= req.size
                && record.offset <= file.metadata().await?.len()
            {
                let mut digest = Sha256::new();
                let mut remaining = record.offset;
                while remaining > 0 {
                    let len = remaining.min(buf.len() as u64) as usize;
                    file.read_exact(&mut buf[..len]).await?;
                    digest.update(&buf[..len]);
                    remaining -= len as u64;
                }
                if format!("{:x}", digest.clone().finalize()) == record.prefix {
                    return Ok((record.offset, digest));
                }
            }
        }
    }
    tokio::fs::remove_file(state)
        .await
        .or_else(ignore_missing)?;
    Ok((0, Sha256::new()))
}

async fn read_chunk(
    stream: &mut TcpStream,
    offset: u64,
    size: u64,
    buf: &mut [u8],
) -> Result<usize> {
    let start = stream.read_u64().await?;
    let len = stream.read_u32().await? as usize;
    if start != offset || len == 0 || len > buf.len() || len as u64 > size - offset {
        bail!("invalid chunk at offset {start} with length {len}");
    }
    stream.read_exact(&mut buf[..len]).await?;
    Ok(len)
}
