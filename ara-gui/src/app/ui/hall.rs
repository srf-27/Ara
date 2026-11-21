use std::net::Ipv4Addr;

use eframe::egui;

use super::{section_card, theme, AraApp, Tab};

impl AraApp {
    pub(super) fn ui_hall(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("创建房间").clicked() {
                self.create = true;
                self.direct_mode = false;
                self.focus_join = true;
                self.tab = Tab::Connect;
            }
            if ui.button("加入房间").clicked() {
                self.create = false;
                self.direct_mode = false;
                self.focus_join = true;
                self.tab = Tab::Connect;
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
                            if ui.button(label).clicked() {
                                self.room = r.code.clone();
                                self.create = false;
                                self.direct_mode = false;
                                self.focus_join = true;
                                self.tab = Tab::Connect;
                                self.note(format!("已选择房间 {}，请填密码后加入", r.code));
                            }
                        }
                    });
                }
            });
            section_card(&mut cols[1], "成员", list_h, |ui| {
                let (members, hint): (Vec<(String, Ipv4Addr, String)>, Option<String>) = if !self
                    .members
                    .is_empty()
                {
                    (
                        self.members
                            .iter()
                            .map(|p| (p.public_key.clone(), p.virtual_ip, p.nickname.clone()))
                            .collect(),
                        None,
                    )
                } else if let Some(s) = self.cached.as_ref().filter(|_| self.room_code.is_empty()) {
                    (
                        s.members
                            .iter()
                            .map(|m| (m.public_key.clone(), m.virtual_ip, m.nickname.clone()))
                            .collect(),
                        Some(format!(
                            "上次房间 {} 的成员（缓存，以服务器为准）",
                            s.room_code
                        )),
                    )
                } else {
                    (Vec::new(), None)
                };
                if members.is_empty() {
                    ui.weak(if self.room_code.is_empty() {
                        "加入房间后显示成员"
                    } else {
                        "暂无其他成员"
                    });
                } else {
                    if let Some(h) = &hint {
                        ui.weak(h);
                        ui.add_space(4.0);
                    }
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for (key, vip, nick) in &members {
                            let name = if nick.is_empty() {
                                "(未命名)"
                            } else {
                                nick.as_str()
                            };
                            ui.horizontal(|ui| {
                                let label = format!("{name} · {vip}");
                                if hint.is_some() {
                                    ui.add(egui::Label::new(label).truncate());
                                } else if ui.add(egui::Button::new(label).truncate()).clicked() {
                                    self.transfer_target = vip.to_string();
                                    self.tab = Tab::Transfer;
                                }
                                if ui.button("复制 ID").clicked() {
                                    ui.ctx().copy_text(key.clone());
                                    self.note("已复制成员 ID");
                                }
                            });
                        }
                    });
                }
            });
        });
    }
}
