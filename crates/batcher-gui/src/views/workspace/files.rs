use super::tree::{TreeRow, build_tree, flatten_tree, lazy_tree_rows};
use crate::components::{divider, icon_tile, pill};
use crate::i18n::{Lang, tr};
use crate::model::FileEntry;
use crate::settings::selected_fill;
use crate::tf;
use batcher_core::media::{DirListing, MediaInfo, format_size};
use cpui::{Align, Color, CursorIcon, IconName, Style, Theme, Ui};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// 每级目录的缩进宽度。
const INDENT: f32 = 16.0;
/// 树形内容的起始左边距。
const TREE_BASE: f32 = 12.0;
/// 折叠箭头块的边长；引导线对齐到它的中心。
const CHEVRON: f32 = 14.0;

/// 画树形层级引导线：每个祖先目录一条竖线，让嵌套层级一眼可辨。
///
/// 竖线贯穿整行高度，相邻行连起来就是一条完整的父级导轨。
fn tree_guides(ui: &mut Ui<'_>, depth: usize, color: Color) {
    for level in 0..depth {
        ui.container(
            Style::default()
                .absolute()
                .left(TREE_BASE + level as f32 * INDENT + CHEVRON / 2.0)
                .inset_y(0)
                .w(1)
                .bg(color),
        )
        .children(|_| {});
    }
}

/// 目录行里的折叠箭头：一个小圆角底块，比裸图标更有可点击感。
fn chevron_tile(ui: &mut Ui<'_>, open: bool, t: &Theme) {
    ui.container(
        Style::row()
            .w(CHEVRON)
            .h(CHEVRON)
            .items_center()
            .justify_center()
            .rounded(4)
            .bg(t.border.alpha(0.4)),
    )
    .children(|ui| {
        ui.icon(if open {
            IconName::ChevronDown
        } else {
            IconName::ChevronRight
        })
        .size(10)
        .text_color(t.muted_foreground);
    });
}

/// 单文件右键菜单里的操作。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FileAction {
    CreateTask,
    ExtractTask,
    Delete,
}

// 两栏共享工作区数据；列表只通过参数回传光标、勾选变更和右键操作。
#[expect(clippy::too_many_arguments)]
pub(super) fn files_panel(
    ui: &mut Ui<'_>,
    lang: Lang,
    workspace_dir: &Path,
    listings: &HashMap<PathBuf, DirListing>,
    files: &[FileEntry],
    probes: &std::collections::HashMap<std::path::PathBuf, MediaInfo>,
    query: &mut String,
    show_products: bool,
    expanded: &mut HashSet<PathBuf>,
    cursor_now: Option<usize>,
    cursor: &mut usize,
    toggles: &mut Vec<(usize, bool)>,
    expand_request: &mut Option<PathBuf>,
    enter_request: &mut Option<PathBuf>,
) -> Option<(usize, FileAction)> {
    let t = ui.theme();
    let q = query.trim().to_lowercase();
    let visible: Vec<usize> = files
        .iter()
        .enumerate()
        .filter(|(_, file)| {
            (show_products || !file.product)
                && (q.is_empty() || file.name.to_lowercase().contains(&q))
        })
        .map(|(i, _)| i)
        .collect();
    if !visible.contains(cursor)
        && let Some(&first) = visible.first()
    {
        *cursor = first;
    }
    let mut clicked_cursor = None;
    let mut menu_action: Option<(usize, FileAction)> = None;
    let mut rows = Vec::new();
    if q.is_empty() {
        lazy_tree_rows(
            workspace_dir,
            listings,
            expanded,
            files,
            show_products,
            &mut rows,
        );
    } else {
        let tree = build_tree(files, &visible, workspace_dir);
        flatten_tree(&tree, 0, &HashSet::new(), true, &mut rows);
    }

    ui.column()
        .w_fill()
        .h_fill()
        .px(14)
        .py(12)
        .gap(10)
        .children(|ui| {
            ui.row().w_fill().gap(9).items_center().children(|ui| {
                icon_tile(ui, IconName::FolderOpen, t.accent, 26.0);
                ui.column().gap(1).children(|ui| {
                    ui.text(tr(lang, "视频文件", "Video files"))
                        .text_sm()
                        .font_semibold();
                    ui.text(tr(lang, "按目录分组浏览", "Grouped by folder"))
                        .text_sm()
                        .muted();
                });
                let shown_count = visible.len();
                ui.container(
                    Style::row()
                        .px(6)
                        .py(1)
                        .rounded(999)
                        .bg(t.muted),
                )
                .children(|ui| {
                    ui.text(tf!(lang, "{shown_count} 个", "{shown_count}"))
                        .text_sm()
                        .muted()
                        .mono();
                });
                ui.spacer();
                ui.text_input(query)
                    .placeholder(tr(lang, "筛选文件…", "Filter files…"))
                    .icon(IconName::Search)
                    .clearable()
                    .small()
                    .w(190.0);
            });

            let selectable: Vec<usize> = visible
                .iter()
                .copied()
                .filter(|&i| !files[i].product)
                .collect();
            let mut all = !selectable.is_empty() && selectable.iter().all(|&i| files[i].selected);
            let any = selectable.iter().any(|&i| files[i].selected);
            let mixed = any && !all;
            let selected_count = files.iter().filter(|f| f.selected && !f.product).count();
            ui.row().w_fill().gap(10).items_center().children(|ui| {
                if ui
                    .checkbox(&mut all, tr(lang, "全选", "Select all"))
                    .indeterminate(mixed)
                    .changed()
                {
                    for &i in &selectable {
                        toggles.push((i, all));
                    }
                }
                ui.text(tf!(
                    lang,
                    "已选 {selected_count} 个",
                    "{selected_count} selected"
                ))
                .text_sm()
                .muted();
                ui.spacer();
                ui.row().gap(5).items_center().children(|ui| {
                    ui.icon(IconName::Info).size(12).text_color(t.muted_foreground);
                    ui.text(tr(
                        lang,
                        "右键文件可操作",
                        "Right-click a file for actions",
                    ))
                    .text_sm()
                    .muted();
                });
            });

            ui.container(
                Style::column()
                    .fill()
                    .bg(t.surface)
                    .border(1, t.border)
                    .rounded(t.radius)
                    .overflow_hidden(),
            )
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .px(12)
                    .py(7)
                    .gap(10)
                    .items_center()
                    .bg(t.muted)
                    .children(|ui| {
                        ui.container(Style::default().w(24.0).h(16.0)).children(|_| {});
                        ui.container(Style::default().w(23.0).h(16.0)).children(|_| {});
                        ui.text(tr(lang, "名称 / 概要", "Name / Summary"))
                            .text_sm()
                            .muted()
                            .font_medium()
                            .w_fill();
                        ui.text(tr(lang, "大小", "Size"))
                            .text_sm()
                            .muted()
                            .font_medium()
                            .w(76.0)
                            .text_align(Align::End);
                    });
                divider(ui);
                if rows.is_empty() {
                    ui.column()
                        .w_fill()
                        .fill()
                        .justify_center()
                        .items_center()
                        .p(24)
                        .children(|ui| {
                            ui.empty(tr(lang, "没有视频文件", "No video files"))
                                .icon(IconName::FileVideo)
                                .description(tr(
                                    lang,
                                    "这个目录里没有可识别的视频；换个工作区目录或重新扫描",
                                    "No recognizable videos here; change the workspace folder or rescan",
                                ));
                        });
                } else {
                    ui.list(rows.len())
                        .estimated_row_height(42.0)
                        .fill()
                        .show(|ui, pos| {
                            let Some(row) = rows.get(pos) else {
                                return;
                            };
                            let last = pos + 1 == rows.len();
                            ui.column().w_fill().children(|ui| {
                                match row {
                                    TreeRow::Dir {
                                        path,
                                        name,
                                        depth,
                                        open,
                                        count,
                                    } => {
                                        let ((), response) = ui
                                            .container(
                                                Style::row()
                                                    .w_fill()
                                                    .pl(TREE_BASE + *depth as f32 * INDENT)
                                                    .pr(14)
                                                    .py(6)
                                                    .gap(7)
                                                    .items_center()
                                                    .bg(t.muted.alpha(0.45)),
                                            )
                                            .hover(|s| s.bg(t.muted))
                                            .children_with_response(|ui| {
                                                tree_guides(ui, *depth, t.border.alpha(0.7));
                                                chevron_tile(ui, *open, &t);
                                                ui.icon(if *open {
                                                    IconName::FolderOpen
                                                } else {
                                                    IconName::Folder
                                                })
                                                .size(15)
                                                .text_color(t.accent);
                                                ui.text(name.as_str())
                                                    .text_sm()
                                                    .font_semibold()
                                                    .w_fill()
                                                    .truncate();
                                                let count = count
                                                    .map(|count| count.to_string())
                                                    .unwrap_or_else(|| "…".into());
                                                ui.container(
                                                    Style::row()
                                                        .px(7)
                                                        .py(1)
                                                        .rounded(999)
                                                        .bg(t.border.alpha(0.45)),
                                                )
                                                .children(|ui| {
                                                    ui.text(count)
                                                        .text_sm()
                                                        .muted()
                                                        .mono();
                                                });
                                            });
                                        if response.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                            ui.tooltip(
                                                &response,
                                                tr(
                                                    lang,
                                                    "单击展开/折叠，双击进入该目录",
                                                    "Click to expand/collapse, double-click to enter",
                                                ),
                                            );
                                        }
                                        if response.double_clicked() {
                                            // 双击进入该目录：切换工作区根目录。
                                            *enter_request = Some(path.clone());
                                        } else if response.clicked() && q.is_empty() {
                                            if !expanded.remove(path) {
                                                expanded.insert(path.clone());
                                                *expand_request = Some(path.clone());
                                            }
                                        }
                                    }
                                    TreeRow::File { index: idx, depth } => {
                                        let file = &files[*idx];
                                        let is_cursor = Some(*idx) == cursor_now;
                                        let product_label = tr(lang, "产物", "Output");
                                        let summary = probes
                                            .get(&file.path)
                                            .map(|info| info.summary())
                                            .unwrap_or_else(|| {
                                                tr(lang, "未探测", "Not probed").to_string()
                                            });
                                        let size = std::fs::metadata(&file.path)
                                            .ok()
                                            .map(|meta| format_size(Some(meta.len())))
                                            .unwrap_or_else(|| "—".into());
                                        let mut checked = file.selected;
                                        let row_bg = if is_cursor {
                                            selected_fill(&t)
                                        } else {
                                            t.surface
                                        };
                                        let ((), response) = ui
                                            .container(
                                                Style::row()
                                                    .w_fill()
                                                    .pl(TREE_BASE + *depth as f32 * INDENT + 8.0)
                                                    .pr(14)
                                                    .py(7)
                                                    .gap(10)
                                                    .items_center()
                                                    .bg(row_bg),
                                            )
                                            .hover(|s| {
                                                s.bg(if is_cursor {
                                                    t.accent.alpha(0.22)
                                                } else {
                                                    t.muted
                                                })
                                            })
                                            .children_with_response(|ui| {
                                                tree_guides(ui, *depth, t.border.alpha(0.7));
                                                if is_cursor {
                                                    // 选中行左侧的强调条，快速定位当前文件。
                                                    ui.container(
                                                        Style::default()
                                                            .absolute()
                                                            .left(0)
                                                            .inset_y(0)
                                                            .w(2)
                                                            .bg(t.accent),
                                                    )
                                                    .children(|_| {});
                                                }
                                                if file.product {
                                                    ui.container(
                                                        Style::default().w(24.0).h(16.0),
                                                    )
                                                    .children(|_| {});
                                                } else {
                                                    ui.container(
                                                        Style::default().w(24.0).items_center(),
                                                    )
                                                    .children(|ui| {
                                                        if ui
                                                            .checkbox(&mut checked, "")
                                                            .changed()
                                                        {
                                                            toggles.push((*idx, checked));
                                                        }
                                                    });
                                                }
                                                icon_tile(
                                                    ui,
                                                    file.kind.icon(),
                                                    file.kind.color(&t),
                                                    24.0,
                                                );
                                                ui.column().w_fill().min_w(0).gap(2).children(|ui| {
                                                    ui.row()
                                                        .w_fill()
                                                        .gap(6)
                                                        .items_center()
                                                        .children(|ui| {
                                                            ui.text(file.name.as_str())
                                                                .text_sm()
                                                                .font_medium()
                                                                .w_fill()
                                                                .truncate()
                                                                .tooltip(
                                                                    file.path
                                                                        .to_string_lossy()
                                                                        .into_owned(),
                                                                );
                                                            if file.product {
                                                                pill(ui, product_label, t.success);
                                                            }
                                                        });
                                                    ui.text(summary.as_str())
                                                        .text_sm()
                                                        .muted()
                                                        .w_fill()
                                                        .truncate();
                                                });
                                                ui.text(size.as_str())
                                                    .text_sm()
                                                    .muted()
                                                    .mono()
                                                    .w(76.0)
                                                    .text_align(Align::End);
                                            });
                                        if response.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if response.clicked() {
                                            clicked_cursor = Some(*idx);
                                        }
                                        // 自定义右键菜单：创建任务 / 提取任务 / 删除。
                                        let usable = !file.product;
                                        if let Some(Some(action)) =
                                            ui.context_menu(&response).children(|ui| {
                                                let mut chosen = None;
                                                if ui
                                                    .menu_item(tr(lang, "创建任务", "Create Task"))
                                                    .icon(IconName::Plus)
                                                    .disabled(!usable)
                                                    .clicked()
                                                {
                                                    chosen = Some(FileAction::CreateTask);
                                                }
                                                if ui
                                                    .menu_item(tr(
                                                        lang,
                                                        "提取任务",
                                                        "Extract Task",
                                                    ))
                                                    .icon(IconName::Scissors)
                                                    .disabled(!usable)
                                                    .clicked()
                                                {
                                                    chosen = Some(FileAction::ExtractTask);
                                                }
                                                ui.menu_separator();
                                                if ui
                                                    .menu_item(tr(lang, "删除", "Delete"))
                                                    .icon(IconName::Trash)
                                                    .danger()
                                                    .clicked()
                                                {
                                                    chosen = Some(FileAction::Delete);
                                                }
                                                chosen
                                            })
                                        {
                                            menu_action = Some((*idx, action));
                                        }
                                    }
                                }
                                if !last {
                                    ui.container(
                                        Style::default()
                                            .w_fill()
                                            .h(1)
                                            .bg(t.border.alpha(0.55)),
                                    )
                                    .children(|_| {});
                                }
                            });
                        });
                }
            });
        });
    if let Some(idx) = clicked_cursor {
        *cursor = idx;
    }
    if let Some((idx, _)) = menu_action {
        *cursor = idx;
    }
    menu_action
}
