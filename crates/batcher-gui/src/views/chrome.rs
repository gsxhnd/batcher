use batcher_core::model::Status;
use cpui::{IconName, Ui};

use crate::app::Shell;
use crate::components::{ghost_icon, mini_progress, nav_item};
use crate::i18n::{Lang, tr};
use crate::model::Page;
use crate::settings::{ThemeMode, chrome_color};
use crate::tf;

const PANE_GUTTER: f32 = 8.0;
const PANE_BORDER: f32 = 1.0;

fn toolbar_height(ui: &Ui<'_>) -> f32 {
    48.0_f32
        .max(ui.title_bar_insets().height)
        .max(ui.theme().control_height_sm + 12.0)
}

pub(super) fn footer_height(ui: &Ui<'_>) -> f32 {
    32.0_f32.max(ui.theme().control_height_sm + 8.0)
}

/// 主内容卡片与窗口四边留出相同的间距，四角使用统一圆角。
pub(super) fn content_pane<'a>(ui: &mut Ui<'a>, body: impl FnOnce(&mut Ui<'a>)) {
    let t = ui.theme();
    let radius = t.radius_lg.min(10.0);
    ui.column().fill().min_h(0).p(PANE_GUTTER).children(|ui| {
        ui.column()
            .fill()
            .min_w(0)
            .min_h(0)
            .p(PANE_BORDER)
            .bg(t.border)
            .rounded(radius)
            .overflow_hidden()
            .children(|ui| {
                ui.column()
                    .fill()
                    .min_w(0)
                    .min_h(0)
                    .bg(t.background)
                    .rounded(radius - PANE_BORDER)
                    .overflow_hidden()
                    .children(body);
            });
    });
}
pub(super) fn toolbar<'a>(ui: &mut Ui<'a>, lang: Lang, content: impl FnOnce(&mut Ui<'a>)) {
    let height = toolbar_height(ui);
    ui.row()
        .w_fill()
        .h(height)
        .min_h(height)
        .px(12)
        .gap(6)
        .items_center()
        .drag_window()
        .children(|ui| {
            content(ui);
            window_controls(ui, lang);
        });
}

impl Shell {
    pub(crate) fn open_settings(&mut self) {
        if self.page != Page::Settings {
            self.previous_page = self.page;
            self.page = Page::Settings;
        }
    }

    pub(super) fn sidebar_width(&self, ui: &Ui<'_>) -> f32 {
        (if ui.window_size().0 < 1100.0 {
            140.0_f32
        } else {
            152.0_f32
        })
        .max(ui.title_bar_insets().left + 8.0)
        .max(ui.theme().font_size * 11.5)
    }

    pub(super) fn content_width(&self, ui: &Ui<'_>) -> f32 {
        ui.window_size().0 - self.sidebar_width(ui) - 2.0 * (PANE_GUTTER + PANE_BORDER)
    }

    pub(crate) fn render_window(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let sidebar_width = self.sidebar_width(ui);
        let height = toolbar_height(ui);
        let footer_height = footer_height(ui);
        ui.row().fill().bg(chrome_color(&t)).children(|ui| {
            ui.column()
                .w(sidebar_width)
                .h_fill()
                .pb(PANE_GUTTER + PANE_BORDER)
                .children(|ui| {
                    // 红绿灯与工具栏共用高度，侧栏以留白区分窗口控制和导航。
                    ui.row()
                        .w_fill()
                        .h(height)
                        .min_h(height)
                        .drag_window()
                        .children(|_| {});
                    let in_settings = self.page == Page::Settings;
                    ui.column().fill().px(8).pt(7).children(|ui| {
                        if in_settings {
                            self.settings_sidebar(ui);
                        } else {
                            self.sidebar(ui);
                        }
                    });
                    if !in_settings {
                        ui.row()
                            .w_fill()
                            .h(footer_height)
                            .min_h(footer_height)
                            .px(8)
                            .items_center()
                            .gap(4)
                            .children(|ui| self.sidebar_footer(ui));
                    }
                });
            ui.column()
                .fill()
                .min_w(0)
                .min_h(0)
                .children(|ui| match self.page {
                    Page::Queue => self.queue_page(ui),
                    Page::Workspace => self.workspace_page(ui),
                    Page::Presets => self.presets_page(ui),
                    Page::Settings => self.settings_page(ui),
                });
        });
    }
    fn sidebar(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let lang = self.settings.lang;
        let failed = self
            .engine
            .tasks
            .iter()
            .filter(|task| task.status == Status::Failed)
            .count();
        let mut selected = self.page;
        ui.column().w_fill().gap(3).children(|ui| {
            for (page, icon, label, badge) in [
                (
                    Page::Workspace,
                    IconName::FolderOpen,
                    tr(lang, "文件工作区", "Workspace"),
                    None,
                ),
                (
                    Page::Queue,
                    IconName::ListTree,
                    tr(lang, "任务队列", "Task Queue"),
                    (failed > 0).then_some(failed),
                ),
                (
                    Page::Presets,
                    IconName::Settings,
                    tr(lang, "转码预设", "Presets"),
                    None,
                ),
            ] {
                nav_item(ui, &mut selected, page, label, icon, badge);
            }
        });
        self.page = selected;
        ui.column().fill().children(|_| {});
        let mut running = self
            .engine
            .tasks
            .iter()
            .filter(|task| task.status == Status::Running);
        if let Some(task) = running.next() {
            let progress = task.progress();
            let count = 1 + running.count();
            let label = if count == 1 {
                tf!(lang, "执行中 {:.0}%", "Running {:.0}%", progress * 100.0)
            } else {
                tf!(lang, "{count} 个任务执行中", "{count} running")
            };
            if ui
                .button(label)
                .icon(IconName::Loader)
                .small()
                .ghost()
                .w_fill()
                .tooltip(task.title.as_str())
                .clicked()
            {
                if let Some(index) = self.engine.tasks.iter().position(|item| item.id == task.id) {
                    self.selected_task = index;
                }
                self.queue_query.clear();
                self.queue_filter = 0;
                self.page = Page::Queue;
            }
            if count == 1 {
                ui.column().px(6).pb(8).children(|ui| {
                    mini_progress(ui, progress, t.accent, (t.font_size * 8.0).min(114.0));
                });
            }
        }
    }

    fn sidebar_footer(&mut self, ui: &mut Ui<'_>) {
        let lang = self.settings.lang;
        if ui
            .button(tr(lang, "设置", "Settings"))
            .icon(IconName::Gear)
            .small()
            .ghost()
            .clicked()
        {
            self.open_settings();
        }
        ui.spacer();
        let dark = ui.theme().is_dark();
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
