use std::{
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    time::Duration,
};

use ara::config::{AccessFile, ResolvedConfig};

use super::{preferences::save_access_path, session, AraApp, GuiEvent, Msg, Phase, Tab};

impl AraApp {
    pub(super) fn load_access(&mut self, path: PathBuf) {
        if self.phase != Phase::Idle {
            return;
        }
        if path.as_os_str().is_empty() {
            self.error("请先填写验证文件路径");
            return;
        }
        match AccessFile::read(&path) {
            Ok(af) => {
                self.reset_probe();
                self.server = af.server.clone();
                self.access_path = path.to_string_lossy().into_owned();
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

    pub(super) fn reset_probe(&mut self) {
        self.probe = self.probe.wrapping_add(1);
        self.refreshing = false;
        self.server_online = false;
        self.rooms_known = false;
        self.rooms.clear();
        self.refresh_error = None;
        self.room.clear();
        self.password.clear();
        self.show_password = false;
        self.focus_join = false;
        self.room_return_focus = None;
        self.status = "尚未连接信令服务器".into();
        self.status_error = false;
    }

    pub(super) fn room_actions_available(&self) -> bool {
        self.can_tunnel && self.server_online && self.phase == Phase::Idle
    }

    pub(super) fn select_room(&mut self, create: bool, code: Option<String>) {
        if !self.room_actions_available() {
            return;
        }
        if create != self.create || code.as_ref().is_some_and(|code| code != &self.room) {
            self.password.clear();
            self.show_password = false;
        }
        if let Some(code) = code {
            self.room = code;
        }
        self.create = create;
        self.focus_join = true;
        self.tab = Tab::Room;
    }

    pub(super) fn refresh_rooms(&mut self) {
        if self.refreshing {
            return;
        }
        if self.server.trim().is_empty() {
            self.error("请填写信令服务器地址或导入验证文件");
            return;
        }
        if self.phase == Phase::Idle {
            self.status_error = false;
            self.status = "正在验证信令服务器…".into();
        }
        self.refreshing = true;
        self.refresh_error = None;
        self.probe = self.probe.wrapping_add(1);
        let probe = self.probe;
        let server = self.server.trim().to_string();
        let access = self.access.clone();
        let tx = self.tx.clone();
        let repaint = self.repaint.clone();
        let gen = self.gen;
        std::thread::spawn(move || {
            let result = (|| -> anyhow::Result<_> {
                let rt = tokio::runtime::Runtime::new()?;
                let (cert, token, public_key) = access.as_ref().map_or(("", "", ""), |a| {
                    (a.cert_pem.as_str(), a.token.as_str(), a.server_pub.as_str())
                });
                rt.block_on(async {
                    let rooms = tokio::time::timeout(
                        Duration::from_secs(10),
                        ara::client::fetch_rooms(&server, cert, token, public_key),
                    )
                    .await
                    .map_err(|_| anyhow::anyhow!("服务器查询超时"))??;
                    Ok(rooms)
                })
            })();
            let _ = tx.send(Msg {
                gen,
                ev: GuiEvent::Rooms(probe, result.map_err(|e| format!("{e:#}"))),
            });
            repaint.request_repaint();
        });
    }

    pub(super) fn disconnect(&mut self, reason: &str) {
        if !self.room_code.is_empty() {
            let snap =
                ara::room_state::RoomSnapshot::from_peers(&self.room_code, self.vip, &self.members);
            if let Err(e) = ara::room_state::save(&snap) {
                self.note(format!("保存房间快照失败：{e}"));
            }
        }
        self.clear_session();
        self.password.clear();
        self.show_password = false;
        self.status_error = false;
        self.status = reason.to_string();
        self.note(reason);
    }

    pub(super) fn clear_session(&mut self) {
        self.incoming = None;
        self.session = None;
        self.tun_ready = false;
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
        self.room_code.clear();
        self.vip = None;
        self.members.clear();
    }

    pub(super) fn connect(&mut self, direct: bool) {
        if self.phase != Phase::Idle {
            return;
        }
        if !self.can_tunnel {
            self.error("请以管理员身份启动以启用虚拟网卡");
            return;
        }
        if !direct && !self.room_actions_available() {
            self.error("请先连接信令服务器");
            return;
        }
        let server = self.server.trim();
        let (host, port) = match server.rsplit_once(':') {
            _ if direct => (String::new(), 0),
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
                self.error("对端虚拟 IP 地址无效");
                return;
            };
            let Ok(own_vip) = self.direct_self_vip.trim().parse::<Ipv4Addr>() else {
                self.error("本机虚拟 IP 地址无效");
                return;
            };
            if own_vip == peer_vip {
                self.error("两端的虚拟 IP 地址必须不同");
                return;
            }
            let Ok(port @ 1..=65535) = self.direct_port_input.trim().parse::<u16>() else {
                self.error("本机 UDP 端口须为 1–65535");
                return;
            };
            if self.direct_key.trim().is_empty() {
                self.error("需填写对端公钥");
                return;
            }
            cfg.local_port = port;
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

        match session::Session::start(
            cfg,
            self.recv_dir.clone(),
            self.gen,
            self.tx.clone(),
            self.repaint.clone(),
        ) {
            Ok(session) => {
                self.session = Some(session);
                self.phase = Phase::Connecting;
                self.status_error = false;
                self.status = "连接中…".into();
            }
            Err(error) => self.error(format!("无法启动会话：{error}")),
        }
    }
}
