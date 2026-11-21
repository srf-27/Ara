use eframe::egui;

use std::path::PathBuf;

use super::{section_card, theme, AraApp, FIELD_W};
use crate::app::session;

impl AraApp {
    pub(super) fn ui_transfer(&mut self, ui: &mut egui::Ui) {
        section_card(ui, "发送文件", 0.0, |ui| {
            egui::Grid::new("transfer_form")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    let label = ui.label("目标虚拟 IP 地址");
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
        section_card(
            ui,
            "成员（点击填入目标虚拟 IP 地址）",
            members_h,
            |ui| {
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
            },
        );
    }
}
