use super::path::{
    dialog_start, dir_suggestion_row, expand_home, folder_dialog, smart_dir_suggestions,
    sync_output_with_source,
};
use super::{SheetAction, render_form_error, sheet_footer};
use crate::app::empty_subtitle_group;
use crate::components::{card_style, section_label};
use crate::i18n::{Lang, tr};
use crate::model::{LANGUAGES, TaskDraft, language_label, language_title};
use cpui::{FileDialog, IconName, Style, Ui};
use std::path::Path;

/// 字体列表最多直接展示的条目数，其余只给出数量。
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
) -> SheetAction {
    if let Some(paths) = ui.file_dialog_result(SOURCE_FOLDER_DIALOG)
        && let Some(path) = paths.first().cloned()
    {
        let old = draft.source.clone();
        draft.source = path.to_string_lossy().into_owned();
        sync_output_with_source(draft, &old);
    }
    if let Some(paths) = ui.file_dialog_result(OUTPUT_FOLDER_DIALOG)
        && let Some(path) = paths.first().cloned()
    {
        draft.output = path.to_string_lossy().into_owned();
    }
    if let Some(paths) = ui.file_dialog_result(FONTS_FOLDER_DIALOG)
        && let Some(path) = paths.first().cloned()
    {
        draft.fonts_dir = path.to_string_lossy().into_owned();
    }
    for (index, group) in draft.groups.iter_mut().enumerate() {
        if let Some(paths) = ui.file_dialog_result(subtitle_file_dialog(index))
            && let Some(path) = paths.first().cloned()
        {
            group.file = path.to_string_lossy().into_owned();
        }
    }
    // 字体目录变化时重新扫描，列出将被打包进容器的字体。
    if draft.add_fonts {
        let dir = expand_home(&draft.fonts_dir);
        draft.sync_fonts(&dir);
    }

    let t = ui.theme();
    let mut add_group = false;
    let mut remove_group: Option<usize> = None;
    let lang_options: Vec<(usize, String)> = (0..LANGUAGES.len())
        .map(|i| (i, language_label(lang, i).to_string()))
        .collect();

    ui.scroll().fill().children(|ui| {
        ui.column().w_fill().pb(16).gap(16).children(|ui| {
            render_form_error(ui, form_error);

            ui.container(card_style(&t)).children(|ui| {
                section_label(ui, tr(lang, "源与输出", "SOURCE & OUTPUT"));
                let old_source = draft.source.clone();
                let mut source_changed = false;
                let mut choose_source = false;
                ui.field(tr(lang, "源视频目录", "Source folder"))
                    .required()
                    .description(tr(
                        lang,
                        "扫描该目录下的视频文件，也可以填一个视频文件；支持选择文件夹和智能提示。",
                        "Scans videos in this folder, or a single video file; pick a folder or use suggestions.",
                    ))
                    .children(|ui| {
                        ui.row().w_fill().gap(6).items_center().children(|ui| {
                            if ui
                                .text_input(&mut draft.source)
                                .placeholder("/path/to/videos")
                                .icon(IconName::FolderOpen)
                                .w_fill()
                                .changed()
                            {
                                source_changed = true;
                            }
                            if ui
                                .button(tr(lang, "选择文件夹", "Choose folder"))
                                .icon(IconName::FolderOpen)
                                .small()
                                .outline()
                                .clicked()
                            {
                                choose_source = true;
                            }
                        });
                    });
                if source_changed {
                    sync_output_with_source(draft, &old_source);
                }
                let source_suggestions =
                    smart_dir_suggestions(&draft.source, workspace_dir, None, false);
                if let Some(chosen) = dir_suggestion_row(
                    ui,
                    lang,
                    &source_suggestions,
                    &draft.source,
                    workspace_dir,
                ) {
                    let old = draft.source.clone();
                    draft.source = chosen.to_string_lossy().into_owned();
                    sync_output_with_source(draft, &old);
                    ui.request_repaint();
                }
                if choose_source {
                    let start = dialog_start(&expand_home(&draft.source), workspace_dir);
                    ui.show_file_dialog(
                        SOURCE_FOLDER_DIALOG,
                        folder_dialog(tr(lang, "选择源视频文件夹", "Choose source folder"), &start),
                    );
                }

                let mut choose_output = false;
                ui.field(tr(lang, "输出目录", "Output folder"))
                    .description(tr(
                        lang,
                        "留空时按源目录的 result 处理；也可以选择文件夹或点选下方提示。",
                        "Defaults to result under the source folder; pick a folder or use suggestions.",
                    ))
                    .children(|ui| {
                        ui.row().w_fill().gap(6).items_center().children(|ui| {
                            ui.text_input(&mut draft.output)
                                .placeholder("/path/to/result")
                                .icon(IconName::Folder)
                                .w_fill();
                            if ui
                                .button(tr(lang, "选择文件夹", "Choose folder"))
                                .icon(IconName::FolderOpen)
                                .small()
                                .outline()
                                .clicked()
                            {
                                choose_output = true;
                            }
                        });
                    });
                let source_hint = expand_home(&draft.source);
                let output_suggestions = smart_dir_suggestions(
                    &draft.output,
                    workspace_dir,
                    Some(&source_hint),
                    true,
                );
                if let Some(chosen) = dir_suggestion_row(
                    ui,
                    lang,
                    &output_suggestions,
                    &draft.output,
                    workspace_dir,
                ) {
                    draft.output = chosen.to_string_lossy().into_owned();
                    ui.request_repaint();
                }
                if choose_output {
                    let start = dialog_start(&expand_home(&draft.output), workspace_dir);
                    ui.show_file_dialog(
                        OUTPUT_FOLDER_DIALOG,
                        folder_dialog(tr(lang, "选择输出文件夹", "Choose output folder"), &start),
                    );
                }
                ui.field(tr(lang, "队列名称", "Queue name"))
                    .description(tr(
                        lang,
                        "用于在任务列表和日志中标识这个批次。",
                        "Identifies this batch in the task list and logs.",
                    ))
                    .children(|ui| {
                        ui.text_input(&mut draft.queue_name)
                            .placeholder(tr(
                                lang,
                                "留空时取输入文件夹名称",
                                "Defaults to the input folder name",
                            ))
                            .w_fill();
                    });
                ui.field(tr(lang, "转码预设", "Transcode preset"))
                    .children(|ui| {
                        if preset_opts.is_empty() {
                            ui.text(tr(
                                lang,
                                "还没有预设，请先到预设页创建",
                                "No presets yet; create one on the Presets page",
                            ))
                            .text_sm()
                            .muted();
                        } else {
                            ui.select(&mut draft.preset, preset_opts).w_fill();
                        }
                    });
            });

            // ---- 字幕 ----
            ui.container(card_style(&t)).children(|ui| {
                ui.row()
                    .w_fill()
                    .items_center()
                    .justify_between()
                    .children(|ui| {
                        section_label(ui, tr(lang, "字幕", "SUBTITLES"));
                        if ui
                            .button(tr(lang, "添加字幕", "Add subtitle"))
                            .icon(IconName::Plus)
                            .ghost()
                            .small()
                            .clicked()
                        {
                            add_group = true;
                        }
                    });
                ui.column().w_fill().gap(4).children(|ui| {
                    ui.switch(
                        &mut draft.add_subtitle,
                        tr(lang, "添加字幕流", "Add subtitle tracks"),
                    );
                    ui.text(tr(
                        lang,
                        "每条字幕会作为独立字幕轨封装进视频，可以添加多条。",
                        "Each entry is muxed as its own subtitle track; add as many as you need.",
                    ))
                    .text_sm()
                    .muted();
                });
                if draft.add_subtitle {
                    if draft.groups.is_empty() {
                        ui.container(
                            Style::column()
                                .w_fill()
                                .p(14)
                                .gap(4)
                                .items_center()
                                .rounded(t.radius)
                                .bg(t.muted),
                        )
                        .children(|ui| {
                            ui.text(tr(lang, "还没有字幕", "No subtitles yet"))
                                .text_sm()
                                .font_medium();
                            ui.text(tr(
                                lang,
                                "点击右上角「添加字幕」开始配置",
                                "Click “Add subtitle” above to start configuring",
                            ))
                            .text_sm()
                            .muted();
                        });
                    } else {
                        for (gi, group) in draft.groups.iter_mut().enumerate() {
                            let row_no = gi + 1;
                            ui.container(
                                Style::column()
                                    .w_fill()
                                    .p(12)
                                    .gap(10)
                                    .rounded(t.radius)
                                    .bg(t.muted.alpha(0.65))
                                    .border(1, t.border),
                            )
                            .children(|ui| {
                                ui.row().w_fill().items_center().gap(8).children(|ui| {
                                    ui.container(
                                        Style::row()
                                            .px(6)
                                            .py(2)
                                            .rounded(t.radius_sm)
                                            .bg(t.accent.alpha(0.12)),
                                    )
                                    .children(|ui| {
                                        ui.text(crate::tf!(
                                            lang,
                                            "字幕 {row_no}",
                                            "Subtitle {row_no}"
                                        ))
                                        .text_sm()
                                        .font_semibold()
                                        .text_color(t.accent);
                                    });
                                    ui.spacer();
                                    if ui
                                        .button(tr(lang, "移除", "Remove"))
                                        .icon(IconName::Trash)
                                        .ghost()
                                        .small()
                                        .clicked()
                                    {
                                        remove_group = Some(gi);
                                    }
                                });
                                ui.checkbox(
                                    &mut group.same_name,
                                    tr(
                                        lang,
                                        "使用与视频相同的文件名",
                                        "Use the same name as the video",
                                    ),
                                );
                                if group.same_name {
                                    ui.field(tr(lang, "后缀", "Suffix"))
                                        .required()
                                        .description(tr(
                                            lang,
                                            "在视频所在目录匹配 <视频名>.<后缀>，例如 srt、zh.srt、ass。",
                                            "Matches <video name>.<suffix> next to the video, e.g. srt, zh.srt, ass.",
                                        ))
                                        .children(|ui| {
                                            ui.text_input(&mut group.suffix)
                                                .placeholder("srt")
                                                .icon(IconName::FileText)
                                                .w_fill();
                                        });
                                } else {
                                    let mut choose_file = false;
                                    ui.field(tr(lang, "字幕文件", "Subtitle file"))
                                        .required()
                                        .description(tr(
                                            lang,
                                            "指定的字幕文件会对这一批所有视频生效。",
                                            "The chosen file is applied to every video in this batch.",
                                        ))
                                        .children(|ui| {
                                            ui.row()
                                                .w_fill()
                                                .gap(6)
                                                .items_center()
                                                .children(|ui| {
                                                    ui.text_input(&mut group.file)
                                                        .placeholder("/path/to/subs.srt")
                                                        .icon(IconName::FileText)
                                                        .w_fill();
                                                    if ui
                                                        .button(tr(lang, "选择文件", "Choose file"))
                                                        .icon(IconName::FileText)
                                                        .small()
                                                        .outline()
                                                        .clicked()
                                                    {
                                                        choose_file = true;
                                                    }
                                                });
                                        });
                                    if choose_file {
                                        let start = dialog_start(
                                            &expand_home(&group.file),
                                            workspace_dir,
                                        );
                                        ui.show_file_dialog(
                                            subtitle_file_dialog(gi),
                                            FileDialog::open_file()
                                                .title(tr(lang, "选择字幕文件", "Choose subtitle file"))
                                                .directory(start)
                                                .filter(
                                                    tr(lang, "字幕", "Subtitles"),
                                                    &["srt", "ass", "ssa", "vtt", "sub", "idx"],
                                                ),
                                        );
                                    }
                                }
                                ui.grid_cols(2).gap(10).children(|ui| {
                                    ui.field(tr(lang, "语言", "Language")).children(|ui| {
                                        ui.select(&mut group.language, &lang_options).w_fill();
                                    });
                                    ui.field(tr(lang, "轨道名称", "Track title"))
                                        .description(tr(
                                            lang,
                                            "留空时用所选语言的默认名称。",
                                            "Defaults to the name of the chosen language.",
                                        ))
                                        .children(|ui| {
                                            ui.text_input(&mut group.title)
                                                .placeholder(language_title(group.language))
                                                .icon(IconName::Tag)
                                                .w_fill();
                                        });
                                });
                                ui.checkbox(
                                    &mut group.default,
                                    tr(lang, "设为默认轨", "Set as default track"),
                                );
                            });
                        }
                    }
                }
            });

            // ---- 字体 ----
            ui.container(card_style(&t)).children(|ui| {
                section_label(ui, tr(lang, "字体", "FONTS"));
                ui.column().w_fill().gap(4).children(|ui| {
                    ui.switch(
                        &mut draft.add_fonts,
                        tr(lang, "内嵌字体到视频容器", "Embed fonts into the container"),
                    );
                    ui.text(tr(
                        lang,
                        "字体作为附件打包进容器，播放器可直接调用；只支持 mkv/mka。",
                        "Fonts are attached to the container so players can use them; mkv/mka only.",
                    ))
                    .text_sm()
                    .muted();
                });
                if draft.add_fonts {
                    let mut choose_fonts = false;
                    ui.field(tr(lang, "字体目录", "Font folder"))
                        .required()
                        .description(tr(
                            lang,
                            "选择存放 ttf/otf/ttc 字体的文件夹，目录下所有字体都会打包。",
                            "Pick the folder holding the ttf/otf/ttc fonts; every font in it is attached.",
                        ))
                        .children(|ui| {
                            ui.row().w_fill().gap(6).items_center().children(|ui| {
                                ui.text_input(&mut draft.fonts_dir)
                                    .placeholder("/path/to/fonts")
                                    .icon(IconName::FolderOpen)
                                    .w_fill();
                                if ui
                                    .button(tr(lang, "选择文件夹", "Choose folder"))
                                    .icon(IconName::FolderOpen)
                                    .small()
                                    .outline()
                                    .clicked()
                                {
                                    choose_fonts = true;
                                }
                            });
                        });
                    if choose_fonts {
                        let start = dialog_start(&expand_home(&draft.fonts_dir), workspace_dir);
                        ui.show_file_dialog(
                            FONTS_FOLDER_DIALOG,
                            folder_dialog(tr(lang, "选择字体文件夹", "Choose font folder"), &start),
                        );
                    }
                    font_list(ui, lang, draft);
                }
            });

            ui.container(card_style(&t)).children(|ui| {
                section_label(ui, tr(lang, "高级选项", "ADVANCED"));
                ui.column().w_fill().gap(4).children(|ui| {
                    ui.switch(
                        &mut draft.overwrite,
                        tr(
                            lang,
                            "允许覆盖已有输出文件",
                            "Allow overwriting existing outputs",
                        ),
                    );
                    ui.text(tr(
                        lang,
                        "默认禁止覆盖；这里的授权只对本次任务生效。",
                        "Overwrite is off by default; this permission applies to this task only.",
                    ))
                    .text_sm()
                    .muted();
                });
            });
        });
    });

    if add_group {
        draft.groups.push(empty_subtitle_group());
        draft.add_subtitle = true;
    }
    if let Some(index) = remove_group {
        draft.groups.remove(index);
    }

    let (hint, submit_label) = if auto_start {
        (
            tr(
                lang,
                "加入后会立即开始执行。",
                "The task starts immediately after being added.",
            ),
            tr(lang, "加入并开始", "Add & Start"),
        )
    } else {
        (
            tr(
                lang,
                "加入后停在等待状态，可在任务队列中开始。",
                "Added as queued; start it from the task queue.",
            ),
            tr(lang, "加入队列", "Add to Queue"),
        )
    };
    sheet_footer(ui, lang, hint, submit_label, IconName::Plus)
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
        Style::column()
            .w_fill()
            .gap(2)
            .p(8)
            .rounded(t.radius)
            .bg(t.muted.alpha(0.65))
            .border(1, t.border),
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
