use eframe::egui;

use super::{section_card, AraApp, Phase, FIELD_W};

impl AraApp {
    pub(super) fn ui_direct(&mut self, ui: &mut egui::Ui) {
        section_card(ui, "离线直连", 0.0, |ui| {
            ui.label("两台设备手动交换局域网地址和 UDP 端口、设备公钥与虚拟 IP 地址。");
            ui.horizontal_wrapped(|ui| {
                if ui.button("复制本机设备公钥").clicked() {
                    ui.ctx().copy_text(self.device_id.clone());
                    self.note("已复制本机设备公钥");
                }
            });
            if self.phase != Phase::Idle {
                ui.label("更改直连设置前，请先结束当前连接。");
            }
            ui.add_enabled_ui(self.phase == Phase::Idle, |ui| {
                egui::Grid::new("direct_form")
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        for (label, value, hint) in [
                            ("本机 UDP 端口", &mut self.direct_port_input, "23947"),
                            (
                                "对方局域网地址与端口",
                                &mut self.direct_peer,
                                "192.168.1.12:23947",
                            ),
                            ("对方设备公钥", &mut self.direct_key, ""),
                            ("本机虚拟 IP 地址", &mut self.direct_self_vip, "10.99.0.1"),
                            ("对方虚拟 IP 地址", &mut self.direct_peer_vip, "10.99.0.2"),
                        ] {
                            let label = ui.label(label);
                            ui.add(
                                egui::TextEdit::singleline(value)
                                    .desired_width(FIELD_W)
                                    .hint_text(hint),
                            )
                            .labelled_by(label.id);
                            ui.end_row();
                        }
                    });
                if ui.button("开始离线直连").clicked() {
                    self.connect(true);
                }
            });
        });
    }
}
