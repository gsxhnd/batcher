//! 内置主题预设。
//!
//! 每个预设带一套浅色与深色配色，以及各自的强调色。配色取自同一色系，
//! 背景 / 卡片 / 边框带轻微色相偏移，避免纯灰的寡淡，同时保证正文对比度。
//! 主题按钮的最终强调色由 `build` 交给 cpui 的 `with_accent` 推导（含 hover、
//! 按下态和文字前景色），这里只提供色值本身。

use cpui::{Color, Theme};

use crate::i18n::Lang;

/// 一套明暗共用的中性色与语义色。
#[derive(Clone, Copy)]
pub struct Palette {
    pub background: u32,
    pub surface: u32,
    pub muted: u32,
    pub foreground: u32,
    pub muted_foreground: u32,
    pub border: u32,
    pub border_strong: u32,
    pub secondary: u32,
    pub secondary_foreground: u32,
    pub success: u32,
    pub warning: u32,
}

/// 一个完整主题：名称 + 两套底色 + 两套强调色。
#[derive(Clone, Copy)]
pub struct ThemePreset {
    pub id: &'static str,
    pub zh: &'static str,
    pub en: &'static str,
    pub accent_light: u32,
    pub accent_dark: u32,
    pub light: Palette,
    pub dark: Palette,
}

impl ThemePreset {
    pub fn name(self, lang: Lang) -> &'static str {
        match lang {
            Lang::Zh => self.zh,
            Lang::En => self.en,
        }
    }
}

pub const PRESETS: [ThemePreset; 8] = [
    // 森林：默认，温润的自然绿。
    ThemePreset {
        id: "forest",
        zh: "森林",
        en: "Forest",
        accent_light: 0x246e57,
        accent_dark: 0x66d6b7,
        light: Palette {
            background: 0xfaf9f5,
            surface: 0xf5f4ef,
            muted: 0xeeeee8,
            foreground: 0x232625,
            muted_foreground: 0x636861,
            border: 0xdedfd8,
            border_strong: 0xbcc6b9,
            secondary: 0xe9ede5,
            secondary_foreground: 0x27352e,
            success: 0x247449,
            warning: 0x875a17,
        },
        dark: Palette {
            background: 0x1b1d20,
            surface: 0x202326,
            muted: 0x2c3033,
            foreground: 0xecede9,
            muted_foreground: 0xa4acaf,
            border: 0x34383b,
            border_strong: 0x50645a,
            secondary: 0x2b3933,
            secondary_foreground: 0xecede9,
            success: 0x93ce83,
            warning: 0xe0b66e,
        },
    },
    // 深海：冷静的蓝灰，适合长时间专注。
    ThemePreset {
        id: "ocean",
        zh: "深海",
        en: "Ocean",
        accent_light: 0x2563eb,
        accent_dark: 0x6ea8fe,
        light: Palette {
            background: 0xf5f8fc,
            surface: 0xfdfeff,
            muted: 0xe7eef7,
            foreground: 0x1b2735,
            muted_foreground: 0x55677c,
            border: 0xd7e1ee,
            border_strong: 0xb2c2d6,
            secondary: 0xe4edf7,
            secondary_foreground: 0x23384f,
            success: 0x1f7a52,
            warning: 0x92610f,
        },
        dark: Palette {
            background: 0x131a24,
            surface: 0x1a2431,
            muted: 0x222f3f,
            foreground: 0xe3ecf7,
            muted_foreground: 0xa2b4ca,
            border: 0x314257,
            border_strong: 0x4a6382,
            secondary: 0x24374d,
            secondary_foreground: 0xe3ecf7,
            success: 0x7fd7a8,
            warning: 0xe6bd78,
        },
    },
    // 暮紫：柔和的紫罗兰，沉静优雅。
    ThemePreset {
        id: "dusk",
        zh: "暮紫",
        en: "Dusk",
        accent_light: 0x7c3aed,
        accent_dark: 0xa78bfa,
        light: Palette {
            background: 0xf8f6fb,
            surface: 0xfdfcff,
            muted: 0xeeebf5,
            foreground: 0x262036,
            muted_foreground: 0x615a75,
            border: 0xe0daec,
            border_strong: 0xbdb2d3,
            secondary: 0xebe6f5,
            secondary_foreground: 0x322845,
            success: 0x25764f,
            warning: 0x8c5d17,
        },
        dark: Palette {
            background: 0x1a1724,
            surface: 0x211d2e,
            muted: 0x2a253b,
            foreground: 0xe9e4f5,
            muted_foreground: 0xb0a6c6,
            border: 0x3b3450,
            border_strong: 0x574a76,
            secondary: 0x302946,
            secondary_foreground: 0xe9e4f5,
            success: 0x8fd7a4,
            warning: 0xe3bc7c,
        },
    },
    // 琥珀：暖阳橙，温暖明快。
    ThemePreset {
        id: "amber",
        zh: "琥珀",
        en: "Amber",
        accent_light: 0xb45309,
        accent_dark: 0xf0a958,
        light: Palette {
            background: 0xfbf8f2,
            surface: 0xfffdf8,
            muted: 0xf3ecdf,
            foreground: 0x2d261b,
            muted_foreground: 0x6c604d,
            border: 0xe8ddc8,
            border_strong: 0xcbb894,
            secondary: 0xf4ead9,
            secondary_foreground: 0x3a2e1c,
            success: 0x2b7a4b,
            warning: 0x9a6208,
        },
        dark: Palette {
            background: 0x1e1a14,
            surface: 0x262019,
            muted: 0x312920,
            foreground: 0xf0e9dc,
            muted_foreground: 0xb8a98f,
            border: 0x463b2b,
            border_strong: 0x67563c,
            secondary: 0x3a2f20,
            secondary_foreground: 0xf0e9dc,
            success: 0x94cf87,
            warning: 0xe8bd73,
        },
    },
    // 玫瑰：柔和玫红，轻盈亲切。
    ThemePreset {
        id: "rose",
        zh: "玫瑰",
        en: "Rose",
        accent_light: 0xe11d48,
        accent_dark: 0xfb7185,
        light: Palette {
            background: 0xfcf7f9,
            surface: 0xfffbfd,
            muted: 0xf6eaf0,
            foreground: 0x30202a,
            muted_foreground: 0x745563,
            border: 0xefd9e2,
            border_strong: 0xd4adbf,
            secondary: 0xf7e9ef,
            secondary_foreground: 0x442a36,
            success: 0x24744d,
            warning: 0x8f5d16,
        },
        dark: Palette {
            background: 0x20171c,
            surface: 0x291e24,
            muted: 0x35262e,
            foreground: 0xf5e8ee,
            muted_foreground: 0xc5a4b3,
            border: 0x4d3743,
            border_strong: 0x705063,
            secondary: 0x3d2a35,
            secondary_foreground: 0xf5e8ee,
            success: 0x90d4a4,
            warning: 0xe5ba7a,
        },
    },
    // 石墨：中性石墨灰，克制专业。
    ThemePreset {
        id: "graphite",
        zh: "石墨",
        en: "Graphite",
        accent_light: 0x475569,
        accent_dark: 0x94a3b8,
        light: Palette {
            background: 0xf7f8f9,
            surface: 0xfcfcfd,
            muted: 0xeceef0,
            foreground: 0x1f2429,
            muted_foreground: 0x5f6a73,
            border: 0xdbdfe3,
            border_strong: 0xb7c0c8,
            secondary: 0xe9ecef,
            secondary_foreground: 0x2b333a,
            success: 0x237a4e,
            warning: 0x8a5d14,
        },
        dark: Palette {
            background: 0x181b1f,
            surface: 0x1f2328,
            muted: 0x272d33,
            foreground: 0xe6e9ed,
            muted_foreground: 0xa6b0b9,
            border: 0x363d45,
            border_strong: 0x515c66,
            secondary: 0x2c333a,
            secondary_foreground: 0xe6e9ed,
            success: 0x8ed2a0,
            warning: 0xe0b870,
        },
    },
    // 青竹：清新的青绿色，通透爽朗。
    ThemePreset {
        id: "bamboo",
        zh: "青竹",
        en: "Bamboo",
        accent_light: 0x0f766e,
        accent_dark: 0x5eead4,
        light: Palette {
            background: 0xf4f9f7,
            surface: 0xfbfffd,
            muted: 0xe6f2ed,
            foreground: 0x192b25,
            muted_foreground: 0x4f6b5e,
            border: 0xd3e7dd,
            border_strong: 0xaccdb8,
            secondary: 0xe4f1ea,
            secondary_foreground: 0x1f3d31,
            success: 0x1f7a52,
            warning: 0x8c6212,
        },
        dark: Palette {
            background: 0x131e1b,
            surface: 0x1a2925,
            muted: 0x22362f,
            foreground: 0xe1f0e9,
            muted_foreground: 0x9cbdb0,
            border: 0x315146,
            border_strong: 0x487565,
            secondary: 0x243f35,
            secondary_foreground: 0xe1f0e9,
            success: 0x7ed3a6,
            warning: 0xe2bb72,
        },
    },
    // 极光：深邃靛蓝，科技感强。
    ThemePreset {
        id: "aurora",
        zh: "极光",
        en: "Aurora",
        accent_light: 0x4f46e5,
        accent_dark: 0x818cf8,
        light: Palette {
            background: 0xf6f7fc,
            surface: 0xfcfdff,
            muted: 0xe9ecf6,
            foreground: 0x1f2438,
            muted_foreground: 0x5a6180,
            border: 0xdbdff0,
            border_strong: 0xb6bddb,
            secondary: 0xe8ebf6,
            secondary_foreground: 0x292f4d,
            success: 0x237a56,
            warning: 0x8c5f16,
        },
        dark: Palette {
            background: 0x151827,
            surface: 0x1c2032,
            muted: 0x252a40,
            foreground: 0xe6e9f6,
            muted_foreground: 0xa5abd0,
            border: 0x363c5a,
            border_strong: 0x535b85,
            secondary: 0x2a3050,
            secondary_foreground: 0xe6e9f6,
            success: 0x8cd6ac,
            warning: 0xe2ba76,
        },
    },
];

/// 夹取到合法预设下标；旧配置里的越界值会安全回落到默认主题。
pub fn index_of(id: &str) -> Option<usize> {
    PRESETS.iter().position(|preset| preset.id == id)
}

pub fn clamp_index(index: usize) -> usize {
    index.min(PRESETS.len() - 1)
}

pub fn preset(index: usize) -> &'static ThemePreset {
    &PRESETS[clamp_index(index)]
}

/// 由预设 + 用户微调构造一套 cpui 主题。
///
/// `accent_override` 非 None 时替换预设强调色（自定义取色器）；深色模式的覆盖色
/// 会提亮，保证在深色背景上依然清晰。
pub fn build(
    index: usize,
    dark: bool,
    radius: f32,
    font_size: f32,
    accent_override: Option<u32>,
) -> Theme {
    let preset = preset(index);
    let palette = if dark { preset.dark } else { preset.light };
    let fallback = if dark {
        preset.accent_dark
    } else {
        preset.accent_light
    };
    let accent = match accent_override {
        Some(value) if dark => Color::hex(value).mix(Color::hex(0xffffff), 0.18),
        Some(value) => Color::hex(value),
        None => Color::hex(fallback),
    };
    let base = if dark { Theme::dark() } else { Theme::light() };
    Theme {
        background: Color::hex(palette.background),
        surface: Color::hex(palette.surface),
        muted: Color::hex(palette.muted),
        foreground: Color::hex(palette.foreground),
        muted_foreground: Color::hex(palette.muted_foreground),
        border: Color::hex(palette.border),
        border_strong: Color::hex(palette.border_strong),
        secondary: Color::hex(palette.secondary),
        secondary_foreground: Color::hex(palette.secondary_foreground),
        success: Color::hex(palette.success),
        warning: Color::hex(palette.warning),
        danger: Color::hex(if dark { 0xef9389 } else { 0xab443b }),
        danger_hover: Color::hex(if dark { 0xf2a398 } else { 0x983b34 }),
        danger_active: Color::hex(if dark { 0xe28078 } else { 0x86332d }),
        ..base
    }
    .with_accent(accent)
    .with_radius(radius)
    .with_font_size(font_size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_have_distinct_accent_and_valid_ids() {
        let mut ids = std::collections::HashSet::new();
        for (index, item) in PRESETS.iter().enumerate() {
            assert!(ids.insert(item.id), "重复的主题 id: {}", item.id);
            assert_ne!(item.accent_light, item.accent_dark);
            assert_eq!(index_of(item.id), Some(index));
        }
    }

    #[test]
    fn build_applies_palette_and_override() {
        let theme = build(1, false, 10.0, 15.0, None);
        assert_eq!(theme.accent, Color::hex(PRESETS[1].accent_light));
        assert_eq!(theme.background, Color::hex(PRESETS[1].light.background));
        assert_eq!(theme.radius, 10.0);
        assert_eq!(theme.font_size, 15.0);

        let dark = build(1, true, 8.0, 13.0, Some(0x123456));
        assert_eq!(dark.background, Color::hex(PRESETS[1].dark.background));
        assert_ne!(dark.accent, Color::hex(0x123456));
    }

    #[test]
    fn out_of_range_index_falls_back() {
        let last = PRESETS.len() - 1;
        assert_eq!(preset(999).id, PRESETS[last].id);
        assert_eq!(clamp_index(usize::MAX), last);
    }
}
