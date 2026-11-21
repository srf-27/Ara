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
use ara::transfer::{Incoming, SendStage};
use eframe::egui;

use crate::platform::is_admin;
use preferences::{load_last_access_path, load_nickname};

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Connecting,
    Connected,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Hall,
    Connect,
    Transfer,
    Log,
}

enum GuiEvent {
    Ui(UiEvent),
    Failed(String),
    Rooms(u64, Result<Vec<RoomInfo>, String>),
    Tun(Result<(), String>),
    Listener(Result<(), String>),
    Sending(SendStage),
    Sent(Result<(), String>),
    Info(String),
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

#[derive(Clone)]
struct LogLine {
    ts: String,
    err: bool,
    msg: String,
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
    show_password: bool,
    direct_mode: bool,
    direct_peer: String,
    direct_key: String,
    direct_peer_vip: String,
    direct_self_vip: String,
    transfer_target: String,
    transfer_file: String,
    status: String,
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
    session: Option<session::Session>,
    probe: u64,
    refreshing: bool,
    rooms_known: bool,
    refresh_error: Option<String>,
    tun: Option<Result<(), String>>,
    listener: Option<Result<(), String>>,
    direct_port: Option<u16>,
    direct_ready: bool,
    focus_join: bool,
    sending: bool,
    send_stage: Option<SendStage>,
    send_label: String,
    send_result: String,
    pending_switch: bool,
    close_prompt: bool,
    tray_available: bool,
    previous_focus: Option<egui::Id>,
    modal_open: bool,
    exiting: bool,
    server_online: bool,
    connect_start: Option<std::time::Instant>,
    tab: Tab,
    incoming: Option<(
        Incoming,
        tokio::sync::oneshot::Sender<session::Decision>,
        Instant,
    )>,
    recv_dir: PathBuf,
    cached: Option<ara::room_state::RoomSnapshot>,
}

impl AraApp {
    fn empty() -> Self {
        let (tx, rx) = channel::<Msg>();
        Self {
            server: "127.0.0.1:23947".into(),
            access_path: String::new(),
            access: None,
            room: String::new(),
            password: String::new(),
            nickname: String::new(),
            create: false,
            show_password: false,
            direct_mode: false,
            direct_peer: String::new(),
            direct_key: String::new(),
            direct_peer_vip: "10.99.0.2".into(),
            direct_self_vip: "10.99.0.1".into(),
            transfer_target: String::new(),
            transfer_file: String::new(),
            status: "未连接".into(),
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
            session: None,
            probe: 0,
            refreshing: false,
            rooms_known: false,
            refresh_error: None,
            tun: None,
            listener: None,
            direct_port: None,
            direct_ready: false,
            focus_join: false,
            sending: false,
            send_stage: None,
            send_label: String::new(),
            send_result: String::new(),
            pending_switch: false,
            close_prompt: false,
            tray_available: false,
            previous_focus: None,
            modal_open: false,
            exiting: false,
            server_online: false,
            connect_start: None,
            tab: Tab::Hall,
            incoming: None,
            recv_dir: std::env::var("USERPROFILE")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("."))
                .join("Downloads")
                .join("Ara"),
            cached: None,
        }
    }

    pub(crate) fn new(cjk_font: bool, tray_available: bool) -> Self {
        let mut app = Self::empty();
        app.tray_available = tray_available;
        app.device_id = ara::client::own_public_key(None);
        app.cached = ara::room_state::load();
        app.nickname = load_nickname().unwrap_or_default();
        if let Some(path) = load_last_access_path() {
            if PathBuf::from(&path).is_file() {
                app.access_path = path;
                app.load_access();
            }
        }
        if !is_admin() {
            app.note("未以管理员身份运行：TUN 网卡不可用；请右键用管理员身份启动");
        }
        if !cjk_font {
            app.note("CJK font not found; set ARA_CJK_FONT");
        }
        if let Some(snapshot) = &app.cached {
            if !snapshot.room_code.trim().is_empty() {
                app.room = snapshot.room_code.clone();
                app.note(format!(
                    "上次房间 {}，{} 位成员（仅作缓存，以服务器为准）",
                    snapshot.room_code,
                    snapshot.members.len()
                ));
            }
        }
        app
    }

    fn note(&mut self, s: impl Into<String>) {
        self.push_log(s.into(), false);
    }

    fn push_log(&mut self, msg: String, err: bool) {
        self.log.push(LogLine {
            ts: timestamp(),
            err,
            msg,
        });
        if self.log.len() > 200 {
            self.log.remove(0);
        }
    }

    fn error(&mut self, s: impl Into<String>) {
        let text = s.into();
        self.status = text.clone();
        self.status_error = true;
        self.push_log(text, true);
    }

    fn clear_error_on(&mut self, resp: &egui::Response) {
        if resp.changed() && self.status_error {
            self.status_error = false;
            if self.phase == Phase::Idle {
                self.status = "未连接".into();
            }
        }
    }

    fn poll(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            self.apply_event(m);
        }
    }

    fn apply_event(&mut self, m: Msg) {
        if m.gen != self.gen && !matches!(m.ev, GuiEvent::Rooms(..)) {
            return;
        }
        match m.ev {
            GuiEvent::Ui(UiEvent::Welcome {
                virtual_ip,
                room_code,
            }) => {
                self.vip = Some(virtual_ip);
                self.phase = Phase::Connected;
                self.connect_start = None;
                self.status_error = false;
                if room_code.is_empty() {
                    self.status = "离线直连".into();
                    self.transfer_target = self.direct_peer_vip.trim().to_string();
                } else {
                    self.room_code = room_code.clone();
                    self.room = room_code.clone();
                    self.status = format!("已加入房间 {room_code}");
                }
                let s = self.status.clone();
                self.note(s);
                if !room_code.is_empty() {
                    self.refresh_rooms();
                }
            }
            GuiEvent::Ui(UiEvent::Peers(peers)) => {
                if peers != self.members {
                    self.note(format!("成员更新：{} 人", peers.len()));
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
                self.disconnect("已被服务器移出");
                self.error(format!("被服务器移出：{reason}"));
            }
            GuiEvent::Ui(UiEvent::DirectBound(port)) => self.direct_port = Some(port),
            GuiEvent::Ui(UiEvent::DirectPeer(ready)) => self.direct_ready = ready,
            GuiEvent::Failed(s) => {
                self.clear_session();
                self.error(s);
            }
            GuiEvent::Rooms(probe, result) if probe == self.probe => {
                self.refreshing = false;
                match result {
                    Ok(rooms) => {
                        self.rooms = rooms;
                        self.rooms_known = true;
                        self.server_online = true;
                        if self.phase == Phase::Idle && !self.status_error {
                            self.status = "服务器在线，未进房".into();
                        }
                    }
                    Err(e) => {
                        self.server_online = false;
                        self.refresh_error = Some(e);
                    }
                }
            }
            GuiEvent::Rooms(..) => {}
            GuiEvent::Tun(result) => {
                if result.is_err() {
                    self.listener = None;
                    self.incoming = None;
                    if self.sending {
                        self.sending = false;
                        self.send_result = "发送已停止：虚拟网卡不可用".into();
                    }
                }
                self.tun = Some(result);
            }
            GuiEvent::Listener(result) => self.listener = Some(result),
            GuiEvent::Sending(stage) => {
                self.send_stage = Some(stage);
                self.send_result = match stage {
                    SendStage::AwaitingAcceptance => "等待对端接受",
                    SendStage::Sending => "发送中",
                    SendStage::Verifying => "等待对端校验",
                    SendStage::Rejected => "对端未接受",
                    SendStage::ConfirmationUnknown => "未收到对端完成确认",
                }
                .into();
            }
            GuiEvent::Sent(result) => {
                self.sending = false;
                match result {
                    Ok(()) => self.send_result = "已完成 · 对端已校验并保存".into(),
                    Err(e) if matches!(self.send_stage, Some(SendStage::Rejected)) => {
                        self.send_result = format!("对端未接受：{e}");
                    }
                    Err(_) if matches!(self.send_stage, Some(SendStage::ConfirmationUnknown)) => {}
                    Err(e) => self.send_result = format!("发送失败：{e}"),
                }
            }
            GuiEvent::Info(s) => self.note(s),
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
}
