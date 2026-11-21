use eframe::egui;

use super::{section_card, theme, AraApp};

impl AraApp {
    pub(super) fn ui_log(&mut self, ui: &mut egui::Ui) {
        let log_h = (ui.available_height() - 70.0).max(120.0);
        section_card(ui, "日志", log_h, |ui| {
            let log = self.log.clone();
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for line in &log {
                        let level = if line.err { "错误" } else { "信息" };
                        let text = format!("{} [{}] {}", line.ts, level, line.msg);
                        if line.err {
                            ui.colored_label(theme::DANGER, egui::RichText::new(text).monospace());
                        } else {
                            ui.monospace(text);
                        }
                    }
                });
        });
        egui::Frame::none()
            .fill(theme::SURFACE)
            .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
            .rounding(egui::Rounding::same(12.0))
            .inner_margin(egui::Margin::symmetric(16.0, 8.0))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.collapsing("设备 ID", |ui| {
                    let id = self.device_id.clone();
                    if ui
                        .add(egui::Button::new("复制设备 ID").frame(false))
                        .on_hover_text(format!("{id}\n点击复制"))
                        .clicked()
                    {
                        ui.ctx().output_mut(|o| o.copied_text = id.clone());
                    }
                });
            });
    }
}
