use std::net::Ipv4Addr;

use anyhow::Result;
use ara::{TUN_MTU, VIRTUAL_PREFIX};
use tokio::sync::mpsc;

pub(super) async fn run_tun(
    vip: Ipv4Addr,
    from_tun_tx: mpsc::Sender<Vec<u8>>,
    to_tun_rx: mpsc::Receiver<Vec<u8>>,
) -> Result<()> {
    let device = ara::device::open(vip)?;
    tracing::info!("TUN device up with {vip}/{VIRTUAL_PREFIX}, MTU {TUN_MTU}");
    tracing::info!("ara is running; press Ctrl+C to stop");
    tokio::select! {
        result = ara::device::forward(device, from_tun_tx, to_tun_rx) => result,
        result = tokio::signal::ctrl_c() => Ok(result?),
    }
}
