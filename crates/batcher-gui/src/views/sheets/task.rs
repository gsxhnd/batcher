use super::path::{
    dialog_start, expand_home, folder_dialog, smart_dir_suggestions, suggestion_label,
    sync_output_with_source,
};
use super::{SheetAction, render_form_error, sheet_footer};
use crate::app::empty_subtitle_group;
use crate::components::{divider, ghost_icon, section_label};
use crate::i18n::{Lang, tr};
use crate::model::{LANGUAGES, SubtitleDraft, TaskDraft, language_label, language_title};
use crate::tf;
use cpui::{FileDialog, IconName, Ui};
use std::path::{Path, PathBuf};

const FONT_LIST_LIMIT: usize = 50;
const SOURCE_FOLDER_DIALOG: &str = "new-task-source-folder";
const OUTPUT_FOLDER_DIALOG: &str = "new-task-output-folder";
const FONTS_FOLDER_DIALOG: &str = "new-task-fonts-folder";

fn subtitle_file_dialog(index: usize) -> String {
    format!("new-task-subtitle-file-{index}")
}

pub fn new_task_form(
    ui: &mut Ui<'_>,
    lang: Lang,
    draft: &mut TaskDraft,
    workspace_dir: &Path,
    preset_opts: &[(usize, String)],
    auto_start: bool,
    form_error: &str,
    editing: bool,
) -> SheetAction {
    if let Some(paths) = ui.file_dialog_result(SOURCE_FOLDER_DIALOG)
        && let Some(path) = paths.first()
        && draft.checked_files.is_empty()
    {
        let old = std::mem::replace(&mut draft.source, path.to_string_lossy().into_owned());
        sync_output_with_source(draft, &old);
    }
    for (dialog, field) in [
        (OUTPUT_FOLDER_DIALOG, &mut draft.output),
        (FONTS_FOLDER_DIALOG, &mut draft.fonts_dir),
    ] {
        if let Some(paths) = ui.file_dialog_result(dialog)
            && let Some(path) = paths.first()
        {
            *field = path.to_string_lossy().into_owned();
        }
    }
    for (index, group) in draft.groups.iter_mut().enumerate() {
        if let Some(paths) = ui.file_dialog_result(subtitle_file_dialog(index))
            && let Some(path) = paths.first()
        {
            group.file = path.to_string_lossy().into_owned();
        }
    }
    let t = ui.theme();
    let picked = draft.checked_files.len();
    let mut show_files = draft.show_checked_files;
    if !form_error.is_empty() {
        render_form_error(ui, form_error);
    }
    ui.scroll().fill().children(|ui| {
        ui.column().w_fill().pb(12).gap(10).children(|ui| {
            if picked == 0 {
                let old = draft.source.clone();
                let suggestions = smart_dir_suggestions(&draft.source, workspace_dir, None, false);
                ui.field(tr(lang, "源目录或视频文件", "Source folder or video"))
                    .required()
                    .children(|ui| {
                        folder_field(
                            ui,
                            lang,
                            &mut draft.source,
                            SOURCE_FOLDER_DIALOG,
                            tr(lang, "输入源路径", "Enter source path"),
                            workspace_dir,
                            &suggestions,
                        );
                    });
                if old != draft.source {
                    sync_output_with_source(draft, &old);
                }
            } else {
                let label = tf!(
                    lang,
                    "仅处理勾选的 {picked} 个文件",
                    "Only the {picked} checked files"
                );
                if picked <= 3 {
                    section_label(ui, &label);
                    checked_files(ui, &draft.checked_files, workspace_dir);
                } else {
                    ui.collapsible(label)
                        .open(&mut show_files)
                        .children(|ui| checked_files(ui, &draft.checked_files, workspace_dir));
                }
            }
            let source_hint = expand_home(&draft.source);
            let suggestions =
                smart_dir_suggestions(&draft.output, workspace_dir, Some(&source_hint), true);
            ui.field(tr(lang, "输出位置", "Output location"))
                .children(|ui| {
                    folder_field(
                        ui,
                        lang,
                        &mut draft.output,
                        OUTPUT_FOLDER_DIALOG,
                        tr(lang, "源目录下的 result", "result next to source"),
                        workspace_dir,
                        &suggestions,
                    );
                });
            ui.grid_cols(2).gap(10).children(|ui| {
                ui.field(tr(lang, "任务名称", "Task name")).children(|ui| {
                    ui.text_input(&mut draft.queue_name)
                        .placeholder(tr(lang, "自动命名", "Automatic name"))
                        .small()
                        .w_fill();
                });
                ui.field(tr(lang, "转码预设", "Transcode preset"))
                    .children(|ui| {
                        if preset_opts.is_empty() {
                            ui.text(tr(lang, "暂无预设", "No presets"))
                                .text_sm()
                                .muted();
                        } else {
                            ui.select(&mut draft.preset, preset_opts).small().w_fill();
                        }
                    });
            });
            divider(ui);
            ui.row().w_fill().gap(6).items_center().children(|ui| {
                ui.icon(IconName::FileText)
                    .size(16)
                    .text_color(t.muted_foreground);
                if ui
                    .switch(
                        &mut draft.add_subtitle,
                        tr(lang, "添加字幕", "Add subtitles"),
                    )
                    .changed()
                    && draft.add_subtitle
                    && draft.groups.is_empty()
                {
                    draft.groups.push(empty_subtitle_group());
                }
                ui.spacer();
                if draft.add_subtitle
                    && ghost_icon(
                        ui,
                        IconName::Plus,
                        tr(lang, "添加字幕轨", "Add subtitle track"),
                    )
                {
                    draft.groups.push(empty_subtitle_group());
                }
            });
            if draft.add_subtitle {
                let language_options: Vec<_> = (0..LANGUAGES.len())
                    .map(|index| (index, language_label(lang, index)))
                    .collect();
                let mut remove = None;
                for (index, row) in draft.groups.iter_mut().enumerate() {
                    ui.key(index, |ui| {
                        if subtitle_group(ui, lang, index, row, &language_options, workspace_dir) {
                            remove = Some(index);
                        }
                    });
                }
                if let Some(index) = remove {
                    draft.groups.remove(index);
                }
            }
            divider(ui);
            ui.row().w_fill().gap(6).items_center().children(|ui| {
                ui.icon(IconName::FileFont)
                    .size(16)
                    .text_color(t.muted_foreground);
                ui.switch(&mut draft.add_fonts, tr(lang, "内嵌字体", "Embed fonts"));
            });
            if draft.add_fonts {
                ui.field(tr(lang, "字体目录（MKV / MKA）", "Font folder (MKV / MKA)"))
                    .required()
                    .children(|ui| {
                        folder_field(
                            ui,
                            lang,
                            &mut draft.fonts_dir,
                            FONTS_FOLDER_DIALOG,
                            tr(lang, "选择字体目录", "Choose font folder"),
                            workspace_dir,
                            &[],
                        );
                    });
                draft.sync_fonts(&expand_home(&draft.fonts_dir));
                font_list(ui, lang, draft);
            }
            divider(ui);
            ui.checkbox(
                &mut draft.overwrite,
                tr(
                    lang,
                    "本次允许覆盖已有输出",
                    "Allow overwriting outputs for this task",
                ),
            );
        });
    });
    draft.show_checked_files = show_files;
    let count = if picked > 0 {
        Some(picked)
    } else {
        draft.source_count.update(&draft.source, &draft.output)
    };
    let hint = if let Some(count) = count {
        tf!(
            lang,
            "{count} 个输入 → {count} 个输出",
            "{count} inputs → {count} outputs"
        )
    } else if draft.source_count.is_pending() {
        ui.request_repaint_after(std::time::Duration::from_millis(100));
        tr(lang, "正在统计输入", "Counting inputs").into()
    } else {
        tr(lang, "请选择有效的源路径", "Choose a valid source path").into()
    };
    let submit = if editing {
        tr(lang, "保存修改", "Save changes")
    } else if auto_start {
        tr(lang, "加入并开始", "Add & Start")
    } else {
        tr(lang, "加入队列", "Add to Queue")
    };
    let icon = if editing {
        IconName::Check
    } else {
        IconName::Plus
    };
    sheet_footer(ui, lang, &hint, submit, icon)
}

fn checked_files(ui: &mut Ui<'_>, files: &[PathBuf], workspace: &Path) {
    let t = ui.theme();
    ui.column()
        .w_fill()
        .p(8)
        .gap(4)
        .rounded(t.radius)
        .bg(t.surface)
        .children(|ui| {
            for path in files {
                let label = path
                    .strip_prefix(workspace)
                    .unwrap_or(path)
                    .to_string_lossy();
                ui.row().w_fill().gap(7).items_center().children(|ui| {
                    ui.icon(IconName::FileVideo)
                        .size(14)
                        .text_color(t.muted_foreground);
                    ui.text(label)
                        .text_sm()
                        .w_fill()
                        .truncate()
                        .tooltip(path.to_string_lossy());
                });
            }
        });
}

fn folder_field(
    ui: &mut Ui<'_>,
    lang: Lang,
    value: &mut String,
    dialog: &str,
    placeholder: &str,
    workspace: &Path,
    suggestions: &[PathBuf],
) {
    ui.row().w_fill().gap(5).items_center().children(|ui| {
        let full_path = value.clone();
        ui.text_input(value)
            .placeholder(placeholder)
            .tooltip(full_path)
            .small()
            .w_fill();
        if !suggestions.is_empty() {
            let label = tr(lang, "路径建议", "Path suggestions");
            let button = ui
                .button(label)
                .icon(IconName::ChevronDown)
                .icon_only()
                .small()
                .ghost()
                .tooltip(label)
                .response();
            if let Some(Some(path)) = ui.dropdown_menu(&button).children(|ui| {
                suggestions.iter().find(|path| {
                    ui.menu_item(suggestion_label(path, value, workspace, lang))
                        .icon(IconName::Folder)
                        .clicked()
                })
            }) {
                *value = path.to_string_lossy().into_owned();
            }
        }
        let label = tr(lang, "选择文件夹", "Choose folder");
        if ghost_icon(ui, IconName::FolderOpen, label) {
            ui.show_file_dialog(
                dialog,
                folder_dialog(label, &dialog_start(&expand_home(value), workspace)),
            );
        }
    });
}

fn subtitle_group(
    ui: &mut Ui<'_>,
    lang: Lang,
    index: usize,
    row: &mut SubtitleDraft,
    languages: &[(usize, &str)],
    workspace: &Path,
) -> bool {
    let t = ui.theme();
    ui.column()
        .w_fill()
        .p(9)
        .gap(7)
        .rounded(t.radius)
        .bg(t.surface)
        .children(|ui| {
            let mut remove = false;
            ui.row().w_fill().gap(6).items_center().children(|ui| {
                section_label(ui, &tf!(lang, "字幕 {}", "Subtitle {}", index + 1));
                ui.spacer();
                remove = ghost_icon(ui, IconName::Trash, tr(lang, "移除字幕", "Remove subtitle"));
            });
            ui.checkbox(
                &mut row.same_name,
                tr(lang, "按视频文件名匹配", "Match the video filename"),
            );
            ui.grid_cols(2).gap(10).children(|ui| {
                if row.same_name {
                    ui.field(tr(lang, "同名字幕后缀", "Subtitle suffix"))
                        .required()
                        .children(|ui| {
                            ui.text_input(&mut row.suffix)
                                .placeholder("zh.srt")
                                .small()
                                .w_fill();
                        });
                } else {
                    ui.field(tr(lang, "字幕文件", "Subtitle file"))
                        .required()
                        .children(|ui| {
                            ui.row().w_fill().gap(4).items_center().children(|ui| {
                                ui.text_input(&mut row.file)
                                    .placeholder("subtitle.srt")
                                    .small()
                                    .w_fill();
                                let label = tr(lang, "选择字幕文件", "Choose subtitle file");
                                if ghost_icon(ui, IconName::FolderOpen, label) {
                                    ui.show_file_dialog(
                                        subtitle_file_dialog(index),
                                        FileDialog::open_file()
                                            .title(label)
                                            .directory(dialog_start(
                                                &expand_home(&row.file),
                                                workspace,
                                            ))
                                            .filter(
                                                tr(lang, "字幕", "Subtitles"),
                                                &["srt", "ass", "ssa", "vtt", "sub", "idx"],
                                            ),
                                    );
                                }
                            });
                        });
                }
                ui.field(tr(lang, "语言", "Language")).children(|ui| {
                    ui.select(&mut row.language, languages).small().w_fill();
                });
            });
            ui.field(tr(lang, "轨道名称", "Track title"))
                .children(|ui| {
                    ui.text_input(&mut row.title)
                        .placeholder(language_title(row.language))
                        .small()
                        .w_fill();
                });
            ui.checkbox(
                &mut row.default,
                tr(lang, "设为默认字幕", "Set as default subtitle"),
            );
            remove
        })
}
/// 列出将被打包进视频容器的字体文件。
fn font_list(ui: &mut Ui<'_>, lang: Lang, draft: &TaskDraft) {
    let t = ui.theme();
    if !draft.fonts_error.is_empty() {
        ui.text(tr(
            lang,
            "扫描字体目录失败：",
            "Failed to scan the font folder: ",
        ))
        .text_sm()
        .text_color(t.danger);
        ui.text(&draft.fonts_error).text_sm().text_color(t.danger);
        return;
    }
    if draft.fonts_dir.trim().is_empty() {
        return;
    }
    if draft.font_files.is_empty() {
        ui.text(tr(
            lang,
            "这个目录里没有 ttf/otf/ttc 字体",
            "No ttf/otf/ttc fonts in this folder",
        ))
        .text_sm()
        .muted();
        return;
    }
    let total = draft.font_files.len();
    ui.row().w_fill().gap(6).items_center().children(|ui| {
        ui.icon(IconName::FileFont).size(13).text_color(t.success);
        ui.text(crate::tf!(
            lang,
            "将打包 {total} 个字体文件",
            "{total} font files will be attached"
        ))
        .text_sm()
        .font_medium();
    });
    ui.container(
        cpui::Style::column()
            .w_fill()
            .gap(2)
            .p(8)
            .rounded(t.radius)
            .bg(t.surface),
    )
    .children(|ui| {
        for path in draft.font_files.iter().take(FONT_LIST_LIMIT) {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            let size = batcher_core::media::format_size(
                std::fs::metadata(path).ok().map(|meta| meta.len()),
            );
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.icon(IconName::FileFont)
                    .size(13)
                    .text_color(t.muted_foreground);
                ui.text(name)
                    .text_sm()
                    .w_fill()
                    .truncate()
                    .tooltip(path.to_string_lossy().into_owned());
                ui.text(size).text_sm().muted();
            });
        }
        if total > FONT_LIST_LIMIT {
            ui.text(crate::tf!(
                lang,
                "还有 {} 个字体未列出",
                "{} more fonts not listed",
                total - FONT_LIST_LIMIT
            ))
            .text_sm()
            .muted();
        }
    });
}
