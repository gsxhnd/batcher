use batcher_core::model::Status;
use cpui::{IconName, Ui};

use crate::app::{SHORTCUTS, Shell};
use crate::components::{divider, ghost_icon, icon_tile, nav_item};
use crate::i18n::{Lang, tr};
use crate::model::{Page, is_active};
use crate::settings::{ThemeMode, chrome_color};
use crate::tf;

const SIDEBAR_WIDTH: f32 = 176.0;

impl Page {
    fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Queue => tr(lang, "任务队列", "Task Queue"),
            Self::Workspace => tr(lang, "文件工作区", "File Workspace"),
            Self::Presets => tr(lang, "转码预设", "Transcode Presets"),
            Self::Settings => tr(lang, "设置", "Settings"),
        }
    }
}

impl Shell {
    pub(crate) fn open_settings(&mut self) {
        if self.page != Page::Settings {
            self.previous_page = self.page;
            self.page = Page::Settings;
        }
    }

    pub(crate) fn render_window(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        ui.column().fill().bg(chrome_color(&t)).children(|ui| {
            self.titlebar(ui);
            ui.row().fill().min_h(0).pr(8).pb(6).children(|ui| {
                ui.column()
                    .w(SIDEBAR_WIDTH)
                    .h_fill()
                    .px(8)
                    .pb(4)
                    .children(|ui| {
                        if self.page == Page::Settings {
                            self.settings_sidebar(ui);
                        } else {
                            self.sidebar(ui);
                        }
                    });
                ui.column()
                    .fill()
                    .min_w(0)
                    .bg(t.background)
                    .border(1, t.border)
                    .rounded(t.radius_lg)
                    .overflow_hidden()
                    .children(|ui| match self.page {
                        Page::Queue => self.queue_page(ui),
                        Page::Workspace => self.workspace_page(ui),
                        Page::Presets => self.presets_page(ui),
                        Page::Settings => self.settings_page(ui),
                    });
            });
            self.statusbar(ui);
        });
    }

    fn titlebar(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let lang = self.settings.lang;
        let insets = ui.title_bar_insets();
        let height = 36.0_f32.max(insets.height).max(t.control_height_sm + 8.0);
        ui.row()
            .w_fill()
            .h(height)
            .min_h(height)
            .pl(SIDEBAR_WIDTH.max(insets.left) + 14.0)
            .pr(insets.right.max(10.0))
            .gap(6)
            .items_center()
            .drag_window()
            .children(|ui| {
                let (parent, current) = if self.page == Page::Settings {
                    (
                        Page::Settings.label(lang),
                        self.settings_section.label(lang),
                    )
                } else {
                    ("Batcher", self.page.label(lang))
                };
                ui.text(parent).text_sm().muted();
                ui.icon(IconName::ChevronRight)
                    .size(12)
                    .text_color(t.muted_foreground);
                ui.text(current).text_sm().font_medium();
                ui.spacer();
                window_controls(ui, lang);
            });
    }

    fn sidebar(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let lang = self.settings.lang;
        ui.row()
            .w_fill()
            .px(6)
            .py(9)
            .gap(9)
            .items_center()
            .children(|ui| {
                icon_tile(ui, IconName::Film, t.accent, 30.0);
                ui.column().min_w(0).gap(1).children(|ui| {
                    ui.text("Batcher").text_size(17.0).font_semibold();
                    ui.text(tr(lang, "媒体工作台", "Media workbench"))
                        .text_sm()
                        .muted()
                        .truncate();
                });
            });
        let active = self
            .engine
            .tasks
            .iter()
            .filter(|task| is_active(task))
            .count();
        let selected = self
            .files
            .iter()
            .filter(|file| file.selected && !file.product)
            .count();
        let mut selected_page = self.page;
        ui.column().w_fill().pt(8).gap(2).children(|ui| {
            for (page, icon, badge) in [
                (
                    Page::Queue,
                    IconName::ListTree,
                    (active > 0).then_some(active),
                ),
                (
                    Page::Workspace,
                    IconName::FolderOpen,
                    (selected > 0).then_some(selected),
                ),
                (
                    Page::Presets,
                    IconName::Settings,
                    Some(self.engine.presets.len()),
                ),
            ] {
                nav_item(ui, &mut selected_page, page, page.label(lang), icon, badge);
            }
        });
        ui.spacer();
        divider(ui);
        ui.column().w_fill().pt(5).children(|ui| {
            nav_item(
                ui,
                &mut selected_page,
                Page::Settings,
                Page::Settings.label(lang),
                IconName::Gear,
                None,
            );
        });
        if selected_page == Page::Settings {
            self.open_settings();
        } else {
            self.page = selected_page;
        }
    }

    fn statusbar(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let lang = self.settings.lang;
        let running = self
            .engine
            .tasks
            .iter()
            .filter(|task| task.status == Status::Running)
            .count();
        let workspace = &self.engine.workspace_dir;
        let folder = workspace
            .file_name()
            .unwrap_or_else(|| workspace.as_os_str());
        ui.row()
            .w_fill()
            .h(32)
            .px(12)
            .gap(10)
            .items_center()
            .children(|ui| {
                ui.icon(IconName::FolderOpen)
                    .size(13)
                    .text_color(t.muted_foreground);
                ui.row().max_w(160).children(|ui| {
                    ui.text(folder.to_string_lossy())
                        .truncate()
                        .text_sm()
                        .muted()
                        .tooltip(workspace.to_string_lossy());
                });
                ui.text("·").text_sm().muted();
                let status = if running > 0 {
                    tf!(lang, "{running} 个任务执行中", "{running} running")
                } else {
                    tr(lang, "队列空闲", "Queue idle").into()
                };
                ui.icon(if running > 0 {
                    IconName::Loader
                } else {
                    IconName::Clock
                })
                .size(13)
                .text_color(if running > 0 {
                    t.accent
                } else {
                    t.muted_foreground
                });
                ui.text(status).text_sm().muted();
                ui.spacer();
                ui.text("SQLite")
                    .text_sm()
                    .muted()
                    .tooltip(self.engine.db_path().to_string_lossy());
                if ui
                    .button(if lang == Lang::Zh { "EN" } else { "中文" })
                    .small()
                    .ghost()
                    .tooltip(tr(lang, "Switch to English", "切换到中文"))
                    .clicked()
                {
                    self.settings.lang = lang.toggle();
                    self.settings_dirty = true;
                    ui.request_repaint();
                }
                let dark = t.is_dark();
                if ghost_icon(
                    ui,
                    if dark { IconName::Sun } else { IconName::Moon },
                    tr(lang, "切换浅色 / 深色主题", "Toggle light / dark theme"),
                ) {
                    self.settings.theme_mode = if dark {
                        ThemeMode::Light
                    } else {
                        ThemeMode::Dark
                    };
                    self.settings_dirty = true;
                    ui.request_repaint();
                }
                if ghost_icon(
                    ui,
                    IconName::Keyboard,
                    tr(lang, "键盘快捷键", "Keyboard shortcuts"),
                ) {
                    ui.open_dialog(SHORTCUTS);
                }
            });
    }
}

fn window_controls(ui: &mut Ui<'_>, lang: Lang) {
    if cfg!(target_os = "macos") {
        return;
    }
    if ghost_icon(
        ui,
        IconName::Minus,
        tr(lang, "最小化窗口", "Minimize window"),
    ) {
        ui.minimize_window();
    }
    let maximized = ui.window_maximized();
    let (icon, label) = if maximized {
        (
            IconName::WindowRestore,
            tr(lang, "还原窗口", "Restore window"),
        )
    } else {
        (
            IconName::WindowMaximize,
            tr(lang, "最大化窗口", "Maximize window"),
        )
    };
    if ui
        .button(label)
        .icon(icon)
        .small()
        .ghost()
        .icon_only()
        .tooltip(label)
        .maximize_button()
        .clicked()
    {
        ui.set_window_maximized(!maximized);
    }
    if ghost_icon(ui, IconName::Close, tr(lang, "关闭窗口", "Close window")) {
        ui.request_close();
    }
}
