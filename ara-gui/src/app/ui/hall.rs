use eframe::egui;

use super::{copy_button, primary, section, status_label, AraApp, Phase, Tab};

impl AraApp {
    pub(super) fn ui_hall(&mut self, ui: &mut egui::Ui) {
        if self.phase == Phase::Connected {
            self.ui_active_room(ui);
            return;
        }
        let actions_enabled = self.room_actions_available();
        section(ui, "房间大厅", |ui| {
            ui.horizontal_wrapped(|ui| {
                let create = if self.can_tunnel {
                    primary(ui, "创建房间", actions_enabled)
                } else {
                    if primary(ui, "刷新", !self.refreshing).clicked() {
                        self.refresh_rooms();
                    }
                    ui.add_enabled(false, egui::Button::new("创建房间"))
                };
                if create.clicked() {
                    self.room_return_focus = Some(create.id);
                    self.select_room(true, None);
                }
                let join = ui.add_enabled(actions_enabled, egui::Button::new("输入房间号加入"));
                if join.clicked() {
                    self.room_return_focus = Some(join.id);
                    self.select_room(false, None);
                }
                if self.can_tunnel
                    && ui
                        .add_enabled(!self.refreshing, egui::Button::new("刷新"))
                        .clicked()
                {
                    self.refresh_rooms();
                }
                if ui.button("服务器设置").clicked() {
                    self.tab = Tab::Connect;
                }
                if ui.button("离线直连").clicked() {
                    self.tab = Tab::Direct;
                }
            });
            if self.refreshing {
                status_label(ui, "正在获取房间…");
            } else if let Some(error) = &self.refresh_error {
                ui.colored_label(ui.visuals().error_fg_color, format!("刷新失败：{error}"));
                if self.rooms_known {
                    ui.label("下方为上次查询结果");
                }
            } else if self.rooms.is_empty() {
                ui.label(if self.rooms_known {
                    "暂无公开房间。其他人创建房间后，点『刷新』查看。"
                } else {
                    "尚未获取房间"
                });
            }

            let rooms = &self.rooms;
            let mut join = None;
            for room in rooms {
                let full = room.members >= room.limit;
                ui.push_id(&room.code, |ui| {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(&room.code).monospace())
                                .selectable(true),
                        );
                        let count = if full {
                            format!("已满 {}/{}", room.members, room.limit)
                        } else {
                            format!("{}/{}", room.members, room.limit)
                        };
                        ui.label(count);
                        ui.push_id("join", |ui| {
                            let button = ui.add_enabled(
                                actions_enabled && !full,
                                egui::Button::new(format!("加入 {}", room.code)),
                            );
                            if button.clicked() {
                                join = Some((room.code.clone(), button.id));
                            }
                        });
                        let creator = room_creator(&room.creator);
                        let width = egui::WidgetText::from(creator)
                            .into_galley(
                                ui,
                                Some(egui::TextWrapMode::Extend),
                                f32::INFINITY,
                                egui::TextStyle::Body,
                            )
                            .size()
                            .x;
                        if width <= ui.available_size_before_wrap().x {
                            ui.label(creator);
                        }
                    });
                    ui.collapsing(format!("{} 的详情", room.code), |ui| {
                        ui.add(
                            egui::Label::new(format!("创建者 · {}", room_creator(&room.creator)))
                                .wrap()
                                .selectable(true),
                        );
                    });
                });
            }
            if let Some((code, id)) = join {
                self.room_return_focus = Some(id);
                self.select_room(false, Some(code));
            }
        });
    }

    fn ui_active_room(&mut self, ui: &mut egui::Ui) {
        if self.room_code.is_empty() {
            self.ui_direct(ui);
            return;
        }
        section(ui, &format!("房间 {}", self.room_code), |ui| {
            ui.horizontal_wrapped(|ui| {
                copy_button(ui, "复制房间号", &self.room_code);
                if ui
                    .add_enabled(!self.refreshing, egui::Button::new("刷新房间列表"))
                    .clicked()
                {
                    self.refresh_rooms();
                }
            });
            self.ui_connection_details(ui);
            ui.separator();
            ui.label(super::subheading(ui, "在线成员"));
            if self.members.is_empty() {
                ui.label("暂无其他在线成员");
            }
            let mut recipient = None;
            for peer in &self.members {
                ui.push_id(&peer.public_key, |ui| {
                    ui.separator();
                    ui.add(
                        egui::Label::new(self.recipient_label(peer.virtual_ip.into()))
                            .wrap()
                            .selectable(true),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(format!("发文件给 {}", peer.virtual_ip)).clicked() {
                            recipient = Some(peer.virtual_ip);
                        }
                        copy_button(
                            ui,
                            &format!("复制 {} 的设备公钥", peer.virtual_ip),
                            &peer.public_key,
                        );
                    });
                });
            }
            if let Some(ip) = recipient {
                self.transfer_target = ip.to_string();
                self.connection_tab = Tab::Hall;
                self.focus_file = true;
                self.tab = Tab::Transfer;
            }
        });
    }

    pub(super) fn ui_connection_details(&self, ui: &mut egui::Ui) {
        ui.collapsing("连接详情", |ui| {
            if !self.room_code.is_empty() {
                ui.add(egui::Label::new(&self.server).wrap().selectable(true));
            }
            if let Some(vip) = self.vip {
                ui.label(format!("本机虚拟 IP · {vip}"));
            }
            if let Some(port) = self.direct_port {
                ui.label(format!("实际监听 UDP 端口 · {port}"));
            }
            if self.tun_ready {
                ui.label("虚拟网卡就绪");
            }
            copy_button(ui, "复制本机设备公钥", &self.device_id);
        });
    }
}

fn room_creator(creator: &str) -> &str {
    if creator.is_empty() {
        "未命名"
    } else {
        creator
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme;

    #[test]
    fn oversized_creator_leaves_room_capacity_and_action_reachable() {
        for (width, scale) in [(840.0, 100), (640.0, 225)] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            theme::setup_visuals(&ctx, theme::SystemStyle::for_test(scale));
            theme::setup_fonts(&ctx);
            let mut app = AraApp::empty();
            app.can_tunnel = false;
            app.server_online = true;
            app.rooms.push(ara::proto::RoomInfo {
                code: "ABC234".into(),
                creator: "上海设备联调与部署交接小组－".repeat(8),
                creator_id: String::new(),
                members: 8,
                limit: 8,
            });
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 400.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.ui_hall(ui));
                },
            );
            let tree = output.platform_output.accesskit_update.unwrap();
            let control = tree
                .nodes
                .iter()
                .find(|(_, node)| node.name() == Some("加入 ABC234"))
                .unwrap()
                .1
                .clone();
            assert!(control.is_disabled());
            assert!(control.bounds().unwrap().x1 <= f64::from(width));
            let bounds = |label: &str| {
                tree.nodes
                    .iter()
                    .find(|(_, node)| node.value() == Some(label) || node.name() == Some(label))
                    .unwrap()
                    .1
                    .bounds()
                    .unwrap()
            };
            let join = control.bounds().unwrap();
            for label in ["ABC234", "已满 8/8"] {
                let rect = bounds(label);
                assert!(rect.y0 < join.y1 && rect.y1 > join.y0);
            }
            assert!(bounds("刷新").x0 < bounds("创建房间").x0);
            assert!(!tree.nodes.iter().any(|(_, node)| {
                node.value() == Some(&app.rooms[0].creator)
                    || node.name() == Some(&app.rooms[0].creator)
            }));
        }
    }
}
