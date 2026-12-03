use eframe::egui;

use super::{copy_button, primary, section, AraApp, Phase, Tab};

fn field(ui: &mut egui::Ui, title: &str, value: &mut String, hint: &str) {
    let label = super::field_label(ui, title);
    ui.add(
        egui::TextEdit::singleline(value)
            .desired_width(320.0)
            .hint_text(crate::theme::input_hint(ui.visuals(), hint)),
    )
    .labelled_by(label.id);
}

impl AraApp {
    pub(super) fn ui_direct(&mut self, ui: &mut egui::Ui) {
        section(ui, "离线直连", |ui| {
            let editable = self.can_tunnel && self.phase == Phase::Idle;
            if self.phase == Phase::Connected && self.room_code.is_empty() {
                ui.label(format!("对方网络端点 · {}", self.direct_peer));
                self.ui_connection_details(ui);
                if primary(ui, "向对方发送文件", self.direct_ready).clicked() {
                    self.connection_tab = Tab::Direct;
                    self.focus_file = true;
                    self.tab = Tab::Transfer;
                }
                return;
            }
            ui.label(if self.can_tunnel {
                "两端填写对方的信息后即可连接。"
            } else {
                "离线直连需要管理员权限。你现在可以复制本机公钥。"
            });
            ui.label(super::subheading(ui, "把这些告诉对方"));
            ui.label("本机局域网地址请从 Windows 网络设置查看。");
            copy_button(ui, "复制本机设备公钥", &self.device_id);
            ui.add_enabled_ui(editable, |ui| {
                field(ui, "本机 UDP 端口", &mut self.direct_port_input, "23947");
                field(ui, "本机虚拟 IP", &mut self.direct_self_vip, "10.99.0.1");
                ui.separator();
                ui.label(super::subheading(ui, "填写对方提供的信息"));
                field(
                    ui,
                    "对方局域网地址与 UDP 端口",
                    &mut self.direct_peer,
                    "192.168.1.12:23947",
                );
                field(ui, "对方设备公钥", &mut self.direct_key, "");
                field(ui, "对方虚拟 IP", &mut self.direct_peer_vip, "10.99.0.2");
            });
            ui.horizontal_wrapped(|ui| {
                if primary(ui, "开始离线直连", editable).clicked() {
                    self.connect(true);
                }
                if ui.button("返回连接").clicked() {
                    self.tab = if self.rooms_known {
                        Tab::Hall
                    } else {
                        Tab::Connect
                    };
                }
            });
        });
    }
}
