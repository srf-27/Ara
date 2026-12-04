use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{mpsc::Sender, Arc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use ara::config::ResolvedConfig;
use ara::transfer::{self, Acceptor, Inbox, ReceiveNotify};
use tokio::sync::{mpsc, oneshot};

use super::{GuiEvent, Msg};

pub(super) type Decision = Result<(), &'static str>;

pub(super) enum Request {
    Send(SocketAddr, PathBuf),
    RetryListener,
}

pub(super) struct Session {
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
    pub requests: mpsc::UnboundedSender<Request>,
}

impl Session {
    pub fn start(
        cfg: ResolvedConfig,
        dir: PathBuf,
        gen: u64,
        tx: Sender<Msg>,
        repaint: eframe::egui::Context,
        inbox: Option<Inbox>,
    ) -> Result<Self> {
        let (stop, stopped) = oneshot::channel();
        let (requests, rx) = mpsc::unbounded_channel();
        let thread = std::thread::Builder::new()
            .name("ara-session".into())
            .spawn(move || {
                let emit = move |ev| {
                    let _ = tx.send(Msg { gen, ev });
                    repaint.request_repaint();
                };
                let result = tokio::runtime::Runtime::new().and_then(|rt| {
                    let result = rt.block_on(async {
                        tokio::select! {
                            _ = stopped => Ok(()),
                            result = run(cfg, dir, rx, &emit, inbox) => result,
                        }
                    });
                    drop(rt);
                    result.map_err(std::io::Error::other)
                });
                if let Err(error) = result {
                    emit(GuiEvent::Failed(format!("{error:#}")));
                }
            })?;
        Ok(Self {
            stop: Some(stop),
            thread: Some(thread),
            requests,
        })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

async fn run(
    cfg: ResolvedConfig,
    dir: PathBuf,
    rx: mpsc::UnboundedReceiver<Request>,
    emit: &(impl Fn(GuiEvent) + Clone + Send + Sync + 'static),
    inbox: Option<Inbox>,
) -> Result<()> {
    let (events, mut incoming) = mpsc::unbounded_channel();
    let (from_tx, from_rx) = mpsc::channel(256);
    let (to_tx, to_rx) = mpsc::channel(256);
    let (assigned, vip) = oneshot::channel();
    let client = async {
        if cfg.direct_peer_addr.is_some() {
            ara::client::run_direct(cfg, from_rx, to_tx, assigned, Some(events)).await
        } else {
            ara::client::run(cfg, from_rx, to_tx, assigned, Some(events)).await
        }
    };

    tokio::select! {
        result = client => {
            result?;
            anyhow::bail!("会话已结束")
        },
        result = async {
            let vip = tokio::time::timeout(Duration::from_secs(20), vip)
                .await
                .context("加入房间超时")?
                .context("未分配虚拟 IP 地址")?;
            let device = ara::device::open(vip).context("虚拟网卡启动失败")?;
            emit(GuiEvent::TunReady);
            tokio::select! {
                result = ara::device::forward(device, from_tx, to_rx) => {
                    anyhow::bail!("虚拟网卡已停止：{result:?}");
                }
                _ = transfers(vip, dir, rx, emit, inbox) => anyhow::bail!("文件传输会话已结束")
            }
        } => result,
        _ = async {
            while let Some(event) = incoming.recv().await {
                emit(GuiEvent::Ui(event));
            }
            std::future::pending::<()>().await
        } => Ok(()),
    }
}

async fn transfers(
    vip: Ipv4Addr,
    dir: PathBuf,
    mut rx: mpsc::UnboundedReceiver<Request>,
    emit: &(impl Fn(GuiEvent) + Clone + Send + Sync + 'static),
    inbox: Option<Inbox>,
) {
    let accept_event = emit.clone();
    let acceptor: Acceptor = Arc::new(move |req| {
        let (reply, decided) = oneshot::channel();
        let deadline = Instant::now() + Duration::from_secs(60);
        accept_event(GuiEvent::Incoming(req, reply, deadline));
        Box::pin(async move {
            match tokio::time::timeout_at(deadline.into(), decided).await {
                Ok(Ok(decision)) => decision,
                Ok(Err(_)) => Err("receiver closed"),
                Err(_) => Err("acceptance timed out"),
            }
        })
    });
    let notify_event = emit.clone();
    let notify: ReceiveNotify = Arc::new(move |event| notify_event(GuiEvent::Received(event)));

    let listen = || async {
        let listener = tokio::net::TcpListener::bind((vip, transfer::TRANSFER_PORT)).await?;
        emit(GuiEvent::Listener(Ok(())));
        if let Some(inbox) = &inbox {
            transfer::serve_queued(listener, dir.clone(), inbox.clone(), notify.clone()).await
        } else {
            transfer::serve_listener_events(listener, dir.clone(), acceptor.clone(), notify.clone())
                .await
        }
    };
    let mut listener = Some(Box::pin(listen()));
    let mut sending = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            result = async { listener.as_mut().expect("active listener").await }, if listener.is_some() => {
                listener = None;
                emit(GuiEvent::Listener(result.map_err(|e| format!("{e:#}"))));
            }
            request = rx.recv() => match request {
                Some(Request::RetryListener) if listener.is_none() => {
                    listener = Some(Box::pin(listen()));
                }
                Some(Request::Send(addr, path)) => {
                    let emit = emit.clone();
                    sending.spawn(async move {
                        let result = transfer::send_with(addr, path, |stage| emit(GuiEvent::Sending(stage))).await;
                        emit(GuiEvent::Sent(result.map_err(|e| format!("{e:#}"))));
                    });
                }
                Some(Request::RetryListener) => {}
                None => return,
            },
            _ = sending.join_next(), if !sending.is_empty() => {}
        }
    }
}
