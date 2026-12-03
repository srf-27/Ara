//! Shared TUN setup and packet forwarding for CLI and GUI.

use std::net::Ipv4Addr;

use anyhow::{Context, Result};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tun::{AsyncDevice, TunPacket};

use crate::{TUN_MTU, VIRTUAL_PREFIX};

pub fn open(vip: Ipv4Addr) -> Result<AsyncDevice> {
    #[cfg(windows)]
    ensure_wintun().context("prepare wintun.dll")?;

    let mut config = tun::configure();
    config
        .name("ara")
        .address(vip)
        .netmask(prefix_mask(VIRTUAL_PREFIX))
        .mtu(TUN_MTU as i32)
        .layer(tun::Layer::L3)
        .up();
    tun::create_as_async(&config).context("create TUN device")
}

pub async fn forward(
    device: AsyncDevice,
    from_tun: mpsc::Sender<Vec<u8>>,
    mut to_tun: mpsc::Receiver<Vec<u8>>,
) -> Result<()> {
    let (mut sink, mut stream) = device.into_framed().split();
    tokio::select! {
        result = async {
            while let Some(packet) = stream.next().await {
                from_tun.send(packet?.get_bytes().to_vec()).await?;
            }
            anyhow::bail!("TUN input stopped")
        } => result,
        result = async {
            while let Some(bytes) = to_tun.recv().await {
                sink.send(TunPacket::new(bytes)).await?;
            }
            anyhow::bail!("TUN output stopped")
        } => result,
    }
}

fn prefix_mask(prefix: u8) -> std::net::Ipv4Addr {
    let mask: u32 = if prefix == 0 {
        0
    } else {
        u32::MAX << (32 - prefix)
    };
    std::net::Ipv4Addr::from(mask)
}

/// The wintun crate loads wintun.dll from the exe directory; embed the official
/// signed DLL and extract it on first run so the binary is self-contained.
#[cfg(target_os = "windows")]
fn ensure_wintun() -> Result<()> {
    const DLL: &[u8] = include_bytes!("../vendor/wintun.dll");
    let exe = std::env::current_exe().context("locate exe")?;
    let dll = exe.parent().context("exe dir")?.join("wintun.dll");
    if !dll.exists() {
        std::fs::write(&dll, DLL).context("extract wintun.dll next to ara.exe")?;
    }
    Ok(())
}
