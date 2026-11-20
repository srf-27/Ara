#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

//! Windows GUI: room form, member list, connection state, TUN data plane and
//! log panel. Console-less by design (`windows_subsystem = "windows"`).

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use ara::client::UiEvent;
use ara::config::{AccessFile, ResolvedConfig};
use ara::proto::{PeerInfo, RoomInfo};
use ara::transfer::{Incoming, SendStage};
use eframe::egui;

mod session;

const FIELD_W: f32 = 240.0;
const ICON_RGBA: &[u8] = include_bytes!("../assets/icon32.rgba");

mod theme {
    use eframe::egui::Color32;
    pub const ACCENT: Color32 = Color32::from_rgb(40, 130, 200);
    pub const TEXT: Color32 = Color32::from_rgb(35, 40, 48);
    pub const SURFACE: Color32 = Color32::from_rgb(255, 255, 255);
    pub const INPUT_BG: Color32 = Color32::from_rgb(249, 251, 253);
    pub const INPUT_BORDER: Color32 = Color32::from_rgb(176, 186, 198);
    pub const CANVAS: Color32 = Color32::from_rgb(245, 247, 250);
    pub const BORDER: Color32 = Color32::from_rgb(224, 228, 234);
    pub const SUCCESS: Color32 = Color32::from_rgb(30, 135, 85);
    pub const DANGER: Color32 = Color32::from_rgb(190, 45, 45);
}

fn main() -> eframe::Result<()> {
    ensure_admin();
    let _instance = single_instance::SingleInstance::new("ara-gui").ok();
    if let Some(instance) = &_instance {
        if !instance.is_single() {
            return Ok(());
        }
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([840.0, 460.0])
            .with_min_inner_size([640.0, 400.0])
            .with_title("Ara")
            .with_icon(egui::IconData {
                rgba: ICON_RGBA.to_vec(),
                width: 32,
                height: 32,
            }),
        ..Default::default()
    };
    let tray = make_tray_icon();
    let tray_available = tray.is_some();
    setup_tray_events();
    eframe::run_native(
        "Ara",
        options,
        Box::new(move |cc| {
            let cjk = setup_fonts(&cc.egui_ctx);
            setup_visuals(&cc.egui_ctx);
            Ok(Box::new(AraApp::new(cjk, tray_available)))
        }),
    )
}

fn setup_visuals(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::light();
    visuals.extreme_bg_color = theme::INPUT_BG;
    let input_border = egui::Stroke::new(1.0_f32, theme::INPUT_BORDER);
    visuals.widgets.inactive.bg_stroke = input_border;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, theme::ACCENT);
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, theme::ACCENT);
    ctx.set_visuals_of(egui::Theme::Light, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Dark, visuals);
}

fn setup_fonts(ctx: &egui::Context) -> bool {
    let mut fonts = egui::FontDefinitions::default();
    let mut paths = Vec::new();
    if let Ok(path) = std::env::var("ARA_CJK_FONT") {
        paths.push(path);
    }
    paths.extend([
        r"C:\Windows\Fonts\simhei.ttf".to_owned(),
        r"C:\Windows\Fonts\simkai.ttf".to_owned(),
        r"C:\Windows\Fonts\simfang.ttf".to_owned(),
    ]);
    let mut loaded = false;
    for path in paths {
        let Ok(data) = std::fs::read(&path) else {
            continue;
        };
        fonts
            .font_data
            .insert("cjk".to_owned(), egui::FontData::from_owned(data));
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .push("cjk".to_owned());
        }
        loaded = true;
        break;
    }
    ctx.set_fonts(fonts);
    loaded
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(target_os = "windows")]
fn is_admin() -> bool {
    #[link(name = "shell32")]
    extern "system" {
        fn IsUserAnAdmin() -> i32;
    }
    unsafe { IsUserAnAdmin() != 0 }
}

#[cfg(not(target_os = "windows"))]
fn is_admin() -> bool {
    true
}

#[cfg(target_os = "windows")]
fn ensure_admin() {
    if is_admin() || std::env::var_os("ARA_NO_ELEVATE").is_some() {
        return;
    }
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            op: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(hwnd: isize, text: *const u16, caption: *const u16, flags: u32) -> i32;
    }
    let text = wide(
        "Ara 需要管理员权限才能创建虚拟网卡（TUN）。\n点“确定”请求管理员权限并重启；点“取消”以受限模式启动（只能管理房间，无法建立虚拟网卡）。",
    );
    let caption = wide("Ara 需要管理员权限");
    if unsafe { MessageBoxW(0, text.as_ptr(), caption.as_ptr(), 0x31) } == 1 {
        if let Ok(exe) = std::env::current_exe() {
            let file = wide(&exe.to_string_lossy());
            let op = wide("runas");
            unsafe {
                let result = ShellExecuteW(
                    0,
                    op.as_ptr(),
                    file.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    1,
                );
                if result > 32 {
                    std::process::exit(0);
                }
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn ensure_admin() {}

fn make_tray_icon() -> Option<tray_icon::TrayIcon> {
    let result: Result<tray_icon::TrayIcon, String> = (|| {
        let icon =
            tray_icon::Icon::from_rgba(ICON_RGBA.to_vec(), 32, 32).map_err(|e| e.to_string())?;
        tray_icon::TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip("Ara · 点击恢复窗口")
            .build()
            .map_err(|e| e.to_string())
    })();
    if let Err(e) = &result {
        eprintln!("tray icon failed: {e}");
    }
    result.ok()
}

fn setup_tray_events() {
    tray_icon::TrayIconEvent::set_event_handler(Some(|ev| {
        let restore = matches!(
            ev,
            tray_icon::TrayIconEvent::DoubleClick {
                button: tray_icon::MouseButton::Left,
                ..
            } | tray_icon::TrayIconEvent::Click {
                button: tray_icon::MouseButton::Left,
                button_state: tray_icon::MouseButtonState::Up,
                ..
            }
        );
        if restore {
            #[cfg(target_os = "windows")]
            {
                use std::ffi::OsStr;
                use std::os::windows::ffi::OsStrExt;
                #[link(name = "user32")]
                extern "system" {
                    fn FindWindowW(class: *const u16, title: *const u16) -> isize;
                    fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
                    fn SetForegroundWindow(hwnd: isize) -> i32;
                }
                let title: Vec<u16> = OsStr::new("Ara")
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
                if hwnd != 0 {
                    unsafe {
                        ShowWindow(hwnd, 9);
                        SetForegroundWindow(hwnd);
                    }
                }
            }
        }
    }));
}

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

struct AraApp {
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

fn human_size(n: u64) -> String {
    if n >= 1024 * 1024 {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    } else if n >= 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{n} B")
    }
}

fn nickname_path() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_owned());
    PathBuf::from(base).join("ara").join("gui-nickname.txt")
}

fn load_nickname() -> Option<String> {
    std::fs::read_to_string(nickname_path())
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn save_nickname(s: &str) {
    let path = nickname_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, s.trim());
}

fn access_meta_path() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_owned());
    PathBuf::from(base).join("ara").join("gui-access-path.txt")
}

fn load_last_access_path() -> Option<String> {
    std::fs::read_to_string(access_meta_path())
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn save_access_path(s: &str) {
    let path = access_meta_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, s.trim());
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

    fn new(cjk_font: bool, tray_available: bool) -> Self {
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

    fn load_access(&mut self) {
        let path = PathBuf::from(self.access_path.trim());
        if path.as_os_str().is_empty() {
            self.error("请先填写验证文件路径");
            return;
        }
        match AccessFile::read(&path) {
            Ok(af) => {
                self.reset_probe();
                self.server = af.server.clone();
                save_access_path(&self.access_path);
                self.status_error = false;
                self.status = if af.cert_pem.is_empty() {
                    "已载入验证文件（明文 ws）".into()
                } else {
                    "已载入验证文件（WSS 加密）".into()
                };
                let s = self.status.clone();
                self.note(s);
                self.access = Some(af);
            }
            Err(e) => self.error(format!("验证文件读取失败：{e}")),
        }
    }

    fn reset_probe(&mut self) {
        self.probe = self.probe.wrapping_add(1);
        self.refreshing = false;
        self.server_online = false;
        self.rooms_known = false;
        self.rooms.clear();
        self.refresh_error = None;
    }

    fn refresh_rooms(&mut self) {
        if self.refreshing {
            return;
        }
        self.refreshing = true;
        self.refresh_error = None;
        self.probe = self.probe.wrapping_add(1);
        let probe = self.probe;
        let server = self.server.trim().to_string();
        let access = self.access.clone();
        let tx = self.tx.clone();
        let gen = self.gen;
        std::thread::spawn(move || {
            let result = (|| {
                let rt = tokio::runtime::Runtime::new()?;
                let (cert, token, public_key) = access.as_ref().map_or(("", "", ""), |a| {
                    (a.cert_pem.as_str(), a.token.as_str(), a.server_pub.as_str())
                });
                rt.block_on(ara::client::fetch_rooms(&server, cert, token, public_key))
            })();
            let _ = tx.send(Msg {
                gen,
                ev: GuiEvent::Rooms(probe, result.map_err(|e| format!("{e:#}"))),
            });
        });
    }

    fn send_target(&self) -> Result<SocketAddr, &'static str> {
        if self.phase != Phase::Connected || !matches!(self.tun, Some(Ok(()))) {
            return Err("连接并启用虚拟网卡后可以发送");
        }
        if self.sending {
            return Err("当前文件正在发送");
        }
        let vip: Ipv4Addr = self
            .transfer_target
            .trim()
            .parse()
            .map_err(|_| "请选择成员或填写目标 VIP")?;
        if Some(vip) == self.vip {
            return Err("目标不能是本机 VIP");
        }
        if !std::path::Path::new(&self.transfer_file).is_file() {
            return Err("请选择有效的文件");
        }
        Ok(SocketAddr::new(
            IpAddr::V4(vip),
            ara::transfer::TRANSFER_PORT,
        ))
    }

    fn send_file(&mut self) {
        let Ok(addr) = self.send_target() else { return };
        let file = PathBuf::from(&self.transfer_file);
        if let Some(session) = &self.session {
            self.send_label = format!(
                "{} → {}",
                file.file_name().unwrap_or_default().to_string_lossy(),
                addr.ip()
            );
            self.send_stage = None;
            self.send_result = "正在准备文件…".into();
            self.sending = session
                .requests
                .send(session::Request::Send(addr, file))
                .is_ok();
            if !self.sending {
                self.send_result = "发送失败：会话已结束".into();
            }
        }
    }

    fn disconnect(&mut self, reason: &str) {
        if !self.room_code.is_empty() {
            let snap =
                ara::room_state::RoomSnapshot::from_peers(&self.room_code, self.vip, &self.members);
            self.cached = Some(snap.clone());
            if let Err(e) = ara::room_state::save(&snap) {
                self.note(format!("保存房间快照失败：{e}"));
            }
        }
        self.clear_session();
        self.status_error = false;
        self.status = reason.to_string();
        self.note(format!("已退出房间：{reason}"));
    }

    fn clear_session(&mut self) {
        self.incoming = None;
        self.session = None;
        self.tun = None;
        self.listener = None;
        self.direct_port = None;
        self.direct_ready = false;
        self.transfer_target.clear();
        if self.sending {
            self.send_result = "发送已停止：连接已结束".into();
        }
        self.sending = false;
        self.gen = self.gen.wrapping_add(1);
        self.phase = Phase::Idle;
        self.connect_start = None;
        self.room_code.clear();
        self.vip = None;
        self.members.clear();
    }

    fn connect(&mut self) {
        if self.phase != Phase::Idle {
            return;
        }
        let server = self.server.trim();
        let (host, port) = match server.rsplit_once(':') {
            _ if self.direct_mode => (String::new(), 0),
            Some((h, p)) => match p.parse::<u16>() {
                Ok(v) => (h.to_string(), v),
                Err(_) => {
                    self.error("服务器端口无效");
                    return;
                }
            },
            None => {
                self.error("服务器地址需为 host:port");
                return;
            }
        };
        let cert = self
            .access
            .as_ref()
            .map(|a| a.cert_pem.clone())
            .unwrap_or_default();
        let token = self
            .access
            .as_ref()
            .map(|a| a.token.clone())
            .unwrap_or_default();
        let server_pub = self
            .access
            .as_ref()
            .map(|a| a.server_pub.clone())
            .unwrap_or_default();
        let direct = self.direct_mode;

        let mut cfg = ResolvedConfig {
            network: String::new(),
            secret: String::new(),
            server_host: host,
            server_port: port,
            local_port: 0,
            tcp_port: 0,
            identity_path: None,
            room_code: String::new(),
            room_password: String::new(),
            access_token: token,
            server_pub,
            server_cert_pem: cert,
            nickname: self.nickname.trim().to_string(),
            create_room: false,
            direct_peer_addr: None,
            direct_peer_key: String::new(),
            direct_peer_vip: None,
            direct_vip: None,
        };

        if direct {
            let Ok(peer) = self.direct_peer.trim().parse::<SocketAddr>() else {
                self.error("对端地址无效（需 IP:端口）");
                return;
            };
            let Ok(peer_vip) = self.direct_peer_vip.trim().parse::<Ipv4Addr>() else {
                self.error("对端虚拟 IP 无效");
                return;
            };
            let Ok(own_vip) = self.direct_self_vip.trim().parse::<Ipv4Addr>() else {
                self.error("本机虚拟 IP 无效");
                return;
            };
            if self.direct_key.trim().is_empty() {
                self.error("需填写对端公钥");
                return;
            }
            cfg.direct_peer_addr = Some(peer);
            cfg.direct_peer_key = self.direct_key.trim().to_string();
            cfg.direct_peer_vip = Some(peer_vip);
            cfg.direct_vip = Some(own_vip);
        } else {
            let room = self.room.trim().to_uppercase();
            if !self.create {
                if room.is_empty() {
                    self.error("请填写房间号或选择创建");
                    return;
                }
                if room.len() != 6
                    || !room
                        .chars()
                        .all(|c| matches!(c, 'A'..='H' | 'J'..='N' | 'P'..='Z' | '2'..='9'))
                {
                    self.error("房间号为 6 位字母/数字（不含 I、O、0、1）");
                    return;
                }
            }
            if self.password.trim().is_empty() {
                self.error(if self.create {
                    "创建房间需要密码"
                } else {
                    "请输入房间密码"
                });
                return;
            }
            cfg.room_code = if self.create { String::new() } else { room };
            cfg.room_password = self.password.clone();
            cfg.create_room = self.create;
        }

        match session::Session::start(cfg, self.recv_dir.clone(), self.gen, self.tx.clone()) {
            Ok(session) => {
                self.session = Some(session);
                self.phase = Phase::Connecting;
                self.connect_start = Some(Instant::now());
                self.status_error = false;
                self.status = "连接中…".into();
            }
            Err(error) => self.error(format!("无法启动会话：{error}")),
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

fn section_card(
    ui: &mut egui::Ui,
    title: &str,
    min_height: f32,
    add_content: impl FnOnce(&mut egui::Ui),
) {
    let outer_bottom = 10.0;
    let inner_top = 12.0;
    let inner_bottom = 14.0;
    let header_h = 26.0;
    let content_h = (min_height - inner_top - inner_bottom - header_h).max(0.0);
    egui::Frame::none()
        .fill(theme::SURFACE)
        .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
        .rounding(egui::Rounding::same(12.0))
        .inner_margin(egui::Margin {
            left: 16.0,
            right: 16.0,
            top: inner_top,
            bottom: inner_bottom,
        })
        .outer_margin(egui::Margin {
            left: 0.0,
            right: 0.0,
            top: 0.0,
            bottom: outer_bottom,
        })
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if !title.is_empty() {
                ui.strong(title);
            }
            ui.add_space(6.0);
            if min_height > 0.0 {
                ui.set_min_height(content_h);
            }
            add_content(ui);
        });
}

fn tab_bar(ui: &mut egui::Ui, current: &mut Tab) {
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        let tabs = [
            ("大厅", Tab::Hall),
            ("连接设置", Tab::Connect),
            ("文件传输", Tab::Transfer),
            ("日志", Tab::Log),
        ];
        for (label, tab) in tabs {
            let active = *current == tab;
            let fill = if active {
                theme::ACCENT
            } else {
                egui::Color32::from_gray(244)
            };
            let text = egui::RichText::new(label)
                .color(if active {
                    egui::Color32::WHITE
                } else {
                    egui::Color32::from_gray(60)
                })
                .strong();
            if ui.add(egui::Button::new(text).fill(fill)).clicked() {
                *current = tab;
            }
        }
    });
}

impl eframe::App for AraApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        let expired = self
            .incoming
            .as_ref()
            .is_some_and(|(_, reply, deadline)| reply.is_closed() || Instant::now() >= *deadline);
        if expired {
            self.incoming = None;
            self.note("接收请求超时未处理，已自动拒绝");
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let dropped = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
        if let Some(path) = dropped.iter().find_map(|f| f.path.as_ref()) {
            self.access_path = path.to_string_lossy().into_owned();
            self.load_access();
        }

        let status_text = match self.connect_start {
            Some(start) => format!(
                "{} · 剩余 {} 秒",
                self.status,
                20u64.saturating_sub(start.elapsed().as_secs())
            ),
            None => self.status.clone(),
        };

        egui::TopBottomPanel::top("status").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                let color = if self.status_error {
                    theme::DANGER
                } else {
                    theme::TEXT
                };
                ui.colored_label(color, &status_text);
                if let Some(vip) = self.vip {
                    ui.label(format!("已分配 VIP {vip}"));
                    match &self.tun {
                        Some(Ok(())) => {
                            ui.colored_label(theme::SUCCESS, "虚拟网卡就绪");
                        }
                        Some(Err(error)) => {
                            ui.colored_label(theme::DANGER, format!("虚拟网卡不可用：{error}"));
                            if !is_admin() {
                                ui.label("请以管理员身份重新启动以启用网卡。");
                            }
                        }
                        None => {
                            ui.label("正在准备虚拟网卡…");
                        }
                    }
                }
                if let Some(port) = self.direct_port {
                    ui.label(format!(
                        "本地 UDP {port} · {}",
                        if self.direct_ready {
                            "对端已确认"
                        } else {
                            "等待对端"
                        }
                    ));
                }
            });
        });

        if ctx.input(|i| i.viewport().close_requested()) && !self.exiting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_prompt = true;
        }
        let modal = self.close_prompt || self.pending_switch || self.incoming.is_some();
        if modal && !self.modal_open {
            self.previous_focus = ctx.memory(|mem| mem.focused());
        } else if !modal && self.modal_open {
            if let Some(id) = self.previous_focus.take() {
                ctx.memory_mut(|mem| mem.request_focus(id));
            }
        }
        self.modal_open = modal;
        egui::TopBottomPanel::top("menubar").show(ctx, |ui| {
            ui.add_space(2.0);
            ui.add_enabled_ui(!modal, |ui| tab_bar(ui, &mut self.tab));
            ui.add_space(2.0);
        });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(theme::CANVAS)
                    .inner_margin(egui::Margin::symmetric(10.0, 8.0)),
            )
            .show(ctx, |ui| {
                ui.add_enabled_ui(!modal, |ui| match self.tab {
                    Tab::Hall => self.ui_hall(ui),
                    Tab::Connect => {
                        egui::ScrollArea::vertical()
                            .show(ui, |ui| self.ui_connect(ui))
                            .inner
                    }
                    Tab::Transfer => {
                        egui::ScrollArea::vertical()
                            .show(ui, |ui| self.ui_transfer(ui))
                            .inner
                    }
                    Tab::Log => self.ui_log(ui),
                });
            });

        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if escape {
            if self.close_prompt {
                self.close_prompt = false;
            } else if self.pending_switch {
                self.pending_switch = false;
            } else if let Some((_, reply, _)) = self.incoming.take() {
                let _ = reply.send(Err("rejected"));
            }
        }
        if self.pending_switch && !self.close_prompt {
            egui::Window::new("切换房间")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.label("你当前已在房间中。切换会先退出当前房间，再连接新房间。");
                    ui.add_space(4.0);
                    ui.weak("按 Esc 或「取消」留在当前房间。");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("取消").clicked() {
                            self.pending_switch = false;
                        }
                        if ui
                            .add(egui::Button::new("切换并连接").fill(theme::ACCENT))
                            .clicked()
                        {
                            self.pending_switch = false;
                            self.disconnect("正在切换房间");
                            self.connect();
                        }
                    });
                });
        }
        let mut minimize = false;
        if self.close_prompt {
            egui::Window::new("关闭 Ara")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.label("要退出程序，还是最小化到系统托盘继续在后台运行？");
                    ui.add_space(4.0);
                    ui.weak("点托盘图标可恢复窗口；按 Esc 取消。");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("取消").clicked() {
                            self.close_prompt = false;
                        }
                        if ui
                            .add_enabled(self.tray_available, egui::Button::new("最小化到托盘"))
                            .clicked()
                        {
                            self.close_prompt = false;
                            minimize = true;
                        }
                        if ui
                            .add(egui::Button::new("退出").fill(theme::DANGER))
                            .clicked()
                        {
                            self.close_prompt = false;
                            self.exiting = true;
                            self.clear_session();
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                });
        }
        if minimize {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.note("已最小化到系统托盘，点托盘图标恢复");
        }
        if self.close_prompt || self.pending_switch {
            return;
        }
        let mut decision = None;
        if let Some((req, _, deadline)) = &self.incoming {
            let left = deadline
                .saturating_duration_since(Instant::now())
                .as_millis()
                .div_ceil(1000);
            egui::Window::new("接收文件")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.set_max_width(420.0);
                    ui.label(format!("来源 {}", req.source));
                    let mut name = req.name.as_str();
                    let label = ui.label(format!("文件名 · {}", human_size(req.size)));
                    ui.add(egui::TextEdit::singleline(&mut name).desired_width(400.0))
                        .labelled_by(label.id);
                    let path = self.recv_dir.join(&req.name).display().to_string();
                    let mut path = path.as_str();
                    let label = ui.label("保存位置");
                    ui.add(egui::TextEdit::singleline(&mut path).desired_width(400.0))
                        .labelled_by(label.id);
                    if req.already_saved {
                        ui.label("已有相同文件，接收将确认之前的保存结果。");
                    }
                    ui.label(format!("剩余 {left} 秒 · 超时自动拒绝"));
                    ui.horizontal(|ui| {
                        if ui.button("拒绝").clicked() {
                            decision = Some(Err("rejected"));
                        }
                        if ui
                            .add_enabled(left > 0, egui::Button::new("接收"))
                            .clicked()
                        {
                            decision = Some(Ok(()));
                        }
                    });
                });
        }
        if let Some(decision) = decision {
            if let Some((_, reply, deadline)) = self.incoming.take() {
                let _ = reply.send(if Instant::now() < deadline {
                    decision
                } else {
                    Err("acceptance timed out")
                });
            }
        }
    }
}

impl AraApp {
    fn ui_hall(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("创建房间").clicked() {
                self.create = true;
                self.direct_mode = false;
                self.focus_join = true;
                self.tab = Tab::Connect;
            }
            if ui.button("加入房间").clicked() {
                self.create = false;
                self.direct_mode = false;
                self.focus_join = true;
                self.tab = Tab::Connect;
            }
        });
        ui.add_space(10.0);

        let list_h = (ui.available_height() - 10.0).max(140.0);
        ui.columns(2, |cols| {
            section_card(&mut cols[0], "", list_h, |ui| {
                ui.horizontal(|ui| {
                    ui.strong("房间列表");
                    if ui
                        .add_enabled(!self.refreshing, egui::Button::new("刷新"))
                        .clicked()
                    {
                        self.refresh_rooms();
                    }
                });
                if self.refreshing {
                    ui.label("正在获取房间…");
                } else if let Some(error) = &self.refresh_error {
                    ui.colored_label(theme::DANGER, format!("刷新失败：{error}"));
                    if self.rooms_known {
                        ui.weak("下方为上次查询结果");
                    }
                } else if self.rooms.is_empty() {
                    ui.weak(if self.rooms_known {
                        "暂无公开房间"
                    } else {
                        "尚未获取房间"
                    });
                }
                if !self.rooms.is_empty() {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        let rooms = self.rooms.clone();
                        for r in &rooms {
                            let label =
                                format!("{}   {}   {}/{}", r.code, r.creator, r.members, r.limit);
                            if ui.button(label).clicked() {
                                self.room = r.code.clone();
                                self.create = false;
                                self.direct_mode = false;
                                self.focus_join = true;
                                self.tab = Tab::Connect;
                                self.note(format!("已选择房间 {}，请填密码后加入", r.code));
                            }
                        }
                    });
                }
            });
            section_card(&mut cols[1], "成员", list_h, |ui| {
                let (members, hint): (Vec<(String, Ipv4Addr, String)>, Option<String>) = if !self
                    .members
                    .is_empty()
                {
                    (
                        self.members
                            .iter()
                            .map(|p| (p.public_key.clone(), p.virtual_ip, p.nickname.clone()))
                            .collect(),
                        None,
                    )
                } else if let Some(s) = self.cached.as_ref().filter(|_| self.room_code.is_empty()) {
                    (
                        s.members
                            .iter()
                            .map(|m| (m.public_key.clone(), m.virtual_ip, m.nickname.clone()))
                            .collect(),
                        Some(format!(
                            "上次房间 {} 的成员（缓存，以服务器为准）",
                            s.room_code
                        )),
                    )
                } else {
                    (Vec::new(), None)
                };
                if members.is_empty() {
                    ui.weak(if self.room_code.is_empty() {
                        "加入房间后显示成员"
                    } else {
                        "暂无其他成员"
                    });
                } else {
                    if let Some(h) = &hint {
                        ui.weak(h);
                        ui.add_space(4.0);
                    }
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for (key, vip, nick) in &members {
                            let name = if nick.is_empty() {
                                "(未命名)"
                            } else {
                                nick.as_str()
                            };
                            ui.horizontal(|ui| {
                                let label = format!("{name} · {vip}");
                                if hint.is_some() {
                                    ui.add(egui::Label::new(label).truncate());
                                } else if ui.add(egui::Button::new(label).truncate()).clicked() {
                                    self.transfer_target = vip.to_string();
                                    self.tab = Tab::Transfer;
                                }
                                if ui.button("复制 ID").clicked() {
                                    ui.ctx().copy_text(key.clone());
                                    self.note("已复制成员 ID");
                                }
                            });
                        }
                    });
                }
            });
        });
    }

    fn ui_connect(&mut self, ui: &mut egui::Ui) {
        let room_ready = self.server_online || self.direct_mode;

        section_card(ui, "连接服务器", 0.0, |ui| {
            egui::Grid::new("server_form")
                .num_columns(2)
                .spacing([12.0, 10.0])
                .show(ui, |ui| {
                    let label = ui.label("服务器");
                    let server_resp = ui
                        .add_enabled(
                            self.access.is_none(),
                            egui::TextEdit::singleline(&mut self.server).desired_width(FIELD_W),
                        )
                        .labelled_by(label.id);
                    if server_resp.changed() {
                        self.reset_probe();
                    }
                    self.clear_error_on(&server_resp);
                    ui.end_row();

                    ui.label("验证文件");
                    ui.horizontal(|ui| {
                        if self.access.is_some() {
                            let full = self.access_path.clone();
                            let name = PathBuf::from(&full)
                                .file_name()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or(full.clone());
                            if ui
                                .add(egui::Button::new(name).frame(false))
                                .on_hover_text(format!("{full}\n点击复制路径"))
                                .clicked()
                            {
                                ui.ctx().output_mut(|o| o.copied_text = full.clone());
                            }
                        } else {
                            let access_resp = ui.add(
                                egui::TextEdit::singleline(&mut self.access_path)
                                    .desired_width(FIELD_W)
                                    .hint_text("access-file.json"),
                            );
                            self.clear_error_on(&access_resp);
                        }
                        if ui.button("浏览").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("Ara 验证文件", &["json"])
                                .pick_file()
                            {
                                self.access_path = path.to_string_lossy().into_owned();
                                self.load_access();
                            }
                        }
                        if self.access.is_some() && ui.button("清除").clicked() {
                            self.access = None;
                            self.reset_probe();
                            save_access_path("");
                            self.note("已清除验证文件");
                        }
                    });
                    ui.end_row();

                    if let Some(af) = &self.access {
                        ui.label("连接模式");
                        ui.weak(if af.cert_pem.is_empty() {
                            "明文 ws"
                        } else {
                            "WSS（证书固定）"
                        });
                        ui.end_row();
                    }
                });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let probe = ui.add_enabled(
                    self.phase != Phase::Connecting && !self.direct_mode && !self.refreshing,
                    egui::Button::new("连接服务器").min_size(egui::vec2(140.0, 32.0)),
                );
                if self.focus_join && !room_ready && probe.enabled() {
                    probe.request_focus();
                }
                if probe.clicked() {
                    self.refresh_rooms();
                }
                if self.refreshing {
                    ui.label("正在获取房间…");
                }
                if self.server_online && self.phase != Phase::Connected {
                    ui.label("服务器在线，未进房");
                }
            });
            if let Some(error) = &self.refresh_error {
                ui.colored_label(theme::DANGER, format!("连接服务器失败：{error}"));
            } else if !room_ready && !self.refreshing {
                ui.label(if self.access.is_some() {
                    "验证文件已载入，连接服务器后可加入房间。"
                } else {
                    "连接服务器后可加入房间。"
                });
            }
        });

        section_card(ui, "加入 / 创建房间", 0.0, |ui| {
            let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
            let mut submit_on_enter = false;
            egui::Grid::new("room_form")
                .num_columns(2)
                .spacing([12.0, 10.0])
                .show(ui, |ui| {
                    let label = ui.label("房间号");
                    let room_resp = ui
                        .add_enabled(
                            room_ready && !self.create,
                            egui::TextEdit::singleline(&mut self.room)
                                .desired_width(FIELD_W)
                                .hint_text("加入已有房间时填写"),
                        )
                        .labelled_by(label.id);
                    if self.focus_join && room_resp.enabled() && self.room.is_empty() {
                        room_resp.request_focus();
                        self.focus_join = false;
                    }
                    submit_on_enter |= enter && room_resp.lost_focus();
                    self.clear_error_on(&room_resp);
                    ui.end_row();

                    let label = ui.label("房间密码");
                    ui.horizontal(|ui| {
                        let pw_resp = ui
                            .add_enabled(
                                room_ready,
                                egui::TextEdit::singleline(&mut self.password)
                                    .password(!self.show_password)
                                    .desired_width(FIELD_W),
                            )
                            .labelled_by(label.id);
                        if self.focus_join && pw_resp.enabled() {
                            pw_resp.request_focus();
                            self.focus_join = false;
                        }
                        submit_on_enter |= enter && pw_resp.lost_focus();
                        self.clear_error_on(&pw_resp);
                        ui.checkbox(&mut self.show_password, "显示");
                    });
                    ui.end_row();

                    let label = ui.label("昵称");
                    let nick_resp = ui
                        .add_enabled(
                            room_ready,
                            egui::TextEdit::singleline(&mut self.nickname)
                                .desired_width(FIELD_W)
                                .hint_text("你的显示名（自动保存）"),
                        )
                        .labelled_by(label.id);
                    submit_on_enter |= enter && nick_resp.lost_focus();
                    self.clear_error_on(&nick_resp);
                    if nick_resp.changed() {
                        save_nickname(&self.nickname);
                    }
                    ui.end_row();
                });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let create_resp = ui.add_enabled(
                    room_ready,
                    egui::Checkbox::new(&mut self.create, "创建新房间（密码必填）"),
                );
                self.clear_error_on(&create_resp);
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let label = if self.direct_mode {
                    "离线直连"
                } else if self.phase == Phase::Connected {
                    "切换 / 加入房间"
                } else if self.phase == Phase::Connecting {
                    "连接中…"
                } else if self.create {
                    "创建房间"
                } else {
                    "加入房间"
                };
                let submit_clicked = ui
                    .add_enabled(
                        room_ready && self.phase != Phase::Connecting,
                        egui::Button::new(label).min_size(egui::vec2(140.0, 32.0)),
                    )
                    .clicked();
                if submit_clicked
                    || (submit_on_enter
                        && ui.is_enabled()
                        && room_ready
                        && self.phase != Phase::Connecting)
                {
                    if self.phase == Phase::Connected {
                        self.pending_switch = true;
                    } else {
                        self.connect();
                    }
                }
                if self.phase != Phase::Idle && ui.button("退出房间").clicked() {
                    self.disconnect("已主动退出房间");
                }
            });
        });

        egui::Frame::none()
            .fill(theme::SURFACE)
            .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
            .rounding(egui::Rounding::same(12.0))
            .inner_margin(egui::Margin::symmetric(16.0, 12.0))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.collapsing("离线直连（高级）", |ui| {
                    egui::Grid::new("direct_form")
                        .num_columns(2)
                        .spacing([12.0, 8.0])
                        .show(ui, |ui| {
                            ui.label("仅用 IP 直连");
                            ui.add_enabled(
                                self.phase == Phase::Idle,
                                egui::Checkbox::new(&mut self.direct_mode, "不连服务器"),
                            );
                            ui.end_row();
                            if self.direct_mode {
                                ui.label("对端地址");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.direct_peer)
                                        .desired_width(FIELD_W),
                                );
                                ui.end_row();
                                ui.label("对端公钥");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.direct_key)
                                        .desired_width(FIELD_W),
                                );
                                ui.end_row();
                                ui.label("对端虚拟 IP");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.direct_peer_vip)
                                        .desired_width(FIELD_W),
                                );
                                ui.end_row();
                                ui.label("本机虚拟 IP");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.direct_self_vip)
                                        .desired_width(FIELD_W),
                                );
                                ui.end_row();
                            }
                        });
                });
            });
    }

    fn ui_transfer(&mut self, ui: &mut egui::Ui) {
        section_card(ui, "发送文件", 0.0, |ui| {
            egui::Grid::new("transfer_form")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    let label = ui.label("目标 VIP");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.transfer_target)
                            .desired_width(FIELD_W)
                            .hint_text("10.99.0.2"),
                    )
                    .labelled_by(label.id);
                    ui.end_row();
                    ui.label("文件");
                    let full = self.transfer_file.clone();
                    let label = if full.is_empty() {
                        "选择文件…".to_owned()
                    } else {
                        PathBuf::from(&full)
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or(full.clone())
                    };
                    let hover = if full.is_empty() {
                        "点击选择文件".to_owned()
                    } else {
                        full.clone()
                    };
                    if ui
                        .add(egui::Button::new(label).truncate())
                        .on_hover_text(hover)
                        .clicked()
                    {
                        if let Some(path) = rfd::FileDialog::new().pick_file() {
                            self.transfer_file = path.to_string_lossy().into_owned();
                        }
                    }
                    ui.end_row();
                    let label = ui.label("接收目录");
                    let path = self.recv_dir.display().to_string();
                    ui.add(egui::TextEdit::singleline(&mut path.as_str()).desired_width(FIELD_W))
                        .labelled_by(label.id);
                    ui.end_row();
                });
            ui.add_space(8.0);
            match &self.listener {
                Some(Ok(())) => {
                    ui.label("接收监听就绪");
                }
                Some(Err(error)) => {
                    ui.colored_label(theme::DANGER, format!("接收暂停：{error}"));
                    if ui.button("重试监听").clicked() {
                        if let Some(session) = &self.session {
                            let _ = session.requests.send(session::Request::RetryListener);
                            self.listener = None;
                        }
                    }
                }
                None => {
                    ui.weak("接收监听未就绪");
                }
            }
            let target = self.send_target();
            if ui
                .add_enabled(target.is_ok(), egui::Button::new("发送文件"))
                .clicked()
            {
                self.send_file();
            }
            if let Err(reason) = target {
                if !self.sending {
                    ui.label(reason);
                }
            }
            if !self.send_result.is_empty() {
                ui.add(egui::Label::new(&self.send_label).wrap());
                ui.add(egui::Label::new(&self.send_result).wrap());
            }
        });

        let members_h = (ui.available_height() - 10.0).max(120.0);
        section_card(ui, "成员（点击填入目标 VIP）", members_h, |ui| {
            if self.members.is_empty() {
                ui.weak(if self.room_code.is_empty() {
                    "加入房间后显示成员"
                } else {
                    "暂无其他成员"
                });
            } else {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let members = self.members.clone();
                    for p in &members {
                        let name = if p.nickname.is_empty() {
                            "(未命名)"
                        } else {
                            p.nickname.as_str()
                        };
                        ui.horizontal(|ui| {
                            let selected = self.transfer_target == p.virtual_ip.to_string();
                            let label = format!("{} · {}", name, p.virtual_ip);
                            if ui
                                .add(egui::Button::new(label).selected(selected).truncate())
                                .clicked()
                            {
                                self.transfer_target = p.virtual_ip.to_string();
                            }
                            if ui.button("复制 ID").clicked() {
                                ui.ctx().copy_text(p.public_key.clone());
                                self.note("已复制成员 ID");
                            }
                        });
                    }
                });
            }
        });
    }

    fn ui_log(&mut self, ui: &mut egui::Ui) {
        let log_h = (ui.available_height() - 70.0).max(120.0);
        section_card(ui, "日志", log_h, |ui| {
            let log = self.log.clone();
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for line in &log {
                        let level = if line.err { "错误" } else { "信息" };
                        let text = format!("{} [{}] {}", line.ts, level, line.msg);
                        if line.err {
                            ui.colored_label(theme::DANGER, egui::RichText::new(text).monospace());
                        } else {
                            ui.monospace(text);
                        }
                    }
                });
        });
        egui::Frame::none()
            .fill(theme::SURFACE)
            .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
            .rounding(egui::Rounding::same(12.0))
            .inner_margin(egui::Margin::symmetric(16.0, 8.0))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.collapsing("设备 ID", |ui| {
                    let id = self.device_id.clone();
                    if ui
                        .add(egui::Button::new("复制设备 ID").frame(false))
                        .on_hover_text(format!("{id}\n点击复制"))
                        .clicked()
                    {
                        ui.ctx().output_mut(|o| o.copied_text = id.clone());
                    }
                });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_session_capabilities_and_stale_events() {
        let mut app = AraApp::empty();
        let gen = app.gen;
        app.apply_event(Msg {
            gen,
            ev: GuiEvent::Ui(UiEvent::Welcome {
                virtual_ip: Ipv4Addr::new(10, 99, 0, 1),
                room_code: String::new(),
            }),
        });
        app.apply_event(Msg {
            gen,
            ev: GuiEvent::Tun(Err("permission denied".into())),
        });
        assert_eq!(app.vip, Some(Ipv4Addr::new(10, 99, 0, 1)));
        assert!(app.send_target().is_err());
        app.apply_event(Msg {
            gen,
            ev: GuiEvent::Tun(Ok(())),
        });
        app.apply_event(Msg {
            gen,
            ev: GuiEvent::Listener(Err("port occupied".into())),
        });
        app.apply_event(Msg {
            gen,
            ev: GuiEvent::Rooms(app.probe, Err("unreachable".into())),
        });
        assert!(matches!(app.tun, Some(Ok(()))));
        assert!(matches!(app.listener, Some(Err(_))));
        assert!(app.refresh_error.is_some());
        app.clear_session();
        app.apply_event(Msg {
            gen,
            ev: GuiEvent::Listener(Ok(())),
        });
        assert!(app.vip.is_none() && app.listener.is_none());
    }

    #[test]
    fn incoming_confirmation_keeps_the_first_request() {
        let mut app = AraApp::empty();
        let incoming = |name: &str| Incoming {
            name: name.into(),
            size: 0,
            source: "10.99.0.2:12345".parse().unwrap(),
            already_saved: false,
        };
        let (first, mut first_result) = tokio::sync::oneshot::channel();
        let (second, mut second_result) = tokio::sync::oneshot::channel();
        let deadline = Instant::now() + Duration::from_secs(60);
        app.apply_event(Msg {
            gen: app.gen,
            ev: GuiEvent::Incoming(incoming("one"), first, deadline),
        });
        app.apply_event(Msg {
            gen: app.gen,
            ev: GuiEvent::Incoming(incoming("two"), second, deadline),
        });
        assert_eq!(second_result.try_recv().unwrap(), Err("receiver busy"));
        assert_eq!(app.incoming.as_ref().unwrap().0.name, "one");
        app.clear_session();
        assert!(matches!(
            first_result.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Closed)
        ));
    }

    #[test]
    fn timestamp_is_bracketed_datetime() {
        let ts = timestamp();
        assert_eq!(ts.len(), 21, "{ts}");
        let b = ts.as_bytes();
        assert_eq!(b[0], b'[');
        assert_eq!(b[20], b']');
        for (i, c) in b[1..20].iter().enumerate() {
            match i {
                4 | 7 => assert_eq!(*c, b'-'),
                10 => assert_eq!(*c, b' '),
                13 | 16 => assert_eq!(*c, b':'),
                _ => assert!(c.is_ascii_digit()),
            }
        }
    }
}
