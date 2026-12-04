mod connect;
mod dialogs;
mod direct;
mod hall;
mod log;
mod room;
mod transfer;

use std::time::{Duration, Instant};

use eframe::egui;

use super::{AraApp, Phase, Tab};
use crate::{platform, theme};

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub(super) enum Dialog {
    Startup,
    Close,
    Receive,
}

fn human_size(n: u64) -> String {
    match n {
        n if n >= 1024 * 1024 * 1024 => format!("{:.1} GiB", n as f64 / (1024.0 * 1024.0 * 1024.0)),
        n if n >= 1024 * 1024 => format!("{:.1} MiB", n as f64 / (1024.0 * 1024.0)),
        n if n >= 1024 => format!("{:.1} KiB", n as f64 / 1024.0),
        _ => format!("{n} B"),
    }
}

fn section(ui: &mut egui::Ui, title: &str, content: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none()
        .fill(ui.visuals().window_fill)
        .stroke(ui.visuals().window_stroke)
        .rounding(egui::Rounding::same(6.0))
        .inner_margin(egui::Margin::same(16.0))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.heading(title);
            content(ui);
        });
    ui.add_space(8.0);
}

fn field_label(ui: &mut egui::Ui, title: &str) -> egui::Response {
    let label = ui.label(title);
    ui.add_space(4.0 - ui.spacing().item_spacing.y);
    label
}

fn subheading(ui: &egui::Ui, text: &str) -> egui::RichText {
    let size = egui::TextStyle::Body.resolve(ui.style()).size * (16.0 / 14.0);
    egui::RichText::new(text).size(size).strong()
}

fn primary(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        let selection = visuals.selection;
        for widget in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
        ] {
            widget.weak_bg_fill = selection.bg_fill;
            widget.fg_stroke.color = selection.stroke.color;
        }
        let response = ui.add_enabled(
            enabled,
            egui::Button::new(egui::RichText::new(label).strong()),
        );
        if response.has_focus() {
            ui.painter().rect_stroke(
                response.rect.expand(2.0),
                4.0,
                egui::Stroke::new(1.0_f32, ui.visuals().text_color()),
            );
        }
        response
    })
    .inner
}

fn status_label(ui: &mut egui::Ui, text: &str) {
    let response = ui.add(egui::Label::new(text).wrap());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_live(egui::accesskit::Live::Polite)
    });
}

fn copy_button(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.push_id((label, value), |ui| {
        let id = ui.id().with("copied");
        let now = ui.input(|i| i.time);
        let feedback = ui
            .data(|data| data.get_temp::<(f64, f32)>(id))
            .filter(|(until, _)| now < *until);
        let button = match feedback {
            Some((until, width)) => {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(until - now));
                egui::Button::new("已复制").min_size(egui::vec2(width, 0.0))
            }
            None => egui::Button::new(label),
        };
        let response = ui.add(button);
        if response.clicked() {
            ui.ctx().copy_text(value.to_owned());
            ui.data_mut(|data| data.insert_temp(id, (now + 1.5, response.rect.width())));
            ui.ctx().request_repaint();
        }
    });
}

fn file_label(name: &str) -> String {
    let mut chars = name.chars();
    let leading: String = chars.by_ref().take(28).collect();
    if chars.clone().take(24).count() < 24 {
        return name.to_owned();
    }
    let trailing: String = chars
        .rev()
        .take(23)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{leading}…{trailing}")
}

fn nav_button(ui: &mut egui::Ui, title: &str, active: bool) -> egui::Response {
    let response = ui.selectable_label(active, title);
    if active {
        let bottom = response.rect.bottom() - 2.0;
        ui.painter().line_segment(
            [
                egui::pos2(response.rect.left() + 5.0, bottom),
                egui::pos2(response.rect.right() - 5.0, bottom),
            ],
            egui::Stroke::new(2.0_f32, ui.visuals().selection.stroke.color),
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect.expand(2.0),
            4.0,
            egui::Stroke::new(1.0_f32, ui.visuals().text_color()),
        );
    }
    response
}

impl AraApp {
    fn navigation(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            let connected_view = !matches!(self.tab, Tab::Transfer | Tab::Log);
            if nav_button(ui, "连接", connected_view).clicked() && !connected_view {
                self.tab = self.connection_tab;
            }
            if nav_button(ui, "传输", self.tab == Tab::Transfer).clicked() {
                if connected_view {
                    self.connection_tab = self.tab;
                }
                self.tab = Tab::Transfer;
            }
            if nav_button(ui, "诊断", self.tab == Tab::Log).clicked() {
                if connected_view {
                    self.connection_tab = self.tab;
                }
                self.tab = Tab::Log;
            }
        });
    }

    fn connection_summary(&mut self, ui: &mut egui::Ui, modal: bool) {
        ui.horizontal_wrapped(|ui| {
            let (summary, action) = match self.phase {
                Phase::Idle => (
                    if self.server_online {
                        "服务器可用"
                    } else {
                        "未连接"
                    }
                    .into(),
                    None,
                ),
                Phase::Connecting => (
                    if self.vip.is_some() {
                        "正在配置虚拟网卡"
                    } else {
                        "正在连接"
                    }
                    .into(),
                    Some(("取消连接", "已取消连接")),
                ),
                Phase::Connected if self.room_code.is_empty() => (
                    if self.direct_ready {
                        "直连对端已确认"
                    } else {
                        "离线直连 · 等待对端"
                    }
                    .into(),
                    Some(("断开直连", "已断开直连")),
                ),
                Phase::Connected => (
                    format!("房间 {}", self.room_code),
                    Some(("退出房间", "已退出房间")),
                ),
            };
            ui.strong(summary);
            if let Some((label, result)) = action {
                if ui.add_enabled(!modal, egui::Button::new(label)).clicked() {
                    self.disconnect(super::UiMessage::new("status.disconnected", result));
                    if label == "退出房间" {
                        self.connection_tab = Tab::Hall;
                        if !matches!(self.tab, Tab::Transfer | Tab::Log) {
                            self.tab = Tab::Hall;
                        }
                        self.refresh_rooms();
                    }
                }
            }
        });
    }

    fn restart_with_permission(&mut self, ctx: &egui::Context) {
        self.startup_prompt = false;
        match platform::restart_as_admin() {
            Ok(()) => {
                self.exiting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(error) => self.error(super::UiMessage::with(
                "error.elevation",
                "未取得管理员权限，可继续浏览大厅。",
                error,
            )),
        }
    }

    fn exit(&mut self, ctx: &egui::Context) {
        self.exiting = true;
        self.clear_session();
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn handle_drop(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .find_map(|file| file.path.clone())
        });
        if let Some(path) = dropped {
            if self.tab == Tab::Connect
                && self.phase == Phase::Idle
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            {
                self.load_access(path);
            } else if self.tab == Tab::Transfer && path.is_file() {
                self.transfer_file = path.to_string_lossy().into_owned();
            }
        }
    }
}

impl eframe::App for AraApp {
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        self.cycle_startup_focus = false;
        if self.startup_prompt && !self.close_prompt {
            input.events.retain(|event| {
                if let egui::Event::Key {
                    key: egui::Key::Tab,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                {
                    if *modifiers == egui::Modifiers::NONE || *modifiers == egui::Modifiers::SHIFT {
                        self.cycle_startup_focus ^= true;
                        return false;
                    }
                }
                true
            });
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.draw_frame(ctx);
    }
}

impl AraApp {
    fn draw_frame(&mut self, ctx: &egui::Context) {
        self.poll();
        if self.style_checked.elapsed() >= Duration::from_secs(1) {
            self.style_checked = Instant::now();
            let style = theme::system_style();
            if style != self.system_style {
                theme::setup_visuals(ctx, style);
                self.system_style = style;
            }
        }
        if self
            .incoming
            .as_ref()
            .is_some_and(|(_, _, deadline)| Instant::now() >= *deadline)
        {
            if let Some((request, reply, _)) = self.incoming.take() {
                let _ = reply.send(Err("acceptance timed out"));
                self.receive_result = format!("已超时拒绝：{}", request.name);
                self.note(super::UiMessage::with(
                    "log.receive_expired",
                    "已超时拒绝：",
                    request.name,
                ));
            }
        } else if self
            .incoming
            .as_ref()
            .is_some_and(|(_, reply, _)| reply.is_closed())
        {
            self.incoming = None;
            self.receive_result = "接收请求已结束".into();
        }

        if platform::tray_restored() {
            self.hidden = false;
            if self.incoming.is_some() {
                self.tab = Tab::Transfer;
            }
        }
        let minimized = ctx.input(|i| i.viewport().minimized == Some(true));
        let should_notify = (self.hidden || minimized) && self.incoming.is_some();
        if should_notify != self.notified {
            self.notified = should_notify;
            if let Some(tray) = &self.tray {
                platform::notify_incoming(tray, should_notify);
            }
        }

        ctx.request_repaint_after(Duration::from_secs(1));
        if ctx.input(|i| i.viewport().close_requested()) && !self.exiting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_prompt = true;
        }

        let kind = if self.close_prompt {
            Some(Dialog::Close)
        } else if self.startup_prompt {
            Some(Dialog::Startup)
        } else if self.incoming.is_some() {
            Some(Dialog::Receive)
        } else {
            None
        };
        let fresh = kind != self.modal_open;
        if self.modal_open.is_none() && kind.is_some() {
            self.previous_focus = ctx.memory(|mem| mem.focused());
        } else if kind.is_none() && self.modal_open.is_some() {
            if let Some(id) = self.previous_focus.take() {
                ctx.memory_mut(|mem| mem.request_focus(id));
            }
        }
        self.modal_open = kind;
        let enabled = kind.is_none();
        if enabled {
            self.handle_drop(ctx);
        }

        egui::TopBottomPanel::top("navigation").show(ctx, |ui| {
            ui.add_enabled_ui(enabled, |ui| self.navigation(ui));
            ui.separator();
            self.connection_summary(ui, !enabled);
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(self.tab as u8)
                .show(ui, |ui| {
                    ui.add_enabled_ui(enabled, |ui| {
                        if !self.can_tunnel && self.tab != Tab::Log {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("当前可浏览和刷新房间；创建或加入房间需要管理员权限");
                                if ui.button("以管理员身份启动").clicked() {
                                    self.restart_with_permission(ctx);
                                }
                            });
                        }
                        if self.status_error {
                            ui.horizontal_wrapped(|ui| {
                                ui.colored_label(ui.visuals().error_fg_color, &self.status.text);
                                if self.tab != Tab::Log && ui.button("查看诊断").clicked() {
                                    if self.tab != Tab::Transfer {
                                        self.connection_tab = self.tab;
                                    }
                                    self.tab = Tab::Log;
                                }
                            });
                        }
                        match self.tab {
                            Tab::Connect => self.ui_connect(ui),
                            Tab::Hall => self.ui_hall(ui),
                            Tab::Room => self.ui_room(ui),
                            Tab::Direct => self.ui_direct(ui),
                            Tab::Transfer => self.ui_transfer(ui),
                            Tab::Log => self.ui_log(ui),
                        }
                    });
                });
        });
        if let Some(kind) = kind {
            self.draw_modal(ctx, kind, fresh);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_while_idle_can_minimize_without_a_tray() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = AraApp::empty();
        app.startup_prompt = true;
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        let output = ctx.run(input, |ctx| app.draw_frame(ctx));
        assert!(output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::CancelClose));
        let output = ctx.run(egui::RawInput::default(), |ctx| app.draw_frame(ctx));
        let (button, _) = output
            .platform_output
            .accesskit_update
            .unwrap()
            .nodes
            .into_iter()
            .find(|(_, node)| node.name() == Some("最小化到任务栏"))
            .unwrap();
        let input = egui::RawInput {
            events: vec![egui::Event::AccessKitActionRequest(
                egui::accesskit::ActionRequest {
                    action: egui::accesskit::Action::Default,
                    target: button,
                    data: None,
                },
            )],
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| app.draw_frame(ctx));
        assert!(output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::Minimized(true)));
        assert!(!app.close_prompt && !app.exiting);
    }

    #[test]
    fn shortened_file_names_keep_both_ends_and_extension() {
        let prefix = "项目交付说明－供应商复核－采购与设计签收－".repeat(3);
        let pdf = file_label(&format!("{prefix}最终版.pdf"));
        let zip = file_label(&format!("{prefix}最终版.zip"));
        assert!(pdf.starts_with("项目交付说明") && pdf.ends_with(".pdf"));
        assert!(zip.starts_with("项目交付说明") && zip.ends_with(".zip"));
        assert_ne!(pdf, zip);
        assert_eq!(file_label("交付说明.pdf"), "交付说明.pdf");
    }
}
