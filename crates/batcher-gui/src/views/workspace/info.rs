use crate::components::{divider, icon_tile, pill, section_label};
use crate::i18n::{Lang, tr};
use crate::model::{
    FileEntry, stream_kind_color, stream_kind_counts, stream_kind_icon, stream_kind_label,
};
use crate::tf;
use batcher_core::media::{MediaInfo, format_bitrate, format_size};
use cpui::{IconName, Style, Ui};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(super) fn info_panel(
    ui: &mut Ui<'_>,
    lang: Lang,
    workspace_dir: &Path,
    files: &[FileEntry],
    cursor: Option<usize>,
    probes: &HashMap<PathBuf, MediaInfo>,
    probe_errors: &HashMap<PathBuf, String>,
    probing: &[&PathBuf],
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
        ui.row()
            .w_fill()
            .px(14)
            .py(11)
            .gap(8)
            .items_center()
            .justify_between()
            .children(|ui| {
                ui.row().gap(9).items_center().children(|ui| {
                    icon_tile(ui, IconName::Info, t.muted_foreground, 26.0);
                    ui.text(tr(lang, "文件信息", "File Info"))
                        .text_sm()
                        .font_semibold();
                });
                if using_selection {
                    pill(ui, tf!(lang, "已选 {n}", "{n} selected"), t.accent);
                } else {
                    pill(ui, tr(lang, "当前文件", "Current file"), t.muted_foreground);
                }
            });
        divider(ui);
        ui.scroll().fill().children(|ui| {
            ui.column().w_fill().p(14).gap(14).children(|ui| {
                if targets.is_empty() {
                    ui.column().w_fill().items_center().pt(48).children(|ui| {
                        ui.empty(tr(lang, "没有可显示的文件", "No file to show"))
                            .icon(IconName::FileVideo)
                            .description(tr(
                                lang,
                                "在左侧选择一个文件查看媒体信息",
                                "Choose a file on the left to view media info",
                            ));
                    });
                }
                for (pos, idx) in targets.iter().copied().enumerate() {
                    if pos > 0 {
                        divider(ui);
                    }
                    let file = &files[idx];
                    // 多选时每个文件各自拥有一棵子树，避免不同文件的流清单 key 冲突。
                    ui.key(idx, |ui| {
                        if let Some(info) = probes.get(&file.path) {
                            file_info(ui, lang, workspace_dir, file, info);
                        } else if let Some(error) = probe_errors.get(&file.path) {
                            file_header(ui, lang, workspace_dir, file);
                            ui.row()
                                .w_fill()
                                .gap(8)
                                .items_start()
                                .p(10)
                                .rounded(t.radius)
                                .bg(t.danger.alpha(0.08))
                                .border(1, t.danger.alpha(0.25))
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
                            file_header(ui, lang, workspace_dir, file);
                            let is_probing = probing.iter().any(|path| **path == file.path);
                            ui.row()
                                .w_fill()
                                .gap(8)
                                .items_center()
                                .px(10)
                                .py(9)
                                .rounded(t.radius)
                                .bg(t.muted.alpha(0.5))
                                .children(|ui| {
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
                    });
                }
                if extra > 0 {
                    ui.row()
                        .w_fill()
                        .gap(6)
                        .items_center()
                        .px(10)
                        .py(7)
                        .rounded(t.radius)
                        .bg(t.muted.alpha(0.5))
                        .children(|ui| {
                            ui.icon(IconName::Info)
                                .size(12)
                                .text_color(t.muted_foreground);
                            ui.text(tf!(
                                lang,
                                "另有 {extra} 个已选文件未展开",
                                "{extra} more selected file(s) not expanded"
                            ))
                            .text_sm()
                            .muted();
                        });
                }
            });
        });
    });
}

fn file_header(ui: &mut Ui<'_>, lang: Lang, workspace_dir: &Path, file: &FileEntry) {
    let t = ui.theme();
    let ext = file
        .path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_uppercase();
    let relative = file.path.strip_prefix(workspace_dir).unwrap_or(&file.path);
    let folder = relative
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(|parent| parent.to_string_lossy().into_owned());
    ui.row().w_fill().gap(10).items_start().children(|ui| {
        icon_tile(ui, file.kind.icon(), file.kind.color(&t), 32.0);
        ui.column().w_fill().min_w(0).gap(3).children(|ui| {
            ui.row().w_fill().gap(6).items_center().children(|ui| {
                ui.text(file.name.as_str())
                    .text_sm()
                    .font_semibold()
                    .w_fill()
                    .truncate()
                    .tooltip(file.path.to_string_lossy().into_owned());
                if file.product {
                    pill(ui, tr(lang, "产物", "Output"), t.success);
                }
                if !ext.is_empty() {
                    ui.container(Style::row().px(6).py(1).rounded(t.radius_sm).bg(t.muted))
                        .children(|ui| {
                            ui.text(ext).text_sm().muted().font_medium();
                        });
                }
            });
            let location = match folder {
                Some(dir) => dir,
                None => tr(lang, "工作区根目录", "Workspace root").to_string(),
            };
            ui.text(location)
                .text_sm()
                .muted()
                .w_fill()
                .truncate()
                .line_height(18.0);
        });
    });
}

fn stat_card(ui: &mut Ui<'_>, label: &str, value: String) {
    let t = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .min_w(0)
            .gap(2)
            .px(10)
            .py(8)
            .rounded(t.radius)
            .bg(t.muted.alpha(0.5))
            .border(1, t.border),
    )
    .children(|ui| {
        ui.text(label).text_sm().muted();
        ui.text(value.as_str())
            .text_sm()
            .font_medium()
            .w_fill()
            .truncate()
            .tooltip(value.as_str());
    });
}

fn file_info(
    ui: &mut Ui<'_>,
    lang: Lang,
    workspace_dir: &Path,
    file: &FileEntry,
    info: &MediaInfo,
) {
    let t = ui.theme();
    file_header(ui, lang, workspace_dir, file);
    ui.grid_cols(2).gap(8).children(|ui| {
        stat_card(ui, tr(lang, "时长", "Duration"), info.duration_text());
        stat_card(ui, tr(lang, "大小", "Size"), format_size(info.size));
        stat_card(
            ui,
            tr(lang, "总体码率", "Bitrate"),
            format_bitrate(info.bit_rate),
        );
        stat_card(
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
    ui.column().w_fill().gap(6).children(|ui| {
        for (i, stream) in info.streams.iter().enumerate() {
            let kind = stream
                .kind
                .unwrap_or(batcher_core::media::StreamKind::Other);
            let color = stream_kind_color(kind, &t);
            ui.key(("stream", i), |ui| {
                ui.container(
                    Style::column()
                        .w_fill()
                        .gap(3)
                        .px(10)
                        .py(8)
                        .rounded(t.radius_sm)
                        .bg(color.alpha(0.07))
                        .border(1, color.alpha(0.28)),
                )
                .children(|ui| {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.icon(stream_kind_icon(kind)).size(14).text_color(color);
                        ui.text(stream.headline())
                            .text_sm()
                            .font_semibold()
                            .w_fill()
                            .truncate();
                        pill(ui, stream_kind_label(lang, kind), color);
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
