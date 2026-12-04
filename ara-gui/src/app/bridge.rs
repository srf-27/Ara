use std::io::{self, BufRead, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use ara::transfer::{Inbox, InboxAction};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{preferences, session, AraApp, Phase, Tab, UiMessage};

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    ApplyServer {
        server: String,
        path: PathBuf,
    },
    Refresh,
    Navigate {
        tab: u8,
    },
    SelectRoom {
        create: bool,
        code: Option<String>,
    },
    Connect {
        room: String,
        password: String,
        nickname: String,
    },
    Direct {
        port: String,
        own_ip: String,
        peer: String,
        key: String,
        peer_ip: String,
    },
    Disconnect,
    Send {
        target: String,
        path: String,
    },
    ReceiveDirectory {
        path: PathBuf,
    },
    Decide {
        id: u64,
        accept: bool,
    },
    CancelReceive {
        id: u64,
    },
    RetryListener,
    Shutdown,
}

impl AraApp {
    fn dispatch(&mut self, command: Command) -> bool {
        match command {
            Command::ApplyServer { server, path } => self.apply_server(server, path),
            Command::Refresh => self.refresh_rooms(),
            Command::Navigate { tab } => {
                self.tab = match tab {
                    0 => self.connection_tab,
                    1 => Tab::Transfer,
                    2 => Tab::Log,
                    3 => Tab::Hall,
                    4 => Tab::Direct,
                    5 => Tab::Connect,
                    _ => return true,
                };
            }
            Command::SelectRoom { create, code } => self.select_room(create, code),
            Command::Connect {
                room,
                password,
                nickname,
            } => {
                self.room = room;
                self.password = password;
                self.nickname = nickname;
                preferences::save_nickname(&self.nickname);
                self.connect(false);
            }
            Command::Direct {
                port,
                own_ip,
                peer,
                key,
                peer_ip,
            } => {
                self.direct_port_input = port;
                self.direct_self_vip = own_ip;
                self.direct_peer = peer;
                self.direct_key = key;
                self.direct_peer_vip = peer_ip;
                self.connect(true);
            }
            Command::Disconnect => {
                self.disconnect(UiMessage::new("status.disconnected", "已断开连接"));
                self.tab = if self.server_online {
                    Tab::Hall
                } else {
                    Tab::Connect
                };
            }
            Command::Send { target, path } => {
                self.transfer_target = target;
                self.transfer_file = path;
                match self.send_target() {
                    Ok(_) => self.send_file(),
                    Err((key, text)) => self.error(UiMessage::new(key, text)),
                }
            }
            Command::ReceiveDirectory { path } if self.phase == Phase::Idle => {
                if path.is_dir() {
                    self.recv_dir = path;
                } else {
                    self.error(UiMessage::new("error.receive_directory", "接收目录不存在"));
                }
            }
            Command::Decide { id, accept } => {
                if let Some(inbox) = &self.inbox {
                    inbox.decide(
                        id,
                        if accept {
                            InboxAction::Accept
                        } else {
                            InboxAction::Reject
                        },
                    );
                }
            }
            Command::CancelReceive { id } => {
                if let Some(inbox) = &self.inbox {
                    inbox.decide(id, InboxAction::Cancel);
                }
            }
            Command::RetryListener => {
                if let Some(session) = &self.session {
                    let _ = session.requests.send(session::Request::RetryListener);
                    self.listener = None;
                }
            }
            Command::Shutdown => return false,
            Command::ReceiveDirectory { .. } => {}
        }
        if !matches!(self.tab, Tab::Transfer | Tab::Log) {
            self.connection_tab = self.tab;
        }
        true
    }

    fn snapshot(&self) -> Value {
        let (receipts, notifications) =
            self.inbox.as_ref().map(Inbox::snapshot).unwrap_or_default();
        let tab = match self.tab {
            Tab::Connect => "connect",
            Tab::Hall => "hall",
            Tab::Room => "room",
            Tab::Direct => "direct",
            Tab::Transfer => "transfer",
            Tab::Log => "log",
        };
        json!({
            "tab": tab, "create": self.create, "admin": self.can_tunnel,
            "phase": match self.phase { Phase::Idle => "idle", Phase::Connecting => "connecting", Phase::Connected => "connected" },
            "server": self.server, "online": self.server_online, "refreshing": self.refreshing,
            "refresh_error": self.refresh_error, "rooms_known": self.rooms_known,
            "validating_server": self.validating_server, "server_validation_error": self.server_validation_error,
            "server_apply_version": self.server_apply_version,
            "status": self.status, "error": self.status_error, "access_path": self.access_path,
            "certificate": self.access.as_ref().map(|a| if a.cert_pem.is_empty() { "access.ws" } else { "access.wss" }),
            "rooms": self.rooms, "members": self.members, "room": self.room,
            "room_code": self.room_code, "nickname": self.nickname, "vip": self.vip,
            "tun_ready": self.tun_ready, "device_key": self.device_id,
            "direct_port": self.direct_port, "direct_ready": self.direct_ready,
            "sending": self.sending, "send_result": self.send_result, "send_label": self.send_label,
            "receive_directory": self.recv_dir,
            "listener": self.listener, "target": self.transfer_target,
            "logs": self.log,
            "receipts": receipts, "notifications": notifications,
        })
    }
}

pub(crate) fn run() -> io::Result<()> {
    let mut app = AraApp::new(true, None, eframe::egui::Context::default());
    app.inbox = Some(Inbox::default());
    let (commands, incoming) = mpsc::channel();
    std::thread::spawn(move || {
        let stdin = io::stdin();
        let mut reader = stdin.lock();
        loop {
            let mut line = String::new();
            match reader.by_ref().take(1024 * 1024).read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) if !line.ends_with('\n') => break,
                Ok(_) => {
                    if commands
                        .send(serde_json::from_str::<Command>(&line))
                        .is_err()
                    {
                        break;
                    }
                }
            }
        }
    });
    let mut output = io::BufWriter::new(io::stdout().lock());
    let mut previous = String::new();
    loop {
        app.poll();
        if !matches!(app.tab, Tab::Transfer | Tab::Log) {
            app.connection_tab = app.tab;
        }
        let state = app.snapshot().to_string();
        if state != previous {
            writeln!(output, "{state}")?;
            output.flush()?;
            previous = state;
        }
        let keep_running = match incoming.recv_timeout(Duration::from_millis(100)) {
            Ok(Ok(command)) => app.dispatch(command),
            Ok(Err(error)) => {
                app.error(UiMessage::with(
                    "error.invalid_command",
                    "桌面命令无效：",
                    error,
                ));
                true
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => false,
            Err(mpsc::RecvTimeoutError::Timeout) => true,
        };
        if !keep_running {
            break;
        }
    }
    app.clear_session();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_preserves_session_on_return_and_omits_credentials() {
        let mut app = AraApp::empty();
        app.server_online = true;
        app.dispatch(Command::SelectRoom {
            create: true,
            code: None,
        });
        app.password = "private-room-password".into();
        assert!(app.tab == Tab::Room);
        app.dispatch(Command::Navigate { tab: 3 });
        assert!(app.tab == Tab::Hall && app.server_online && app.phase == Phase::Idle);
        assert!(!app.snapshot().to_string().contains("private-room-password"));
        assert!(serde_json::from_str::<Command>(
            r#"{"action":"navigate","tab":3,"password":"bad"}"#
        )
        .is_err());
    }
}
