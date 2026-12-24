use super::{setting_row, switch_row};
use crate::components::divider;
use crate::i18n::{Lang, tr};
use crate::settings::{
    Settings, ThemeMode, WINDOW_SIZES, chrome_color, selected_fill, window_size_index,
};
use cpui::{Color, CursorIcon, IconName, Style, Ui};

use crate::themes as theme_presets;

fn color_hex(color: Color) -> u32 {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
    (channel(color.r) << 16) | (channel(color.g) << 8) | channel(color.b)
}

/// 带「清除」按钮的颜色覆盖行，值为 `None` 时沿用主题预设。
fn color_override_row<'a>(
    ui: &mut Ui<'a>,
    value: &mut Option<u32>,
    fallback: u32,
    swatches: &[Color],
    label: &str,
    description: &str,
    lang: Lang,
) -> bool {
    let has_value = value.is_some();
    let mut color = Color::hex(value.unwrap_or(fallback));
    let mut next = *value;
    let changed = setting_row(ui, label, description, |ui| {
        ui.row().gap(8).items_center().children(|ui| {
            let mut changed = ui.color_picker(&mut color).presets(swatches).changed();
            if changed {
                next = Some(color_hex(color));
            }
            if has_value
                && ui
                    .button(tr(lang, "清除", "Clear"))
                    .small()
                    .outline()
                    .clicked()
            {
                next = None;
                changed = true;
            }
            changed
        })
    });
    if changed {
        *value = next;
    }
    changed
}

pub(super) fn appearance(ui: &mut Ui<'_>, settings: &mut Settings, lang: Lang) -> bool {
    ui.column().w_fill().gap(14).children(|ui| {
        let theme_changed =
            appearance_group(ui, tr(lang, "主题与配色", "Theme & colors"), |ui| {
                theme_settings(ui, settings, lang)
            });
        let window_changed = appearance_group(ui, tr(lang, "窗口", "Window"), |ui| {
            window_settings(ui, settings, lang)
        });
        let layout_changed = appearance_group(ui, tr(lang, "界面布局", "Layout"), |ui| {
            layout_settings(ui, settings, lang)
        });
        let motion_changed = appearance_group(ui, tr(lang, "动效", "Motion"), |ui| {
            motion_settings(ui, settings, lang)
        });
        theme_changed || window_changed || layout_changed || motion_changed
    })
}

fn appearance_group<'a>(
    ui: &mut Ui<'a>,
    title: &str,
    content: impl FnOnce(&mut Ui<'a>) -> bool,
) -> bool {
    ui.column().w_fill().children(|ui| {
        ui.text(title).text_size(16.0).font_semibold();
        content(ui)
    })
}

fn theme_settings(ui: &mut Ui<'_>, settings: &mut Settings, lang: Lang) -> bool {
    let previous_preset = settings.theme_preset;
    let swatches: Vec<Color> = theme_presets::PRESETS
        .iter()
        .map(|preset| Color::hex(preset.accent_light))
        .chain(std::iter::once(Color::hex(0x2563eb)))
        .collect();
    // 取色器占位色用当前实际生效的底色，避免深色主题下显示浅色值造成困惑。
    let active = ui.theme();
    let background_fallback = color_hex(active.background);
    let surface_fallback = color_hex(active.surface);

    let mode_changed = setting_row(ui, tr(lang, "显示模式", "Appearance"), "", |ui| {
        let before = settings.theme_mode;
        ui.segmented(&mut settings.theme_mode)
            .small()
            .children(|group| {
                group.item(ThemeMode::System, tr(lang, "跟随系统", "System"));
                group.item(ThemeMode::Light, tr(lang, "浅色", "Light"));
                group.item(ThemeMode::Dark, tr(lang, "深色", "Dark"));
            });
        before != settings.theme_mode
    });

    // 主题画廊：每张卡片用真实配色渲染迷你预览，一眼看清整体气质。
    ui.column().w_fill().py(12).gap(8).children(|ui| {
        ui.text(tr(lang, "主题风格", "Theme")).font_medium();
        let dark = ui.theme().is_dark();
        ui.grid_cols(4).w_fill().gap(8).children(|ui| {
            for (index, preset) in theme_presets::PRESETS.iter().enumerate() {
                let t = ui.theme();
                let selected = settings.theme_preset == index;
                let (_, card) = ui
                    .column()
                    .w_fill()
                    .min_w(0)
                    .p(6)
                    .gap(6)
                    .rounded(t.radius)
                    .bg(if selected {
                        selected_fill(&t)
                    } else {
                        t.surface
                    })
                    .border(1, if selected { t.accent } else { t.border })
                    .hover(|style| style.border(1, t.accent))
                    .children_with_response(|ui| {
                        ui.row()
                            .w_fill()
                            .h(38)
                            .gap(2)
                            .rounded_sm()
                            .overflow_hidden()
                            .children(|ui| {
                                preset_preview(ui, index, dark);
                            });
                        ui.row().w_fill().gap(4).items_center().children(|ui| {
                            ui.text(preset.name(lang)).text_sm().font_medium();
                            if selected {
                                ui.icon(IconName::Check).size(13).text_color(t.accent);
                            }
                        });
                    });
                if card.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if card.clicked() {
                    settings.theme_preset = index;
                }
            }
        });
    });
    divider(ui);

    let custom_changed = color_override_row(
        ui,
        &mut settings.custom_accent,
        color_hex(active.accent),
        &swatches,
        tr(lang, "自定义强调色", "Custom accent"),
        tr(
            lang,
            "覆盖当前主题的强调色，用于按钮和选中状态。",
            "Override the theme accent used for buttons and selections.",
        ),
        lang,
    );

    let background_changed = color_override_row(
        ui,
        &mut settings.custom_background,
        background_fallback,
        &swatches,
        tr(lang, "自定义背景色", "Custom background"),
        tr(
            lang,
            "覆盖窗口背景色（明暗模式同时生效），留空则跟随主题。",
            "Override the window background in both modes; clear to follow the theme.",
        ),
        lang,
    );
    let surface_changed = color_override_row(
        ui,
        &mut settings.custom_surface,
        surface_fallback,
        &swatches,
        tr(lang, "自定义表面色", "Custom surface"),
        tr(
            lang,
            "覆盖卡片与输入框表面色（明暗模式同时生效）。",
            "Override the color of cards and inputs in both modes.",
        ),
        lang,
    );

    mode_changed
        || settings.theme_preset != previous_preset
        || custom_changed
        || background_changed
        || surface_changed
}

fn window_settings(ui: &mut Ui<'_>, settings: &mut Settings, lang: Lang) -> bool {
    let name = tr(lang, "窗口大小", "Window size");
    let sizes: Vec<(usize, String)> = WINDOW_SIZES
        .iter()
        .enumerate()
        .map(|(index, (width, height))| (index, format!("{width} × {height}")))
        .collect();
    let mut window_size = window_size_index(settings.window_size);
    let window_changed = setting_row(
        ui,
        name,
        tr(
            lang,
            "设置下次启动时的窗口尺寸。",
            "Applied the next time the app starts.",
        ),
        |ui| {
            ui.select(&mut window_size, &sizes)
                .w(160)
                .aria_label(name)
                .changed()
        },
    );
    if window_changed {
        settings.window_size = window_size;
    }
    window_changed
}

fn layout_settings(ui: &mut Ui<'_>, settings: &mut Settings, lang: Lang) -> bool {
    let font_changed = pixel_slider(
        ui,
        &mut settings.font_size,
        10.0..=20.0,
        48,
        tr(lang, "界面字号", "Interface font size"),
        tr(
            lang,
            "调整全局文字与控件高度。",
            "Scale text and control heights across the interface.",
        ),
    );

    let radius_changed = pixel_slider(
        ui,
        &mut settings.radius,
        4.0..=16.0,
        42,
        tr(lang, "圆角", "Corner radius"),
        tr(
            lang,
            "调整卡片和控件的圆角。",
            "Adjust the corners of cards and controls.",
        ),
    );

    let spacing_changed = pixel_slider(
        ui,
        &mut settings.spacing,
        4.0..=14.0,
        48,
        tr(lang, "界面间距", "Interface spacing"),
        tr(
            lang,
            "调整卡片、行与控件之间的疏密。",
            "Adjust the gaps between cards, rows and controls.",
        ),
    );

    let compact_changed = switch_row(
        ui,
        &mut settings.compact,
        tr(lang, "紧凑布局", "Compact layout"),
        tr(
            lang,
            "缩小控件，显示更多内容。",
            "Use smaller controls to fit more on screen.",
        ),
    );
    font_changed || radius_changed || spacing_changed || compact_changed
}

fn motion_settings(ui: &mut Ui<'_>, settings: &mut Settings, lang: Lang) -> bool {
    let previous_motion = (
        settings.motion_scroll,
        settings.motion_popup,
        settings.motion_feedback,
        settings.motion_reorder,
    );
    let animations_changed = switch_row(
        ui,
        &mut settings.animations,
        tr(lang, "界面动效", "Interface motion"),
        tr(
            lang,
            "关闭弹窗、悬停与滚动动画。",
            "Turn off popup, hover and scroll animations.",
        ),
    );

    // 动效细节：总开关关闭时，细分开关只保留设置、不产生动画。
    ui.column().w_fill().gap(8).pb(10).children(|ui| {
        ui.text(tr(lang, "动效细节", "Motion details"))
            .font_medium();
        ui.text(tr(
            lang,
            "分别关闭不必要的动画；需要先开启上方的「界面动效」。",
            "Disable individual animations; requires “Interface motion” above to be on.",
        ))
        .text_sm()
        .muted();
        ui.grid_cols(2).w_fill().gap(8).children(|ui| {
            ui.toggle(
                &mut settings.motion_scroll,
                tr(lang, "滚动动画", "Scrolling"),
            )
            .small()
            .outline();
            ui.toggle(&mut settings.motion_popup, tr(lang, "弹窗动画", "Popups"))
                .small()
                .outline();
            ui.toggle(
                &mut settings.motion_feedback,
                tr(lang, "交互反馈", "Feedback"),
            )
            .small()
            .outline();
            ui.toggle(
                &mut settings.motion_reorder,
                tr(lang, "列表排序", "Reordering"),
            )
            .small()
            .outline();
        });
    });
    divider(ui);

    animations_changed
        || previous_motion
            != (
                settings.motion_scroll,
                settings.motion_popup,
                settings.motion_feedback,
                settings.motion_reorder,
            )
}

/// 用预设配色渲染的迷你预览：左侧导航条 + 右侧卡片，跟随当前明暗模式。
fn preset_preview(ui: &mut Ui<'_>, index: usize, dark: bool) {
    let t = theme_presets::build(index, dark, 8.0, 13.0, None);
    ui.row()
        .fill()
        .min_w(0)
        .bg(chrome_color(&t))
        .p(4)
        .gap(4)
        .children(|ui| {
            ui.column().w(9).gap(3).items_center().pt(3).children(|ui| {
                preview_bar(ui, 6.0, 6.0, t.accent);
                preview_bar(ui, 7.0, 2.0, t.border_strong);
                preview_bar(ui, 7.0, 2.0, t.border_strong);
            });
            ui.column()
                .fill()
                .min_w(0)
                .p(5)
                .gap(3)
                .rounded(3)
                .bg(t.background)
                .border(1, t.border)
                .children(|ui| {
                    preview_bar(ui, 22.0, 3.0, t.foreground);
                    preview_bar(ui, 14.0, 2.0, t.muted_foreground);
                    preview_bar(ui, 18.0, 4.0, t.accent);
                });
        });
}

fn preview_bar(ui: &mut Ui<'_>, width: f32, height: f32, color: cpui::Color) {
    ui.container(
        Style::default()
            .w(width)
            .h(height)
            .rounded(height / 2.0)
            .bg(color),
    )
    .children(|_| {});
}

fn pixel_slider(
    ui: &mut Ui<'_>,
    value: &mut u32,
    range: std::ops::RangeInclusive<f64>,
    label_width: u32,
    name: &str,
    description: &str,
) -> bool {
    let mut pixels = f64::from(*value);
    let changed = setting_row(ui, name, description, |ui| {
        ui.row().gap(10).items_center().children(|ui| {
            let changed = ui
                .slider(&mut pixels, range)
                .w(142)
                .step(1.0)
                .aria_label(name)
                .changed();
            ui.text(format!("{pixels:.0} px"))
                .w(label_width)
                .text_sm()
                .mono()
                .muted();
            changed
        })
    });
    if changed {
        *value = pixels.round() as u32;
    }
    changed
}
