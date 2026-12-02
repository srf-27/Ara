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
    repaint: egui::Context,
    session: Option<session::Session>,
    probe: u64,
    refreshing: bool,
    rooms_known: bool,
    refresh_error: Option<String>,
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
    send_result: String,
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
            status: "尚未连接信令服务器".into(),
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
            send_result: String::new(),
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
            app.note("CJK font not found; set ARA_CJK_FONT");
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
                if self.vip.is_some_and(|vip| vip != virtual_ip) {
                    self.clear_session();
                    self.error("虚拟 IP 已改变，请重新连接");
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
            GuiEvent::Ui(UiEvent::DirectPeer(ready)) => {
                self.direct_ready = ready;
                if ready && self.transfer_target.is_empty() {
                    self.transfer_target = self.direct_peer_vip.trim().to_string();
                }
            }
            GuiEvent::Failed(s) => {
                self.clear_session();
                self.error(s);
                self.focus_join = self.tab == Tab::Room;
            }
            GuiEvent::Rooms(probe, result) if probe == self.probe => {
                self.refreshing = false;
                match result {
                    Ok(rooms) => {
                        self.rooms = rooms;
                        self.rooms_known = true;
                        self.server_online = true;
                        if self.phase == Phase::Idle && !self.status_error {
                            self.status = "信令服务器可用，尚未加入房间".into();
                            if self.tab == Tab::Connect {
                                self.tab = Tab::Hall;
                            }
                        }
                    }
                    Err(e) => {
                        self.server_online = false;
                        self.refresh_error = Some(e);
                        self.focus_retry = self.tab == Tab::Connect;
                        if self.phase == Phase::Idle {
                            self.status = "信令服务器不可用".into();
                        }
                    }
                }
            }
            GuiEvent::Rooms(..) => {}
            GuiEvent::TunReady => {
                self.tun_ready = true;
                self.complete_connection();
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
            GuiEvent::Received(event) => {
                self.receive_result = match event {
                    ara::transfer::ReceiveEvent::Rejected {
                        name,
                        reason: "acceptance timed out",
                    } => format!("已超时拒绝：{name}"),
                    ara::transfer::ReceiveEvent::Rejected {
                        name,
                        reason: "rejected",
                    } => format!("已拒绝：{name}"),
                    event => event.to_string(),
                };
                self.note(self.receive_result.clone());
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
            "正在等待直连对端".into()
        } else {
            if self.tab == Tab::Room {
                self.tab = Tab::Hall;
            }
            if self.connection_tab == Tab::Room {
                self.connection_tab = Tab::Hall;
            }
            self.refresh_rooms();
            format!("已加入房间 {}", self.room_code)
        };
        self.note(self.status.clone());
    }
}
