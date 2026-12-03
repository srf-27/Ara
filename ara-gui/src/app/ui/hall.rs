use eframe::egui;

use super::{copy_button, primary, section, status_label, AraApp, Phase, Tab};

impl AraApp {
    pub(super) fn ui_hall(&mut self, ui: &mut egui::Ui) {
        if self.phase == Phase::Connected {
            self.ui_active_room(ui);
            return;
        }
        let actions_enabled = self.room_actions_available();
        egui::Frame::group(ui.style())
            .fill(ui.visuals().window_fill)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.heading("房间大厅");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        for (label, create) in [("创建房间", true), ("输入房号加入", false)]
                        {
                            let button = ui.add_enabled(actions_enabled, egui::Button::new(label));
                            if button.clicked() {
                                self.room_return_focus = Some(button.id);
                                self.select_room(create, None);
                            }
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.label(super::subheading(
                        ui,
                        &format!("公开房间 · {}", self.rooms.len()),
                    ));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(!self.refreshing, egui::Button::new("刷新"))
                            .clicked()
                        {
                            self.refresh_rooms();
                        }
                    });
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

                let em = egui::TextStyle::Body.resolve(ui.style()).size;
                let gap = ui.spacing().item_spacing.x;
                let action_width = 2.0 * (2.0 * em + 2.0 * ui.spacing().button_padding.x) + gap;
                let available = ui.available_width() - action_width - 3.0 * gap;
                let code_width = (available * 0.28).max(4.5 * em);
                let count_width = (available * 0.24).max(3.4 * em);
                let creator_width = (available - code_width - count_width).max(em);
                let cell = |ui: &mut egui::Ui, width, text: egui::RichText| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, 0.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_width(width);
                            ui.add(egui::Label::new(text).truncate().selectable(true))
                        },
                    )
                    .inner
                };
                ui.horizontal(|ui| {
                    for (width, label) in [
                        (code_width, "房号"),
                        (creator_width, "创建者"),
                        (count_width, "人数"),
                    ] {
                        cell(ui, width, egui::RichText::new(label).strong());
                    }
                    ui.strong("操作");
                });
                let mut join = None;
                for room in &self.rooms {
                    let full = room.members >= room.limit;
                    ui.push_id(&room.code, |ui| {
                        let details = ui.make_persistent_id("details");
                        ui.painter().hline(
                            ui.max_rect().x_range(),
                            ui.cursor().top() - ui.spacing().item_spacing.y / 2.0,
                            ui.visuals().window_stroke,
                        );
                        let open = ui
                            .horizontal(|ui| {
                                cell(ui, code_width, egui::RichText::new(&room.code).monospace());
                                let creator = room_creator(&room.creator);
                                cell(ui, creator_width, egui::RichText::new(creator))
                                    .on_hover_text(creator);
                                cell(
                                    ui,
                                    count_width,
                                    egui::RichText::new(format!("{}/{}", room.members, room.limit)),
                                );
                                let label = if full { "已满" } else { "加入" };
                                let button = primary(ui, label, actions_enabled && !full);
                                ui.ctx().accesskit_node_builder(button.id, |node| {
                                    node.set_name(format!("{label} {}", room.code))
                                });
                                if button.clicked() {
                                    join = Some((room.code.clone(), button.id));
                                }
                                let toggle = ui.button("详情");
                                let open = ui.data_mut(|data| {
                                    let open = data.get_temp_mut_or_default::<bool>(details);
                                    if toggle.clicked() {
                                        *open = !*open;
                                    }
                                    *open
                                });
                                ui.ctx().accesskit_node_builder(toggle.id, |node| {
                                    node.set_name(format!("{} 的详情", room.code));
                                    node.set_expanded(open);
                                });
                                open
                            })
                            .inner;
                        if open {
                            ui.add(
                                egui::Label::new(format!(
                                    "创建者 · {}",
                                    room_creator(&room.creator)
                                ))
                                .wrap()
                                .selectable(true),
                            );
                        }
                    });
                }
                if let Some((code, id)) = join {
                    self.room_return_focus = Some(id);
                    self.select_room(false, Some(code));
                }
            });
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.link("离线直连").clicked() {
                    self.tab = Tab::Direct;
                }
                if ui.link("服务器设置").clicked() {
                    self.tab = Tab::Connect;
                }
            })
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
                .find(|(_, node)| node.name() == Some("已满 ABC234"))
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
            for label in ["ABC234", "8/8", &app.rooms[0].creator] {
                let rect = bounds(label);
                assert!(rect.y0 < join.y1 && rect.y1 > join.y0);
            }
            assert!((bounds("创建者").x0 - bounds(&app.rooms[0].creator).x0).abs() < 0.5);
            assert!(bounds("刷新").y1 <= join.y0);
            assert!(bounds("ABC234 的详情").x1 <= f64::from(width));
            assert!(bounds("服务器设置").y0 >= join.y1);
        }
    }
    #[test]
    fn joining_a_row_opens_the_form_for_that_room() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = AraApp::empty();
        app.can_tunnel = true;
        app.server_online = true;
        for code in ["ABC234", "BX9T63"] {
            app.rooms.push(ara::proto::RoomInfo {
                code: code.into(),
                creator: "林晓".into(),
                creator_id: String::new(),
                members: 3,
                limit: 6,
            });
        }
        let mut frame = |events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.ui_hall(ui));
                },
            )
        };
        let tree = frame(vec![]).platform_output.accesskit_update.unwrap();
        let target = tree
            .nodes
            .iter()
            .find(|(_, n)| n.name() == Some("加入 BX9T63"))
            .unwrap()
            .0;
        frame(vec![egui::Event::AccessKitActionRequest(
            egui::accesskit::ActionRequest {
                action: egui::accesskit::Action::Default,
                target,
                data: None,
            },
        )]);
        assert!(app.tab == Tab::Room && !app.create && app.room_return_focus.is_some());
        assert_eq!(app.room, "BX9T63");
    }
}
