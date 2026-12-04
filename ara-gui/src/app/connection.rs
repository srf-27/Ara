use std::{
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    time::Duration,
};

use ara::config::{AccessFile, ResolvedConfig};
use ara::proto::RoomInfo;

use super::{preferences::save_access_path, session, AraApp, GuiEvent, Msg, Phase, Tab, UiMessage};

pub(super) struct ValidatedServer {
    server: String,
    path: String,
    access: Option<AccessFile>,
    rooms: Vec<RoomInfo>,
}

fn fetch_rooms(server: &str, access: Option<&AccessFile>) -> anyhow::Result<Vec<RoomInfo>> {
    let (cert, token, public_key) = access.map_or(("", "", ""), |a| {
        (a.cert_pem.as_str(), a.token.as_str(), a.server_pub.as_str())
    });
    tokio::runtime::Runtime::new()?.block_on(async {
        tokio::time::timeout(
            Duration::from_secs(10),
            ara::client::fetch_rooms(server, cert, token, public_key),
        )
        .await
        .map_err(|_| anyhow::anyhow!("服务器查询超时"))?
    })
}

impl AraApp {
    pub(super) fn load_access(&mut self, path: PathBuf) {
        if self.phase != Phase::Idle {
            return;
        }
        if path.as_os_str().is_empty() {
            self.error(UiMessage::new("error.access_path", "请先填写验证文件路径"));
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
                    UiMessage::new("status.access_ws", "已载入验证文件（明文 ws）")
                } else {
                    UiMessage::new("status.access_wss", "已载入验证文件（WSS 加密）")
                };
                self.note(self.status.clone());
                self.access = Some(af);
            }
            Err(e) => self.error(UiMessage::with(
                "error.access_read",
                "验证文件读取失败：",
                e,
            )),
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
        self.status = UiMessage::new("status.offline", "尚未连接信令服务器");
        self.status_error = false;
    }

    pub(super) fn room_actions_available(&self) -> bool {
        self.can_tunnel
            && self.server_online
            && self.phase == Phase::Idle
            && !self.validating_server
    }

    pub(super) fn select_room(&mut self, create: bool, code: Option<String>) {
        if !self.room_actions_available() {
            return;
        }
        if self.status_error {
            self.status = UiMessage::new("status.online", "信令服务器可用，尚未加入房间");
            self.status_error = false;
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
            self.error(UiMessage::new(
                "error.server_required",
                "请填写信令服务器地址或导入验证文件",
            ));
            return;
        }
        if self.phase == Phase::Idle {
            self.status_error = false;
            self.status = UiMessage::new("status.checking_server", "正在验证信令服务器…");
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
            let _ = tx.send(Msg {
                gen,
                ev: GuiEvent::Rooms(
                    probe,
                    fetch_rooms(&server, access.as_ref()).map_err(|e| format!("{e:#}")),
                ),
            });
            repaint.request_repaint();
        });
    }

    pub(super) fn apply_server(&mut self, server: String, path: PathBuf) {
        if self.phase != Phase::Idle || self.validating_server {
            return;
        }
        self.validating_server = true;
        self.server_validation_error = None;
        let active = self.rooms_known.then(|| {
            (
                self.server.clone(),
                self.access_path.clone(),
                self.access.clone(),
            )
        });
        let tx = self.tx.clone();
        let gen = self.gen;
        std::thread::spawn(move || {
            let result = (|| {
                let access = if path.as_os_str().is_empty() {
                    None
                } else {
                    Some(AccessFile::read(&path).map_err(|error| {
                        UiMessage::with("error.access_read", "验证文件读取失败：", error)
                    })?)
                };
                let server = access
                    .as_ref()
                    .map_or(server.as_str(), |a| &a.server)
                    .trim();
                let path = path.to_string_lossy().into_owned();
                if active.is_some_and(|(address, file, old_access)| {
                    address.trim() == server
                        && file == path
                        && match (old_access.as_ref(), access.as_ref()) {
                            (None, None) => true,
                            (Some(old), Some(new)) => {
                                old.cert_pem == new.cert_pem
                                    && old.token == new.token
                                    && old.server_pub == new.server_pub
                            }
                            _ => false,
                        }
                }) {
                    return Ok(None);
                }
                let Some((host, port)) = server.rsplit_once(':').filter(|(h, _)| !h.is_empty())
                else {
                    return Err(UiMessage::new(
                        "error.server_address",
                        "服务器地址需为 host:port",
                    ));
                };
                if host.trim() != host || !matches!(port.parse::<u16>(), Ok(1..=65535)) {
                    return Err(UiMessage::new("error.server_port", "服务器端口无效"));
                }
                let rooms = fetch_rooms(server, access.as_ref()).map_err(|error| {
                    UiMessage::with(
                        "connection.validation_failed",
                        "服务器配置验证失败：",
                        format!("{error:#}"),
                    )
                })?;
                Ok(Some(ValidatedServer {
                    server: server.to_owned(),
                    path,
                    access,
                    rooms,
                }))
            })();
            let _ = tx.send(Msg {
                gen,
                ev: GuiEvent::ServerValidated(result),
            });
        });
    }

    pub(super) fn finish_server_validation(
        &mut self,
        result: Result<Option<ValidatedServer>, UiMessage>,
    ) {
        self.validating_server = false;
        if result.is_ok() {
            self.server_apply_version = self.server_apply_version.wrapping_add(1);
        }
        self.server_validation_error = match result {
            Ok(None) => None,
            Ok(Some(candidate)) => {
                self.reset_probe();
                self.server = candidate.server;
                self.access = candidate.access;
                if self.access_path != candidate.path {
                    self.access_path = candidate.path;
                    save_access_path(&self.access_path);
                }
                self.publish_rooms(candidate.rooms);
                None
            }
            Err(error) => {
                self.push_log(error.clone(), true);
                Some(error)
            }
        };
    }

    pub(super) fn publish_rooms(&mut self, rooms: Vec<RoomInfo>) {
        self.rooms = rooms;
        self.rooms_known = true;
        self.server_online = true;
        if self.phase == Phase::Idle && !self.status_error {
            self.status = UiMessage::new("status.online", "信令服务器可用，尚未加入房间");
            self.note(self.status.clone());
            if self.tab == Tab::Connect {
                self.tab = Tab::Hall;
            }
        }
    }

    pub(super) fn disconnect(&mut self, reason: UiMessage) {
        if !self.room_code.is_empty() {
            let snap =
                ara::room_state::RoomSnapshot::from_peers(&self.room_code, self.vip, &self.members);
            if let Err(e) = ara::room_state::save(&snap) {
                self.push_log(
                    UiMessage::with("log.room_snapshot_failed", "保存房间快照失败：", e),
                    true,
                );
            }
        }
        self.clear_session();
        self.password.clear();
        self.show_password = false;
        self.status_error = false;
        self.note(reason.clone());
        self.status = reason;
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
            self.send_result =
                if matches!(self.send_stage, Some(ara::transfer::SendStage::Verifying)) {
                    UiMessage::new("send.unknown", "未收到对端完成确认")
                } else {
                    UiMessage::new("send.disconnected", "发送已停止：连接已结束")
                };
        }
        self.sending = false;
        self.gen = self.gen.wrapping_add(1);
        self.phase = Phase::Idle;
        self.room_code.clear();
        self.vip = None;
        self.members.clear();
    }

    pub(super) fn connect(&mut self, direct: bool) {
        if self.phase != Phase::Idle || self.validating_server {
            return;
        }
        if !self.can_tunnel {
            self.error(UiMessage::new(
                "error.admin_required",
                "请以管理员身份启动以启用虚拟网卡",
            ));
            return;
        }
        if !direct && !self.room_actions_available() {
            self.error(UiMessage::new(
                "error.connect_server_first",
                "请先连接信令服务器",
            ));
            return;
        }
        let server = self.server.trim();
        let (host, port) = match server.rsplit_once(':') {
            _ if direct => (String::new(), 0),
            Some((h, p)) => match p.parse::<u16>() {
                Ok(v) => (h.to_string(), v),
                Err(_) => {
                    self.error(UiMessage::new("error.server_port", "服务器端口无效"));
                    return;
                }
            },
            None => {
                self.error(UiMessage::new(
                    "error.server_address",
                    "服务器地址需为 host:port",
                ));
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
                self.error(UiMessage::new(
                    "error.peer_endpoint",
                    "对端地址无效（需 IP:端口）",
                ));
                return;
            };
            let Ok(peer_vip) = self.direct_peer_vip.trim().parse::<Ipv4Addr>() else {
                self.error(UiMessage::new("error.peer_ip", "对端虚拟 IP 地址无效"));
                return;
            };
            let Ok(own_vip) = self.direct_self_vip.trim().parse::<Ipv4Addr>() else {
                self.error(UiMessage::new("error.own_ip", "本机虚拟 IP 地址无效"));
                return;
            };
            if own_vip == peer_vip {
                self.error(UiMessage::new(
                    "error.duplicate_ip",
                    "两端的虚拟 IP 地址必须不同",
                ));
                return;
            }
            let Ok(port @ 1..=65535) = self.direct_port_input.trim().parse::<u16>() else {
                self.error(UiMessage::new(
                    "error.direct_port",
                    "本机 UDP 端口须为 1–65535",
                ));
                return;
            };
            if self.direct_key.trim().is_empty() {
                self.error(UiMessage::new("error.peer_key", "需填写对端公钥"));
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
                    self.error(UiMessage::new(
                        "error.room_required",
                        "请填写房间号或选择创建",
                    ));
                    return;
                }
                if room.len() != 6
                    || !room
                        .chars()
                        .all(|c| matches!(c, 'A'..='H' | 'J'..='N' | 'P'..='Z' | '2'..='9'))
                {
                    self.error(UiMessage::new(
                        "error.room_code",
                        "房间号为 6 位字母/数字（不含 I、O、0、1）",
                    ));
                    return;
                }
            }
            if self.password.trim().is_empty() {
                self.error(if self.create {
                    UiMessage::new("error.create_password", "创建房间需要密码")
                } else {
                    UiMessage::new("error.join_password", "请输入房间密码")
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
            self.inbox.clone(),
        ) {
            Ok(session) => {
                self.session = Some(session);
                self.phase = Phase::Connecting;
                self.status_error = false;
                self.status = UiMessage::new("status.connecting", "连接中…");
            }
            Err(error) => self.error(UiMessage::with(
                "error.start_session",
                "无法启动会话：",
                error,
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_validation_commits_only_success_and_discards_the_old_probe() {
        let mut app = AraApp::empty();
        app.server = "localhost:12345".into();
        app.tab = Tab::Hall;
        let room = |code: &str| RoomInfo {
            code: code.into(),
            creator: String::new(),
            creator_id: String::new(),
            members: 1,
            limit: 4,
        };
        app.publish_rooms(vec![room("ABC234")]);
        app.refreshing = true;
        app.validating_server = true;
        let gen = app.gen;
        let probe = app.probe;
        app.apply_event(Msg {
            gen,
            ev: GuiEvent::Rooms(probe, Ok(vec![room("ABC235")])),
        });
        app.apply_event(Msg {
            gen,
            ev: GuiEvent::ServerValidated(Err(UiMessage::new("test", "invalid"))),
        });
        assert_eq!(app.server, "localhost:12345");
        assert_eq!(app.rooms, [room("ABC235")]);
        assert!(app.server_online && app.server_validation_error.is_some());
        assert!(app.tab == Tab::Hall);

        app.apply_event(Msg {
            gen,
            ev: GuiEvent::Rooms(probe, Err("offline".into())),
        });
        assert!(!app.server_online && app.rooms_known);
        assert_eq!(app.rooms, [room("ABC235")]);
        app.apply_event(Msg {
            gen,
            ev: GuiEvent::ServerValidated(Ok(Some(ValidatedServer {
                server: "localhost:12346".into(),
                path: String::new(),
                access: None,
                rooms: vec![room("DEF234")],
            }))),
        });
        app.apply_event(Msg {
            gen,
            ev: GuiEvent::Rooms(probe, Ok(vec![room("ABC235")])),
        });
        assert_eq!(app.server, "localhost:12346");
        assert_eq!(app.rooms, [room("DEF234")]);
        assert!(app.server_online && app.server_validation_error.is_none());

        app.apply_server(" localhost:12346 ".into(), PathBuf::new());
        let unchanged = app.rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(unchanged.ev, GuiEvent::ServerValidated(Ok(None))));
    }
}
