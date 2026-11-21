#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

//! Windows GUI: room form, member list, connection state, TUN data plane and
//! log panel. Console-less by design (`windows_subsystem = "windows"`).

mod app;
mod platform;
mod theme;

use app::AraApp;
use eframe::egui;
use platform::{ensure_admin, make_tray_icon, setup_tray_events, ICON_RGBA};
use theme::{setup_fonts, setup_visuals};

fn main() -> eframe::Result<()> {
    ensure_admin();
    let _instance = single_instance::SingleInstance::new("ara-gui").ok();
    if let Some(instance) = &_instance {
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
    let tray_available = tray.is_some();
    setup_tray_events();
    eframe::run_native(
        "Ara",
        options,
        Box::new(move |cc| {
            let cjk = setup_fonts(&cc.egui_ctx);
            setup_visuals(&cc.egui_ctx);
            Ok(Box::new(AraApp::new(cjk, tray_available)))
        }),
    )
}
