use eframe::egui::{self, Color32, Stroke, Theme, Visuals};

fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct SystemStyle {
    contrast: Option<[Color32; 4]>,
    text_scale: u32,
}

#[cfg(test)]
impl SystemStyle {
    pub(crate) fn for_test(text_scale: u32) -> Self {
        Self {
            contrast: None,
            text_scale,
        }
    }
}

pub(crate) fn system_style() -> SystemStyle {
    #[cfg(windows)]
    {
        use windows_sys::Win32::{
            Graphics::Gdi::{
                GetSysColor, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT,
            },
            System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD},
            UI::{
                Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
                WindowsAndMessaging::{SystemParametersInfoW, SPI_GETHIGHCONTRAST},
            },
        };
        let mut contrast = HIGHCONTRASTW {
            cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        let enabled = unsafe {
            SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                contrast.cbSize,
                (&mut contrast as *mut HIGHCONTRASTW).cast(),
                0,
            )
        } != 0
            && contrast.dwFlags & HCF_HIGHCONTRASTON != 0;
        let contrast = enabled.then(|| {
            [
                COLOR_WINDOW,
                COLOR_WINDOWTEXT,
                COLOR_HIGHLIGHT,
                COLOR_HIGHLIGHTTEXT,
            ]
            .map(|index| {
                let c = unsafe { GetSysColor(index) };
                rgb(c as u8, (c >> 8) as u8, (c >> 16) as u8)
            })
        });
        let key: Vec<_> = "Software\\Microsoft\\Accessibility\0"
            .encode_utf16()
            .collect();
        let value: Vec<_> = "TextScaleFactor\0".encode_utf16().collect();
        let mut scale = 100u32;
        let mut len = 4;
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&mut scale as *mut u32).cast(),
                &mut len,
            );
        }
        SystemStyle {
            contrast,
            text_scale: scale.clamp(100, 225),
        }
    }
    #[cfg(not(windows))]
    SystemStyle {
        contrast: None,
        text_scale: 100,
    }
}

fn visuals(theme: Theme, system: SystemStyle) -> Visuals {
    let dark = theme == Theme::Dark;
    let mut v = theme.default_visuals();
    let (canvas, surface, text, accent, selected_text, border) =
        if let Some([bg, fg, accent, selected]) = system.contrast {
            (bg, bg, fg, accent, selected, fg)
        } else if dark {
            (
                rgb(23, 26, 30),
                rgb(34, 38, 44),
                rgb(239, 243, 248),
                rgb(146, 198, 255),
                rgb(11, 33, 57),
                rgb(130, 146, 165),
            )
        } else {
            (
                rgb(244, 247, 250),
                Color32::WHITE,
                rgb(30, 42, 55),
                rgb(15, 78, 145),
                Color32::WHITE,
                rgb(111, 126, 144),
            )
        };
    v.panel_fill = canvas;
    v.window_fill = surface;
    v.extreme_bg_color = surface;
    v.window_stroke = Stroke::new(1.0_f32, border);
    v.override_text_color = None;
    v.selection.bg_fill = accent;
    v.selection.stroke = Stroke::new(1.0_f32, selected_text);
    v.hyperlink_color = accent;
    if system.contrast.is_some() {
        v.error_fg_color = text;
        v.warn_fg_color = text;
        v.faint_bg_color = canvas;
    } else if dark {
        v.error_fg_color = rgb(255, 173, 168);
        v.warn_fg_color = rgb(255, 214, 144);
    } else {
        v.error_fg_color = rgb(165, 33, 34);
        v.warn_fg_color = rgb(115, 74, 0);
    }
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.bg_fill = surface;
        w.weak_bg_fill = surface;
        w.bg_stroke = Stroke::new(1.0_f32, border);
        w.fg_stroke.color = text;
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, accent);
    v.widgets.active.bg_stroke = Stroke::new(2.0_f32, accent);
    v.widgets.hovered.weak_bg_fill = if system.contrast.is_some() {
        surface
    } else {
        surface.lerp_to_gamma(accent, 0.10)
    };
    v.widgets.active.weak_bg_fill = if system.contrast.is_some() {
        surface
    } else {
        surface.lerp_to_gamma(accent, 0.18)
    };
    v
}

fn input_hint_color(v: &Visuals) -> Color32 {
    if v.panel_fill == v.window_fill {
        v.text_color()
    } else {
        v.text_color().lerp_to_gamma(v.extreme_bg_color, 0.25)
    }
}

pub(crate) fn input_hint(v: &Visuals, text: &str) -> egui::RichText {
    egui::RichText::new(text).color(input_hint_color(v))
}

pub(crate) fn setup_visuals(ctx: &egui::Context, system: SystemStyle) {
    let scale = system.text_scale.max(100) as f32 / 100.0;
    for theme in [Theme::Light, Theme::Dark] {
        ctx.style_mut_of(theme, |style| {
            style.visuals = visuals(theme, system);
            style.spacing.item_spacing = egui::vec2(8.0, 8.0);
            style.spacing.interact_size.y = 32.0 * scale;
            style.spacing.button_padding = egui::vec2(10.0, 4.0);
            style.animation_time = 0.0;
            for (kind, size) in [
                (egui::TextStyle::Body, 14.0),
                (egui::TextStyle::Button, 14.0),
                (egui::TextStyle::Small, 12.0),
                (egui::TextStyle::Heading, 20.0),
                (egui::TextStyle::Monospace, 14.0),
            ] {
                let font = style.text_styles.get_mut(&kind).unwrap();
                font.size = size * scale;
            }
        });
    }
}

pub(crate) fn setup_fonts(ctx: &egui::Context) -> bool {
    let mut fonts = egui::FontDefinitions::default();
    if let Ok(data) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts
            .font_data
            .insert("windows-ui".into(), egui::FontData::from_owned(data));
        fonts
            .families
            .get_mut(&egui::FontFamily::Proportional)
            .unwrap()
            .insert(0, "windows-ui".into());
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color32, b: Color32) -> f64 {
        let luminance = |color: Color32| {
            [color.r(), color.g(), color.b()]
                .into_iter()
                .zip([0.2126, 0.7152, 0.0722])
                .map(|(channel, weight)| {
                    let c = f64::from(channel) / 255.0;
                    weight
                        * if c <= 0.04045 {
                            c / 12.92
                        } else {
                            ((c + 0.055) / 1.055).powf(2.4)
                        }
                })
                .sum::<f64>()
        };
        let [a, b] = [luminance(a), luminance(b)];
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn themed_foregrounds_meet_readability_targets() {
        for theme in [Theme::Light, Theme::Dark] {
            let v = visuals(theme, SystemStyle::default());
            for fg in [v.text_color(), v.error_fg_color, v.warn_fg_color] {
                assert!(contrast(fg, v.panel_fill) >= 4.5);
                assert!(contrast(fg, v.window_fill) >= 4.5);
            }
            assert!(contrast(input_hint_color(&v), v.extreme_bg_color) >= 4.5);
            assert!(contrast(v.selection.stroke.color, v.selection.bg_fill) >= 4.5);
            assert!(contrast(v.window_stroke.color, v.window_fill) >= 3.0);
        }
    }
}
