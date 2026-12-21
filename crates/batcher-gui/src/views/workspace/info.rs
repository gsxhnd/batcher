use crate::components::{divider, kv_row, pill, section_label};
use crate::i18n::{Lang, tr};
use crate::model::{
    FileEntry, stream_kind_color, stream_kind_counts, stream_kind_icon, stream_kind_label,
};
use crate::tf;
use batcher_core::media::{MediaInfo, format_bitrate, format_size};
use cpui::{IconName, Style, Ui};

pub(super) fn info_panel(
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
