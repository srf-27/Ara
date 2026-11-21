use eframe::egui;

use super::{section_card, AraApp, Tab, FIELD_W};
use crate::app::preferences::save_nickname;

impl AraApp {
    pub(super) fn ui_room(&mut self, ui: &mut egui::Ui) {
        let room_ready = self.room_actions_available();
        section_card(
            ui,
            if self.create {
                "创建房间"
            } else {
                "加入房间"
            },
            0.0,
            |ui| {
                let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
                let mut submit_on_enter = false;
                egui::Grid::new("room_form")
                    .num_columns(2)
                    .spacing([12.0, 10.0])
                    .show(ui, |ui| {
                        let label = ui.label("房间号");
                        let room_resp = ui
                            .add_enabled(
                                room_ready && !self.create,
                                egui::TextEdit::singleline(&mut self.room)
                                    .desired_width(FIELD_W)
                                    .hint_text("加入已有房间时填写"),
                            )
                            .labelled_by(label.id);
                        if self.focus_join && room_resp.enabled() && self.room.is_empty() {
                            room_resp.request_focus();
                            self.focus_join = false;
                        }
                        submit_on_enter |= enter && room_resp.lost_focus();
                        self.clear_error_on(&room_resp);
                        ui.end_row();

                        let label = ui.label("房间密码");
                        ui.horizontal(|ui| {
                            let pw_resp = ui
                                .add_enabled(
                                    room_ready,
                                    egui::TextEdit::singleline(&mut self.password)
                                        .password(!self.show_password)
                                        .desired_width(FIELD_W),
                                )
                                .labelled_by(label.id);
                            if self.focus_join && pw_resp.enabled() {
                                pw_resp.request_focus();
                                self.focus_join = false;
                            }
                            submit_on_enter |= enter && pw_resp.lost_focus();
                            self.clear_error_on(&pw_resp);
                            ui.checkbox(&mut self.show_password, "显示");
                        });
                        ui.end_row();

                        let label = ui.label("昵称");
                        let nick_resp = ui
                            .add_enabled(
                                room_ready,
                                egui::TextEdit::singleline(&mut self.nickname)
                                    .desired_width(FIELD_W)
                                    .hint_text("你的显示名（自动保存）"),
                            )
                            .labelled_by(label.id);
                        submit_on_enter |= enter && nick_resp.lost_focus();
                        self.clear_error_on(&nick_resp);
                        if nick_resp.changed() {
                            save_nickname(&self.nickname);
                        }
                        ui.end_row();
                    });

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let label = if self.create {
                        "创建房间"
                    } else {
                        "加入房间"
                    };
                    let submit_clicked = ui
                        .add_enabled(
                            room_ready,
                            egui::Button::new(label).min_size(egui::vec2(140.0, 32.0)),
                        )
                        .clicked();
                    if submit_clicked || (submit_on_enter && ui.is_enabled() && room_ready) {
                        self.connect(false);
                    }
                    if ui.button("返回大厅").clicked() {
                        self.tab = Tab::Hall;
                    }
                });
            },
        );
    }
}
