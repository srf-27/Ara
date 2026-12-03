use std::time::Instant;

use eframe::egui;

use super::{copy_button, human_size, primary, AraApp, Dialog, Phase};

impl AraApp {
    pub(super) fn draw_modal(&mut self, ctx: &egui::Context, kind: Dialog, fresh: bool) {
        let title = match kind {
            Dialog::Startup => "你想如何使用 Ara？",
            Dialog::Close => "关闭 Ara",
            Dialog::Receive => "接收这个文件？",
        };
        let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if fresh {
            ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
            });
        }
        let width = (ctx.screen_rect().width() - 48.0).min(520.0);
        let dialog = egui::Window::new(title)
            .id(egui::Id::new(kind))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .movable(false)
            .fixed_size([width, 0.0])
            .show(ctx, |ui| {
                ui.set_width(width);
                if kind == Dialog::Startup {
                    ui.label(
                        "浏览房间无需管理员权限；加入房间、离线直连和文件传输需要管理员权限。",
                    );
                    ui.horizontal_wrapped(|ui| {
                        let browse = primary(ui, "浏览房间", true);
                        if fresh {
                            browse.request_focus();
                        }
                        if browse.clicked() || escape {
                            self.startup_prompt = false;
                        }
                        let admin = ui.button("以管理员身份启动");
                        if self.cycle_startup_focus && !fresh {
                            if browse.has_focus() {
                                admin.request_focus();
                            } else {
                                browse.request_focus();
                            }
                        }
                        if admin.clicked() {
                            self.restart_with_permission(ctx);
                        }
                    });
                } else if kind == Dialog::Close {
                    let connected = self.phase != Phase::Idle;
                    if self.sending {
                        ui.label("退出会中断文件发送。");
                    } else if connected {
                        ui.label("退出会断开当前连接。");
                    }
                    if let Some((_, _, deadline)) = &self.incoming {
                        ui.label(format!(
                            "有文件待接收 · 剩余 {} 秒",
                            seconds_left(*deadline)
                        ));
                    }
                    ui.horizontal_wrapped(|ui| {
                        let cancel = ui.button("取消");
                        if fresh {
                            cancel.request_focus();
                        }
                        if cancel.clicked() || escape {
                            self.close_prompt = false;
                        }
                        if ui.button("最小化到任务栏").clicked() {
                            self.close_prompt = false;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }
                        if ui
                            .add_enabled(self.tray.is_some(), egui::Button::new("最小化到托盘"))
                            .clicked()
                        {
                            self.close_prompt = false;
                            self.hidden = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                        }
                        if ui
                            .button(if connected {
                                "退出并断开"
                            } else {
                                "退出 Ara"
                            })
                            .clicked()
                        {
                            self.exit(ctx);
                        }
                    });
                } else if let Some((req, _, deadline)) = &self.incoming {
                    let left = seconds_left(*deadline);
                    let mut decision = None;
                    egui::ScrollArea::vertical()
                        .max_height(
                            (ctx.screen_rect().height()
                                - ui.spacing().interact_size.y * 3.0
                                - 75.0)
                                .max(65.0),
                        )
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(super::subheading(ui, &req.name))
                                    .wrap()
                                    .selectable(true),
                            );
                            ui.label(format!(
                                "{} · 来源 {}",
                                human_size(req.size),
                                req.source.ip()
                            ));
                            let path = self.recv_dir.join(&req.name);
                            ui.collapsing("保存位置", |ui| {
                                let path = path.to_string_lossy();
                                ui.add(egui::Label::new(path.as_ref()).wrap().selectable(true));
                                copy_button(ui, "复制保存位置", &path);
                            });
                            if req.already_saved {
                                ui.label("已有相同文件，接收将确认之前的保存结果。");
                            }
                        });
                    ui.add(egui::Label::new(
                        egui::RichText::new(format!("剩余 {left:02} 秒 · 超时自动拒绝"))
                            .monospace(),
                    ));
                    ui.horizontal_wrapped(|ui| {
                        let reject = ui.button("拒绝");
                        if fresh {
                            reject.request_focus();
                        }
                        if reject.clicked() || escape {
                            decision = Some(Err("rejected"));
                        } else if primary(ui, "接收", left > 0).clicked() {
                            decision = Some(Ok(()));
                        }
                    });
                    if let Some(decision) = decision {
                        if let Some((_, reply, deadline)) = self.incoming.take() {
                            let _ = reply.send(if Instant::now() < deadline {
                                decision
                            } else {
                                Err("acceptance timed out")
                            });
                        }
                    }
                }
            });
        if let Some(dialog) = dialog {
            ctx.accesskit_node_builder(dialog.response.id, |node| {
                node.set_role(egui::accesskit::Role::Dialog);
                node.set_name(title);
                node.set_modal();
            });
        }
    }
}

fn seconds_left(deadline: Instant) -> u128 {
    deadline
        .saturating_duration_since(Instant::now())
        .as_millis()
        .div_ceil(1000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme;
    use std::time::Duration;

    #[test]
    fn startup_tab_cycles_between_actions() {
        use eframe::App;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = AraApp::empty();
        app.startup_prompt = true;
        let mut frame = |key: Option<(egui::Key, egui::Modifiers)>| {
            let mut input = egui::RawInput::default();
            if let Some((key, modifiers)) = key {
                input.events.push(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                });
            }
            app.raw_input_hook(&ctx, &mut input);
            let output = ctx.run(input, |ctx| app.draw_frame(ctx));
            let tree = output.platform_output.accesskit_update.unwrap();
            tree.nodes
                .iter()
                .find(|(id, _)| *id == tree.focus)
                .and_then(|(_, node)| node.name())
                .map(str::to_owned)
        };
        frame(None);
        assert_eq!(frame(None).as_deref(), Some("浏览房间"));
        for modifiers in [egui::Modifiers::NONE, egui::Modifiers::SHIFT] {
            for expected in ["以管理员身份启动", "浏览房间"] {
                frame(Some((egui::Key::Tab, modifiers)));
                assert_eq!(frame(None).as_deref(), Some(expected));
            }
        }
        frame(Some((egui::Key::Enter, egui::Modifiers::NONE)));
        assert!(!app.startup_prompt);
    }

    #[test]
    fn long_receive_request_keeps_both_decisions_on_screen() {
        for scale in [100, 150, 200, 225] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            theme::setup_visuals(&ctx, theme::SystemStyle::for_test(scale));
            theme::setup_fonts(&ctx);
            let mut app = AraApp::empty();
            let (reply, _result) = tokio::sync::oneshot::channel();
            app.incoming = Some((
                ara::transfer::Incoming {
                    name: format!("{}最终版.zip", "项目交付说明－供应商复核－".repeat(9)),
                    size: 12 * 1024 * 1024 * 1024,
                    source: "10.99.0.2:43001".parse().unwrap(),
                    already_saved: true,
                },
                reply,
                Instant::now() + Duration::from_secs(60),
            ));
            let input = || egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(640.0, 400.0),
                )),
                ..Default::default()
            };
            let _ = ctx.run(input(), |ctx| app.draw_modal(ctx, Dialog::Receive, true));
            let tree = ctx
                .run(input(), |ctx| app.draw_modal(ctx, Dialog::Receive, false))
                .platform_output
                .accesskit_update
                .unwrap();
            for name in ["拒绝", "接收"] {
                let (id, node) = tree
                    .nodes
                    .iter()
                    .find(|(_, node)| node.name() == Some(name))
                    .unwrap();
                let bounds = node.bounds().unwrap();
                assert!(
                    bounds.x0 >= 0.0
                        && bounds.y0 >= 0.0
                        && bounds.x1 <= 640.0
                        && bounds.y1 <= 400.0,
                    "{name} at {scale}%: {bounds:?}"
                );
                assert_eq!(tree.focus == *id, name == "拒绝");
            }
        }
    }
}
