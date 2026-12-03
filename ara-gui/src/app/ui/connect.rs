use eframe::egui;

use std::path::PathBuf;

use super::{copy_button, primary, section, AraApp, Phase, Tab};
use crate::app::preferences::save_access_path;

fn address_hint(address: &str) -> Option<&'static str> {
    let address = address.trim();
    if address.contains('：') {
        return Some("请把地址中的全角冒号「：」改为半角冒号「:」。");
    }
    if address.contains("://") {
        return Some("请删除协议前缀，只填写服务器名称和端口。");
    }
    if address.contains(char::is_whitespace) {
        return Some("请删除服务器地址中间的空白字符。");
    }
    match address.rsplit_once(':') {
        None => Some("请在服务器名称后添加半角冒号和端口，例如 localhost:23947。"),
        Some(("", _)) => Some("请在冒号前填写服务器名称或 IP 地址。"),
        Some((_, port)) if port.parse::<u16>().map_or(true, |p| p == 0) => {
            Some("请把冒号后的端口改为 1 到 65535 之间的数字。")
        }
        _ => None,
    }
}

impl AraApp {
    pub(super) fn ui_connect(&mut self, ui: &mut egui::Ui) {
        section(ui, "连接", |ui| {
            ui.label("连接服务器后，可以查看房间和选择要加入的房间。");
            let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
            let mut submit = false;
            ui.add_enabled_ui(self.phase == Phase::Idle, |ui| {
                if let Some(access) = &self.access {
                    let path = PathBuf::from(&self.access_path);
                    let filename = path
                        .file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy();
                    ui.add(egui::Label::new(filename.as_ref()).wrap().selectable(true));
                    ui.add(egui::Label::new(&self.server).wrap().selectable(true));
                    ui.label(if access.cert_pem.is_empty() {
                        "明文 WebSocket"
                    } else {
                        "WSS · 固定证书"
                    });
                }
                let mut opened = false;
                ui.horizontal_wrapped(|ui| {
                    let label = if self.access.is_some() {
                        "更换验证文件…"
                    } else {
                        "选择验证文件…"
                    };
                    if ui.button(label).clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Ara 验证文件", &["json"])
                            .pick_file()
                        {
                            self.load_access(path);
                        }
                    }
                    if self.access.is_some() {
                        copy_button(ui, "复制文件路径", &self.access_path);
                        if ui.button("取消使用此文件").clicked() {
                            self.access = None;
                            self.reset_probe();
                            self.access_path.clear();
                            self.server.clear();
                            save_access_path("");
                        }
                    } else if ui
                        .selectable_label(self.manual_server, "手动输入地址")
                        .clicked()
                    {
                        self.manual_server = !self.manual_server;
                        opened = self.manual_server;
                    }
                });
                if self.access.is_none() && self.manual_server {
                    let label = ui.label("服务器地址");
                    let response = ui
                        .add(
                            egui::TextEdit::singleline(&mut self.server)
                                .desired_width(320.0)
                                .hint_text(crate::theme::input_hint(
                                    ui.visuals(),
                                    "服务器名称:端口",
                                )),
                        )
                        .labelled_by(label.id);
                    if opened {
                        response.request_focus();
                    } else {
                        submit = enter && response.lost_focus();
                    }
                    if response.changed() {
                        self.reset_probe();
                    }
                    self.clear_error_on(&response);
                }
            });
            let mut retry = false;
            if let Some(error) = &self.refresh_error {
                let hint = if error == "服务器查询超时" {
                    retry = true;
                    "连接超时，请重试连接。"
                } else if let Some(hint) = address_hint(&self.server) {
                    if self.access.is_some() {
                        "验证文件中的服务器地址格式有误，请更换验证文件。"
                    } else {
                        hint
                    }
                } else {
                    retry = true;
                    "连接失败，请检查服务器地址后重试，或在「诊断」中查看原因。"
                };
                let summary = ui.colored_label(ui.visuals().error_fg_color, hint);
                ui.ctx().accesskit_node_builder(summary.id, |node| {
                    node.set_live(egui::accesskit::Live::Polite)
                });
            }
            let enabled =
                self.phase == Phase::Idle && !self.refreshing && !self.server.trim().is_empty();
            ui.horizontal_wrapped(|ui| {
                let button = primary(
                    ui,
                    if retry {
                        "重试连接"
                    } else {
                        "连接并查看房间"
                    },
                    enabled,
                );
                if std::mem::take(&mut self.focus_retry)
                    && retry
                    && button.enabled()
                    && ui.memory(|m| m.focused().is_none())
                {
                    button.request_focus();
                }
                if button.clicked() || (submit && enabled && ui.is_enabled()) {
                    self.refresh_rooms();
                }
                if (self.server_online || self.rooms_known) && ui.button("查看房间").clicked() {
                    self.tab = Tab::Hall;
                }
                if ui.button("离线直连").clicked() {
                    self.tab = Tab::Direct;
                }
            });
            if self.refreshing {
                super::status_label(ui, "正在连接服务器…");
            }
            if self.access.is_none() {
                ui.label("也可将验证文件拖入此页。");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_hints_identify_the_correction() {
        assert!(address_hint("localhost：23947")
            .unwrap()
            .contains("半角冒号"));
        assert!(address_hint("localhost:abc").unwrap().contains("数字"));
        assert!(address_hint("ws://localhost:23947")
            .unwrap()
            .contains("协议前缀"));
        assert_eq!(address_hint("[::1]:23947"), None);
    }

    #[test]
    fn timeout_keeps_address_and_focuses_visible_retry() {
        use crate::app::{GuiEvent, Msg};
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = AraApp::empty();
        app.manual_server = true;
        app.server = "localhost:23947".into();
        app.apply_event(Msg {
            gen: app.gen,
            ev: GuiEvent::Rooms(app.probe, Err("服务器查询超时".into())),
        });
        let frame = |app: &mut AraApp| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(640.0, 400.0),
                    )),
                    ..Default::default()
                },
                |ctx| app.draw_frame(ctx),
            )
        };
        frame(&mut app);
        let tree = frame(&mut app).platform_output.accesskit_update.unwrap();
        let (_, retry) = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
        assert_eq!(retry.name(), Some("重试连接"));
        assert!(retry.bounds().unwrap().y1 <= 400.0);
        assert_eq!(app.server, "localhost:23947");
    }

    #[test]
    fn keyboard_opens_address_field_and_submits_once() {
        let mut app = AraApp::empty();
        let ctx = egui::Context::default();
        let frame = |app: &mut AraApp, events| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.ui_connect(ui));
            });
        };
        let press = |app: &mut AraApp, key| {
            for pressed in [true, false] {
                frame(
                    app,
                    vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Default::default(),
                    }],
                );
            }
        };
        frame(&mut app, vec![]);
        press(&mut app, egui::Key::Tab);
        press(&mut app, egui::Key::Tab);
        press(&mut app, egui::Key::Enter);
        assert!(app.manual_server && !app.refreshing);
        frame(&mut app, vec![egui::Event::Text("127.0.0.1:1".into())]);
        assert_eq!(app.server, "127.0.0.1:1");
        let probe = app.probe;
        press(&mut app, egui::Key::Enter);
        assert!(app.refreshing);
        assert_eq!(app.probe, probe + 1);
    }
}
