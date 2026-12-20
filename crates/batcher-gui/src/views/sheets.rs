//! 新建任务与提取任务的侧边表单。

use cpui::{IconName, Style, Ui};

use crate::app::empty_subtitle_group;
use crate::components::{card_style, divider, section_label};
use crate::i18n::{Lang, tr};
use crate::model::{ExtractDraft, LANGUAGES, TaskDraft, language_label};

pub enum SheetAction {
    None,
    Cancel,
    Submit,
}

pub fn new_task_form(
    ui: &mut Ui<'_>,
    lang: Lang,
    draft: &mut TaskDraft,
    preset_opts: &[(usize, String)],
    auto_start: bool,
    form_error: &str,
) -> SheetAction {
    let t = ui.theme();
    let mut action = SheetAction::None;
    let mut add_group = false;
    let mut remove_group: Option<usize> = None;
    let lang_options: Vec<(usize, String)> = (0..LANGUAGES.len())
        .map(|i| (i, language_label(lang, i).to_string()))
        .collect();

    ui.scroll().fill().children(|ui| {
        ui.column().w_fill().pb(16).gap(16).children(|ui| {
            if !form_error.is_empty() {
                ui.row()
                    .w_fill()
                    .gap(8)
                    .items_start()
                    .p(10)
                    .rounded(t.radius)
                    .bg(t.danger.alpha(0.08))
                    .children(|ui| {
                        ui.icon(IconName::Warning).size(14).text_color(t.danger);
                        ui.text(form_error)
                            .text_sm()
                            .text_color(t.danger)
                            .w_fill()
                            .line_height(19.0);
                    });
            }

            ui.container(card_style(&t)).children(|ui| {
                section_label(ui, tr(lang, "源与输出", "SOURCE & OUTPUT"));
                ui.field(tr(lang, "源视频目录", "Source folder"))
                    .required()
                    .description(tr(
                        lang,
                        "扫描该目录下的视频文件；也可以直接填一个视频文件。",
                        "Scans videos in this folder; a single video file also works.",
                    ))
                    .children(|ui| {
                        ui.text_input(&mut draft.source)
                            .placeholder("/path/to/videos")
                            .icon(IconName::FolderOpen)
                            .w_fill();
                    });
                ui.field(tr(lang, "输出目录", "Output folder"))
                    .children(|ui| {
                        ui.text_input(&mut draft.output)
                            .placeholder("/path/to/result")
                            .icon(IconName::Folder)
                            .w_fill();
                    });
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

    divider(ui);
    ui.row()
        .w_fill()
        .pt(14)
        .gap(8)
        .items_center()
        .justify_between()
        .children(|ui| {
            ui.text(if auto_start {
                tr(
                    lang,
                    "加入后会立即开始执行。",
                    "The task starts immediately after being added.",
                )
            } else {
                tr(
                    lang,
                    "加入后停在等待状态，可在任务队列中开始。",
                    "Added as queued; start it from the task queue.",
                )
            })
            .text_sm()
            .muted();
            ui.row().gap(8).items_center().children(|ui| {
                if ui.button(tr(lang, "取消", "Cancel")).outline().clicked() {
                    action = SheetAction::Cancel;
                }
                let submit_label = if auto_start {
                    tr(lang, "加入并开始", "Add & Start")
                } else {
                    tr(lang, "加入队列", "Add to Queue")
                };
                if ui
                    .button(submit_label)
                    .icon(IconName::Plus)
                    .primary()
                    .clicked()
                {
                    action = SheetAction::Submit;
                }
            });
        });
    action
}

pub fn extract_form(
    ui: &mut Ui<'_>,
    lang: Lang,
    draft: &mut ExtractDraft,
    form_error: &str,
) -> SheetAction {
    let t = ui.theme();
    let mut action = SheetAction::None;
    ui.scroll().fill().children(|ui| {
        ui.column().w_fill().pb(16).gap(16).children(|ui| {
            if !form_error.is_empty() {
                ui.row()
                    .w_fill()
                    .gap(8)
                    .items_start()
                    .p(10)
                    .rounded(t.radius)
                    .bg(t.danger.alpha(0.08))
                    .children(|ui| {
                        ui.icon(IconName::Warning).size(14).text_color(t.danger);
                        ui.text(form_error)
                            .text_sm()
                            .text_color(t.danger)
                            .w_fill()
                            .line_height(19.0);
                    });
            }

            ui.container(card_style(&t)).children(|ui| {
                section_label(ui, tr(lang, "源文件", "SOURCE"));
                ui.field(tr(lang, "视频路径", "Video path"))
                    .required()
                    .description(tr(
                        lang,
                        "只提取当前这一个视频，不会处理左侧勾选的其他文件。",
                        "Extracts only this video and ignores other checked files.",
                    ))
                    .children(|ui| {
                        ui.text_input(&mut draft.source)
                            .placeholder("/path/to/video.mp4")
                            .icon(IconName::FileVideo)
                            .w_fill();
                    });
                ui.text(tr(
                    lang,
                    "输出会写到源文件所在目录的 result/ 下，封装为 MKV。",
                    "Output goes to result/ next to the source file, as MKV.",
                ))
                .text_sm()
                .muted();
            });

            ui.container(card_style(&t)).children(|ui| {
                section_label(ui, tr(lang, "要提取的流", "STREAMS TO EXTRACT"));
                extract_row(
                    ui,
                    &mut draft.video,
                    tr(lang, "视频流", "Video stream"),
                    IconName::Video,
                );
                divider(ui);
                extract_row(
                    ui,
                    &mut draft.audio,
                    tr(lang, "音频流", "Audio stream"),
                    IconName::Music,
                );
                divider(ui);
                extract_row(
                    ui,
                    &mut draft.subtitle,
                    tr(lang, "字幕流", "Subtitle streams"),
                    IconName::FileText,
                );
                divider(ui);
                extract_row(
                    ui,
                    &mut draft.overwrite,
                    tr(
                        lang,
                        "允许覆盖已有输出",
                        "Allow overwriting existing output",
                    ),
                    IconName::Alert,
                );
            });

            ui.row()
                .w_fill()
                .gap(8)
                .items_start()
                .p(10)
                .rounded(t.radius)
                .bg(t.muted)
                .children(|ui| {
                    ui.icon(IconName::Info)
                        .size(14)
                        .text_color(t.muted_foreground);
                    ui.text(tr(
                        lang,
                        "提取只重新封装勾选的流，不重新编码视频与音频。",
                        "Extraction remuxes selected streams without re-encoding video or audio.",
                    ))
                    .text_sm()
                    .muted()
                    .w_fill()
                    .line_height(19.0);
                });
        });
    });
    divider(ui);
    ui.row()
        .w_fill()
        .pt(14)
        .gap(8)
        .items_center()
        .justify_between()
        .children(|ui| {
            ui.text(tr(
                lang,
                "将作为一个独立任务加入队列。",
                "Added to the queue as a separate task.",
            ))
            .text_sm()
            .muted();
            ui.row().gap(8).items_center().children(|ui| {
                if ui.button(tr(lang, "取消", "Cancel")).outline().clicked() {
                    action = SheetAction::Cancel;
                }
                if ui
                    .button(tr(lang, "创建提取任务", "Create Extraction"))
                    .icon(IconName::Scissors)
                    .primary()
                    .clicked()
                {
                    action = SheetAction::Submit;
                }
            });
        });
    action
}

fn extract_row(ui: &mut Ui<'_>, checked: &mut bool, label: &str, icon: IconName) {
    let t = ui.theme();
    ui.row().w_fill().gap(10).items_center().children(|ui| {
        ui.icon(icon).size(15).text_color(t.muted_foreground);
        ui.checkbox(checked, label);
    });
}
