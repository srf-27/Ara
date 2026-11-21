use eframe::egui;

use super::{section_card, theme, AraApp, Tab};

impl AraApp {
    pub(super) fn ui_hall(&mut self, ui: &mut egui::Ui) {
        if !self.rooms_known && !self.server_online && !self.refreshing {
            ui.label("连接信令服务器后可查看、创建和加入房间。");
            if ui.button("前往连接服务器").clicked() {
                self.tab = Tab::Connect;
            }
            return;
        }
        let room_actions = self.room_actions_available();
        if self.phase != super::Phase::Idle {
            ui.label("加入其他房间前，请先结束当前连接。");
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(room_actions, egui::Button::new("创建房间"))
                .clicked()
            {
                self.select_room(true, None);
            }
            if ui
                .add_enabled(room_actions, egui::Button::new("输入房间号加入"))
                .clicked()
            {
                self.select_room(false, None);
            }
        });
        ui.add_space(10.0);

        let list_h = (ui.available_height() - 10.0).max(140.0);
        ui.columns(2, |cols| {
            section_card(&mut cols[0], "", list_h, |ui| {
                ui.horizontal(|ui| {
                    ui.strong("房间列表");
                    if ui
                        .add_enabled(!self.refreshing, egui::Button::new("刷新"))
                        .clicked()
                    {
                        self.refresh_rooms();
                    }
                });
                if self.refreshing {
                    ui.label("正在获取房间…");
                } else if let Some(error) = &self.refresh_error {
                    ui.colored_label(theme::DANGER, format!("刷新失败：{error}"));
                    if self.rooms_known {
                        ui.weak("下方为上次查询结果");
                    }
                } else if self.rooms.is_empty() {
                    ui.weak(if self.rooms_known {
                        "暂无公开房间"
                    } else {
                        "尚未获取房间"
                    });
                }
                if !self.rooms.is_empty() {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        let rooms = self.rooms.clone();
                        for r in &rooms {
                            let label =
                                format!("{}   {}   {}/{}", r.code, r.creator, r.members, r.limit);
                            if ui
                                .add_enabled(
                                    room_actions && r.members < r.limit,
                                    egui::Button::new(label).truncate(),
                                )
                                .clicked()
                            {
                                self.select_room(false, Some(r.code.clone()));
                            }
                        }
                    });
                }
            });
            section_card(&mut cols[1], "成员", list_h, |ui| {
                if self.members.is_empty() {
                    ui.weak(if self.room_code.is_empty() {
                        "加入房间后显示在线成员"
                    } else {
                        "暂无其他成员"
                    });
                } else {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for peer in self.members.clone() {
                            let name = if peer.nickname.is_empty() {
                                "未命名"
                            } else {
                                &peer.nickname
                            };
                            ui.horizontal(|ui| {
                                let label = format!("{name} · {}", peer.virtual_ip);
                                if ui.add(egui::Button::new(label).truncate()).clicked() {
                                    self.transfer_target = peer.virtual_ip.to_string();
                                    self.tab = Tab::Transfer;
                                }
                                if ui.button("复制设备公钥").clicked() {
                                    ui.ctx().copy_text(peer.public_key.clone());
                                    self.note("已复制设备公钥");
                                }
                            });
                        }
                    });
                }
            });
        });
    }
}
