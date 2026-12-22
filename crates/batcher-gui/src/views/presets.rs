//! 转码预设页：固定列表与操作栏，右侧滚动编辑。

use batcher_core::command::parse_advance;
use batcher_core::model::Preset;
use cpui::{CursorIcon, IconName, Style, Ui};

use crate::app::Shell;
use crate::components::{divider, ghost_icon, search_input, section_label};
use crate::i18n::{Lang, tr};
use crate::model::{
    AUDIOS, CODECS, RESOLUTIONS, SPEEDS, audio_index, audio_label, codec_index, codec_label,
    preset_summary, preset_tags, preset_uses_crf, resolution_index, resolution_label, speed_index,
    speed_label,
};
use crate::settings::selected_fill;
use crate::tf;

#[derive(PartialEq, Eq)]
enum PresetAction {
    New,
    Duplicate,
    Save,
    Delete,
    Reset,
}

impl Shell {
    pub fn presets_page(&mut self, ui: &mut Ui<'_>) {
        let lang = self.settings.lang;
        let mut action = None;
        let visible = visible_presets(&self.engine.presets, &self.preset_query);
        let selected = visible
            .contains(&self.selected_preset)
            .then_some(self.selected_preset)
            .or_else(|| visible.first().copied());
        let current = selected.and_then(|index| self.engine.presets.get(index));
        super::chrome::toolbar(ui, lang, |ui| {
            ui.row().w(190).children(|ui| {
                search_input(
                    ui,
                    &mut self.preset_query,
                    tr(lang, "筛选预设…", "Filter presets…"),
                );
            });
            if ghost_icon(ui, IconName::Plus, tr(lang, "新建预设", "New preset")) {
                action = Some(PresetAction::New);
            }
            ui.spacer();
            if let Some(preset) = current {
                if ghost_icon(
                    ui,
                    IconName::Copy,
                    tr(lang, "复制为新预设", "Duplicate preset"),
                ) {
                    action = Some(PresetAction::Duplicate);
                }
                if preset.builtin {
                    if ghost_icon(
                        ui,
                        IconName::RotateCcw,
                        tr(lang, "恢复默认", "Reset to defaults"),
                    ) {
                        action = Some(PresetAction::Reset);
                    }
                } else if ghost_icon(ui, IconName::Trash, tr(lang, "删除预设", "Delete preset"))
                {
                    action = Some(PresetAction::Delete);
                }
                if ui
                    .button(tr(lang, "保存预设", "Save Preset"))
                    .icon(IconName::Save)
                    .primary()
                    .small()
                    .clicked()
                {
                    action = Some(PresetAction::Save);
                }
            }
        });
        if let Some(index) = selected {
            self.selected_preset = index;
        }
        match action {
            Some(PresetAction::New) => {
                self.create_preset();
                self.preset_query.clear();
                ui.request_repaint();
            }
            Some(PresetAction::Duplicate) => {
                self.duplicate_selected_preset();
                self.preset_query.clear();
                ui.request_repaint();
            }
            Some(PresetAction::Reset) => {
                self.reset_selected_preset();
                ui.toast(tr(lang, "已恢复内置默认值", "Built-in defaults restored"))
                    .success();
            }
            Some(PresetAction::Delete) => {
                self.delete_preset_target = selected;
                ui.open_dialog(crate::app::DELETE_PRESET);
            }
            Some(PresetAction::Save) => {
                if let Some(preset) = current {
                    if let Some(error) = argument_error(preset, lang) {
                        ui.toast(error).danger();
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
            }
            None => {}
        }
        let visible = visible_presets(&self.engine.presets, &self.preset_query);
        let selected = visible
            .contains(&self.selected_preset)
            .then_some(self.selected_preset)
            .or_else(|| visible.first().copied());
        let t = ui.theme();
        let narrow = ui.window_size().0 < 1100.0;
        super::chrome::content_pane(ui, |ui| {
            ui.row().fill().min_h(0).children(|ui| {
                if let Some(index) =
                    preset_list(ui, lang, &self.engine.presets, &visible, selected, narrow)
                {
                    self.selected_preset = index;
                    ui.request_repaint();
                }
                ui.column().w(1).h_fill().bg(t.border).children(|_| {});
                if let Some(index) = selected {
                    let preset = &mut self.engine.presets[index];
                    let id = preset.id.clone();
                    ui.key(id, |ui| preset_editor(ui, lang, preset));
                }
            });
        });
    }
}

fn visible_presets(presets: &[Preset], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    presets
        .iter()
        .enumerate()
        .filter(|(_, preset)| {
            query.is_empty()
                || [&preset.name, &preset.codec]
                    .iter()
                    .any(|text| text.to_lowercase().contains(&query))
        })
        .map(|(index, _)| index)
        .collect()
}

fn preset_list(
    ui: &mut Ui<'_>,
    lang: Lang,
    presets: &[Preset],
    visible: &[usize],
    selected: Option<usize>,
    narrow: bool,
) -> Option<usize> {
    let t = ui.theme();
    let mut clicked = None;
    ui.column()
        .h_fill()
        .w(if narrow { 228 } else { 264 })
        .bg(t.surface)
        .children(|ui| {
            if visible.is_empty() {
                ui.column()
                    .fill()
                    .p(14)
                    .justify_center()
                    .items_center()
                    .children(|ui| {
                        ui.empty(tr(lang, "没有匹配的预设", "No matching presets"))
                            .icon(IconName::Search);
                    });
                return;
            }
            ui.scroll().fill().p(8).children(|ui| {
                for (builtin, label) in [
                    (true, tr(lang, "内置", "Built-in")),
                    (false, tr(lang, "自定义", "Custom")),
                ] {
                    let mut indices = visible
                        .iter()
                        .copied()
                        .filter(|index| presets[*index].builtin == builtin)
                        .peekable();
                    if indices.peek().is_none() {
                        continue;
                    }
                    ui.column()
                        .px(8)
                        .py(8)
                        .children(|ui| section_label(ui, label));
                    for index in indices {
                        let preset = &presets[index];
                        let fill = if selected == Some(index) {
                            selected_fill(&t)
                        } else {
                            t.surface
                        };
                        ui.key(index, |ui| {
                            let (_, response) = ui
                                .container(
                                    Style::column()
                                        .w_fill()
                                        .px(8)
                                        .py(7)
                                        .gap(3)
                                        .rounded(t.radius)
                                        .bg(fill),
                                )
                                .hover(|style| {
                                    style.bg(if selected == Some(index) {
                                        fill
                                    } else {
                                        t.muted
                                    })
                                })
                                .children_with_response(|ui| {
                                    ui.text(&preset.name)
                                        .text_sm()
                                        .font_semibold()
                                        .w_fill()
                                        .truncate()
                                        .tooltip(&preset.name);
                                    let tags = preset_tags(lang, preset);
                                    ui.text(&tags)
                                        .text_sm()
                                        .muted()
                                        .w_fill()
                                        .truncate()
                                        .tooltip(&tags);
                                });
                            if response.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if response.clicked() {
                                clicked = Some(index);
                            }
                        });
                    }
                }
            });
        });
    clicked
}

fn preset_editor(ui: &mut Ui<'_>, lang: Lang, preset: &mut Preset) {
    let t = ui.theme();
    ui.column().fill().min_w(0).min_h(0).children(|ui| {
        ui.scroll().fill().children(|ui| {
            ui.column().w_fill().p(16).gap(11).children(|ui| {
                ui.field(tr(lang, "预设名称", "Preset name"))
                    .children(|ui| {
                        ui.text_input(&mut preset.name).small().w_fill();
                    });
                ui.field(tr(lang, "说明", "Description")).children(|ui| {
                    ui.text_input(&mut preset.description).small().w_fill();
                });
                divider(ui);
                let was_custom = preset.command_args.is_some();
                let mut custom = was_custom as usize;
                ui.segmented(&mut custom)
                    .small()
                    .aria_label(tr(lang, "参数来源", "Argument source"))
                    .children(|group| {
                        group.item(0, tr(lang, "编码设置", "Encoder settings"));
                        group.item(1, tr(lang, "完整参数", "Full arguments"));
                    });
                if (custom != 0) != was_custom {
                    preset.command_args = (custom != 0).then(|| preset_summary(preset));
                }
                if let Some(args) = &mut preset.command_args {
                    ui.field(tr(lang, "完整 FFmpeg 参数", "Full FFmpeg arguments"))
                        .children(|ui| {
                            ui.textarea(args).mono().multiline(4).w_fill();
                        });
                    ui.text(tr(
                        lang,
                        "完整参数会覆盖编码设置。",
                        "Full arguments replace the encoder settings.",
                    ))
                    .text_sm()
                    .muted();
                } else {
                    encoder_settings(ui, lang, preset);
                }
            });
        });
        divider(ui);
        ui.column()
            .w_fill()
            .px(16)
            .py(9)
            .gap(4)
            .bg(t.surface)
            .children(|ui| {
                let summary = preset_summary(preset);
                let error = argument_error(preset, lang);
                ui.row().w_fill().items_center().gap(6).children(|ui| {
                    section_label(
                        ui,
                        tr(lang, "生效的 FFmpeg 参数", "Effective FFmpeg arguments"),
                    );
                    ui.spacer();
                    if ghost_icon(ui, IconName::Copy, tr(lang, "复制参数", "Copy arguments")) {
                        ui.copy_text(&summary);
                    }
                });
                if let Some(error) = error {
                    ui.text(error).text_sm().muted().w_fill().line_clamp(2);
                }
                ui.text(&summary)
                    .mono()
                    .text_sm()
                    .w_fill()
                    .line_clamp(3)
                    .tooltip(&summary)
                    .selectable();
            });
    });
}

fn argument_error(preset: &Preset, lang: Lang) -> Option<String> {
    let args = preset
        .command_args
        .as_deref()
        .unwrap_or(&preset.args)
        .trim();
    if args.is_empty() {
        return preset.command_args.is_some().then(|| {
            tr(
                lang,
                "完整参数不能为空。",
                "Full arguments cannot be empty.",
            )
            .into()
        });
    }
    parse_advance(args)
        .err()
        .map(|error| tf!(lang, "参数无效：{error}", "Invalid arguments: {error}"))
}

fn encoder_settings(ui: &mut Ui<'_>, lang: Lang, preset: &mut Preset) {
    let codec_options: Vec<_> = (0..CODECS.len())
        .map(|index| (index, codec_label(lang, index)))
        .collect();
    let resolution_options: Vec<_> = (0..RESOLUTIONS.len())
        .map(|index| (index, resolution_label(lang, index)))
        .collect();
    let speed_options: Vec<_> = (0..SPEEDS.len())
        .map(|index| (index, speed_label(lang, index)))
        .collect();
    let audio_options: Vec<_> = (0..AUDIOS.len())
        .map(|index| (index, audio_label(lang, index)))
        .collect();
    ui.grid_cols(2).gap(10).children(|ui| {
        ui.field(tr(lang, "视频编码器", "Video encoder"))
            .children(|ui| {
                let mut codec = codec_index(&preset.codec);
                if ui
                    .select(&mut codec, &codec_options)
                    .small()
                    .w_fill()
                    .changed()
                {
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
                    .small()
                    .w_fill()
                    .changed()
                {
                    preset.resolution = RESOLUTIONS[resolution].into();
                }
            });
        if preset_uses_crf(preset) {
            ui.field(tr(lang, "质量（CRF）", "Quality (CRF)"))
                .children(|ui| {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.column().w_fill().children(|ui| {
                            ui.slider(&mut preset.crf, 0.0..=51.0)
                                .step(1.0)
                                .aria_label(tr(lang, "质量（CRF）", "Quality (CRF)"));
                        });
                        ui.text(format!("{:.0}", preset.crf))
                            .text_sm()
                            .tabular_nums(true);
                    });
                });
            ui.field(tr(lang, "编码速度", "Encoding speed"))
                .children(|ui| {
                    let mut speed = speed_index(&preset.speed);
                    if ui
                        .select(&mut speed, &speed_options)
                        .small()
                        .w_fill()
                        .changed()
                    {
                        preset.speed = SPEEDS[speed].into();
                    }
                });
        }
        ui.field(tr(lang, "音频处理", "Audio handling"))
            .children(|ui| {
                let mut audio = audio_index(&preset.audio);
                if ui
                    .select(&mut audio, &audio_options)
                    .small()
                    .w_fill()
                    .changed()
                {
                    preset.audio = AUDIOS[audio].into();
                }
            });
        ui.column().w_fill().pt(5).gap(5).children(|ui| {
            ui.switch(
                &mut preset.faststart,
                tr(lang, "快速启动（+faststart）", "Fast start (+faststart)"),
            );
            ui.switch(
                &mut preset.metadata,
                tr(lang, "保留元数据与章节", "Preserve metadata & chapters"),
            );
        });
    });
    ui.field(tr(lang, "额外 FFmpeg 参数", "Extra FFmpeg arguments"))
        .children(|ui| {
            ui.text_input(&mut preset.args)
                .placeholder("-pix_fmt yuv420p10le")
                .small()
                .mono()
                .w_fill();
        });
}
