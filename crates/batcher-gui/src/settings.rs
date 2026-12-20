use std::path::PathBuf;

use cpui::{Appearance, Color, Options, Theme};

use crate::i18n::Lang;

pub const ACCENTS: [u32; 5] = [
    0x2459cd, // 蓝
    0x246e57, // 翡翠绿
    0x7c3aed, // 紫罗兰
    0x9d5b13, // 琥珀
    0xb72564, // 玫红
];

pub fn accent_name(lang: Lang, index: usize) -> &'static str {
    match (index.min(ACCENTS.len() - 1), lang) {
        (0, Lang::Zh) => "靛蓝",
        (0, Lang::En) => "Indigo",
        (1, Lang::Zh) => "翡翠绿",
        (1, Lang::En) => "Emerald",
        (2, Lang::Zh) => "紫罗兰",
        (2, Lang::En) => "Violet",
        (3, Lang::Zh) => "琥珀",
        (3, Lang::En) => "Amber",
        (4, Lang::Zh) => "玫红",
        (_, Lang::En) => "Rose",
        (_, Lang::Zh) => "玫红",
    }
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
    pub theme_mode: ThemeMode,
    pub accent: usize,
    pub radius: u32,
    pub compact: bool,
    pub auto_start: bool,
    pub show_products: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lang: Lang::Zh,
            theme_mode: ThemeMode::System,
            accent: 1,
            radius: 8,
            compact: false,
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
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "lang" => settings.lang = Lang::from_code(value),
                "theme" => settings.theme_mode = ThemeMode::from_code(value),
                "accent" => {
                    settings.accent = value
                        .parse::<usize>()
                        .unwrap_or(settings.accent)
                        .min(ACCENTS.len() - 1);
                }
                "radius" => {
                    settings.radius = value.parse::<u32>().unwrap_or(8).clamp(4, 16);
                }
                "compact" => settings.compact = value == "1" || value == "true",
                "auto_start" => settings.auto_start = value == "1" || value == "true",
                "show_products" => settings.show_products = value == "1" || value == "true",
                _ => {}
            }
        }
        settings
    }

    pub fn save(&self) {
        let Some(path) = config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let text = format!(
            "lang={}\ntheme={}\naccent={}\nradius={}\ncompact={}\nauto_start={}\nshow_products={}\n",
            self.lang.code(),
            self.theme_mode.code(),
            self.accent,
            self.radius,
            self.compact as u8,
            self.auto_start as u8,
            self.show_products as u8,
        );
        let _ = std::fs::write(path, text);
    }
}

fn config_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("BATCHER_SHELL_CONFIG") {
        return Some(PathBuf::from(path));
    }
    Some(batcher_core::store::default_data_dir().join("shell.conf"))
}

pub fn themes(settings: &Settings) -> (Theme, Theme) {
    let base = Color::hex(ACCENTS[settings.accent.min(ACCENTS.len() - 1)]);
    let radius = settings.radius.clamp(4, 16) as f32;

    let light = Theme {
        background: Color::hex(0xf8f7f2),
        surface: Color::hex(0xfdfcf8),
        muted: Color::hex(0xeeede5),
        foreground: Color::hex(0x202923),
        muted_foreground: Color::hex(0x57635c),
        border: Color::hex(0xdedfd4),
        border_strong: Color::hex(0xbcc6b9),
        secondary: Color::hex(0xe9ede5),
        secondary_foreground: Color::hex(0x27352e),
        success: Color::hex(0x247449),
        warning: Color::hex(0x875a17),
        ..Theme::light()
    }
    .with_accent(base)
    .with_radius(radius);
    let dark = Theme {
        background: Color::hex(0x171d1b),
        surface: Color::hex(0x1d2522),
        muted: Color::hex(0x26302c),
        foreground: Color::hex(0xe5ebe3),
        muted_foreground: Color::hex(0xa7b6ac),
        border: Color::hex(0x35423b),
        border_strong: Color::hex(0x50645a),
        secondary: Color::hex(0x2b3933),
        secondary_foreground: Color::hex(0xe5ebe3),
        success: Color::hex(0x93ce83),
        warning: Color::hex(0xe0b66e),
        ..Theme::dark()
    }
    .with_accent(base.mix(Color::hex(0xedfff6), 0.42))
    .with_radius(radius);

    if settings.compact {
        (light.compact(), dark.compact())
    } else {
        (light, dark)
    }
}

pub(crate) fn chrome_color(theme: &Theme) -> Color {
    if theme.is_dark() {
        Color::hex(0x202925)
    } else {
        Color::hex(0xebece3)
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
    Options::new("Batcher")
        .size(1180, 760)
        .min_size(1000, 640)
        .centered()
        .decorations(native_title_bar)
        .integrated_title_bar(native_title_bar)
        .locale(settings.lang.locale())
        .appearance(settings.theme_mode.appearance())
        .themes(light, dark)
}
