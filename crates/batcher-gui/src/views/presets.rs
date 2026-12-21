//! 转码预设页：左侧数据库里的预设列表，右侧编辑器。

use batcher_core::command::parse_advance;
use batcher_core::model::Preset;
use cpui::{CursorIcon, IconName, Style, Ui};

use crate::app::Shell;
use crate::components::{card_style, divider, icon_tile, page_header, section_label};
use crate::i18n::{Lang, tr};
use crate::model::{
    AUDIOS, CODECS, RESOLUTIONS, SPEEDS, audio_index, audio_label, codec_index, codec_label,
    preset_icon, preset_summary, preset_tags, preset_uses_crf, resolution_index, resolution_label,
    speed_index, speed_label,
};
use crate::settings::selected_fill;
use crate::tf;

pub enum PresetAction {
    None,
    Save,
    Delete,
    Reset,
}

impl Shell {
    pub fn presets_page(&mut self, ui: &mut Ui<'_>) {
        let lang = self.settings.lang;
        let count = self.engine.presets.len();
        let builtin = self
            .engine
            .presets
            .iter()
            .filter(|preset| preset.builtin)
            .count();
        let mut create = false;
        let mut duplicate = false;
        page_header(
            ui,
            tr(lang, "转码预设", "Transcode Presets"),
            tf!(
                lang,
                "{count} 个预设 · {builtin} 个内置",
                "{count} presets · {builtin} built-in"
            ),
            |ui| {
                if ui
                    .button(tr(lang, "复制当前", "Duplicate"))
                    .icon(IconName::Copy)
                    .small()
                    .outline()
                    .clicked()
                {
                    duplicate = true;
                }
                if ui
                    .button(tr(lang, "新建预设", "New Preset"))
                    .icon(IconName::Plus)
                    .small()
                    .primary()
                    .clicked()
                {
                    create = true;
                }
            },
        );
        if create {
            self.create_preset();
            ui.toast(tr(lang, "已新建自定义预设", "New custom preset created"))
                .success();
        }
        if duplicate {
            self.duplicate_selected_preset();
            ui.toast(tr(lang, "已复制当前预设", "Preset duplicated"))
                .success();
        }

        let mut clicked = None;
        let mut action = PresetAction::None;
        let mut delete_requested: Option<usize> = None;
        {
            let Shell {
                engine,
                selected_preset,
                ..
            } = self;
            let presets = &mut engine.presets;
            let selected = (*selected_preset).min(presets.len().saturating_sub(1));
            ui.row().fill().min_h(0).children(|ui| {
                clicked = preset_list(ui, lang, presets, selected);
                ui.container(Style::default().w(1).h_fill().bg(ui.theme().border))
                    .children(|_| {});
                action = preset_editor(ui, lang, presets, selected);
            });
            if let Some(index) = clicked {
                *selected_preset = index;
            } else {
                *selected_preset = selected;
            }
            match action {
                PresetAction::Save => {}
                PresetAction::Reset => {}
                PresetAction::Delete => {
                    delete_requested = Some(*selected_preset);
                }
                PresetAction::None => {}
            }
        }

        match action {
            PresetAction::Save => {
                let invalid = self
                    .engine
                    .presets
                    .get(self.selected_preset)
                    .and_then(|preset| {
                        let args = preset
                            .command_args
                            .as_deref()
                            .unwrap_or(&preset.args)
                            .trim();
                        if args.is_empty() {
                            None
                        } else {
                            parse_advance(args).err()
                        }
                    });
                if let Some(error) = invalid {
                    ui.toast(tf!(
                        lang,
                        "自定义参数无效：{error}",
                        "Invalid custom arguments: {error}"
                    ))
                    .danger();
                } else {
                    match self.engine.save_presets() {
                        Ok(()) => {
                            ui.toast(tr(lang, "预设已保存", "Preset saved")).success();
                        }
                        Err(error) => {
                            ui.toast(error).danger();
                        }
                    }
                }
            }
            PresetAction::Reset => {
                self.reset_selected_preset();
                ui.toast(tr(lang, "已恢复内置默认值", "Built-in defaults restored"))
                    .success();
            }
            _ => {}
        }

        if let Some(index) = delete_requested {
            self.delete_preset_target = Some(index);
            ui.open_dialog(crate::app::DELETE_PRESET);
        }
    }
}

fn preset_list(ui: &mut Ui<'_>, lang: Lang, presets: &[Preset], selected: usize) -> Option<usize> {
    let t = ui.theme();
    let mut clicked = None;
    let count = presets.len();
    ui.column().w(264.0).h_fill().bg(t.surface).children(|ui| {
        ui.row()
            .w_fill()
            .px(12)
            .py(10)
            .items_center()
            .justify_between()
            .children(|ui| {
                section_label(ui, tr(lang, "预设列表", "PRESETS"));
                ui.text(tf!(lang, "{count} 项", "{count} items"))
                    .text_sm()
                    .muted();
            });
        divider(ui);
        if presets.is_empty() {
            ui.column().w_fill().p(24).items_center().children(|ui| {
                ui.empty(tr(lang, "还没有预设", "No presets yet"))
                    .description(tr(
                        lang,
                        "点击右上角「新建预设」创建",
                        "Use “New Preset” above to create one",
                    ));
            });
        } else {
            ui.scroll().fill().p(7).gap(3).children(|ui| {
                for (i, preset) in presets.iter().enumerate() {
                    let active = i == selected;
                    let color = if active { t.accent } else { t.muted_foreground };
                    ui.key(preset.id.clone(), |ui| {
                        let (_, response) = ui
                            .container(
                                Style::row()
                                    .w_fill()
                                    .px(8)
                                    .py(6)
                                    .gap(8)
                                    .items_center()
                                    .rounded(t.radius)
                                    .bg(if active { selected_fill(&t) } else { t.surface }),
                            )
                            .hover(|s| {
                                s.bg(if active {
                                    t.accent.alpha(0.22)
                                } else {
                                    t.muted
                                })
                            })
                            .children_with_response(|ui| {
                                icon_tile(ui, preset_icon(preset), color, 25.0);
                                ui.column().w_fill().gap(3).children(|ui| {
                                    ui.text(preset.name.as_str())
                                        .text_sm()
                                        .font_semibold()
                                        .w_fill()
                                        .truncate();
                                    ui.row().w_fill().gap(6).items_center().children(|ui| {
                                        ui.text(preset_tags(lang, preset))
                                            .text_sm()
                                            .muted()
                                            .w_fill()
                                            .truncate();
                                        ui.text(if preset.builtin {
                                            tr(lang, "内置", "Built-in")
                                        } else {
                                            tr(lang, "自定义", "Custom")
                                        })
                                        .text_sm()
                                        .muted();
                                    });
                                });
                            });
                        if response.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if response.clicked() {
                            clicked = Some(i);
                        }
                    });
                }
            });
        }
    });
    clicked
}

fn preset_editor(
    ui: &mut Ui<'_>,
    lang: Lang,
    presets: &mut [Preset],
    selected: usize,
) -> PresetAction {
    let t = ui.theme();
    let mut action = PresetAction::None;
    let Some(idx) = (selected < presets.len()).then_some(selected) else {
        ui.column()
            .w_fill()
            .h_fill()
            .items_center()
            .justify_center()
            .gap(8)
            .children(|ui| {
                ui.text(tr(lang, "没有选中的预设", "No preset selected"))
                    .font_semibold();
                ui.text(tr(
                    lang,
                    "在左侧选择一个预设，或新建自定义预设",
                    "Pick a preset on the left or create a custom one",
                ))
                .text_sm()
                .muted();
            });
        return action;
    };

    let codec_options: Vec<(usize, String)> = (0..CODECS.len())
        .map(|i| (i, codec_label(lang, i).to_string()))
        .collect();
    let speed_options: Vec<(usize, String)> = (0..SPEEDS.len())
        .map(|i| (i, speed_label(lang, i).to_string()))
        .collect();
    let resolution_options: Vec<(usize, String)> = (0..RESOLUTIONS.len())
        .map(|i| (i, resolution_label(lang, i).to_string()))
        .collect();
    let audio_options: Vec<(usize, String)> = (0..AUDIOS.len())
        .map(|i| (i, audio_label(lang, i).to_string()))
        .collect();

    let preset = &mut presets[idx];
    let uses_crf = preset_uses_crf(preset);
    ui.scroll().fill().children(|ui| {
        ui.column().w_fill().p(14).gap(10).children(|ui| {
            ui.row()
                .w_fill()
                .gap(16)
                .items_center()
                .justify_between()
                .children(|ui| {
                    ui.column().w_fill().gap(4).children(|ui| {
                        ui.text(preset.name.as_str())
                            .text_size(19.0)
                            .line_height(25.0)
                            .font_semibold()
                            .w_fill()
                            .truncate();
                        ui.text(preset.description.as_str())
                            .text_sm()
                            .muted()
                            .w_fill()
                            .truncate();
                    });
                    ui.row().gap(8).items_center().children(|ui| {
                        if preset.builtin {
                            if ui
                                .button(tr(lang, "恢复默认", "Reset"))
                                .icon(IconName::RotateCcw)
                                .outline()
                                .small()
                                .clicked()
                            {
                                action = PresetAction::Reset;
                            }
                        } else if ui
                            .button(tr(lang, "删除", "Delete"))
                            .icon(IconName::Trash)
                            .outline()
                            .small()
                            .clicked()
                        {
                            action = PresetAction::Delete;
                        }
                        if ui
                            .button(tr(lang, "保存预设", "Save Preset"))
                            .icon(IconName::Save)
                            .primary()
                            .small()
                            .clicked()
                        {
                            action = PresetAction::Save;
                        }
                    });
                });

            ui.container(card_style(&t)).children(|ui| {
                section_label(ui, tr(lang, "基本信息", "GENERAL"));
                ui.field(tr(lang, "预设名称", "Preset name"))
                    .children(|ui| {
                        ui.text_input(&mut preset.name).w_fill();
                    });
                ui.field(tr(lang, "说明", "Description")).children(|ui| {
                    ui.text_input(&mut preset.description).w_fill();
                });
            });

            ui.container(card_style(&t)).children(|ui| {
                section_label(ui, tr(lang, "视频", "VIDEO"));
                ui.grid_cols(2).gap(12).children(|ui| {
                    ui.field(tr(lang, "编码器", "Encoder")).children(|ui| {
                        let mut codec = codec_index(&preset.codec);
                        if ui.select(&mut codec, &codec_options).w_fill().changed() {
                            preset.codec = CODECS[codec].to_string();
                            if !preset_uses_crf(preset) {
                                preset.crf = 0.0;
                            } else if preset.crf <= 0.0 {
                                preset.crf = 20.0;
                            }
                        }
                    });
                    ui.field(tr(lang, "输出分辨率", "Output resolution"))
                        .children(|ui| {
                            let mut resolution = resolution_index(&preset.resolution);
                            if ui
                                .select(&mut resolution, &resolution_options)
                                .w_fill()
                                .changed()
                            {
                                preset.resolution = RESOLUTIONS[resolution].to_string();
                            }
                        });
                });
                if uses_crf {
                    ui.column().w_fill().gap(6).children(|ui| {
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .children(|ui| {
                                ui.text(tr(lang, "质量 (CRF)", "Quality (CRF)"))
                                    .text_sm()
                                    .muted();
                                ui.text(format!("{:.0}", preset.crf))
                                    .text_sm()
                                    .mono()
                                    .font_medium();
                            });
                        ui.slider(&mut preset.crf, 0.0..=51.0)
                            .step(1.0)
                            .aria_label(tr(lang, "质量 (CRF)", "Quality (CRF)"));
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .children(|ui| {
                                ui.text(tr(
                                    lang,
                                    "数值越小，画质越高",
                                    "Lower values keep more detail",
                                ))
                                .text_sm()
                                .muted();
                                ui.text(tr(
                                    lang,
                                    "数值越大，体积越小",
                                    "Higher values produce smaller files",
                                ))
                                .text_sm()
                                .muted();
                            });
                    });
                    ui.field(tr(lang, "编码速度", "Encoding speed"))
                        .children(|ui| {
                            let mut speed = speed_index(&preset.speed);
                            if ui.select(&mut speed, &speed_options).w_fill().changed() {
                                preset.speed = SPEEDS[speed].to_string();
                            }
                        });
                } else {
                    let hint = if preset.codec == "copy" {
                        tr(
                            lang,
                            "无损复制不会重新编码视频，画质与原片一致，CRF 与编码速度不生效。",
                            "Lossless copy does not re-encode video; CRF and speed do not apply.",
                        )
                    } else {
                        tr(
                            lang,
                            "ProRes 不适用 CRF，将按 ProRes 422 档位直接编码。",
                            "CRF does not apply to ProRes; output uses ProRes 422 directly.",
                        )
                    };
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
                            ui.text(hint).text_sm().muted().w_fill().line_height(19.0);
                        });
                }
            });

            ui.container(card_style(&t)).children(|ui| {
                section_label(ui, tr(lang, "音频与封装", "AUDIO & CONTAINER"));
                ui.field(tr(lang, "音频处理", "Audio handling"))
                    .children(|ui| {
                        let mut audio = audio_index(&preset.audio);
                        if ui.select(&mut audio, &audio_options).w_fill().changed() {
                            preset.audio = AUDIOS[audio].to_string();
                        }
                    });
                ui.column().w_fill().gap(4).children(|ui| {
                    ui.switch(
                        &mut preset.faststart,
                        tr(lang, "快速启动（+faststart）", "Fast start (+faststart)"),
                    );
                    ui.text(tr(
                        lang,
                        "将 moov 原子移到文件头部，便于网络播放。",
                        "Moves the moov atom to the front for faster web playback.",
                    ))
                    .text_sm()
                    .muted();
                });
                ui.column().w_fill().gap(4).children(|ui| {
                    ui.switch(
                        &mut preset.metadata,
                        tr(lang, "保留元数据与章节", "Preserve metadata & chapters"),
                    );
                    ui.text(tr(
                        lang,
                        "复制原片的标题、拍摄信息与章节标记。",
                        "Copies title, camera info and chapter markers from the source.",
                    ))
                    .text_sm()
                    .muted();
                });
            });

            ui.container(card_style(&t)).children(|ui| {
                section_label(ui, tr(lang, "自定义参数", "CUSTOM ARGUMENTS"));
                if let Some(args) = &mut preset.command_args {
                    ui.field(tr(lang, "完整 ffmpeg 参数", "Full ffmpeg arguments"))
                        .description(tr(lang, "这组参数会覆盖上方的编码设置。", "These arguments override the settings above."))
                        .children(|ui| { ui.text_input(args).w_fill(); });
                    if ui.button(tr(lang, "使用编码设置", "Use encoder settings")).outline().small().clicked() {
                        preset.command_args = None;
                    }
                    return;
                }
                ui.field(tr(lang, "额外 ffmpeg 参数", "Extra ffmpeg arguments"))
                    .description(tr(
                        lang,
                        "手动输入追加到转码命令末尾的参数，例如 -pix_fmt yuv420p10le -x265-params log-level=error。支持引号，不允许额外输入、输出或 -y。",
                        "Manually enter arguments appended to the ffmpeg command, e.g. -pix_fmt yuv420p10le -x265-params log-level=error. Quotes are supported; extra inputs, outputs and -y are not allowed.",
                    ))
                    .children(|ui| {
                        ui.text_input(&mut preset.args)
                            .placeholder("-pix_fmt yuv420p10le -x265-params log-level=error")
                            .w_fill();
                    });
            });

            let summary = preset_summary(preset);
            ui.container(
                Style::row()
                    .w_fill()
                    .p(12)
                    .gap(8)
                    .items_center()
                    .rounded(t.radius)
                    .bg(t.muted),
            )
            .children(|ui| {
                ui.icon(IconName::Terminal)
                    .size(14)
                    .text_color(t.muted_foreground);
                ui.text(summary.as_str())
                    .text_sm()
                    .mono()
                    .muted()
                    .w_fill()
                    .line_height(19.0);
            });
        });
    });
    action
}
