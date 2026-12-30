//! Visual language: bundled fonts (Inter + JetBrains Mono), light/dark palettes
//! and egui style setup.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Visuals};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub panel: Color32,
    pub sidebar: Color32,
    pub topbar: Color32,
    pub card: Color32,
    pub card_alt: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub input_bg: Color32,
    pub code_bg: Color32,
    pub scroll: Color32,
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            dark: true,
            bg: Color32::from_rgb(13, 17, 23),
            panel: Color32::from_rgb(19, 26, 35),
            sidebar: Color32::from_rgb(15, 21, 29),
            topbar: Color32::from_rgb(16, 22, 30),
            card: Color32::from_rgb(22, 31, 42),
            card_alt: Color32::from_rgb(27, 38, 50),
            border: Color32::from_rgb(38, 50, 65),
            border_strong: Color32::from_rgb(56, 72, 92),
            text: Color32::from_rgb(230, 237, 245),
            muted: Color32::from_rgb(147, 164, 184),
            faint: Color32::from_rgb(107, 124, 145),
            accent: Color32::from_rgb(76, 141, 255),
            accent_hover: Color32::from_rgb(106, 162, 255),
            accent_soft: Color32::from_rgb(27, 45, 74),
            on_accent: Color32::from_rgb(255, 255, 255),
            success: Color32::from_rgb(52, 211, 153),
            success_soft: Color32::from_rgb(15, 46, 37),
            warning: Color32::from_rgb(251, 191, 36),
            warning_soft: Color32::from_rgb(51, 40, 14),
            danger: Color32::from_rgb(248, 113, 113),
            danger_soft: Color32::from_rgb(58, 26, 29),
            input_bg: Color32::from_rgb(13, 20, 28),
            code_bg: Color32::from_rgb(11, 17, 24),
            scroll: Color32::from_rgb(51, 65, 85),
        }
    } else {
        Palette {
            dark: false,
            bg: Color32::from_rgb(243, 245, 249),
            panel: Color32::from_rgb(255, 255, 255),
            sidebar: Color32::from_rgb(255, 255, 255),
            topbar: Color32::from_rgb(255, 255, 255),
            card: Color32::from_rgb(255, 255, 255),
            card_alt: Color32::from_rgb(247, 249, 252),
            border: Color32::from_rgb(225, 231, 239),
            border_strong: Color32::from_rgb(203, 213, 225),
            text: Color32::from_rgb(15, 23, 42),
            muted: Color32::from_rgb(100, 116, 139),
            faint: Color32::from_rgb(148, 163, 184),
            accent: Color32::from_rgb(37, 99, 235),
            accent_hover: Color32::from_rgb(29, 78, 216),
            accent_soft: Color32::from_rgb(232, 240, 254),
            on_accent: Color32::from_rgb(255, 255, 255),
            success: Color32::from_rgb(21, 128, 61),
            success_soft: Color32::from_rgb(220, 252, 231),
            warning: Color32::from_rgb(180, 83, 9),
            warning_soft: Color32::from_rgb(254, 243, 199),
            danger: Color32::from_rgb(220, 38, 38),
            danger_soft: Color32::from_rgb(254, 226, 226),
            input_bg: Color32::from_rgb(255, 255, 255),
            code_bg: Color32::from_rgb(241, 245, 249),
            scroll: Color32::from_rgb(203, 213, 225),
        }
    }
}

pub fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}
pub fn semibold_family() -> FontFamily {
    FontFamily::Name("semibold".into())
}
pub fn medium_family() -> FontFamily {
    FontFamily::Name("medium".into())
}

pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, bold_family())
}
pub fn font_semibold(size: f32) -> FontId {
    FontId::new(size, semibold_family())
}
pub fn font_medium(size: f32) -> FontId {
    FontId::new(size, medium_family())
}
pub fn font_regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn font_mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// Look for a system font with CJK (Chinese / Japanese / Korean) glyphs.
/// Windows does not always ship one, so several common fonts are tried in order:
/// Microsoft YaHei, Microsoft JhengHei, SimSun, Noto Sans CJK, Yu Gothic, Meiryo,
/// Malgun Gothic, Arial Unicode.  The first one found is added as a fallback
/// family for all text (product names from Tuya Cloud are often in Chinese).
fn load_system_cjk_font() -> Option<(String, Vec<u8>)> {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
    let mut dirs = vec![std::path::PathBuf::from(&windir).join("Fonts")];
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        dirs.push(std::path::PathBuf::from(local).join("Microsoft").join("Windows").join("Fonts"));
    }
    let candidates = [
        "msyh.ttc", "msyh.ttf", "msjh.ttc", "simsun.ttc", "simhei.ttf",
        "NotoSansSC-Regular.otf", "NotoSansSC-Regular.ttf", "NotoSansCJK-Regular.ttc", "NotoSansCJKsc-Regular.otf",
        "NotoSansJP-VF.ttf", "YuGothR.ttc", "meiryo.ttc", "malgun.ttf", "arialuni.ttf", "ARIALUNI.TTF",
    ];
    for dir in &dirs {
        for name in candidates {
            let path = dir.join(name);
            match std::fs::read(&path) {
                Ok(bytes) if bytes.len() > 100_000 && bytes.len() < 80_000_000 => {
                    return Some((path.display().to_string(), bytes));
                }
                _ => {}
            }
        }
    }
    None
}

/// Install bundled fonts plus a system CJK fallback. Safe to call once at startup.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let add = |fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.to_string(), Arc::new(FontData::from_static(bytes)));
    };
    add(&mut fonts, "inter", include_bytes!("../assets/fonts/Inter-Regular.ttf"));
    add(&mut fonts, "inter-medium", include_bytes!("../assets/fonts/Inter-Medium.ttf"));
    add(&mut fonts, "inter-semibold", include_bytes!("../assets/fonts/Inter-SemiBold.ttf"));
    add(&mut fonts, "inter-bold", include_bytes!("../assets/fonts/Inter-Bold.ttf"));
    add(&mut fonts, "jbmono", include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"));
    add(&mut fonts, "jbmono-medium", include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf"));

    // System CJK fallback (not bundled to keep the release small).
    let mut cjk: Option<String> = None;
    if let Some((label, bytes)) = load_system_cjk_font() {
        fonts.font_data.insert("cjk-fallback".to_string(), Arc::new(FontData::from_owned(bytes)));
        cjk = Some("cjk-fallback".to_string());
        crate::config::log_line(&format!("CJK fallback font loaded: {label}"));
    } else {
        crate::config::log_line("CJK fallback font not found; Chinese/Japanese/Korean glyphs may not render");
    }

    let prop_defaults = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mono_defaults = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();

    let mut prop = vec!["inter".to_string(), "inter-medium".to_string(), "inter-semibold".to_string(), "inter-bold".to_string()];
    if let Some(c) = &cjk {
        prop.push(c.clone());
    }
    prop.extend(prop_defaults.clone());
    fonts.families.insert(FontFamily::Proportional, prop);

    let mut mono = vec!["jbmono".to_string(), "jbmono-medium".to_string()];
    if let Some(c) = &cjk {
        mono.push(c.clone());
    }
    mono.extend(mono_defaults.clone());
    fonts.families.insert(FontFamily::Monospace, mono);

    let mut bold = vec!["inter-bold".to_string(), "inter-semibold".to_string(), "inter".to_string()];
    if let Some(c) = &cjk {
        bold.push(c.clone());
    }
    bold.extend(prop_defaults.clone());
    fonts.families.insert(bold_family(), bold);

    let mut semibold = vec!["inter-semibold".to_string(), "inter-medium".to_string(), "inter".to_string()];
    if let Some(c) = &cjk {
        semibold.push(c.clone());
    }
    semibold.extend(prop_defaults.clone());
    fonts.families.insert(semibold_family(), semibold);

    let mut medium = vec!["inter-medium".to_string(), "inter".to_string()];
    if let Some(c) = &cjk {
        medium.push(c.clone());
    }
    medium.extend(prop_defaults);
    fonts.families.insert(medium_family(), medium);

    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context, p: &Palette) {
    let theme = if p.dark { egui::Theme::Dark } else { egui::Theme::Light };
    ctx.set_theme(if p.dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });

    let mut visuals = if p.dark { Visuals::dark() } else { Visuals::light() };
    visuals.dark_mode = p.dark;
    visuals.override_text_color = Some(p.text);
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.panel;
    visuals.window_stroke = Stroke::new(1.0_f32, p.border);
    visuals.window_corner_radius = CornerRadius::same(14);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.extreme_bg_color = p.input_bg;
    visuals.faint_bg_color = p.card_alt;
    visuals.code_bg_color = p.code_bg;
    visuals.hyperlink_color = p.accent;
    visuals.warn_fg_color = p.warning;
    visuals.error_fg_color = p.danger;
    visuals.selection.bg_fill = p.accent;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.on_accent);
    visuals.window_shadow = egui::epaint::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(if p.dark { 90 } else { 30 }) };
    visuals.popup_shadow = egui::epaint::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(if p.dark { 90 } else { 35 }) };

    let radius = CornerRadius::same(8);
    for w in [&mut visuals.widgets.noninteractive, &mut visuals.widgets.inactive, &mut visuals.widgets.hovered, &mut visuals.widgets.active, &mut visuals.widgets.open] {
        w.corner_radius = radius;
    }
    visuals.widgets.noninteractive.bg_fill = p.panel;
    visuals.widgets.noninteractive.weak_bg_fill = p.panel;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);

    visuals.widgets.inactive.bg_fill = p.card_alt;
    visuals.widgets.inactive.weak_bg_fill = p.card_alt;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);

    visuals.widgets.hovered.bg_fill = p.accent_soft;
    visuals.widgets.hovered.weak_bg_fill = p.accent_soft;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);

    visuals.widgets.active.bg_fill = p.accent_soft;
    visuals.widgets.active.weak_bg_fill = p.accent_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text);

    visuals.widgets.open.bg_fill = p.card_alt;
    visuals.widgets.open.weak_bg_fill = p.card_alt;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.text);

    ctx.set_visuals_of(theme, visuals);

    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 7.0);
        style.spacing.interact_size = egui::vec2(40.0, 34.0);
        style.spacing.window_margin = egui::Margin::same(18);
        style.spacing.menu_margin = egui::Margin::same(8);
        style.spacing.scroll.bar_width = 9.0;
        style.spacing.scroll.floating = true;
        style.spacing.combo_width = 180.0;
        style.text_styles = BTreeMap::from([
            (TextStyle::Heading, font_bold(24.0)),
            (TextStyle::Body, font_regular(14.0)),
            (TextStyle::Button, font_medium(14.0)),
            (TextStyle::Small, font_regular(12.0)),
            (TextStyle::Monospace, font_mono(12.5)),
        ]);
    });
}
