use std::{
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    time::Instant,
};

use ara::config::{AccessFile, ResolvedConfig};

use super::{preferences::save_access_path, session, AraApp, GuiEvent, Msg, Phase};

impl AraApp {
    pub(super) fn load_access(&mut self) {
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

    pub(super) fn reset_probe(&mut self) {
        self.probe = self.probe.wrapping_add(1);
        self.refreshing = false;
        self.server_online = false;
        self.rooms_known = false;
        self.rooms.clear();
        self.refresh_error = None;
    }

    pub(super) fn refresh_rooms(&mut self) {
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

    pub(super) fn disconnect(&mut self, reason: &str) {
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

    pub(super) fn clear_session(&mut self) {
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

    pub(super) fn connect(&mut self) {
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
}
