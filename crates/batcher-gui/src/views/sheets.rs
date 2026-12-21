//! 新建任务与提取任务的侧边表单。

use std::path::{Path, PathBuf};

use cpui::{FileDialog, IconName, Style, Ui};

use crate::app::empty_subtitle_group;
use crate::components::{card_style, divider, section_label};
use crate::i18n::{Lang, tr};
use crate::model::{ExtractDraft, LANGUAGES, TaskDraft, language_label};

const SOURCE_FOLDER_DIALOG: &str = "new-task-source-folder";
const OUTPUT_FOLDER_DIALOG: &str = "new-task-output-folder";

pub enum SheetAction {
    None,
    Cancel,
    Submit,
}

fn expand_home(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        return home_dir().unwrap_or_else(|| PathBuf::from("~"));
    }
    if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
        && let Some(home) = home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(trimmed)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn child_dir_suggestions(dir: &Path, prefix: &str, limit: usize) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let needle = prefix.to_lowercase();
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    let mut out = Vec::new();
    for path in dirs {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if name.starts_with('.') && !needle.starts_with('.') {
            continue;
        }
        if needle.is_empty() || name.starts_with(&needle) {
            out.push(path);
        }
        if out.len() >= limit {
            break;
        }
    }
    out
}

fn smart_dir_suggestions(
    input: &str,
    workspace_dir: &Path,
    source_hint: Option<&Path>,
    is_output: bool,
) -> Vec<PathBuf> {
    let raw = input.trim();
    let expanded = expand_home(raw);
    let mut out = Vec::new();
    let mut push = |path: PathBuf| {
        if !out.contains(&path) {
            out.push(path);
        }
    };
    if !raw.is_empty() {
        if expanded.is_dir() {
            for child in child_dir_suggestions(&expanded, "", 4) {
                push(child);
            }
            if let Some(parent) = expanded
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty() && parent.is_dir())
            {
                push(parent.to_path_buf());
            }
        } else {
            let parent = expanded
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            let prefix = expanded
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            for child in child_dir_suggestions(&parent, &prefix, 4) {
                push(child);
            }
            if parent.is_dir() {
                push(parent);
            }
        }
    }
    if is_output {
        if let Some(source) = source_hint {
            for name in ["result", "output"] {
                let candidate = source.join(name);
                if candidate.is_dir() {
                    push(candidate);
                }
            }
        }
        let workspace_result = workspace_dir.join("result");
        if workspace_result.is_dir() {
            push(workspace_result);
        }
    } else if workspace_dir.is_dir() {
        for child in child_dir_suggestions(workspace_dir, "", 3) {
            push(child);
        }
        push(workspace_dir.to_path_buf());
    }
    out.truncate(6);
    out
}

fn suggestion_label(path: &Path, current_input: &str, workspace_dir: &Path, lang: Lang) -> String {
    if path == workspace_dir {
        return tr(lang, "工作区根目录", "Workspace").to_string();
    }
    if let Ok(relative) = path.strip_prefix(workspace_dir)
        && !relative.as_os_str().is_empty()
    {
        return relative.to_string_lossy().into_owned();
    }
    let expanded = expand_home(current_input);
    if expanded.parent() == Some(path) {
        return tr(lang, "上级目录", "Parent folder").to_string();
    }
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

fn dir_suggestion_row(
    ui: &mut Ui<'_>,
    lang: Lang,
    suggestions: &[PathBuf],
    current_input: &str,
    workspace_dir: &Path,
) -> Option<PathBuf> {
    if suggestions.is_empty() {
        return None;
    }
    let mut chosen = None;
    let muted = ui.theme().muted_foreground;
    ui.row().w_fill().gap(6).items_center().children(|ui| {
        ui.icon(IconName::Info).size(12).text_color(muted);
        ui.text(tr(lang, "智能提示", "Suggestions"))
            .text_sm()
            .muted();
        for path in suggestions.iter().take(4) {
            let label = suggestion_label(path, current_input, workspace_dir, lang);
            if ui
                .button(label)
                .icon(IconName::Folder)
                .small()
                .ghost()
                .tooltip(path.to_string_lossy().into_owned())
                .clicked()
            {
                chosen = Some(path.clone());
            }
        }
    });
    chosen
}

fn sync_output_with_source(draft: &mut TaskDraft, old_source: &str) {
    let old_auto = expand_home(old_source).join("result");
    let current_output = expand_home(&draft.output);
    if draft.output.trim().is_empty() || current_output == old_auto {
        draft.output = expand_home(&draft.source)
            .join("result")
            .to_string_lossy()
            .into_owned();
    }
}

fn dialog_start(path: &Path, fallback: &Path) -> PathBuf {
    if path.is_dir() {
        return path.to_path_buf();
    }
    if let Some(parent) = path.parent()
        && parent.is_dir()
    {
        return parent.to_path_buf();
    }
    if fallback.is_dir() {
        return fallback.to_path_buf();
    }
    PathBuf::from(".")
}

fn folder_dialog(title: impl Into<String>, start: &Path) -> FileDialog {
    FileDialog::open_folder()
        .title(title.into())
        .directory(start.to_path_buf())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("batcher-gui-sheets-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn smart_suggestions_complete_prefix_and_workspace_children() {
        let root = temp_dir("suggest");
        std::fs::create_dir_all(root.join("clips")).unwrap();
        std::fs::create_dir_all(root.join("result")).unwrap();
        let suggestions = smart_dir_suggestions("", &root, None, false);
        assert!(suggestions.contains(&root.join("clips")));
        assert!(suggestions.contains(&root));

        let partial = format!("{}/cl", root.display());
        let completed = smart_dir_suggestions(&partial, &root, None, false);
        assert!(completed.contains(&root.join("clips")));

        let source = root.join("clips");
        let outputs = smart_dir_suggestions("", &root, Some(&source), true);
        assert!(outputs.contains(&root.join("result")));
    }

    #[test]
    fn output_follows_source_only_when_not_customized() {
        let mut draft = TaskDraft::new("/videos/old", "/videos/old/result");
        draft.source = "/videos/new".into();
        sync_output_with_source(&mut draft, "/videos/old");
        assert_eq!(draft.output, "/videos/new/result");

        let mut custom = TaskDraft::new("/videos/old", "/custom/out");
        custom.source = "/videos/new".into();
        sync_output_with_source(&mut custom, "/videos/old");
        assert_eq!(custom.output, "/custom/out");
    }

    #[test]
    fn folder_dialog_uses_existing_directory_as_start() {
        let root = temp_dir("dialog");
        let dialog = folder_dialog("Choose", &root);
        assert_eq!(dialog.directory.as_deref(), Some(root.as_path()));
    }
}
