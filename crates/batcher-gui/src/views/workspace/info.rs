use crate::components::{divider, section_label};
use crate::engine::Engine;
use crate::i18n::{Lang, tr};
use crate::model::{FileEntry, stream_kind_icon, stream_kind_label};
use crate::tf;
use batcher_core::media::{MediaInfo, StreamKind, format_bitrate, format_size};
use cpui::{IconName, Sizing, Style, Ui};

pub(super) fn info_panel(ui: &mut Ui<'_>, lang: Lang, file: Option<&FileEntry>, engine: &Engine) {
    let t = ui.theme();
    ui.column()
        .fill()
        .min_w(0)
        .min_h(0)
        .bg(t.surface)
        .children(|ui| {
            let Some(file) = file else {
                ui.column()
                    .fill()
                    .p(16)
                    .items_center()
                    .justify_center()
                    .children(|ui| {
                        ui.empty(tr(lang, "没有可查看的文件", "No file to show"))
                            .icon(IconName::FileVideo);
                    });
                return;
            };
            let info = engine.probes.get(&file.path);
            let probe_error = engine.probe_errors.get(&file.path);
            ui.key(&file.path, |ui| {
                ui.scroll().fill().children(|ui| {
                    ui.column().w_fill().p(14).gap(11).children(|ui| {
                        let height = if ui.window_size().1 < 700.0 {
                            126.0
                        } else {
                            150.0
                        };
                        match engine.preview(&file.path) {
                            Some(Some(bitmap)) => {
                                ui.column()
                                    .w_fill()
                                    .h(height)
                                    .overflow_hidden()
                                    .rounded(t.radius)
                                    .bg(cpui::Color::hex(0x151719))
                                    .children(|ui| {
                                        ui.image(bitmap).size(Sizing::FILL, height).alt(tr(
                                            lang,
                                            "影片静帧",
                                            "Video still",
                                        ));
                                        if let Some(info) = info {
                                            ui.container(
                                                Style::row()
                                                    .absolute()
                                                    .right(7)
                                                    .bottom(7)
                                                    .px(5)
                                                    .py(2)
                                                    .rounded(t.radius_sm)
                                                    .bg(cpui::Color::hex(0x101415).alpha(0.80)),
                                            )
                                            .children(
                                                |ui| {
                                                    ui.text(info.duration_text())
                                                        .text_sm()
                                                        .text_color(cpui::Color::hex(0xfaf9f5))
                                                        .tabular_nums(true);
                                                },
                                            );
                                        }
                                    });
                            }
                            Some(None) => preview_placeholder(
                                ui,
                                height,
                                tr(lang, "无法显示影片静帧", "Video still unavailable"),
                            ),
                            None if probe_error.is_some() => preview_placeholder(
                                ui,
                                height,
                                tr(lang, "没有可用的预览", "No preview available"),
                            ),
                            None => {
                                ui.skeleton()
                                    .w_fill()
                                    .h(height)
                                    .rounded(t.radius)
                                    .children(|_| {});
                            }
                        }
                        ui.column().w_fill().gap(4).children(|ui| {
                            ui.text(&file.name)
                                .font_semibold()
                                .w_fill()
                                .truncate()
                                .tooltip(file.path.to_string_lossy());
                            let format = info
                                .and_then(|info| info.format.split(',').next())
                                .filter(|name| !name.is_empty());
                            let size =
                                format_size(file.size.or_else(|| info.and_then(|info| info.size)));
                            let summary =
                                format.map_or(size.clone(), |format| format!("{format} · {size}"));
                            ui.text(summary).text_sm().muted().w_fill().truncate();
                        });
                        divider(ui);
                        if let Some(info) = info {
                            media_details(ui, lang, info);
                        } else if let Some(error) = probe_error {
                            ui.text(tf!(lang, "探测失败：{error}", "Probe failed: {error}"))
                                .text_sm()
                                .text_color(t.danger)
                                .w_fill();
                        } else {
                            for width in [130.0, 176.0, 116.0] {
                                ui.skeleton()
                                    .w(width)
                                    .h(12)
                                    .rounded(t.radius_sm)
                                    .children(|_| {});
                            }
                        }
                    });
                });
            });
        });
}

fn preview_placeholder(ui: &mut Ui<'_>, height: f32, label: &str) {
    let t = ui.theme();
    ui.column()
        .w_fill()
        .h(height)
        .gap(6)
        .items_center()
        .justify_center()
        .bg(t.muted)
        .rounded(t.radius)
        .children(|ui| {
            ui.icon(IconName::FileVideo)
                .size(22)
                .text_color(t.muted_foreground);
            ui.text(label).text_sm().muted();
        });
}

fn media_details(ui: &mut Ui<'_>, lang: Lang, info: &MediaInfo) {
    let t = ui.theme();
    let fps = info
        .streams_of(StreamKind::Video)
        .find_map(|stream| stream.frame_rate)
        .map_or_else(|| "—".into(), |rate| format!("{rate:.3} fps"));
    ui.column().w_fill().gap(5).children(|ui| {
        for (label, value) in [
            (tr(lang, "时长", "Duration"), info.duration_text()),
            (
                tr(lang, "分辨率", "Resolution"),
                info.resolution().unwrap_or_else(|| "—".into()),
            ),
            (tr(lang, "帧率", "Frame rate"), fps),
            (
                tr(lang, "总体码率", "Bitrate"),
                format_bitrate(info.bit_rate),
            ),
        ] {
            ui.row()
                .w_fill()
                .items_center()
                .justify_between()
                .gap(6)
                .children(|ui| {
                    ui.text(label).text_sm().muted();
                    ui.text(&value)
                        .text_sm()
                        .tabular_nums(true)
                        .truncate()
                        .tooltip(&value);
                });
        }
    });
    divider(ui);
    let count = info.streams.len();
    ui.row()
        .w_fill()
        .items_center()
        .justify_between()
        .children(|ui| {
            section_label(ui, tr(lang, "媒体轨道", "Media tracks"));
            ui.text(tf!(lang, "{count} 条", "{count} tracks"))
                .text_sm()
                .muted();
        });
    ui.column().w_fill().children(|ui| {
        for (index, stream) in info.streams.iter().enumerate() {
            let kind = stream.kind.unwrap_or(StreamKind::Other);
            let headline = if stream.title.is_empty() {
                stream.headline()
            } else {
                stream.title.clone()
            };
            let codec = (!stream.title.is_empty()).then(|| stream.headline());
            let spec = stream.spec_line();
            let bitrate = stream
                .bit_rate
                .filter(|rate| *rate > 0)
                .map(|rate| format_bitrate(Some(rate)));
            let language = (stream.language != "und").then_some(stream.language.as_str());
            let default = stream
                .default_track
                .then_some(tr(lang, "默认轨", "Default"));
            let forced = stream.forced.then_some(tr(lang, "强制轨", "Forced"));
            let details = std::iter::once(stream_kind_label(lang, kind))
                .chain(codec.as_deref())
                .chain(bitrate.as_deref())
                .chain(language)
                .chain(default)
                .chain(forced)
                .chain([spec.as_str(), stream.file_name.as_str()])
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            if index > 0 {
                divider(ui);
            }
            ui.container(Style::row().w_fill().gap(8).py(8).items_start())
                .children(|ui| {
                    ui.icon(stream_kind_icon(kind))
                        .size(15)
                        .text_color(t.muted_foreground);
                    ui.column().w_fill().min_w(0).gap(3).children(|ui| {
                        ui.text(&headline)
                            .text_sm()
                            .font_medium()
                            .w_fill()
                            .truncate()
                            .tooltip(&headline);
                        ui.text(&details).text_sm().muted().w_fill();
                    });
                });
        }
    });
}
