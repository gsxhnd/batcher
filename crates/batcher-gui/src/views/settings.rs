use cpui::{CursorIcon, IconName, Scrollbar, Shortcut, Style, Theme, Ui};

use crate::app::Shell;
use crate::components::{divider, icon_tile, nav_item, section_label};
use crate::i18n::{Lang, tr};
use crate::settings::{
    ACCENTS, Settings, ThemeMode, accent_name, chrome_color, selected_fill, themes,
};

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

fn appearance(ui: &mut Ui<'_>, settings: &mut Settings, lang: Lang) -> bool {
    let previous = settings.theme_mode;
    ui.column().w_fill().pb(12).gap(8).children(|ui| {
        ui.text(tr(lang, "主题", "Color theme")).font_medium();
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
                            .h(58)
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

    let name = tr(lang, "强调色", "Accent color");
    let accents = std::array::from_fn::<_, { ACCENTS.len() }, _>(|i| (i, accent_name(lang, i)));
    let accent_changed = setting_row(
        ui,
        name,
        tr(
            lang,
            "用于按钮和选中状态。",
            "Used for buttons and selections.",
        ),
        |ui| {
            ui.select(&mut settings.accent, &accents)
                .w(160)
                .aria_label(name)
                .changed()
        },
    );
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
    settings.theme_mode != previous || accent_changed || radius_changed || compact_changed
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
