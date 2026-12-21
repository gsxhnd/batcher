use super::path::{
    dialog_start, dir_suggestion_row, expand_home, folder_dialog, smart_dir_suggestions,
    sync_output_with_source,
};
use super::{SheetAction, render_form_error, sheet_footer};
use crate::app::empty_subtitle_group;
use crate::components::{card_style, section_label};
use crate::i18n::{Lang, tr};
use crate::model::{LANGUAGES, TaskDraft, language_label};
use cpui::{IconName, Style, Ui};
use std::path::Path;

const SOURCE_FOLDER_DIALOG: &str = "new-task-source-folder";
const OUTPUT_FOLDER_DIALOG: &str = "new-task-output-folder";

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

            ui.container(card_style(&t)).children(|ui| {
                ui.row()
                    .w_fill()
                    .items_center()
                    .justify_between()
                    .children(|ui| {
                        section_label(ui, tr(lang, "字幕与字体", "SUBTITLES & FONTS"));
                        if ui
                            .button(tr(lang, "添加字幕组", "Add group"))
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
                        &mut draft.burn_subtitles,
                        tr(
                            lang,
                            "内嵌字幕并附加字体",
                            "Embed subtitles and attach fonts",
                        ),
                    );
                    ui.text(tr(
                        lang,
                        "转码、字幕和字体会合并到同一条 ffmpeg 命令里。",
                        "Transcode, subtitles and fonts are combined into one ffmpeg command.",
                    ))
                    .text_sm()
                    .muted();
                });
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
                        ui.text(tr(lang, "还没有字幕组", "No subtitle groups yet"))
                            .text_sm()
                            .font_medium();
                        ui.text(tr(
                            lang,
                            "点击右上角「添加字幕组」开始配置",
                            "Click “Add group” above to start configuring",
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
                                        "字幕组 {row_no}",
                                        "Subtitle group {row_no}"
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
                            ui.grid_cols(2).gap(10).children(|ui| {
                                ui.field(tr(lang, "字幕文件", "Subtitle file"))
                                    .required()
                                    .children(|ui| {
                                        ui.text_input(&mut group.subtitle)
                                            .placeholder(tr(
                                                lang,
                                                "正片.srt / .ass",
                                                "subs.srt / .ass",
                                            ))
                                            .icon(IconName::FileText)
                                            .w_fill();
                                    });
                                ui.field(tr(lang, "字体", "Font")).children(|ui| {
                                    ui.text_input(&mut group.font)
                                        .placeholder(tr(lang, "思源黑体 CN Medium", "Inter Medium"))
                                        .icon(IconName::FileFont)
                                        .w_fill();
                                });
                            });
                            ui.row().w_fill().gap(12).items_end().children(|ui| {
                                ui.column().w_fill().gap(6).children(|ui| {
                                    ui.field(tr(lang, "语言", "Language")).children(|ui| {
                                        ui.select(&mut group.language, &lang_options).w_fill();
                                    });
                                });
                                ui.container(Style::default().pb(7.0)).children(|ui| {
                                    ui.checkbox(
                                        &mut group.default,
                                        tr(lang, "设为默认轨", "Set as default track"),
                                    );
                                });
                            });
                        });
                    }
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
