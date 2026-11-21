use eframe::egui::Color32;
pub const ACCENT: Color32 = Color32::from_rgb(40, 130, 200);
pub const TEXT: Color32 = Color32::from_rgb(35, 40, 48);
pub const SURFACE: Color32 = Color32::from_rgb(255, 255, 255);
pub const INPUT_BG: Color32 = Color32::from_rgb(249, 251, 253);
pub const INPUT_BORDER: Color32 = Color32::from_rgb(176, 186, 198);
pub const CANVAS: Color32 = Color32::from_rgb(245, 247, 250);
pub const BORDER: Color32 = Color32::from_rgb(224, 228, 234);
pub const SUCCESS: Color32 = Color32::from_rgb(30, 135, 85);
pub const DANGER: Color32 = Color32::from_rgb(190, 45, 45);

use eframe::egui;

pub(crate) fn setup_visuals(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::light();
    visuals.extreme_bg_color = INPUT_BG;
    let input_border = egui::Stroke::new(1.0_f32, INPUT_BORDER);
    visuals.widgets.inactive.bg_stroke = input_border;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, ACCENT);
    ctx.set_visuals_of(egui::Theme::Light, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Dark, visuals);
}

pub(crate) fn setup_fonts(ctx: &egui::Context) -> bool {
    let mut fonts = egui::FontDefinitions::default();
    let mut paths = Vec::new();
    if let Ok(path) = std::env::var("ARA_CJK_FONT") {
        paths.push(path);
    }
    paths.extend([
        r"C:\Windows\Fonts\simhei.ttf".to_owned(),
        r"C:\Windows\Fonts\simkai.ttf".to_owned(),
        r"C:\Windows\Fonts\simfang.ttf".to_owned(),
    ]);
    let mut loaded = false;
    for path in paths {
        let Ok(data) = std::fs::read(&path) else {
            continue;
        };
        fonts
            .font_data
            .insert("cjk".to_owned(), egui::FontData::from_owned(data));
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .push("cjk".to_owned());
        }
        loaded = true;
        break;
    }
    ctx.set_fonts(fonts);
    loaded
}
