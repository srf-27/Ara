pub(crate) mod bridge;
mod connection;
mod preferences;
mod session;
mod transfer;
mod ui;

#[cfg(test)]
mod tests;

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Instant;

use ara::client::UiEvent;
use ara::config::AccessFile;
use ara::proto::{PeerInfo, RoomInfo};
use ara::transfer::{Inbox, Incoming, SendStage};
use eframe::egui;

use crate::{platform::is_admin, theme};
use preferences::{load_last_access_path, load_nickname};

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Connecting,
    Connected,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Connect,
    Hall,
    Room,
    Direct,
    Transfer,
    Log,
}

enum GuiEvent {
    Ui(UiEvent),
    Failed(String),
    Rooms(u64, Result<Vec<RoomInfo>, String>),
    ServerValidated(Result<Option<connection::ValidatedServer>, UiMessage>),
    TunReady,
    Listener(Result<(), String>),
    Sending(SendStage),
    Sent(Result<(), String>),
    Received(ara::transfer::ReceiveEvent),
    Incoming(
        Incoming,
        tokio::sync::oneshot::Sender<session::Decision>,
        Instant,
    ),
}

struct Msg {
    gen: u64,
    ev: GuiEvent,
}

#[derive(Clone, Default, serde::Serialize)]
struct UiMessage {
    key: &'static str,
    arg: Option<String>,
    #[serde(skip)]
    text: String,
}

impl UiMessage {
    fn new(key: &'static str, text: &str) -> Self {
        Self {
            key,
            arg: None,
            text: text.into(),
        }
    }

    fn with(key: &'static str, prefix: &str, arg: impl ToString) -> Self {
        let arg = arg.to_string();
        Self {
            key,
            text: format!("{prefix}{arg}"),
            arg: Some(arg),
        }
    }
}

#[derive(Clone, serde::Serialize)]
struct LogLine {
    id: u64,
    ts: String,
    err: bool,
    msg: UiMessage,
}

fn timestamp() -> String {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    format!(
        "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}]",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    )
}

pub(crate) struct AraApp {
    server: String,
    access_path: String,
    access: Option<AccessFile>,
    room: String,
    password: String,
    nickname: String,
    create: bool,
    can_tunnel: bool,
    startup_prompt: bool,
    cycle_startup_focus: bool,
    show_password: bool,
    direct_port_input: String,
    direct_peer: String,
    direct_key: String,
    direct_peer_vip: String,
    direct_self_vip: String,
    transfer_target: String,
    transfer_file: String,
    status: UiMessage,
    status_error: bool,
    phase: Phase,
    room_code: String,
    vip: Option<Ipv4Addr>,
    members: Vec<PeerInfo>,
    rooms: Vec<RoomInfo>,
    log: Vec<LogLine>,
    device_id: String,
    gen: u64,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    repaint: egui::Context,
    session: Option<session::Session>,
    probe: u64,
    refreshing: bool,
    rooms_known: bool,
    refresh_error: Option<String>,
    validating_server: bool,
    server_apply_version: u64,
    server_validation_error: Option<UiMessage>,
    focus_retry: bool,
    tun_ready: bool,
    listener: Option<Result<(), String>>,
    direct_port: Option<u16>,
    direct_ready: bool,
    focus_join: bool,
    room_return_focus: Option<egui::Id>,
    focus_file: bool,
    sending: bool,
    send_stage: Option<SendStage>,
    send_label: String,
    send_result: UiMessage,
    close_prompt: bool,
    tray: Option<tray_icon::TrayIcon>,
    hidden: bool,
    notified: bool,
    previous_focus: Option<egui::Id>,
    modal_open: Option<ui::Dialog>,
    exiting: bool,
    server_online: bool,
    tab: Tab,
    connection_tab: Tab,
    manual_server: bool,
    receive_result: String,
    system_style: theme::SystemStyle,
    style_checked: Instant,
    incoming: Option<(
        Incoming,
        tokio::sync::oneshot::Sender<session::Decision>,
        Instant,
    )>,
    inbox: Option<Inbox>,
    recv_dir: PathBuf,
}

impl AraApp {
    fn empty() -> Self {
        let (tx, rx) = channel::<Msg>();
        Self {
            server: String::new(),
            access_path: String::new(),
            access: None,
            room: String::new(),
            password: String::new(),
            nickname: String::new(),
            create: false,
            can_tunnel: true,
            startup_prompt: false,
            cycle_startup_focus: false,
            show_password: false,
            direct_port_input: ara::DEFAULT_PORT.to_string(),
            direct_peer: String::new(),
            direct_key: String::new(),
            direct_peer_vip: "10.99.0.2".into(),
            direct_self_vip: "10.99.0.1".into(),
            transfer_target: String::new(),
            transfer_file: String::new(),
            status: UiMessage::new("status.offline", "尚未连接信令服务器"),
            status_error: false,
            phase: Phase::Idle,
            room_code: String::new(),
            vip: None,
            members: Vec::new(),
            rooms: Vec::new(),
            log: Vec::new(),
            device_id: String::new(),
            gen: 0,
            tx,
            rx,
            repaint: egui::Context::default(),
            session: None,
            probe: 0,
            refreshing: false,
            rooms_known: false,
            refresh_error: None,
            validating_server: false,
            server_apply_version: 0,
            server_validation_error: None,
            focus_retry: false,
            tun_ready: false,
            listener: None,
            direct_port: None,
            direct_ready: false,
            focus_join: false,
            room_return_focus: None,
            focus_file: false,
            sending: false,
            send_stage: None,
            send_label: String::new(),
            send_result: UiMessage::default(),
            close_prompt: false,
            tray: None,
            hidden: false,
            notified: false,
            previous_focus: None,
            modal_open: None,
            exiting: false,
            server_online: false,
            tab: Tab::Connect,
            connection_tab: Tab::Connect,
            manual_server: false,
            receive_result: String::new(),
            system_style: theme::SystemStyle::default(),
            style_checked: Instant::now(),
            incoming: None,
            inbox: None,
            recv_dir: std::env::var("USERPROFILE")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("."))
                .join("Downloads")
                .join("Ara"),
        }
    }

    pub(crate) fn new(
        cjk_font: bool,
        tray: Option<tray_icon::TrayIcon>,
        repaint: egui::Context,
    ) -> Self {
        let mut app = Self::empty();
        app.repaint = repaint;
        app.tray = tray;
        app.can_tunnel = is_admin();
        app.startup_prompt = !app.can_tunnel && std::env::var_os("ARA_NO_ELEVATE").is_none();
        app.system_style = theme::system_style();
        app.device_id = ara::client::own_public_key(None);
        app.nickname = load_nickname().unwrap_or_default();
        if let Some(path) = load_last_access_path() {
            if PathBuf::from(&path).is_file() {
                app.load_access(PathBuf::from(path));
            }
        }
        if !cjk_font {
            app.note(UiMessage::new(
                "log.font_missing",
                "CJK font not found; set ARA_CJK_FONT",
            ));
        }
        app
    }

    fn note(&mut self, message: UiMessage) {
        self.push_log(message, false);
    }

    fn push_log(&mut self, msg: UiMessage, err: bool) {
        self.log.push(LogLine {
            id: self.log.last().map_or(1, |line| line.id + 1),
            ts: timestamp(),
            err,
            msg,
        });
        if self.log.len() > 200 {
            self.log.remove(0);
        }
    }

    fn error(&mut self, message: UiMessage) {
        self.push_log(message.clone(), true);
        self.status = message;
        self.status_error = true;
    }

    fn clear_error_on(&mut self, resp: &egui::Response) {
        if resp.changed() && self.status_error {
            self.status_error = false;
            if self.phase == Phase::Idle {
                self.status = UiMessage::new("status.offline", "未连接");
            }
        }
    }

    fn poll(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            self.apply_event(m);
        }
    }

    fn apply_event(&mut self, m: Msg) {
        if m.gen != self.gen && !matches!(m.ev, GuiEvent::Rooms(..) | GuiEvent::ServerValidated(..))
        {
            return;
        }
        match m.ev {
            GuiEvent::Ui(UiEvent::Welcome {
                virtual_ip,
                room_code,
            }) => {
                if self.vip.is_some_and(|vip| vip != virtual_ip) {
                    self.clear_session();
                    self.error(UiMessage::new(
                        "error.virtual_ip_changed",
                        "虚拟 IP 已改变，请重新连接",
                    ));
                    return;
                }
                self.vip = Some(virtual_ip);
                if !room_code.is_empty() {
                    self.room.clone_from(&room_code);
                }
                self.room_code = room_code;
                self.complete_connection();
            }
            GuiEvent::Ui(UiEvent::Peers(peers)) => {
                if peers != self.members {
                    self.note(UiMessage::with(
                        "log.members",
                        "成员更新，人数：",
                        peers.len(),
                    ));
                    if !self.room_code.is_empty() {
                        let snap = ara::room_state::RoomSnapshot::from_peers(
                            &self.room_code,
                            self.vip,
                            &peers,
                        );
                        let _ = ara::room_state::save(&snap);
                    }
                    self.members = peers;
                }
            }
            GuiEvent::Ui(UiEvent::Kicked(reason)) => {
                self.disconnect(UiMessage::new("status.kicked", "已被服务器移出"));
                self.error(UiMessage::with("error.kicked", "被服务器移出：", reason));
            }
            GuiEvent::Ui(UiEvent::DirectBound(port)) => self.direct_port = Some(port),
            GuiEvent::Ui(UiEvent::DirectPeer(ready)) => {
                self.direct_ready = ready;
                if ready && self.transfer_target.is_empty() {
                    self.transfer_target = self.direct_peer_vip.trim().to_string();
                }
            }
            GuiEvent::Failed(s) => {
                self.clear_session();
                self.error(UiMessage::with("error.session", "连接终止：", s));
                self.focus_join = self.tab == Tab::Room;
            }
            GuiEvent::Rooms(probe, result) if probe == self.probe => {
                self.refreshing = false;
                match result {
                    Ok(rooms) => self.publish_rooms(rooms),
                    Err(e) => {
                        self.server_online = false;
                        self.refresh_error = Some(e);
                        self.focus_retry = self.tab == Tab::Connect;
                        if self.phase == Phase::Idle {
                            self.status = UiMessage::new("status.unavailable", "信令服务器不可用");
                        }
                    }
                }
            }
            GuiEvent::Rooms(..) => {}
            GuiEvent::ServerValidated(result) => self.finish_server_validation(result),
            GuiEvent::TunReady => {
                self.tun_ready = true;
                self.complete_connection();
            }
            GuiEvent::Listener(result) => self.listener = Some(result),
            GuiEvent::Sending(stage) => {
                self.send_stage = Some(stage);
                let (key, text) = match stage {
                    SendStage::AwaitingAcceptance => ("send.awaiting", "等待对端接受"),
                    SendStage::Queued => ("send.queued", "对端已接受，正在排队"),
                    SendStage::Sending => ("send.sending", "发送中"),
                    SendStage::Verifying => ("send.verifying", "等待对端校验"),
                    SendStage::Rejected => ("send.rejected", "对端未接受"),
                    SendStage::Expired => ("send.expired", "对端确认已过期"),
                    SendStage::Cancelled => ("send.cancelled", "收件方已取消"),
                    SendStage::Busy => ("send.busy", "收件方正忙，可重试"),
                    SendStage::Disconnected => ("send.disconnected", "连接已断开"),
                    SendStage::WaitTimedOut => ("send.wait_timed_out", "本机等待回执超时"),
                    SendStage::ConfirmationUnknown => ("send.unknown", "未收到对端完成确认"),
                };
                self.send_result = UiMessage::new(key, text);
            }
            GuiEvent::Sent(result) => {
                self.sending = false;
                match result {
                    Ok(()) => {
                        self.send_result =
                            UiMessage::new("send.saved", "已完成 · 对端已校验并保存");
                        self.note(self.send_result.clone());
                    }
                    Err(e) => {
                        if matches!(
                            self.send_stage,
                            None | Some(
                                SendStage::AwaitingAcceptance
                                    | SendStage::Queued
                                    | SendStage::Sending
                                    | SendStage::Verifying
                            )
                        ) {
                            self.send_result = UiMessage::with("send.failed", "发送失败：", e);
                            self.push_log(self.send_result.clone(), true);
                        } else {
                            self.note(self.send_result.clone());
                            self.push_log(
                                UiMessage::with("log.send_diagnostic", "发送诊断：", e),
                                true,
                            );
                        }
                    }
                }
            }
            GuiEvent::Received(event) => {
                use ara::transfer::ReceiveEvent;
                let message = match event {
                    ReceiveEvent::Saved(name) => {
                        UiMessage::with("log.received", "接收完成：", name)
                    }
                    ReceiveEvent::Rejected {
                        name,
                        reason: "acceptance timed out",
                    } => UiMessage::with("log.receive_expired", "已超时拒绝：", name),
                    ReceiveEvent::Rejected {
                        name,
                        reason: "rejected",
                    } => UiMessage::with("log.receive_rejected", "已拒绝：", name),
                    ReceiveEvent::Rejected {
                        name,
                        reason: "receiver cancelled",
                    } => UiMessage::with("log.receive_cancelled", "已取消排队：", name),
                    ReceiveEvent::Rejected { name, .. } => {
                        UiMessage::with("log.receive_busy", "接收正忙：", name)
                    }
                    ReceiveEvent::Failed(error) => {
                        UiMessage::with("log.receive_failed", "传输失败：", error)
                    }
                };
                self.receive_result.clone_from(&message.text);
                let failed = message.key == "log.receive_failed";
                self.push_log(message, failed);
            }
            GuiEvent::Incoming(req, reply, deadline) => {
                if reply.is_closed() || Instant::now() >= deadline {
                    let _ = reply.send(Err("acceptance timed out"));
                } else if let Some((_, current, _)) = &self.incoming {
                    if !current.is_closed() {
                        let _ = reply.send(Err("receiver busy"));
                        return;
                    }
                    self.incoming = Some((req, reply, deadline));
                } else {
                    self.incoming = Some((req, reply, deadline));
                }
            }
        }
    }

    fn complete_connection(&mut self) {
        if self.phase != Phase::Connecting || self.vip.is_none() || !self.tun_ready {
            return;
        }
        self.phase = Phase::Connected;
        self.status_error = false;
        self.show_password = false;
        self.status = if self.room_code.is_empty() {
            UiMessage::new("status.direct_wait", "正在等待直连对端")
        } else {
            if self.tab == Tab::Room {
                self.tab = Tab::Hall;
            }
            if self.connection_tab == Tab::Room {
                self.connection_tab = Tab::Hall;
            }
            self.refresh_rooms();
            UiMessage::with("status.joined", "已加入房间 ", &self.room_code)
        };
        self.note(self.status.clone());
    }
}
