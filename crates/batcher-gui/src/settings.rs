use std::path::PathBuf;

use cpui::{Appearance, Color, MotionEffects, Options, Theme};

use crate::i18n::Lang;
use crate::themes;

fn default_font_size() -> u32 {
    if cfg!(target_os = "macos") { 13 } else { 14 }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn appearance(self) -> Appearance {
        match self {
            ThemeMode::System => Appearance::System,
            ThemeMode::Light => Appearance::Light,
            ThemeMode::Dark => Appearance::Dark,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            ThemeMode::System => "system",
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        }
    }

    pub fn from_code(code: &str) -> Self {
        match code {
            "light" => ThemeMode::Light,
            "dark" => ThemeMode::Dark,
            _ => ThemeMode::System,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub lang: Lang,
    /// 浅色 / 深色 / 跟随系统。
    pub theme_mode: ThemeMode,
    /// 主题预设下标，见 `themes::PRESETS`。
    pub theme_preset: usize,
    /// 自定义强调色，覆盖预设强调色。
    pub custom_accent: Option<u32>,
    /// 自定义窗口背景色，覆盖预设背景。
    pub custom_background: Option<u32>,
    /// 自定义卡片/表面色，覆盖预设表面。
    pub custom_surface: Option<u32>,
    pub font_size: u32,
    pub radius: u32,
    /// 全局间距基准（逻辑像素），4–14。
    pub spacing: u32,
    pub compact: bool,
    pub animations: bool,
    /// 各类动效开关；总开关 `animations` 关闭时全部停用时。
    pub motion_scroll: bool,
    pub motion_popup: bool,
    pub motion_feedback: bool,
    pub motion_reorder: bool,
    /// 启动窗口尺寸下标，见 `window_size`。
    pub window_size: usize,
    pub auto_start: bool,
    pub show_products: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lang: Lang::Zh,
            theme_mode: ThemeMode::System,
            theme_preset: 0,
            custom_accent: None,
            custom_background: None,
            custom_surface: None,
            font_size: default_font_size(),
            radius: 8,
            spacing: 8,
            compact: false,
            animations: true,
            motion_scroll: true,
            motion_popup: true,
            motion_feedback: true,
            motion_reorder: true,
            window_size: 1,
            auto_start: false,
            show_products: true,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        let mut settings = Settings::default();
        let Some(path) = config_path() else {
            return settings;
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            return settings;
        };
        parse_config(&text, &mut settings);
        settings
    }

    pub fn save(&self) {
        let Some(path) = config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, serialize_config(self));
    }
}

/// 把配置文件文本应用到设置上；纯函数，便于测试旧键兼容。
fn parse_config(text: &str, settings: &mut Settings) {
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "lang" => settings.lang = Lang::from_code(value),
            "theme" => settings.theme_mode = ThemeMode::from_code(value),
            "preset" => {
                settings.theme_preset = themes::index_of(value)
                    .or_else(|| value.parse::<usize>().ok())
                    .map(themes::clamp_index)
                    .unwrap_or(settings.theme_preset);
            }
            "custom_accent" => {
                settings.custom_accent = parse_hex(value);
            }
            "custom_background" => {
                settings.custom_background = parse_hex(value);
            }
            "custom_surface" => {
                settings.custom_surface = parse_hex(value);
            }
            "font_size" => {
                settings.font_size = value
                    .parse::<u32>()
                    .unwrap_or(settings.font_size)
                    .clamp(10, 20);
            }
            "radius" => {
                settings.radius = value.parse::<u32>().unwrap_or(8).clamp(4, 16);
            }
            "spacing" => {
                settings.spacing = value
                    .parse::<u32>()
                    .unwrap_or(settings.spacing)
                    .clamp(4, 14);
            }
            "compact" => settings.compact = value == "1" || value == "true",
            "animations" => settings.animations = value == "1" || value == "true",
            "motion_scroll" => settings.motion_scroll = value == "1" || value == "true",
            "motion_popup" => settings.motion_popup = value == "1" || value == "true",
            "motion_feedback" => settings.motion_feedback = value == "1" || value == "true",
            "motion_reorder" => settings.motion_reorder = value == "1" || value == "true",
            "window_size" => {
                settings.window_size = value
                    .parse::<usize>()
                    .map(window_size_index)
                    .unwrap_or(settings.window_size);
            }
            "auto_start" => settings.auto_start = value == "1" || value == "true",
            "show_products" => settings.show_products = value == "1" || value == "true",
            // 旧版配置里的 accent / base 已由主题预设取代，忽略即可。
            _ => {}
        }
    }
}

/// 把设置序列化成配置文件文本；纯函数，便于测试往返。
fn serialize_config(settings: &Settings) -> String {
    let hex = |value: Option<u32>| value.map(|v| format!("{v:06x}")).unwrap_or_default();
    let preset = themes::preset(settings.theme_preset).id;
    format!(
        "lang={}\ntheme={}\npreset={}\ncustom_accent={}\ncustom_background={}\ncustom_surface={}\nfont_size={}\nradius={}\nspacing={}\ncompact={}\nanimations={}\nmotion_scroll={}\nmotion_popup={}\nmotion_feedback={}\nmotion_reorder={}\nwindow_size={}\nauto_start={}\nshow_products={}\n",
        settings.lang.code(),
        settings.theme_mode.code(),
        preset,
        hex(settings.custom_accent),
        hex(settings.custom_background),
        hex(settings.custom_surface),
        settings.font_size,
        settings.radius,
        settings.spacing,
        settings.compact as u8,
        settings.animations as u8,
        settings.motion_scroll as u8,
        settings.motion_popup as u8,
        settings.motion_feedback as u8,
        settings.motion_reorder as u8,
        settings.window_size,
        settings.auto_start as u8,
        settings.show_products as u8,
    )
}

fn parse_hex(value: &str) -> Option<u32> {
    let value = value
        .trim()
        .trim_start_matches('#')
        .trim_start_matches("0x");
    if value.is_empty() {
        return None;
    }
    u32::from_str_radix(value, 16).ok().map(|v| v & 0x00ff_ffff)
}

/// 可选的启动窗口尺寸（宽, 高）。
pub const WINDOW_SIZES: [(u32, u32); 3] = [(1024, 680), (1180, 760), (1440, 900)];

pub fn window_size_index(raw: usize) -> usize {
    raw.min(WINDOW_SIZES.len() - 1)
}

/// 各种动效开关对应的主题配置。
fn motion_effects(settings: &Settings) -> MotionEffects {
    MotionEffects {
        scroll: settings.motion_scroll,
        popup: settings.motion_popup,
        feedback: settings.motion_feedback,
        reorder: settings.motion_reorder,
    }
}

fn config_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("BATCHER_SHELL_CONFIG") {
        return Some(PathBuf::from(path));
    }
    Some(batcher_core::store::default_data_dir().join("shell.conf"))
}

pub fn themes(settings: &Settings) -> (Theme, Theme) {
    let radius = settings.radius.clamp(4, 16) as f32;
    let font_size = settings.font_size.clamp(10, 20) as f32;
    let index = settings.theme_preset;

    let mut light = themes::build(index, false, radius, font_size, settings.custom_accent);
    let mut dark = themes::build(index, true, radius, font_size, settings.custom_accent);

    // 自定义背景 / 表面色直接覆盖预设对应字段。
    if let Some(color) = settings.custom_background {
        light.background = Color::hex(color);
        dark.background = Color::hex(color);
    }
    if let Some(color) = settings.custom_surface {
        light.surface = Color::hex(color);
        dark.surface = Color::hex(color);
    }

    if settings.compact {
        light = light.compact();
        dark = dark.compact();
    }
    // 间距滑杆是权威值，放在 compact() 之后避免被其折减覆盖。
    let spacing = settings.spacing.clamp(4, 14) as f32;
    light.spacing = spacing;
    dark.spacing = spacing;

    let effects = motion_effects(settings);
    light = light.with_motion_effects(effects);
    dark = dark.with_motion_effects(effects);
    if !settings.animations {
        light = Theme {
            motion: 0.0,
            ..light
        };
        dark = Theme {
            motion: 0.0,
            ..dark
        };
    }
    (light, dark)
}

pub(crate) fn chrome_color(theme: &Theme) -> Color {
    if theme.is_dark() {
        theme.surface
    } else {
        theme.muted
    }
}

pub(crate) fn selected_fill(theme: &Theme) -> Color {
    theme
        .accent
        .alpha(if theme.is_dark() { 0.17 } else { 0.12 })
}

pub fn options(settings: &Settings) -> Options {
    let (light, dark) = themes(settings);
    let native_title_bar = cfg!(target_os = "macos");
    let (width, height) = WINDOW_SIZES[window_size_index(settings.window_size)];
    Options::new("Batcher")
        .size(width, height)
        .min_size(1000, 640)
        .centered()
        .decorations(native_title_bar)
        .integrated_title_bar(native_title_bar)
        .locale(settings.lang.locale())
        .appearance(settings.theme_mode.appearance())
        .themes(light, dark)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_round_trip_in_config() {
        let mut settings = Settings::default();
        settings.theme_preset = 4;
        settings.custom_accent = Some(0x123456);
        settings.custom_background = Some(0x101014);
        settings.custom_surface = Some(0x1c1c22);
        settings.font_size = 18;
        settings.radius = 12;
        settings.spacing = 11;
        settings.animations = false;
        settings.motion_scroll = false;
        settings.motion_popup = false;
        settings.motion_feedback = false;
        settings.motion_reorder = false;
        settings.window_size = 2;
        settings.compact = true;

        let text = serialize_config(&settings);
        let mut loaded = Settings::default();
        parse_config(&text, &mut loaded);
        assert_eq!(loaded.theme_preset, 4);
        assert_eq!(loaded.custom_accent, Some(0x123456));
        assert_eq!(loaded.custom_background, Some(0x101014));
        assert_eq!(loaded.custom_surface, Some(0x1c1c22));
        assert_eq!(loaded.font_size, 18);
        assert_eq!(loaded.radius, 12);
        assert_eq!(loaded.spacing, 11);
        assert!(!loaded.animations);
        assert!(!loaded.motion_scroll);
        assert!(!loaded.motion_popup);
        assert!(!loaded.motion_feedback);
        assert!(!loaded.motion_reorder);
        assert_eq!(loaded.window_size, 2);
        assert!(loaded.compact);
    }

    #[test]
    fn themes_apply_preset_and_fine_tuning() {
        let mut settings = Settings::default();
        let (default_light, default_dark) = themes(&settings);
        assert_eq!(default_light.font_size, settings.font_size as f32);
        assert_eq!(
            default_light.accent,
            Color::hex(themes::PRESETS[0].accent_light)
        );

        settings.theme_preset = 5;
        settings.custom_accent = Some(0x123456);
        settings.font_size = 18;
        settings.animations = false;
        settings.compact = true;
        let (light, dark) = themes(&settings);
        assert_eq!(light.accent, Color::hex(0x123456));
        assert_eq!(light.font_size, 18.0);
        assert_eq!(dark.font_size, 18.0);
        assert_eq!(light.motion, 0.0);
        assert_eq!(dark.motion, 0.0);
        assert_ne!(light.background, default_light.background);
        assert_ne!(dark.background, default_dark.background);
    }

    #[test]
    fn color_spacing_and_motion_overrides_apply() {
        let mut settings = Settings::default();
        settings.custom_background = Some(0x010203);
        settings.custom_surface = Some(0x040506);
        settings.spacing = 13;
        settings.motion_scroll = false;
        settings.motion_reorder = false;
        let (light, dark) = themes(&settings);
        assert_eq!(light.background, Color::hex(0x010203));
        assert_eq!(dark.background, Color::hex(0x010203));
        assert_eq!(light.surface, Color::hex(0x040506));
        assert_eq!(dark.surface, Color::hex(0x040506));
        assert_eq!(light.spacing, 13.0);
        assert_eq!(dark.spacing, 13.0);
        assert!(!light.motion_effects.scroll);
        assert!(!dark.motion_effects.reorder);
        assert!(light.motion_effects.popup);
    }

    #[test]
    fn window_size_is_clamped() {
        assert_eq!(window_size_index(0), 0);
        assert_eq!(window_size_index(1), 1);
        assert_eq!(window_size_index(999), WINDOW_SIZES.len() - 1);
        let mut loaded = Settings::default();
        parse_config("window_size=999", &mut loaded);
        assert_eq!(loaded.window_size, WINDOW_SIZES.len() - 1);
    }

    #[test]
    fn legacy_config_keys_are_ignored() {
        let mut loaded = Settings::default();
        parse_config(
            "lang=zh\ntheme=dark\naccent=2\nbase=5\npreset=ocean\n",
            &mut loaded,
        );
        assert_eq!(loaded.theme_preset, 1);
        assert_eq!(loaded.theme_mode, ThemeMode::Dark);
    }
}
