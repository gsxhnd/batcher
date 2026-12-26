use crate::components::{divider, icon_tile};
use crate::i18n::{Lang, tr};
use cpui::{IconName, Shortcut, Style, Ui};

pub(crate) fn shortcut_list(ui: &mut Ui<'_>, lang: Lang) {
    let key = |shortcut: Shortcut| shortcut.to_string();
    ui.column().w_fill().gap(14).children(|ui| {
        shortcut_group(
            ui,
            IconName::Sparkle,
            tr(lang, "通用", "GENERAL"),
            &[
                (
                    IconName::FilePlus,
                    tr(lang, "新建任务", "New task"),
                    key(Shortcut::command('n')),
                ),
                (
                    IconName::Download,
                    tr(lang, "提取任务", "Extract task"),
                    key(Shortcut::command('e')),
                ),
                (
                    IconName::Edit,
                    tr(lang, "编辑工作区路径", "Edit workspace path"),
                    key(Shortcut::command('l')),
                ),
                (
                    IconName::Refresh,
                    tr(lang, "刷新数据", "Refresh"),
                    key(Shortcut::command('r')),
                ),
                (
                    IconName::Keyboard,
                    tr(lang, "打开快捷键帮助", "Open shortcuts"),
                    key(Shortcut::command('/')),
                ),
                (
                    IconName::Palette,
                    tr(lang, "切换浅色 / 深色主题", "Toggle light / dark theme"),
                    key(Shortcut::command('l').shift()),
                ),
            ],
        );
        shortcut_group(
            ui,
            IconName::Layers,
            tr(lang, "页面", "PAGES"),
            &[
                (
                    IconName::Checklist,
                    tr(lang, "任务队列", "Task Queue"),
                    key(Shortcut::command('1')),
                ),
                (
                    IconName::FolderOpen,
                    tr(lang, "文件工作区", "File Workspace"),
                    key(Shortcut::command('2')),
                ),
                (
                    IconName::Settings,
                    tr(lang, "转码预设", "Transcode Presets"),
                    key(Shortcut::command('3')),
                ),
                (
                    IconName::Gear,
                    tr(lang, "设置", "Settings"),
                    key(Shortcut::command('4')),
                ),
                (
                    IconName::FileConfig,
                    tr(lang, "打开设置", "Open settings"),
                    key(Shortcut::command(',')),
                ),
                (
                    IconName::Close,
                    tr(lang, "关闭弹窗 / 取消", "Close dialog / cancel"),
                    "Esc".to_string(),
                ),
            ],
        );
    });
}

/// 一组快捷键：带图标的小标题 + 容纳各条目的卡片。
fn shortcut_group(ui: &mut Ui<'_>, icon: IconName, title: &str, rows: &[(IconName, &str, String)]) {
    let t = ui.theme();
    ui.column().w_fill().gap(8).children(|ui| {
        ui.row().w_fill().gap(7).items_center().children(|ui| {
            ui.icon(icon).size(13).text_color(t.accent);
            ui.text(title).font_semibold().text_sm();
        });
        ui.column()
            .w_fill()
            .rounded(t.radius)
            .bg(t.surface)
            .border(1, t.border)
            .px(10)
            .py(2)
            .children(|ui| {
                for (index, (item_icon, label, key)) in rows.iter().enumerate() {
                    if index > 0 {
                        divider(ui);
                    }
                    shortcut_row(ui, *item_icon, label, key);
                }
            });
    });
}

/// 单条快捷键：柔和图标块 + 名称 + 键帽。
fn shortcut_row(ui: &mut Ui<'_>, icon: IconName, label: &str, key: &str) {
    let t = ui.theme();
    ui.row()
        .w_fill()
        .gap(10)
        .items_center()
        .py(7)
        .justify_between()
        .children(|ui| {
            ui.row().gap(10).items_center().children(|ui| {
                icon_tile(ui, icon, t.accent, 26.0);
                ui.text(label).text_sm();
            });
            let cap = t.font_size_sm + 9.0;
            ui.container(
                Style::row()
                    .h(cap)
                    .min_w(cap)
                    .px(6)
                    .center()
                    .bg(t.muted)
                    .border(1, t.border_strong)
                    .rounded(t.radius_sm),
            )
            .children(|ui| {
                ui.text(key)
                    .text_sm()
                    .font_medium()
                    .text_color(t.muted_foreground);
            });
        });
}
