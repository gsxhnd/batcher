use super::tree::{TreeRow, build_tree, flatten_tree, lazy_tree_rows};
use crate::components::divider;
use crate::i18n::{Lang, tr};
use crate::model::FileEntry;
use crate::settings::selected_fill;
use crate::tf;
use batcher_core::media::{DirListing, MediaInfo, format_size};
use cpui::{Align, IconName, Style, Ui};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const INDENT: f32 = 14.0;
const TABLE_PADDING: f32 = 14.0;
const COLUMN_GAP: f32 = 8.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FileAction {
    CreateTask,
    ExtractTask,
    Delete,
}

#[derive(Default)]
pub(super) struct FileEvents {
    pub cursor: Option<usize>,
    pub toggles: Vec<(usize, bool)>,
    pub expand: Option<PathBuf>,
    pub enter: Option<PathBuf>,
    pub tree_changed: bool,
    pub menu: Option<(usize, FileAction)>,
    pub visible: Vec<usize>,
    pub file_count: usize,
}

#[expect(clippy::too_many_arguments)]
pub(super) fn files_panel(
    ui: &mut Ui<'_>,
    lang: Lang,
    workspace_dir: &Path,
    listings: &HashMap<PathBuf, DirListing>,
    files: &[FileEntry],
    probes: &HashMap<PathBuf, MediaInfo>,
    query: &str,
    show_products: bool,
    expanded: &mut HashSet<PathBuf>,
    cursor: Option<usize>,
    pane_width: f32,
    compact: bool,
) -> FileEvents {
    let t = ui.theme();
    let mut events = FileEvents::default();
    let mut rows = Vec::new();
    if query.trim().is_empty() {
        lazy_tree_rows(
            workspace_dir,
            listings,
            expanded,
            files,
            show_products,
            &mut rows,
        );
    } else {
        let query = query.trim().to_lowercase();
        let matches: Vec<_> = files
            .iter()
            .enumerate()
            .filter(|(_, file)| {
                (show_products || !file.product) && file.name.to_lowercase().contains(&query)
            })
            .map(|(index, _)| index)
            .collect();
        let tree = build_tree(files, &matches, workspace_dir);
        flatten_tree(&tree, 0, &HashSet::new(), true, &mut rows);
    }
    let displayed: Vec<_> = rows
        .iter()
        .filter_map(|row| match row {
            TreeRow::File { index, .. } => Some(*index),
            TreeRow::Dir { .. } => None,
        })
        .collect();
    let focused = cursor
        .filter(|index| displayed.contains(index))
        .or_else(|| displayed.first().copied());
    events.cursor = focused;
    let checkable: Vec<_> = displayed
        .iter()
        .copied()
        .filter(|&index| !files[index].product)
        .collect();
    let mut all = !checkable.is_empty() && checkable.iter().all(|&index| files[index].selected);
    let mixed = !all && checkable.iter().any(|&index| files[index].selected);
    events.file_count = displayed.len();
    let layout = FileColumns::new(pane_width, t.font_size);
    let check_width = (t.font_size + 5.0).max(18.0);
    let row_height = (if compact { 30.0_f32 } else { 34.0_f32 }).max(t.control_height_sm + 4.0);

    ui.column().fill().min_w(0).min_h(0).children(|ui| {
        ui.row()
            .w_fill()
            .h(row_height)
            .min_h(row_height)
            .px(TABLE_PADDING)
            .gap(COLUMN_GAP)
            .items_center()
            .bg(t.surface)
            .children(|ui| {
                ui.row().w(check_width).items_center().children(|ui| {
                    if ui
                        .checkbox(&mut all, "")
                        .aria_label(tr(lang, "全选可见源文件", "Select all visible sources"))
                        .disabled(checkable.is_empty())
                        .indeterminate(mixed)
                        .changed()
                    {
                        events
                            .toggles
                            .extend(checkable.iter().map(|&index| (index, all)));
                    }
                });
                ui.text(tr(lang, "名称", "Name"))
                    .text_sm()
                    .muted()
                    .w_fill()
                    .truncate();
                layout.render(
                    ui,
                    [
                        tr(lang, "时长", "Duration"),
                        tr(lang, "分辨率", "Resolution"),
                        tr(lang, "编码", "Codec"),
                        tr(lang, "大小", "Size"),
                    ],
                );
            });
        divider(ui);
        if rows.is_empty() {
            ui.column()
                .fill()
                .items_center()
                .justify_center()
                .p(16)
                .children(|ui| {
                    if query.trim().is_empty() {
                        ui.empty(tr(lang, "没有视频文件", "No videos here"))
                            .icon(IconName::FileVideo)
                            .description(tr(
                                lang,
                                "选择其他目录或重新扫描",
                                "Choose another folder or rescan",
                            ));
                    } else {
                        ui.empty(tr(lang, "没有匹配的文件", "No matching files"))
                            .icon(IconName::Search);
                    }
                });
        } else {
            ui.list(rows.len())
                .estimated_row_height(row_height)
                .fill()
                .show(|ui, pos| match &rows[pos] {
                    TreeRow::Dir {
                        path,
                        name,
                        depth,
                        open,
                        count,
                    } => {
                        let indent = (*depth).min(5) as f32 * INDENT;
                        let (_, response) = ui
                            .container(
                                Style::row()
                                    .w_fill()
                                    .h(row_height)
                                    .pl(TABLE_PADDING + indent)
                                    .pr(TABLE_PADDING)
                                    .gap(COLUMN_GAP)
                                    .items_center(),
                            )
                            .hover(|style| style.bg(t.muted))
                            .children_with_response(|ui| {
                                ui.icon(if *open {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .size(14)
                                .text_color(t.muted_foreground);
                                ui.icon(IconName::Folder)
                                    .size(16)
                                    .text_color(t.muted_foreground);
                                ui.text(name)
                                    .text_sm()
                                    .font_medium()
                                    .w_fill()
                                    .truncate()
                                    .tooltip(path.to_string_lossy());
                                if path == &workspace_dir.join("result") {
                                    ui.text(tr(lang, "产物", "Output")).text_sm().muted();
                                }
                                if let Some(count) = count {
                                    ui.text(count).text_sm().muted().tabular_nums(true);
                                }
                            });
                        if response.double_clicked() {
                            events.enter = Some(path.clone());
                        } else if response.clicked() && query.trim().is_empty() {
                            events.tree_changed = true;
                            if !expanded.remove(path) {
                                expanded.insert(path.clone());
                                events.expand = Some(path.clone());
                            }
                        }
                    }
                    TreeRow::File { index, depth } => {
                        let file = &files[*index];
                        let is_focused = focused == Some(*index);
                        let mut checked = file.selected;
                        let indent = depth.saturating_sub(1).min(5) as f32 * INDENT;
                        let info = probes.get(&file.path);
                        let resolution = info.and_then(MediaInfo::resolution);
                        let duration = info.map(MediaInfo::duration_text);
                        let codec = info
                            .and_then(|info| info.video_codec.as_ref())
                            .map(|codec| match codec.as_str() {
                                "h264" => "H.264".into(),
                                "hevc" => "HEVC".into(),
                                codec => codec.to_uppercase(),
                            });
                        let size =
                            format_size(file.size.or_else(|| info.and_then(|info| info.size)));
                        events.visible.push(*index);
                        let row = Style::row()
                            .w_fill()
                            .h(row_height)
                            .px(TABLE_PADDING)
                            .gap(COLUMN_GAP)
                            .items_center();
                        let (_, response) = ui
                            .container(if is_focused {
                                row.bg(selected_fill(&t))
                            } else {
                                row
                            })
                            .hover(|style| {
                                style.bg(if is_focused {
                                    selected_fill(&t)
                                } else {
                                    t.muted
                                })
                            })
                            .children_with_response(|ui| {
                                if is_focused {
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
                                ui.row().w(check_width).items_center().children(|ui| {
                                    if !file.product
                                        && ui
                                            .checkbox(&mut checked, "")
                                            .aria_label(tf!(
                                                lang,
                                                "勾选 {}",
                                                "Select {}",
                                                file.name
                                            ))
                                            .changed()
                                    {
                                        events.toggles.push((*index, checked));
                                    }
                                });
                                ui.row()
                                    .w_fill()
                                    .min_w(0)
                                    .pl(indent)
                                    .gap(7)
                                    .items_center()
                                    .children(|ui| {
                                        ui.icon(IconName::FileVideo).size(15).text_color(
                                            if is_focused {
                                                t.accent
                                            } else {
                                                t.muted_foreground
                                            },
                                        );
                                        file_name(ui, &file.name, &file.path);
                                        if file.product {
                                            ui.text(tr(lang, "产物", "Output")).text_sm().muted();
                                        }
                                    });
                                layout.render(
                                    ui,
                                    [
                                        duration.as_deref().unwrap_or("—"),
                                        resolution.as_deref().unwrap_or("—"),
                                        codec.as_deref().unwrap_or("—"),
                                        &size,
                                    ],
                                );
                            });
                        if response.clicked() && checked == file.selected {
                            events.cursor = Some(*index);
                        }
                        if let Some(action) = file_menu(ui, &response, lang, file.product) {
                            events.cursor = Some(*index);
                            events.menu = Some((*index, action));
                        }
                    }
                });
        }
    });
    events
}

/// 与侧栏底部控件对齐，统计属于整个工作区，跨越列表与详情分栏。
pub(super) fn workspace_footer(ui: &mut Ui<'_>, lang: Lang, count: usize, files: &[FileEntry]) {
    let t = ui.theme();
    let checked = files.iter().filter(|file| file.selected && !file.product);
    let selected = checked.clone().count();
    let sum = checked
        .clone()
        .try_fold(0_u64, |sum, file| sum.checked_add(file.size?));
    let height = super::super::chrome::footer_height(ui);
    divider(ui);
    ui.row()
        .w_fill()
        .h(height)
        .min_h(height)
        .px(TABLE_PADDING)
        .gap(8)
        .items_center()
        .bg(t.surface)
        .children(|ui| {
            ui.text(tf!(lang, "{count} 个文件", "{count} files"))
                .text_sm()
                .muted();
            ui.spacer();
            if selected > 0 {
                ui.text(tf!(lang, "已选 {selected} 个", "{selected} selected"))
                    .text_sm()
                    .font_medium();
                if let Some(bytes) = sum {
                    ui.text(format_size(Some(bytes)))
                        .text_sm()
                        .muted()
                        .tabular_nums(true);
                }
            }
        });
}
struct FileColumns([Option<f32>; 4]);

impl FileColumns {
    fn new(pane_width: f32, font_size: f32) -> Self {
        Self([
            Some(font_size * 5.6),
            (pane_width >= font_size * 35.0).then_some(font_size * 7.3),
            (pane_width >= font_size * 46.0).then_some(font_size * 5.7),
            Some(font_size * 6.2),
        ])
    }

    fn render(&self, ui: &mut Ui<'_>, values: [&str; 4]) {
        for (width, text) in self.0.into_iter().zip(values) {
            if let Some(width) = width {
                ui.row().w(width).min_w(width).children(|ui| {
                    ui.text(text)
                        .text_sm()
                        .muted()
                        .w_fill()
                        .tabular_nums(true)
                        .text_align(Align::End)
                        .truncate();
                });
            }
        }
    }
}

fn file_name(ui: &mut Ui<'_>, name: &str, path: &Path) {
    ui.row().w_fill().min_w(0).items_center().children(|ui| {
        let (stem, extension) = name.rsplit_once('.').unwrap_or((name, ""));
        let full = path.to_string_lossy();
        ui.text(stem).text_sm().truncate().tooltip(&full);
        if !extension.is_empty() {
            ui.row().layout_priority(1.0).children(|ui| {
                ui.text(format!(".{extension}"))
                    .text_sm()
                    .muted()
                    .tooltip(&full);
            });
        }
    });
}

fn file_menu(
    ui: &mut Ui<'_>,
    response: &cpui::Response,
    lang: Lang,
    product: bool,
) -> Option<FileAction> {
    ui.context_menu(response)
        .children(|ui| {
            let mut action = None;
            if !product {
                if ui
                    .menu_item(tr(lang, "创建任务", "Create Task"))
                    .icon(IconName::Plus)
                    .clicked()
                {
                    action = Some(FileAction::CreateTask);
                }
                if ui
                    .menu_item(tr(lang, "提取任务", "Extract Task"))
                    .icon(IconName::Scissors)
                    .clicked()
                {
                    action = Some(FileAction::ExtractTask);
                }
                ui.menu_separator();
            }
            if ui
                .menu_item(tr(lang, "删除", "Delete"))
                .icon(IconName::Trash)
                .danger()
                .clicked()
            {
                action = Some(FileAction::Delete);
            }
            action
        })
        .flatten()
}
