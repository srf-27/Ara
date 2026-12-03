use eframe::egui;

use super::{primary, section, AraApp, Tab};
use crate::app::preferences::save_nickname;

impl AraApp {
    pub(super) fn ui_room(&mut self, ui: &mut egui::Ui) {
        let ready = self.room_actions_available();
        let title = if self.create {
            "创建房间"
        } else {
            "加入房间"
        };
        section(ui, title, |ui| {
            let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
            let mut submit = false;
            ui.add_enabled_ui(ready, |ui| {
                if self.create {
                    ui.label("房号将在创建后生成。");
                } else {
                    let label = super::field_label(ui, "房间号");
                    let response = ui
                        .add(egui::TextEdit::singleline(&mut self.room).desired_width(320.0))
                        .labelled_by(label.id);
                    if self.focus_join && ready && ui.is_enabled() && self.room.is_empty() {
                        response.request_focus();
                        self.focus_join = false;
                    }
                    submit |= enter && response.lost_focus();
                    self.clear_error_on(&response);
                }

                let label = super::field_label(ui, "房间密码");
                ui.horizontal_wrapped(|ui| {
                    let response = ui
                        .add(
                            egui::TextEdit::singleline(&mut self.password)
                                .password(!self.show_password)
                                .desired_width(280.0),
                        )
                        .labelled_by(label.id);
                    if self.focus_join && ready && ui.is_enabled() {
                        response.request_focus();
                        self.focus_join = false;
                    }
                    submit |= enter && response.lost_focus();
                    self.clear_error_on(&response);
                    ui.checkbox(&mut self.show_password, "显示密码");
                });
                let label = super::field_label(ui, "昵称");
                let response = ui
                    .add(egui::TextEdit::singleline(&mut self.nickname).desired_width(320.0))
                    .labelled_by(label.id);
                if response.changed() {
                    save_nickname(&self.nickname);
                }
                self.clear_error_on(&response);
                submit |= enter && response.lost_focus();
            });
            ui.horizontal_wrapped(|ui| {
                if primary(ui, title, ready).clicked() || (submit && ready && ui.is_enabled()) {
                    self.connect(false);
                }
                if ui.button("返回大厅").clicked() {
                    self.tab = Tab::Hall;
                    if let Some(id) = self.room_return_focus.take() {
                        ui.memory_mut(|memory| memory.request_focus(id));
                    }
                }
            });
        });
    }
}
