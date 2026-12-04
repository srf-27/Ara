use std::{net::IpAddr, path::PathBuf};

use eframe::egui;

use super::{copy_button, file_label, primary, section, status_label, AraApp, Phase};
use crate::app::session;

impl AraApp {
    pub(super) fn ui_transfer(&mut self, ui: &mut egui::Ui) {
        section(ui, "发送文件", |ui| {
            let target = self.send_target();
            if let Err((_, reason)) = target {
                if !self.sending {
                    ui.label(reason);
                }
            }
            ui.label("收件人");
            let current = self
                .transfer_target
                .parse::<IpAddr>()
                .ok()
                .map(|ip| self.recipient_label(ip))
                .unwrap_or_else(|| "选择成员".into());
            if !self.members.is_empty() {
                egui::ComboBox::from_id_salt("recipients")
                    .selected_text(file_label(&current))
                    .truncate()
                    .show_ui(ui, |ui| {
                        for peer in &self.members {
                            let ip = peer.virtual_ip.to_string();
                            let name = self.recipient_label(peer.virtual_ip.into());
                            ui.selectable_value(&mut self.transfer_target, ip, name);
                        }
                    });
            }
            ui.collapsing("手动填写虚拟 IP", |ui| {
                let label = ui.label("收件人的虚拟 IP");
                ui.add(
                    egui::TextEdit::singleline(&mut self.transfer_target)
                        .desired_width(240.0)
                        .hint_text(crate::theme::input_hint(ui.visuals(), "10.99.0.2")),
                )
                .labelled_by(label.id);
            });
            if self.members.is_empty() && !self.transfer_target.is_empty() {
                ui.add(egui::Label::new(current).wrap().selectable(true));
            }
            ui.add_space(8.0);
            let file = PathBuf::from(&self.transfer_file);
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            if !name.is_empty() {
                ui.add(egui::Label::new(file_label(&name)).wrap().selectable(true));
            }
            ui.horizontal_wrapped(|ui| {
                let picker = ui.button(if name.is_empty() {
                    "选择文件…"
                } else {
                    "更换文件…"
                });
                if self.focus_file && ui.is_enabled() {
                    picker.request_focus();
                    self.focus_file = false;
                }
                if picker.clicked() {
                    if let Some(path) = rfd::FileDialog::new().pick_file() {
                        self.transfer_file = path.to_string_lossy().into_owned();
                    }
                }
                if name.is_empty() {
                    ui.label("也可将文件拖入此页。");
                }
            });
            if !name.is_empty() {
                ui.collapsing("查看完整文件名和路径", |ui| {
                    ui.add(
                        egui::Label::new(&self.transfer_file)
                            .wrap()
                            .selectable(true),
                    );
                });
            }

            let send = primary(ui, "发送文件", target.is_ok());
            if send.clicked() {
                self.send_file();
            }
            if let Err((_, reason)) = target {
                ui.ctx()
                    .accesskit_node_builder(send.id, |node| node.set_description(reason));
            }
            if !self.send_result.text.is_empty() {
                ui.separator();
                ui.add(egui::Label::new(&self.send_label).wrap().selectable(true));
                status_label(ui, &self.send_result.text);
            }
        });

        section(ui, "接收文件", |ui| {
            match &self.listener {
                Some(Ok(())) => {
                    ui.label("可接收文件");
                }
                Some(Err(error)) => {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        format!("可发送 · 接收暂停：{error}"),
                    );
                    if ui.button("重试接收").clicked() {
                        if let Some(session) = &self.session {
                            let _ = session.requests.send(session::Request::RetryListener);
                            self.listener = None;
                        }
                    }
                }
                None => {
                    ui.label(if self.tun_ready {
                        "正在启动接收监听…"
                    } else {
                        "连接后可接收文件"
                    });
                }
            }
            let path = self.recv_dir.to_string_lossy().into_owned();
            ui.add(
                egui::Label::new(format!("保存到 {path}"))
                    .wrap()
                    .selectable(true),
            );
            ui.horizontal_wrapped(|ui| {
                copy_button(ui, "复制接收目录", &path);
                if ui
                    .add_enabled(
                        self.phase == Phase::Idle,
                        egui::Button::new("选择接收目录…"),
                    )
                    .on_disabled_hover_text("退出当前连接后可以更改接收目录")
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_directory(&self.recv_dir)
                        .pick_folder()
                    {
                        self.recv_dir = path;
                    }
                }
            });
            if !self.receive_result.is_empty() {
                status_label(ui, &self.receive_result);
            }
        });
    }
}
