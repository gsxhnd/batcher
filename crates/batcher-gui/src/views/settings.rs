use cpui::{Color, CursorIcon, IconName, Scrollbar, Shortcut, Style, Theme, Ui};

use crate::app::Shell;
use crate::components::{divider, icon_tile, nav_item, section_label};
use crate::i18n::{Lang, tr};
use crate::settings::{Settings, ThemeMode, chrome_color, selected_fill, themes};
use crate::themes as theme_presets;

#[derive(Clone, Copy, Default, Hash, PartialEq, Eq)]
pub(crate) enum SettingsSection {
    #[default]
    Appearance,
    Language,
    Workflow,
    Shortcuts,
    About,
}

impl SettingsSection {
    pub(crate) fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Appearance => tr(lang, "外观", "Appearance"),
            Self::Language => tr(lang, "语言", "Language"),
            Self::Workflow => tr(lang, "工作流", "Workflow"),
            Self::Shortcuts => tr(lang, "快捷键", "Shortcuts"),
            Self::About => tr(lang, "关于", "About"),
        }
    }
}

impl Shell {
    pub(crate) fn settings_sidebar(&mut self, ui: &mut Ui<'_>) {
        let lang = self.settings.lang;
        ui.column().w_fill().px(4).pt(5).pb(8).children(|ui| {
            if ui
                .button(tr(lang, "返回工作台", "Back to workbench"))
                .icon(IconName::ArrowLeft)
                .small()
                .ghost()
                .clicked()
            {
                self.page = self.previous_page;
            }
        });
        divider(ui);
        ui.column().w_fill().pt(10).gap(3).children(|ui| {
            ui.column().w_fill().px(8).pb(4).children(|ui| {
                section_label(ui, tr(lang, "偏好设置", "PREFERENCES"));
            });
            for (section, icon) in [
                (SettingsSection::Appearance, IconName::Palette),
                (SettingsSection::Language, IconName::Globe),
                (SettingsSection::Workflow, IconName::Settings),
                (SettingsSection::Shortcuts, IconName::Keyboard),
                (SettingsSection::About, IconName::Info),
            ] {
                nav_item(
                    ui,
                    &mut self.settings_section,
                    section,
                    section.label(lang),
                    icon,
                    None,
                );
            }
        });
    }

    pub(crate) fn settings_page(&mut self, ui: &mut Ui<'_>) {
        let lang = self.settings.lang;
        let section = self.settings_section;
        let changed = ui.key(section, |ui| {
            ui.scroll()
                .fill()
                .px(24)
                .py(20)
                .scrollbar(Scrollbar::Auto)
                .children(|ui| {
                    ui.column().w_fill().max_w(900).gap(12).children(|ui| {
                        ui.text(section.label(lang))
                            .text_size(21.0)
                            .line_height(26.0)
                            .font_semibold();
                        ui.column().w_fill().children(|ui| match section {
                            SettingsSection::Appearance => appearance(ui, &mut self.settings, lang),
                            SettingsSection::Language => language(ui, &mut self.settings, lang),
                            SettingsSection::Workflow => workflow(ui, &mut self.settings, lang),
                            SettingsSection::Shortcuts => {
                                shortcut_list(ui, lang);
                                false
                            }
                            SettingsSection::About => about(ui, &mut self.settings, lang),
                        })
                    })
                })
        });
        if changed {
            self.settings_dirty = true;
            ui.request_repaint();
        }
    }
}

fn color_hex(color: Color) -> u32 {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
    (channel(color.r) << 16) | (channel(color.g) << 8) | channel(color.b)
}

fn appearance(ui: &mut Ui<'_>, settings: &mut Settings, lang: Lang) -> bool {
    let previous = settings.theme_mode;
    let previous_preset = settings.theme_preset;
    let swatches: Vec<Color> = theme_presets::PRESETS
        .iter()
        .map(|preset| Color::hex(preset.accent_light))
        .chain(std::iter::once(Color::hex(0x2563eb)))
        .collect();

    // 主题画廊：每张卡片用真实配色渲染迷你预览，一眼看清整体气质。
    ui.column().w_fill().pb(12).gap(8).children(|ui| {
        ui.text(tr(lang, "主题风格", "Theme")).font_medium();
        ui.text(tr(
            lang,
            "选择一套配色，稍后可在下方微调明暗与强调色。",
            "Pick a palette, then fine-tune the mode and accent below.",
        ))
        .text_sm()
        .muted();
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
                            .h(46)
                            .gap(2)
                            .rounded_sm()
                            .overflow_hidden()
                            .children(|ui| {
                                preset_preview(ui, index, false);
                                preset_preview(ui, index, true);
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

    // 明暗模式：沿用迷你预览，帮助区分跟随系统 / 浅色 / 深色。
    ui.column().w_fill().pb(4).gap(8).children(|ui| {
        ui.text(tr(lang, "显示模式", "Appearance")).font_medium();
        let (light, dark) = themes(settings);
        ui.grid_cols(3).w_fill().gap(8).children(|ui| {
            for (mode, label) in [
                (ThemeMode::System, tr(lang, "跟随系统", "System")),
                (ThemeMode::Light, tr(lang, "浅色", "Light")),
                (ThemeMode::Dark, tr(lang, "深色", "Dark")),
            ] {
                let t = ui.theme();
                let selected = settings.theme_mode == mode;
                let (radio, card) = ui
                    .column()
                    .w_fill()
                    .min_w(0)
                    .p(6)
                    .gap(5)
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
                            .h(52)
                            .gap(2)
                            .rounded_sm()
                            .overflow_hidden()
                            .children(|ui| {
                                if mode != ThemeMode::Dark {
                                    palette_preview(ui, &light);
                                }
                                if mode != ThemeMode::Light {
                                    palette_preview(ui, &dark);
                                }
                            });
                        ui.radio(&mut settings.theme_mode, mode, label).response()
                    });
                if card.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if card.clicked() {
                    settings.theme_mode = mode;
                    ui.focus(&radio);
                }
            }
        });
    });
    divider(ui);

    let name = tr(lang, "自定义强调色", "Custom accent");
    let mut custom_color = Color::hex(
        settings
            .custom_accent
            .unwrap_or(theme_presets::preset(settings.theme_preset).accent_light),
    );
    let mut custom_value = settings.custom_accent;
    let custom_changed = setting_row(
        ui,
        name,
        tr(
            lang,
            "覆盖当前主题的强调色，用于按钮和选中状态。",
            "Override the theme accent used for buttons and selections.",
        ),
        |ui| {
            ui.row().gap(8).items_center().children(|ui| {
                let mut changed = ui
                    .color_picker(&mut custom_color)
                    .presets(&swatches)
                    .changed();
                if changed {
                    custom_value = Some(color_hex(custom_color));
                }
                if settings.custom_accent.is_some()
                    && ui
                        .button(tr(lang, "清除", "Clear"))
                        .small()
                        .outline()
                        .clicked()
                {
                    custom_value = None;
                    changed = true;
                }
                changed
            })
        },
    );
    if custom_changed {
        settings.custom_accent = custom_value;
    }

    let name = tr(lang, "界面字号", "Interface font size");
    let mut font_size = f64::from(settings.font_size);
    let font_changed = setting_row(
        ui,
        name,
        tr(
            lang,
            "调整全局文字与控件高度。",
            "Scale text and control heights across the interface.",
        ),
        |ui| {
            ui.row().gap(10).items_center().children(|ui| {
                let changed = ui
                    .slider(&mut font_size, 10.0..=20.0)
                    .w(142)
                    .step(1.0)
                    .aria_label(name)
                    .changed();
                ui.text(format!("{font_size:.0} px"))
                    .w(48)
                    .text_sm()
                    .mono()
                    .muted();
                changed
            })
        },
    );
    if font_changed {
        settings.font_size = font_size.round() as u32;
    }

    let name = tr(lang, "圆角", "Corner radius");
    let mut radius = f64::from(settings.radius);
    let radius_changed = setting_row(
        ui,
        name,
        tr(
            lang,
            "调整卡片和控件的圆角。",
            "Adjust the corners of cards and controls.",
        ),
        |ui| {
            ui.row().gap(10).items_center().children(|ui| {
                let changed = ui
                    .slider(&mut radius, 4.0..=16.0)
                    .w(142)
                    .step(1.0)
                    .aria_label(name)
                    .changed();
                ui.text(format!("{radius:.0} px"))
                    .w(42)
                    .text_sm()
                    .mono()
                    .muted();
                changed
            })
        },
    );
    if radius_changed {
        settings.radius = radius.round() as u32;
    }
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
    settings.theme_mode != previous
        || settings.theme_preset != previous_preset
        || custom_changed
        || font_changed
        || radius_changed
        || compact_changed
        || animations_changed
}

/// 用预设配色渲染的迷你预览：左侧导航条 + 右侧卡片，明暗各一张。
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

fn palette_preview(ui: &mut Ui<'_>, t: &Theme) {
    ui.row()
        .fill()
        .min_w(0)
        .bg(chrome_color(t))
        .p(4)
        .gap(4)
        .children(|ui| {
            ui.column()
                .w(12)
                .gap(4)
                .items_center()
                .pt(3)
                .children(|ui| {
                    preview_bar(ui, 7.0, 7.0, t.accent);
                    preview_bar(ui, 9.0, 2.0, t.border_strong);
                    preview_bar(ui, 9.0, 2.0, t.border_strong);
                });
            ui.column()
                .fill()
                .min_w(0)
                .p(6)
                .gap(4)
                .rounded(4)
                .bg(t.background)
                .border(1, t.border)
                .children(|ui| {
                    preview_bar(ui, 24.0, 3.0, t.foreground);
                    ui.column()
                        .w_fill()
                        .h(11)
                        .rounded(3)
                        .bg(t.muted)
                        .border(1, t.border)
                        .children(|_| {});
                    preview_bar(ui, 20.0, 5.0, t.accent);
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

fn language(ui: &mut Ui<'_>, settings: &mut Settings, lang: Lang) -> bool {
    let name = tr(lang, "界面语言", "Interface language");
    setting_row(
        ui,
        name,
        tr(lang, "切换后立即生效。", "Changes take effect immediately."),
        |ui| {
            ui.select(
                &mut settings.lang,
                &[(Lang::Zh, "简体中文"), (Lang::En, "English")],
            )
            .aria_label(name)
            .w(160)
            .changed()
        },
    )
}

fn workflow(ui: &mut Ui<'_>, settings: &mut Settings, lang: Lang) -> bool {
    let auto_start = switch_row(
        ui,
        &mut settings.auto_start,
        tr(lang, "入队后自动开始", "Start tasks when added"),
        tr(
            lang,
            "关闭后，新建任务会停在等待状态。",
            "When off, new tasks wait in the queue.",
        ),
    );
    let show_products = switch_row(
        ui,
        &mut settings.show_products,
        tr(lang, "在工作区显示产物", "Show outputs in the workspace"),
        tr(
            lang,
            "在文件列表中显示 result/ 下的产物。",
            "Include files under result/ in the file list.",
        ),
    );
    auto_start || show_products
}

fn about(ui: &mut Ui<'_>, settings: &mut Settings, lang: Lang) -> bool {
    let t = ui.theme();
    ui.row()
        .w_fill()
        .gap(10)
        .py(12)
        .items_center()
        .children(|ui| {
            icon_tile(ui, IconName::Film, t.accent, 38.0);
            ui.column().gap(3).children(|ui| {
                ui.text(concat!("Batcher ", env!("CARGO_PKG_VERSION")))
                    .font_semibold();
                ui.text(tr(
                    lang,
                    "批量转码、字幕封装和媒体轨道提取",
                    "Batch transcoding, subtitle muxing and track extraction",
                ))
                .text_sm()
                .muted();
            });
        });
    divider(ui);
    let reset = setting_row(
        ui,
        tr(lang, "恢复默认设置", "Reset preferences"),
        tr(
            lang,
            "重置外观、语言与工作流偏好。",
            "Reset appearance, language and workflow preferences.",
        ),
        |ui| {
            ui.button(tr(lang, "恢复默认", "Reset to defaults"))
                .icon(IconName::RotateCcw)
                .outline()
                .small()
                .clicked()
        },
    );
    if reset {
        *settings = Settings::default();
    }
    reset
}

fn switch_row(ui: &mut Ui<'_>, value: &mut bool, label: &str, description: &str) -> bool {
    setting_row(ui, label, description, |ui| {
        ui.switch(value, "")
            .min_w(42)
            .min_h(30)
            .aria_label(label)
            .changed()
    })
}

fn setting_row<'a>(
    ui: &mut Ui<'a>,
    label: &str,
    description: &str,
    control: impl FnOnce(&mut Ui<'a>) -> bool,
) -> bool {
    let changed = ui
        .row()
        .w_fill()
        .gap(16)
        .py(10)
        .min_h(56)
        .items_center()
        .children(|ui| {
            ui.column().w_fill().min_w(0).gap(3).children(|ui| {
                ui.text(label).font_medium();
                ui.text(description).text_sm().muted().w_fill();
            });
            control(ui)
        });
    divider(ui);
    changed
}

pub(crate) fn shortcut_list(ui: &mut Ui<'_>, lang: Lang) {
    section_label(ui, tr(lang, "通用", "GENERAL"));
    for (zh, en, shortcut) in [
        ("新建任务", "New task", Shortcut::command('n')),
        ("提取任务", "Extract task", Shortcut::command('e')),
        ("刷新数据", "Refresh", Shortcut::command('r')),
        ("打开快捷键帮助", "Open shortcuts", Shortcut::command('/')),
        (
            "切换浅色 / 深色主题",
            "Toggle light / dark theme",
            Shortcut::command('l').shift(),
        ),
    ] {
        shortcut_row(ui, tr(lang, zh, en), shortcut);
    }
    ui.column()
        .w_fill()
        .pt(10)
        .children(|ui| section_label(ui, tr(lang, "页面", "PAGES")));
    for (zh, en, shortcut) in [
        ("任务队列", "Task Queue", Shortcut::command('1')),
        ("文件工作区", "File Workspace", Shortcut::command('2')),
        ("转码预设", "Transcode Presets", Shortcut::command('3')),
        ("设置", "Settings", Shortcut::command('4')),
        ("打开设置", "Open settings", Shortcut::command(',')),
    ] {
        shortcut_row(ui, tr(lang, zh, en), shortcut);
    }
    shortcut_row(
        ui,
        tr(lang, "关闭弹窗 / 取消", "Close dialog / cancel"),
        "Esc",
    );
}

fn shortcut_row(ui: &mut Ui<'_>, label: &str, key: impl std::fmt::Display) {
    ui.row()
        .w_fill()
        .gap(8)
        .items_center()
        .justify_between()
        .py(4)
        .children(|ui| {
            ui.text(label).text_sm();
            ui.kbd(key);
        });
    divider(ui);
}
