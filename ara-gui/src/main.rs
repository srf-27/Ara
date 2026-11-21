#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

//! Windows GUI: room form, member list, connection state, TUN data plane and
//! log panel. Console-less by design (`windows_subsystem = "windows"`).

mod app;
mod platform;
mod theme;

use app::AraApp;
use eframe::egui;
use platform::{make_tray_icon, setup_tray_events, ICON_RGBA};
use theme::{setup_fonts, setup_visuals};

fn main() -> eframe::Result<()> {
    let mut instance = single_instance::SingleInstance::new("ara-gui").ok();
    if platform::is_admin() && std::env::args_os().any(|arg| arg == "--elevated-restart") {
        for _ in 0..40 {
            if !instance.as_ref().is_some_and(|lock| !lock.is_single()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            instance = single_instance::SingleInstance::new("ara-gui").ok();
        }
    }
    if let Some(instance) = &instance {
        if !instance.is_single() {
            return Ok(());
        }
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([840.0, 460.0])
            .with_min_inner_size([640.0, 400.0])
            .with_title("Ara")
            .with_icon(egui::IconData {
                rgba: ICON_RGBA.to_vec(),
                width: 32,
                height: 32,
            }),
        ..Default::default()
    };
    let tray = make_tray_icon();
    setup_tray_events();
    eframe::run_native(
        "Ara",
        options,
        Box::new(move |cc| {
            let cjk = setup_fonts(&cc.egui_ctx);
            setup_visuals(&cc.egui_ctx, theme::system_style());
            Ok(Box::new(AraApp::new(cjk, tray, cc.egui_ctx.clone())))
        }),
    )
}
