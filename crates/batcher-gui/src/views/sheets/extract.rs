use super::{SheetAction, render_form_error, sheet_footer};
use crate::components::{card_style, divider, section_label};
use crate::i18n::{Lang, tr};
use crate::model::ExtractDraft;
use cpui::{IconName, Ui};

pub fn extract_form(
    ui: &mut Ui<'_>,
    lang: Lang,
    draft: &mut ExtractDraft,
    form_error: &str,
) -> SheetAction {
    let t = ui.theme();
    ui.scroll().fill().children(|ui| {
        ui.column().w_fill().pb(16).gap(16).children(|ui| {
            render_form_error(ui, form_error);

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
    sheet_footer(
        ui,
        lang,
        tr(
            lang,
            "将作为一个独立任务加入队列。",
            "Added to the queue as a separate task.",
        ),
        tr(lang, "创建提取任务", "Create Extraction"),
        IconName::Scissors,
    )
}

fn extract_row(ui: &mut Ui<'_>, checked: &mut bool, label: &str, icon: IconName) {
    let t = ui.theme();
    ui.row().w_fill().gap(10).items_center().children(|ui| {
        ui.icon(icon).size(15).text_color(t.muted_foreground);
        ui.checkbox(checked, label);
    });
}
