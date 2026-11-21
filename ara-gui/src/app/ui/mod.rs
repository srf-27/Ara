mod connect;
mod direct;
mod hall;
mod log;
mod room;
mod transfer;

use std::time::{Duration, Instant};

use eframe::egui;

use super::{AraApp, Phase, Tab};
use crate::{platform::is_admin, theme};

const FIELD_W: f32 = 240.0;

fn human_size(n: u64) -> String {
    if n >= 1024 * 1024 {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    } else if n >= 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{n} B")
    }
}

fn section_card(
    ui: &mut egui::Ui,
    title: &str,
    min_height: f32,
    add_content: impl FnOnce(&mut egui::Ui),
) {
    let outer_bottom = 10.0;
    let inner_top = 12.0;
    let inner_bottom = 14.0;
    let header_h = 26.0;
    let content_h = (min_height - inner_top - inner_bottom - header_h).max(0.0);
    egui::Frame::none()
        .fill(theme::SURFACE)
        .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
        .rounding(egui::Rounding::same(12.0))
        .inner_margin(egui::Margin {
            left: 16.0,
            right: 16.0,
            top: inner_top,
            bottom: inner_bottom,
        })
        .outer_margin(egui::Margin {
            left: 0.0,
            right: 0.0,
            top: 0.0,
            bottom: outer_bottom,
        })
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if !title.is_empty() {
                ui.strong(title);
            }
            ui.add_space(6.0);
            if min_height > 0.0 {
                ui.set_min_height(content_h);
            }
            add_content(ui);
        });
}

fn tab_bar(ui: &mut egui::Ui, current: &mut Tab) {
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        let tabs = [
            ("服务器", Tab::Connect),
            ("房间大厅", Tab::Hall),
            ("离线直连", Tab::Direct),
            ("文件传输", Tab::Transfer),
            ("日志", Tab::Log),
        ];
        for (label, tab) in tabs {
            let active = *current == tab || (*current == Tab::Room && tab == Tab::Hall);
            let fill = if active {
                theme::ACCENT
            } else {
                egui::Color32::from_gray(244)
            };
            let text = egui::RichText::new(label)
                .color(if active {
                    egui::Color32::WHITE
                } else {
                    egui::Color32::from_gray(60)
                })
                .strong();
            if ui.add(egui::Button::new(text).fill(fill)).clicked() {
                *current = tab;
            }
        }
    });
}

impl eframe::App for AraApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        let expired = self
            .incoming
            .as_ref()
            .is_some_and(|(_, reply, deadline)| reply.is_closed() || Instant::now() >= *deadline);
        if expired {
            self.incoming = None;
            self.note("接收请求超时未处理，已自动拒绝");
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        if ctx.input(|i| i.viewport().close_requested()) && !self.exiting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_prompt = true;
        }
        let modal = self.close_prompt || self.incoming.is_some();
        if !modal {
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
        let status_text = match self.connect_start {
            Some(start) => format!(
                "{} · 剩余 {} 秒",
                self.status,
                20u64.saturating_sub(start.elapsed().as_secs())
            ),
            None => self.status.clone(),
        };

        let end_action = match self.phase {
            Phase::Idle => None,
            Phase::Connecting => Some(("取消连接", "已取消连接")),
            Phase::Connected if self.room_code.is_empty() => Some(("断开直连", "已断开直连")),
            Phase::Connected => Some(("退出房间", "已退出房间")),
        };
        egui::TopBottomPanel::top("status").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                let color = if self.status_error {
                    theme::DANGER
                } else {
                    theme::TEXT
                };
                ui.colored_label(color, &status_text);
                if let Some(vip) = self.vip {
                    ui.label(format!("本机虚拟 IP 地址 {vip}"));
                    match &self.tun {
                        Some(Ok(())) => {
                            ui.colored_label(theme::SUCCESS, "虚拟网卡就绪");
                        }
                        Some(Err(error)) => {
                            ui.colored_label(theme::DANGER, format!("虚拟网卡不可用：{error}"));
                            if !is_admin() {
                                ui.label("请以管理员身份重新启动以启用网卡。");
                            }
                        }
                        None => {
                            ui.label("正在准备虚拟网卡…");
                        }
                    }
                }
                if let Some(port) = self.direct_port {
                    ui.label(format!(
                        "本地 UDP {port} · {}",
                        if self.direct_ready {
                            "对端已确认"
                        } else {
                            "等待对端"
                        }
                    ));
                }
                if let Some((label, result)) = end_action {
                    if ui.add_enabled(!modal, egui::Button::new(label)).clicked() {
                        self.disconnect(result);
                        if label == "退出房间" {
                            self.tab = Tab::Hall;
                            self.refresh_rooms();
                        }
                    }
                }
            });
        });

        if modal && !self.modal_open {
            self.previous_focus = ctx.memory(|mem| mem.focused());
        } else if !modal && self.modal_open {
            if let Some(id) = self.previous_focus.take() {
                ctx.memory_mut(|mem| mem.request_focus(id));
            }
        }
        self.modal_open = modal;
        egui::TopBottomPanel::top("menubar").show(ctx, |ui| {
            ui.add_space(2.0);
            ui.add_enabled_ui(!modal, |ui| tab_bar(ui, &mut self.tab));
            ui.add_space(2.0);
        });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(theme::CANVAS)
                    .inner_margin(egui::Margin::symmetric(10.0, 8.0)),
            )
            .show(ctx, |ui| {
                ui.add_enabled_ui(!modal, |ui| match self.tab {
                    Tab::Hall => self.ui_hall(ui),
                    Tab::Room => {
                        egui::ScrollArea::vertical()
                            .show(ui, |ui| self.ui_room(ui))
                            .inner
                    }
                    Tab::Direct => {
                        egui::ScrollArea::vertical()
                            .show(ui, |ui| self.ui_direct(ui))
                            .inner
                    }
                    Tab::Connect => {
                        egui::ScrollArea::vertical()
                            .show(ui, |ui| self.ui_connect(ui))
                            .inner
                    }
                    Tab::Transfer => {
                        egui::ScrollArea::vertical()
                            .show(ui, |ui| self.ui_transfer(ui))
                            .inner
                    }
                    Tab::Log => self.ui_log(ui),
                });
            });

        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if escape {
            if self.close_prompt {
                self.close_prompt = false;
            } else if let Some((_, reply, _)) = self.incoming.take() {
                let _ = reply.send(Err("rejected"));
            }
        }
        let mut minimize = false;
        if self.close_prompt {
            egui::Window::new("关闭 Ara")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.label("要退出程序，还是最小化到系统托盘继续在后台运行？");
                    ui.add_space(4.0);
                    ui.weak("点托盘图标可恢复窗口；按 Esc 取消。");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("取消").clicked() {
                            self.close_prompt = false;
                        }
                        if ui
                            .add_enabled(self.tray_available, egui::Button::new("最小化到托盘"))
                            .clicked()
                        {
                            self.close_prompt = false;
                            minimize = true;
                        }
                        if ui
                            .add(egui::Button::new("退出").fill(theme::DANGER))
                            .clicked()
                        {
                            self.close_prompt = false;
                            self.exiting = true;
                            self.clear_session();
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                });
        }
        if minimize {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.note("已最小化到系统托盘，点托盘图标恢复");
        }
        if self.close_prompt {
            return;
        }
        let mut decision = None;
        if let Some((req, _, deadline)) = &self.incoming {
            let left = deadline
                .saturating_duration_since(Instant::now())
                .as_millis()
                .div_ceil(1000);
            egui::Window::new("接收文件")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.set_max_width(420.0);
                    ui.label(format!("来源 {}", req.source));
                    let mut name = req.name.as_str();
                    let label = ui.label(format!("文件名 · {}", human_size(req.size)));
                    ui.add(egui::TextEdit::singleline(&mut name).desired_width(400.0))
                        .labelled_by(label.id);
                    let path = self.recv_dir.join(&req.name).display().to_string();
                    let mut path = path.as_str();
                    let label = ui.label("保存位置");
                    ui.add(egui::TextEdit::singleline(&mut path).desired_width(400.0))
                        .labelled_by(label.id);
                    if req.already_saved {
                        ui.label("已有相同文件，接收将确认之前的保存结果。");
                    }
                    ui.label(format!("剩余 {left} 秒 · 超时自动拒绝"));
                    ui.horizontal(|ui| {
                        if ui.button("拒绝").clicked() {
                            decision = Some(Err("rejected"));
                        }
                        if ui
                            .add_enabled(left > 0, egui::Button::new("接收"))
                            .clicked()
                        {
                            decision = Some(Ok(()));
                        }
                    });
                });
        }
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
}
