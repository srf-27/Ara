use eframe::egui;

use super::{copy_button, section, AraApp};

impl AraApp {
    pub(super) fn ui_log(&mut self, ui: &mut egui::Ui) {
        section(ui, "诊断", |ui| {
            self.ui_connection_details(ui);
            if let Some(error) = &self.refresh_error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.collapsing("复制诊断摘要", |ui| {
                let summary = format!(
                    "Ara {} · {}\n服务器可用：{}\n虚拟网卡就绪：{}\n接收监听就绪：{}",
                    env!("CARGO_PKG_VERSION"),
                    std::env::consts::OS,
                    self.server_online,
                    self.tun_ready,
                    matches!(self.listener, Some(Ok(()))),
                );
                ui.add(egui::Label::new(&summary).wrap().selectable(true));
                copy_button(ui, "复制摘要", &summary);
            });
        });
        section(ui, "日志", |ui| {
            if self.log.is_empty() {
                ui.label("暂无记录");
            }
            let height = (ui.ctx().screen_rect().height() * 0.4).max(120.0);
            egui::ScrollArea::vertical()
                .id_salt("logs")
                .max_height(height)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for line in &self.log {
                        let level = if line.err { "错误" } else { "信息" };
                        let mut text =
                            egui::RichText::new(format!("{} [{level}] {}", line.ts, line.msg.text));
                        if line.err {
                            text = text.color(ui.visuals().error_fg_color);
                        }
                        ui.add(egui::Label::new(text).wrap().selectable(true));
                    }
                });
        });
    }
}
