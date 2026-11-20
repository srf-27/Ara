//! File transfer over the room's virtual network: one TCP connection per file,
//! request/accept handshake, 64 KiB chunks with offsets, resumable via
//! per-file checkpoints, SHA-256 verified end to end.

use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub const TRANSFER_PORT: u16 = 43001;
const CHUNK: usize = 64 * 1024;

#[derive(Debug, Serialize, Deserialize)]
struct Request {
    name: String,
    size: u64,
    sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Reply {
    accept: bool,
    offset: u64,
    reason: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Final {
    ok: bool,
    reason: String,
}

#[derive(Serialize, Deserialize)]
struct Checkpoint {
    size: u64,
    sha256: String,
    offset: u64,
    prefix: String,
}

const STAGING: &str = ".ara-transfers";
const CHECKPOINT_INTERVAL: u64 = 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(60);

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

async fn write_json<W: AsyncWriteExt + Unpin>(w: &mut W, v: &impl Serialize) -> Result<()> {
    let body = serde_json::to_vec(v)?;
    w.write_all(&(body.len() as u32).to_be_bytes()).await?;
    w.write_all(&body).await?;
    w.flush().await?;
    Ok(())
}

async fn read_json<T: for<'de> Deserialize<'de>, R: AsyncReadExt + Unpin>(r: &mut R) -> Result<T> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len).await?;
    let len = u32::from_be_bytes(len) as usize;
    if len == 0 || len > 64 * 1024 {
        bail!("bad control frame length {len}");
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).await?;
    Ok(serde_json::from_slice(&body)?)
}

async fn hash_file(path: &Path) -> Result<String> {
    let mut f = tokio::fs::File::open(path).await?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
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
pub type Notify = Arc<dyn Fn(String) + Send + Sync>;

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

/// Send one file to a peer VIP. Returns after the receiver acknowledged all
/// chunks and the receiver-side checksum passed.
pub async fn send(to: SocketAddr, file: PathBuf) -> Result<()> {
    send_with(to, file, |_| {}).await
}

#[derive(Clone, Copy)]
pub enum SendStage {
    AwaitingAcceptance,
    Sending,
    Verifying,
    Rejected,
    ConfirmationUnknown,
}

pub async fn send_with(to: SocketAddr, file: PathBuf, report: impl Fn(SendStage)) -> Result<()> {
    let size = std::fs::metadata(&file)?.len();
    let sha256 = hash_file(&file).await?;
    let name = file
        .file_name()
        .and_then(|s| s.to_str())
        .context("invalid file name")?
        .to_string();
    let mut stream = tokio::time::timeout(Duration::from_secs(15), TcpStream::connect(to))
        .await
        .context("connect timeout")?
        .with_context(|| format!("connect {to}"))?;
    write_json(
        &mut stream,
        &Request {
            name,
            size,
            sha256: sha256.clone(),
        },
    )
    .await?;
    report(SendStage::AwaitingAcceptance);
    let reply: Reply = tokio::time::timeout(Duration::from_secs(75), read_json(&mut stream))
        .await
        .context("receiver did not answer")??;
    if !reply.accept {
        report(SendStage::Rejected);
        bail!("receiver rejected: {}", reply.reason);
    }
    if reply.offset > size {
        bail!("receiver offset exceeds file size");
    }
    report(SendStage::Sending);
    let mut f = tokio::fs::File::open(&file).await?;
    if reply.offset > 0 {
        f.seek(std::io::SeekFrom::Start(reply.offset)).await?;
    }
    let mut offset = reply.offset;
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = f.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        if n as u64 > size - offset {
            bail!("source file changed during transfer");
        }
        tokio::time::timeout(IO_TIMEOUT, async {
            stream.write_all(&offset.to_be_bytes()).await?;
            stream.write_all(&(n as u32).to_be_bytes()).await?;
            stream.write_all(&buf[..n]).await
        })
        .await
        .context("send timed out")??;
        offset += n as u64;
    }
    stream.flush().await?;
    if offset != size {
        bail!("sent {offset} of {size} bytes");
    }
    report(SendStage::Verifying);
    let final_msg: Final = match tokio::time::timeout(IO_TIMEOUT, read_json(&mut stream)).await {
        Ok(Ok(msg)) => msg,
        _ => {
            report(SendStage::ConfirmationUnknown);
            bail!("receiver completion was not confirmed");
        }
    };
    if !final_msg.ok {
        bail!("receiver rejected the transfer: {}", final_msg.reason);
    }
    Ok(())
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
    let mut transfers = tokio::task::JoinSet::new();
    loop {
        let (stream, source) = tokio::select! {
            result = listener.accept() => result?,
            _ = transfers.join_next(), if !transfers.is_empty() => continue,
        };
        let dir = dir.clone();
        let accept = accept.clone();
        let notify = notify.clone();
        transfers.spawn(async move {
            if let Err(e) = handle(stream, source, dir, &accept, &notify).await {
                notify(format!("传输失败：{e:#}"));
            }
        });
    }
}

async fn reply(stream: &mut TcpStream, result: std::result::Result<u64, &str>) -> Result<()> {
    let response = match result {
        Ok(offset) => Reply {
            accept: true,
            offset,
            reason: String::new(),
        },
        Err(reason) => Reply {
            accept: false,
            offset: 0,
            reason: reason.into(),
        },
    };
    write_json(stream, &response).await
}

async fn handle(
    mut stream: TcpStream,
    source: SocketAddr,
    dir: PathBuf,
    accept: &Acceptor,
    notify: &Notify,
) -> Result<()> {
    let req: Request = tokio::time::timeout(IO_TIMEOUT, read_json(&mut stream)).await??;
    let name = sanitize(&req.name)?;
    if req.sha256.len() != 64 || !req.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return reply(&mut stream, Err("invalid SHA-256")).await;
    }
    let path = dir.join(&name);
    tokio::fs::create_dir_all(&dir).await?;
    let root = dir.join(STAGING);
    create_staging_dir(&root).await?;
    let staging = root.join(&name);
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
            return reply(&mut stream, Err("busy: destination is in use")).await;
        }
        Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
    }

    let already_saved = match tokio::fs::symlink_metadata(&path).await {
        Ok(meta) if meta.is_file() && meta.len() == req.size => {
            if hash_file(&path).await? != req.sha256 {
                return reply(&mut stream, Err("file already exists; rename and retry")).await;
            }
            true
        }
        Ok(_) => return reply(&mut stream, Err("file already exists; rename and retry")).await,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(e.into()),
    };
    if let Err(reason) = accept(Incoming {
        name: name.clone(),
        size: req.size,
        source,
        already_saved,
    })
    .await
    {
        notify(format!("未接收：{name}（{reason}）"));
        return reply(&mut stream, Err(reason)).await;
    }
    if !already_saved {
        return receive(&mut stream, &req, &staging, &path, notify, &name).await;
    }
    if hash_file(&path).await? != req.sha256 {
        return reply(&mut stream, Err("destination changed; rename and retry")).await;
    }
    reply(&mut stream, Ok(req.size)).await?;
    finish(&mut stream, &name, notify, Ok(())).await
}

async fn finish(
    stream: &mut TcpStream,
    name: &str,
    notify: &Notify,
    result: Result<()>,
) -> Result<()> {
    let reason = match &result {
        Ok(()) => {
            notify(format!("接收完成：{name}（SHA-256 校验通过）"));
            String::new()
        }
        Err(e) => format!("{e:#}"),
    };
    let response = Final {
        ok: result.is_ok(),
        reason,
    };
    let ack = write_json(stream, &response).await;
    result?;
    ack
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

async fn receive(
    stream: &mut TcpStream,
    req: &Request,
    staging: &Path,
    path: &Path,
    notify: &Notify,
    name: &str,
) -> Result<()> {
    let partial = staging.join("data.part");
    let state = staging.join("checkpoint.json");
    let verified = staging.join("verified");
    let mut buf = vec![0u8; CHUNK];
    let prepare = async {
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
        Ok::<_, anyhow::Error>((file, offset, digest))
    };
    let (mut file, mut offset, mut digest) = match prepare.await {
        Ok(prepared) => prepared,
        Err(error) => {
            reply(stream, Err("cannot prepare receive file")).await?;
            return Err(error);
        }
    };
    reply(stream, Ok(offset)).await?;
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
        if let Err(error) = tokio::fs::hard_link(&verified, path).await {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_rejects_traversal() {
        assert_eq!(sanitize("a.txt").unwrap(), "a.txt");
        assert_eq!(sanitize("./a.txt").unwrap(), "a.txt");
        assert!(sanitize("../a.txt").is_err());
        assert!(sanitize("/etc/passwd").is_err());
        assert!(sanitize("dir/a.txt").is_ok());
    }

    #[tokio::test]
    async fn resume_rejects_checkpoint_with_changed_prefix() {
        let dir = std::env::temp_dir().join(format!("ara-prefix-{:016x}", rand::random::<u64>()));
        tokio::fs::create_dir(&dir).await.unwrap();
        let req = Request {
            name: "test".into(),
            size: 4,
            sha256: "whole-file-hash".into(),
        };
        let state = dir.join("checkpoint.json");
        let record = Checkpoint {
            size: req.size,
            sha256: req.sha256.clone(),
            offset: 2,
            prefix: format!("{:x}", Sha256::digest(b"ab")),
        };
        tokio::fs::write(&state, serde_json::to_vec(&record).unwrap())
            .await
            .unwrap();
        let partial = dir.join("data.part");
        tokio::fs::write(&partial, b"ax").await.unwrap();
        let mut file = tokio::fs::File::open(partial).await.unwrap();
        let (offset, _) = resume(&mut file, &state, &req, &mut [0; 16]).await.unwrap();
        assert_eq!(offset, 0);
        assert!(!state.exists());
        drop(file);
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[tokio::test]
    async fn destination_isolation_and_lost_ack() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let dir =
            std::env::temp_dir().join(format!("ara-isolation-{:016x}", rand::random::<u64>()));
        let receiver_dir = dir.clone();
        let server = tokio::spawn(async move {
            serve_listener(listener, receiver_dir, true).await.unwrap();
        });
        let request = |name: &str| Request {
            name: name.to_string(),
            size: 3,
            sha256: format!("{:x}", Sha256::digest(b"new")),
        };
        async fn offer(address: SocketAddr, req: Request) -> (TcpStream, Reply) {
            let mut connection = TcpStream::connect(address).await.unwrap();
            write_json(&mut connection, &req).await.unwrap();
            let result = read_json(&mut connection).await.unwrap();
            (connection, result)
        }
        async fn data(connection: &mut TcpStream) {
            connection.write_u64(0).await.unwrap();
            connection.write_u32(3).await.unwrap();
            connection.write_all(b"new").await.unwrap();
        }

        tokio::time::timeout(Duration::from_secs(10), async {
            let (mut first, response) = offer(address, request("one")).await;
            assert!(response.accept);
            let (_, duplicate) = offer(address, request("one")).await;
            assert!(!duplicate.accept && duplicate.reason.contains("busy"));
            let (mut other, response) = offer(address, request("two")).await;
            assert!(response.accept);

            // A different application may create the destination while the transfer runs.
            std::fs::write(dir.join("one"), b"original").unwrap();
            data(&mut first).await;
            assert!(!read_json::<Final, _>(&mut first).await.unwrap().ok);
            assert_eq!(std::fs::read(dir.join("one")).unwrap(), b"original");

            data(&mut other).await;
            drop(other);
            loop {
                let (mut retry, response) = offer(address, request("two")).await;
                if response.reason.contains("busy") {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                    continue;
                }
                assert!(response.accept);
                assert_eq!(response.offset, 3);
                assert!(read_json::<Final, _>(&mut retry).await.unwrap().ok);
                break;
            }
            assert_eq!(std::fs::read(dir.join("two")).unwrap(), b"new");
            assert!(!dir.join(STAGING).join("two").join("data.part").exists());
        })
        .await
        .unwrap();
        server.abort();
        let _ = server.await;
        std::fs::remove_dir_all(dir).unwrap();
    }
}
