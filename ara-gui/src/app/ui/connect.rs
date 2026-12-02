use eframe::egui;

use std::path::PathBuf;

use super::{copy_button, primary, section, AraApp, Phase, Tab};
use crate::app::preferences::save_access_path;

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
                                .hint_text("服务器名称:端口"),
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
                if self.access.is_none() {
                    ui.label("也可将验证文件拖入此页。");
                }
            });
            let enabled =
                self.phase == Phase::Idle && !self.refreshing && !self.server.trim().is_empty();
            ui.horizontal_wrapped(|ui| {
                if primary(ui, "连接并查看房间", enabled).clicked()
                    || (submit && enabled && ui.is_enabled())
                {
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
            if let Some(error) = &self.refresh_error {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    format!("连接服务器失败：{error}"),
                );
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
