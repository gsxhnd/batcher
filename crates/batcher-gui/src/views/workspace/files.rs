use super::tree::{TreeRow, build_tree, flatten_tree};
use crate::components::{divider, icon_tile, pill};
use crate::i18n::{Lang, tr};
use crate::model::FileEntry;
use crate::settings::selected_fill;
use crate::tf;
use batcher_core::media::{MediaInfo, format_size};
use cpui::{Align, CursorIcon, IconName, Style, Ui};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

// 两栏共享工作区数据；列表只通过参数回传光标和勾选变更。
#[expect(clippy::too_many_arguments)]
pub(super) fn files_panel(
    ui: &mut Ui<'_>,
    lang: Lang,
    workspace_dir: &Path,
    files: &[FileEntry],
    probes: &std::collections::HashMap<std::path::PathBuf, MediaInfo>,
    query: &mut String,
    show_products: bool,
    collapsed: &mut HashSet<PathBuf>,
    cursor_now: Option<usize>,
    cursor: &mut usize,
    toggles: &mut Vec<(usize, bool)>,
) {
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
    let tree = build_tree(files, &visible, workspace_dir);
    let mut rows = Vec::new();
    flatten_tree(&tree, 0, collapsed, !q.is_empty(), &mut rows);

    ui.column()
        .w_fill()
        .h_fill()
        .px(12)
        .py(10)
        .gap(7)
        .children(|ui| {
            ui.row().w_fill().gap(10).items_center().children(|ui| {
                ui.icon(IconName::FolderOpen)
                    .size(16)
                    .text_color(t.muted_foreground);
                ui.text(tr(lang, "视频文件", "Video files"))
                    .text_sm()
                    .font_medium()
                    .w_fill();
                ui.text_input(query)
                    .placeholder(tr(lang, "筛选文件…", "Filter files…"))
                    .icon(IconName::Search)
                    .clearable()
                    .small()
                    .w(180.0);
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
            let shown_count = visible.len();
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
                    "已选 {selected_count} 个文件",
                    "{selected_count} selected"
                ))
                .text_sm()
                .muted();
                ui.text(tf!(lang, "· 共 {shown_count} 个", "· {shown_count} total"))
                    .text_sm()
                    .muted();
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
                    .py(6)
                    .gap(10)
                    .items_center()
                    .bg(t.muted)
                    .children(|ui| {
                        ui.container(Style::default().w(24.0).h(16.0))
                            .children(|_| {});
                        ui.container(Style::default().w(26.0).h(1.0))
                            .children(|_| {});
                        ui.text(tr(lang, "名称 / 概要", "Name / Summary"))
                            .text_sm()
                            .muted()
                            .font_medium()
                            .w_fill();
                        ui.text(tr(lang, "大小", "Size"))
                            .text_sm()
                            .muted()
                            .font_medium()
                            .w(72.0)
                            .text_align(Align::End);
                    });
                divider(ui);
                if rows.is_empty() {
                    ui.column().w_fill().p(24).items_center().children(|ui| {
                        ui.empty(tr(lang, "没有视频文件", "No video files"))
                            .description(tr(
                                lang,
                                "这个目录里没有可识别的视频；换个工作区目录或重新扫描",
                                "No recognizable videos here; change the workspace folder or rescan",
                            ));
                    });
                } else {
                    ui.scroll().fill().children(|ui| {
                        let last = rows.len().saturating_sub(1);
                        for (pos, row) in rows.iter().enumerate() {
                            match row {
                                TreeRow::Dir {
                                    path,
                                    name,
                                    depth,
                                    open,
                                    count,
                                } => {
                                    ui.key(format!("dir-{}", path.display()), |ui| {
                                        let ((), response) = ui
                                            .container(
                                                Style::row()
                                                    .w_fill()
                                                    .pl(12.0 + *depth as f32 * 15.0)
                                                    .pr(12)
                                                    .py(5)
                                                    .gap(6)
                                                    .items_center()
                                                    .bg(t.surface),
                                            )
                                            .hover(|s| s.bg(t.muted))
                                            .children_with_response(|ui| {
                                                ui.icon(if *open {
                                                    IconName::ChevronDown
                                                } else {
                                                    IconName::ChevronRight
                                                })
                                                .size(12)
                                                .text_color(t.muted_foreground);
                                                ui.icon(if *open {
                                                    IconName::FolderOpen
                                                } else {
                                                    IconName::Folder
                                                })
                                                .size(15)
                                                .text_color(t.accent);
                                                ui.text(name.as_str())
                                                    .text_sm()
                                                    .font_medium()
                                                    .w_fill()
                                                    .truncate();
                                                ui.text(format!("{count}"))
                                                    .text_sm()
                                                    .muted()
                                                    .mono();
                                            });
                                        if response.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if response.clicked()
                                            && !collapsed.remove(path) {
                                                collapsed.insert(path.clone());
                                            }
                                    });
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
                                    ui.key(format!("file-{idx}"), |ui| {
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
                                                    .pl(12.0 + *depth as f32 * 15.0 + 8.0)
                                                    .pr(12)
                                                    .py(6)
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
                                                if file.product {
                                                    ui.container(
                                                        Style::default().w(24.0).h(16.0),
                                                    )
                                                    .children(|_| {});
                                                } else if ui.checkbox(&mut checked, "").changed()
                                                {
                                                    toggles.push((*idx, checked));
                                                }
                                                icon_tile(
                                                    ui,
                                                    file.kind.icon(),
                                                    file.kind.color(&t),
                                                    23.0,
                                                );
                                                ui.column().w_fill().gap(2).children(|ui| {
                                                    ui.row()
                                                        .w_fill()
                                                        .gap(6)
                                                        .items_center()
                                                        .children(|ui| {
                                                            ui.text(file.name.as_str())
                                                                .text_sm()
                                                                .font_medium()
                                                                .w_fill()
                                                                .truncate();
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
                                                    .w(72.0)
                                                    .text_align(Align::End);
                                            });
                                        if response.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if response.clicked() {
                                            clicked_cursor = Some(*idx);
                                        }
                                    });
                                }
                            }
                            if pos < last {
                                divider(ui);
                            }
                        }
                    });
                }
            });
        });
    if let Some(idx) = clicked_cursor {
        *cursor = idx;
    }
}
