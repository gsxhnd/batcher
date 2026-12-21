//! 文件工作区页：左侧按目录树展示真实扫描到的文件，右侧 ffprobe 探测结果。

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use batcher_core::media::{MediaInfo, format_bitrate, format_size};
use cpui::{Align, CursorIcon, IconName, Style, Ui};

use crate::app::Shell;
use crate::components::{
    divider, icon_tile, kv_row, outline_icon, page_header, pill, section_label,
};
use crate::i18n::{Lang, tr};
use crate::model::{
    FileEntry, stream_kind_color, stream_kind_counts, stream_kind_icon, stream_kind_label,
};
use crate::settings::selected_fill;
use crate::tf;

impl Shell {
    pub fn workspace_page(&mut self, ui: &mut Ui<'_>) {
        let lang = self.settings.lang;
        if let Some(paths) = ui.file_dialog_result("workspace-folder-dialog")
            && let Some(path) = paths.first().cloned()
        {
            let text = path.to_string_lossy().into_owned();
            self.ws_dir_input = text;
            self.apply_workspace_dir(ui);
        }
        let selected_count = self
            .files
            .iter()
            .filter(|file| file.selected && !file.product)
            .count();
        let show_products = self.settings.show_products;
        let visible_count = self
            .files
            .iter()
            .filter(|file| show_products || !file.product)
            .count();
        let workspace_display = self.engine.workspace_dir.to_string_lossy().into_owned();
        let mut open_new = false;
        let mut open_extract = false;
        let mut refresh = false;
        page_header(
            ui,
            tr(lang, "文件工作区", "File Workspace"),
            tf!(
                lang,
                "{visible_count} 个文件 · 已选 {selected_count}",
                "{visible_count} files · {selected_count} selected"
            ),
            |ui| {
                if outline_icon(
                    ui,
                    IconName::Refresh,
                    tr(lang, "重新扫描目录", "Rescan folder"),
                ) {
                    refresh = true;
                }
                if ui
                    .button(tr(lang, "提取任务", "Extract Task"))
                    .icon(IconName::Scissors)
                    .small()
                    .outline()
                    .clicked()
                {
                    open_extract = true;
                }
                if ui
                    .button(tr(lang, "新建任务", "New Task"))
                    .icon(IconName::Plus)
                    .small()
                    .primary()
                    .clicked()
                {
                    open_new = true;
                }
            },
        );
        if refresh {
            self.engine.rescan_workspace();
            self.sync_files();
            ui.toast(tr(lang, "已重新扫描目录", "Folder rescanned"))
                .success();
        }
        let muted_fg = ui.theme().muted_foreground;
        let mut choose_folder = false;
        let switch_folder = ui
            .row()
            .w_fill()
            .px(14)
            .py(7)
            .gap(8)
            .items_center()
            .children(|ui| {
                ui.icon(IconName::FolderOpen).size(15).text_color(muted_fg);
                let submitted = ui
                    .text_input(&mut self.ws_dir_input)
                    .placeholder(&workspace_display)
                    .aria_label(tr(lang, "工作区目录", "Workspace folder"))
                    .tooltip(&workspace_display)
                    .w_fill()
                    .small()
                    .submitted();
                let picked = ui
                    .button(tr(lang, "选择文件夹", "Choose folder"))
                    .icon(IconName::FolderOpen)
                    .outline()
                    .small()
                    .clicked();
                if picked {
                    choose_folder = true;
                }
                let clicked = ui
                    .button(tr(lang, "切换目录", "Switch folder"))
                    .outline()
                    .small()
                    .clicked();
                submitted || clicked
            });
        if choose_folder {
            ui.show_file_dialog(
                "workspace-folder-dialog",
                cpui::FileDialog::open_folder()
                    .title(tr(lang, "选择工作区文件夹", "Choose workspace folder"))
                    .directory(self.engine.workspace_dir.clone()),
            );
        }
        if switch_folder {
            self.apply_workspace_dir(ui);
        }
        divider(ui);
        if open_new {
            self.open_new_task(ui);
        }
        if open_extract {
            self.open_extract_task(ui);
        }

        let mut dirty = false;
        {
            let Shell {
                engine,
                files,
                ws_cursor,
                ws_query,
                ws_collapsed,
                ws_info_width,
                ..
            } = self;
            let cursor_now = files
                .get(*ws_cursor)
                .filter(|file| show_products || !file.product)
                .map(|_| *ws_cursor)
                .or_else(|| files.iter().position(|file| show_products || !file.product));
            let mut cursor_edit = cursor_now.unwrap_or(*ws_cursor);
            let mut info_w = *ws_info_width;
            let mut toggles: Vec<(usize, bool)> = Vec::new();
            let files_ref: &[FileEntry] = files.as_slice();
            let probes = &engine.probes;
            let probe_errors = &engine.probe_errors;
            let probing: Vec<&std::path::PathBuf> = engine
                .files
                .iter()
                .filter(|path| engine.is_probing(path))
                .collect();
            ui.row().fill().min_h(0).children(|ui| {
                ui.resizable(&mut info_w)
                    .size_second()
                    .min(250.0)
                    .max(430.0)
                    .min_rest(360.0)
                    .first(|ui| {
                        files_panel(
                            ui,
                            lang,
                            &engine.workspace_dir,
                            files_ref,
                            probes,
                            ws_query,
                            show_products,
                            ws_collapsed,
                            cursor_now,
                            &mut cursor_edit,
                            &mut toggles,
                        );
                    })
                    .second(|ui| {
                        info_panel(
                            ui,
                            lang,
                            files_ref,
                            cursor_now,
                            probes,
                            probe_errors,
                            &probing,
                        );
                    });
            });
            *ws_info_width = info_w;
            if cursor_edit != *ws_cursor {
                *ws_cursor = cursor_edit;
                dirty = true;
            }
            for (i, selected) in toggles {
                if let Some(file) = files.get_mut(i) {
                    file.selected = selected;
                }
                dirty = true;
            }
            if dirty {
                ui.request_repaint();
            }
        }

        // 光标或勾选变化后，为要展示的文件请求探测（命中缓存时不会重复起进程）。
        let targets: Vec<std::path::PathBuf> = {
            let selected: Vec<std::path::PathBuf> = self
                .files
                .iter()
                .filter(|file| file.selected && !file.product)
                .take(2)
                .map(|file| file.path.clone())
                .collect();
            if !selected.is_empty() {
                selected
            } else {
                self.files
                    .get(self.ws_cursor)
                    .filter(|file| show_products || !file.product)
                    .map(|file| file.path.clone())
                    .into_iter()
                    .collect()
            }
        };
        for path in targets {
            self.engine.request_probe(&path);
        }
    }
}

#[derive(Default)]
struct DirNode {
    name: String,
    path: PathBuf,
    dirs: BTreeMap<String, DirNode>,
    files: Vec<usize>,
}

enum TreeRow {
    Dir {
        path: PathBuf,
        name: String,
        depth: usize,
        open: bool,
        count: usize,
    },
    File {
        index: usize,
        depth: usize,
    },
}

fn build_tree(files: &[FileEntry], visible: &[usize], root: &Path) -> DirNode {
    let mut node = DirNode {
        name: String::new(),
        path: root.to_path_buf(),
        ..Default::default()
    };
    for &index in visible {
        let file = &files[index];
        let relative = file.path.strip_prefix(root).unwrap_or(&file.path);
        let components: Vec<String> = relative
            .components()
            .filter_map(|component| match component {
                std::path::Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect();
        if components.is_empty() {
            continue;
        }
        let mut cursor = &mut node;
        for part in &components[..components.len().saturating_sub(1)] {
            let dir_path = cursor.path.join(part);
            cursor = cursor.dirs.entry(part.clone()).or_insert_with(|| DirNode {
                name: part.clone(),
                path: dir_path,
                dirs: BTreeMap::new(),
                files: Vec::new(),
            });
        }
        cursor.files.push(index);
    }
    fn sort_node(node: &mut DirNode, files: &[FileEntry]) {
        node.files.sort_by(|&a, &b| {
            files[a]
                .name
                .to_lowercase()
                .cmp(&files[b].name.to_lowercase())
        });
        for child in node.dirs.values_mut() {
            sort_node(child, files);
        }
    }
    sort_node(&mut node, files);
    node
}

fn count_tree_files(node: &DirNode) -> usize {
    node.files.len() + node.dirs.values().map(count_tree_files).sum::<usize>()
}

fn flatten_tree(
    node: &DirNode,
    depth: usize,
    collapsed: &HashSet<PathBuf>,
    force_open: bool,
    rows: &mut Vec<TreeRow>,
) {
    for dir in node.dirs.values() {
        let open = force_open || !collapsed.contains(&dir.path);
        rows.push(TreeRow::Dir {
            path: dir.path.clone(),
            name: dir.name.clone(),
            depth,
            open,
            count: count_tree_files(dir),
        });
        if open {
            flatten_tree(dir, depth + 1, collapsed, force_open, rows);
        }
    }
    for &index in &node.files {
        rows.push(TreeRow::File { index, depth });
    }
}

#[allow(clippy::too_many_arguments)]
fn files_panel(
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
                                        if response.clicked() {
                                            if !collapsed.remove(path) {
                                                collapsed.insert(path.clone());
                                            }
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

fn info_panel(
    ui: &mut Ui<'_>,
    lang: Lang,
    files: &[FileEntry],
    cursor: Option<usize>,
    probes: &std::collections::HashMap<std::path::PathBuf, MediaInfo>,
    probe_errors: &std::collections::HashMap<std::path::PathBuf, String>,
    probing: &[&std::path::PathBuf],
) {
    let t = ui.theme();
    let selected: Vec<usize> = files
        .iter()
        .enumerate()
        .filter(|(_, file)| file.selected && !file.product)
        .map(|(i, _)| i)
        .collect();
    let using_selection = !selected.is_empty();
    let targets: Vec<usize> = if using_selection {
        selected.iter().copied().take(2).collect()
    } else {
        cursor.into_iter().collect()
    };
    let n = selected.len();
    let extra = if using_selection {
        selected.len().saturating_sub(targets.len())
    } else {
        0
    };

    ui.column().w_fill().h_fill().bg(t.surface).children(|ui| {
        ui.column().w_fill().px(12).py(10).gap(3).children(|ui| {
            ui.row()
                .w_fill()
                .items_center()
                .justify_between()
                .children(|ui| {
                    ui.text(tr(lang, "文件信息", "File Info")).font_semibold();
                    if using_selection {
                        pill(ui, tf!(lang, "已选 {n}", "{n} selected"), t.accent);
                    } else {
                        pill(ui, tr(lang, "当前文件", "Current file"), t.muted_foreground);
                    }
                });
        });
        divider(ui);
        ui.scroll().fill().children(|ui| {
            ui.column().w_fill().p(12).gap(12).children(|ui| {
                if targets.is_empty() {
                    ui.empty(tr(lang, "没有可显示的文件", "No file to show"))
                        .description(tr(
                            lang,
                            "在左侧选择一个文件查看媒体信息",
                            "Choose a file on the left to view media info",
                        ));
                }
                for (pos, idx) in targets.iter().copied().enumerate() {
                    if pos > 0 {
                        divider(ui);
                    }
                    let file = &files[idx];
                    if let Some(info) = probes.get(&file.path) {
                        file_info(ui, lang, file, info);
                    } else if let Some(error) = probe_errors.get(&file.path) {
                        file_header(ui, lang, file);
                        ui.row()
                            .w_fill()
                            .gap(8)
                            .items_start()
                            .p(10)
                            .rounded(t.radius)
                            .bg(t.danger.alpha(0.08))
                            .children(|ui| {
                                ui.icon(IconName::Warning).size(14).text_color(t.danger);
                                ui.text(format!(
                                    "{}: {error}",
                                    tr(lang, "探测失败", "Probe failed")
                                ))
                                .text_sm()
                                .text_color(t.danger)
                                .w_fill();
                            });
                    } else {
                        file_header(ui, lang, file);
                        let is_probing = probing.iter().any(|path| **path == file.path);
                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                            if is_probing {
                                ui.spinner().size(12);
                            }
                            ui.text(if is_probing {
                                tr(lang, "正在探测…", "Probing…")
                            } else {
                                tr(lang, "稍候…", "Waiting…")
                            })
                            .text_sm()
                            .muted();
                        });
                    }
                }
                if extra > 0 {
                    ui.text(tf!(
                        lang,
                        "另有 {extra} 个已选文件未展开",
                        "{extra} more selected file(s) not expanded"
                    ))
                    .text_sm()
                    .muted();
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(root: &Path, rel: &str) -> FileEntry {
        let path = root.join(rel);
        FileEntry::from_path(&path, &root.join("result"))
    }

    #[test]
    fn directory_tree_nests_files_and_respects_collapse() {
        let root = PathBuf::from("/workspace");
        let files = vec![
            entry(&root, "a.mp4"),
            entry(&root, "clips/b.mp4"),
            entry(&root, "clips/nested/c.mp4"),
            entry(&root, "result/out.mp4"),
        ];
        let visible: Vec<usize> = (0..files.len()).collect();
        let tree = build_tree(&files, &visible, &root);
        let mut rows = Vec::new();
        let mut collapsed = HashSet::new();
        flatten_tree(&tree, 0, &collapsed, false, &mut rows);
        assert!(
            matches!(&rows[0], TreeRow::Dir { name, depth: 0, open: true, count: 2, .. } if name == "clips")
        );
        assert!(
            matches!(&rows[1], TreeRow::Dir { name, depth: 1, open: true, count: 1, .. } if name == "nested")
        );
        assert!(matches!(&rows[2], TreeRow::File { depth: 2, .. }));
        assert!(
            rows.iter()
                .any(|row| matches!(row, TreeRow::File { index: 0, depth: 0 }))
        );

        collapsed.insert(root.join("clips"));
        rows.clear();
        flatten_tree(&tree, 0, &collapsed, false, &mut rows);
        assert!(
            matches!(&rows[0], TreeRow::Dir { name, open: false, count: 2, .. } if name == "clips")
        );
        assert!(
            !rows.iter().any(
                |row| matches!(row, TreeRow::File { index, .. } if *index == 1 || *index == 2)
            ),
            "折叠后子目录里的文件不应显示"
        );

        rows.clear();
        flatten_tree(&tree, 0, &collapsed, true, &mut rows);
        assert!(
            rows.iter()
                .any(|row| matches!(row, TreeRow::File { index: 2, depth: 2 }))
        );
    }
}

fn file_header(ui: &mut Ui<'_>, lang: Lang, file: &FileEntry) {
    let t = ui.theme();
    let ext = file
        .path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_uppercase();
    let _ = lang;
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.icon(file.kind.icon())
            .size(15)
            .text_color(file.kind.color(&t));
        ui.text(file.name.as_str())
            .text_sm()
            .font_semibold()
            .w_fill()
            .truncate();
        ui.container(Style::row().px(6).py(2).rounded(t.radius_sm).bg(t.muted))
            .children(|ui| {
                ui.text(ext).text_sm().muted().font_medium();
            });
    });
}

fn file_info(ui: &mut Ui<'_>, lang: Lang, file: &FileEntry, info: &MediaInfo) {
    let t = ui.theme();
    file_header(ui, lang, file);
    ui.column().w_fill().gap(2).children(|ui| {
        kv_row(ui, tr(lang, "时长", "Duration"), info.duration_text());
        kv_row(ui, tr(lang, "大小", "Size"), format_size(info.size));
        kv_row(
            ui,
            tr(lang, "总体码率", "Bitrate"),
            format_bitrate(info.bit_rate),
        );
        kv_row(
            ui,
            tr(lang, "封装", "Container"),
            if info.format.is_empty() {
                "—".to_string()
            } else {
                info.format.clone()
            },
        );
    });
    let stream_count = info.streams.len();
    section_label(
        ui,
        &tf!(
            lang,
            "流清单 · {stream_count} 条 · {}",
            "STREAMS · {stream_count} · {}",
            stream_kind_counts(lang, info)
        ),
    );
    ui.column().w_fill().gap(5).children(|ui| {
        for (i, stream) in info.streams.iter().enumerate() {
            let kind = stream
                .kind
                .unwrap_or(batcher_core::media::StreamKind::Other);
            let color = stream_kind_color(kind, &t);
            ui.key(("stream", i), |ui| {
                ui.container(
                    Style::column()
                        .w_fill()
                        .px(8)
                        .py(6)
                        .gap(2)
                        .rounded(t.radius_sm)
                        .border(1, t.border),
                )
                .children(|ui| {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.icon(stream_kind_icon(kind)).size(14).text_color(color);
                        ui.text(stream.headline())
                            .text_sm()
                            .font_semibold()
                            .w_fill()
                            .truncate();
                        ui.text(stream_kind_label(lang, kind)).text_sm().muted();
                    });
                    let spec = stream.spec_line();
                    if !spec.is_empty() {
                        ui.text(spec).text_sm().muted().w_fill().line_height(18.0);
                    }
                    let meta = stream.meta_line();
                    if !meta.is_empty() {
                        ui.text(meta).text_sm().muted().w_fill().line_height(18.0);
                    }
                });
            });
        }
    });
}
