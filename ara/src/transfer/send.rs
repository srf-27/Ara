use std::{net::SocketAddr, path::PathBuf, time::Duration};

use anyhow::{bail, Context, Result};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    net::TcpStream,
};

use super::{
    wire::{hash_file, read_json, write_json, Final, Reply, Request},
    CHUNK, IO_TIMEOUT,
};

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
