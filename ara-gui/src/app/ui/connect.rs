use eframe::egui;

use std::path::PathBuf;

use super::{section_card, theme, AraApp, Phase, FIELD_W};
use crate::app::preferences::{save_access_path, save_nickname};

impl AraApp {
    pub(super) fn ui_connect(&mut self, ui: &mut egui::Ui) {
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
}
