use eframe::egui;

use std::path::PathBuf;

use super::{section_card, theme, AraApp, Phase, FIELD_W};
use crate::app::preferences::save_access_path;

impl AraApp {
    pub(super) fn ui_connect(&mut self, ui: &mut egui::Ui) {
        section_card(ui, "连接信令服务器", 0.0, |ui| {
            ui.label("信令服务器提供房间列表和建房、入房服务。");
            ui.add_enabled_ui(self.phase == Phase::Idle, |ui| {
                egui::Grid::new("server_form")
                    .num_columns(2)
                    .spacing([12.0, 10.0])
                    .show(ui, |ui| {
                        let label = ui.label("地址（主机名或 IP:端口）");
                        let server_resp = ui
                            .add_enabled(
                                self.access.is_none(),
                                egui::TextEdit::singleline(&mut self.server)
                                    .desired_width(FIELD_W)
                                    .hint_text("127.0.0.1:23947"),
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
                                if ui.button("导入").clicked() {
                                    self.load_access(PathBuf::from(self.access_path.trim()));
                                }
                            }
                            if ui.button("浏览").clicked() {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("Ara 验证文件", &["json"])
                                    .pick_file()
                                {
                                    self.load_access(path);
                                }
                            }
                            if self.access.is_some() && ui.button("清除").clicked() {
                                self.access = None;
                                self.reset_probe();
                                self.access_path.clear();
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
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let probe = ui.add_enabled(
                    self.phase == Phase::Idle && !self.refreshing,
                    egui::Button::new("连接服务器").min_size(egui::vec2(140.0, 32.0)),
                );
                if probe.clicked() {
                    self.refresh_rooms();
                }
                if self.refreshing {
                    ui.label("正在获取房间…");
                }
                if self.server_online && self.phase != Phase::Connected {
                    ui.label("信令服务器可用");
                }
            });
            if let Some(error) = &self.refresh_error {
                ui.colored_label(theme::DANGER, format!("连接服务器失败：{error}"));
            } else if self.phase != Phase::Idle {
                ui.label("要更换服务器，请先结束当前连接。");
            } else if !self.server_online && !self.refreshing {
                ui.label(if self.access.is_some() {
                    "验证文件已载入，连接服务器后可加入房间。"
                } else {
                    "填写已知的服务器地址，或导入管理员提供的验证文件。"
                });
            }
        });
    }
}
