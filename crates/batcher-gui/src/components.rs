use std::fmt::Display;

use batcher_core::model::Task;
use cpui::{Color, IconName, Rect, Sizing, Style, Theme, Ui};

use crate::i18n::Lang;
use crate::model::{Status, StatusExt};
use crate::settings::{chrome_color, selected_fill};

pub fn card_style(t: &Theme) -> Style {
    Style::column()
        .w_fill()
        .p(12)
        .gap(10)
        .bg(t.surface)
        .border(1, t.border)
        .rounded(t.radius_lg)
}

pub fn page_header<'a>(
    ui: &mut Ui<'a>,
    title: &str,
    subtitle: impl Display,
    actions: impl FnOnce(&mut Ui<'a>),
) {
    let t = ui.theme();
    ui.column().w_fill().children(|ui| {
        ui.row()
            .w_fill()
            .px(16)
            .py(12)
            .gap(16)
            .items_center()
            .justify_between()
            .children(|ui| {
                ui.column().w_fill().min_w(0).gap(3).children(|ui| {
                    ui.text(title)
                        .text_size(21.0)
                        .line_height(25.0)
                        .font_semibold();
                    let subtitle = subtitle.to_string();
                    ui.text(&subtitle)
                        .w_fill()
                        .text_sm()
                        .muted()
                        .truncate()
                        .tooltip(&subtitle);
                });
                ui.row().gap(8).items_center().children(actions);
            });
        ui.container(Style::default().w_fill().h(1).bg(t.border))
            .children(|_| {});
    });
}

pub fn divider(ui: &mut Ui<'_>) {
    let t = ui.theme();
    ui.container(Style::default().w_fill().h(1).bg(t.border))
        .children(|_| {});
}

pub fn nav_item<T: Copy + PartialEq>(
    ui: &mut Ui<'_>,
    current: &mut T,
    value: T,
    label: &str,
    icon: IconName,
    badge: Option<usize>,
) {
    let t = ui.theme();
    let item_theme = Theme {
        muted: chrome_color(&t).mix(t.accent, selected_fill(&t).a),
        foreground: if *current == value {
            t.accent
        } else {
            t.foreground
        },
        ..t
    };
    ui.with_theme(item_theme, |ui| {
        let item = ui.sidebar_item(current, value, label).icon(icon);
        if let Some(count) = badge {
            item.badge(count).response();
        }
    });
}

pub fn pill<'a>(ui: &mut Ui<'a>, label: impl Display, color: Color) -> cpui::Response {
    ui.container(
        Style::row()
            .px(8)
            .py(2)
            .gap(5)
            .items_center()
            .rounded(999)
            .bg(color.alpha(0.12)),
    )
    .children_with_response(|ui| {
        ui.container(Style::default().w(6).h(6).rounded(3).bg(color))
            .children(|_| {});
        ui.text(label).text_sm().text_color(color).font_medium();
    })
    .1
}

pub fn status_pill(ui: &mut Ui<'_>, status: Status, lang: Lang) -> cpui::Response {
    let color = status.color(&ui.theme());
    pill(ui, status.label_for(lang), color)
}

pub fn icon_tile(ui: &mut Ui<'_>, icon: IconName, color: Color, side: f32) -> cpui::Response {
    ui.container(
        Style::row()
            .w(side)
            .h(side)
            .items_center()
            .justify_center()
            .rounded((side * 0.28).min(10.0))
            .bg(color.alpha(0.12)),
    )
    .children_with_response(|ui| {
        ui.icon(icon).size(side * 0.55).text_color(color);
    })
    .1
}

pub fn ghost_icon(ui: &mut Ui<'_>, icon: IconName, tip: &str) -> bool {
    ui.button(tip)
        .small()
        .icon(icon)
        .ghost()
        .icon_only()
        .tooltip(tip)
        .clicked()
}

pub fn outline_icon(ui: &mut Ui<'_>, icon: IconName, tip: &str) -> bool {
    ui.button(tip)
        .small()
        .icon(icon)
        .outline()
        .icon_only()
        .tooltip(tip)
        .clicked()
}

pub fn mini_progress(ui: &mut Ui<'_>, fraction: f32, color: Color, width: f32) {
    let f = fraction.clamp(0.0, 1.0);
    ui.canvas(width, 5.0).paint(move |p| {
        let (w, h) = p.size();
        let track = p.theme().border;
        let y = (h - 5.0) / 2.0;
        p.rounded(Rect::new(0.0, y, w, 5.0), 2.5, track);
        let fw = w * f;
        if fw > 0.5 {
            p.rounded(Rect::new(0.0, y, fw, 5.0), (fw / 2.0).min(2.5), color);
        }
    });
}

/// 每个子任务一段的分段进度条。
///
/// 完成=成功色、执行中=强调色（按进度填充）、失败=危险色、暂停=警告色、等待=边框色。
/// 一眼能看出「卡在哪一个文件」，比一条总进度条更有信息量。
pub fn segmented_progress(ui: &mut Ui<'_>, task: &Task, height: f32) {
    let segments: Vec<(f32, Status)> = task
        .subtasks
        .iter()
        .map(|sub| (sub.fraction(), sub.status))
        .collect();
    if segments.is_empty() {
        ui.progress(f64::from(task.progress())).w_fill();
        return;
    }
    ui.canvas(Sizing::FILL, height).paint(move |p| {
        let (width, height) = p.size();
        // 先把颜色取出来：p.theme() 借用 p，之后还要用 p 画图。
        let (done, running, failed, paused, queued, track) = {
            let t = p.theme();
            (
                t.success,
                t.accent,
                t.danger,
                t.warning,
                t.muted_foreground,
                t.border,
            )
        };
        let count = segments.len() as f32;
        let gap = (width / count / 3.0).min(3.0);
        let segment = (width - gap * (count - 1.0)) / count;
        let radius = segment.min(height) / 2.0;
        for (index, (fraction, status)) in segments.iter().enumerate() {
            let x = index as f32 * (segment + gap);
            let color = match status {
                Status::Done => done,
                Status::Running => running,
                Status::Failed => failed,
                Status::Paused => paused,
                Status::Queued | Status::Skipped | Status::Cancelled => queued,
            };
            p.rounded(Rect::new(x, 0.0, segment, height), radius, track);
            let filled = segment * fraction.clamp(0.0, 1.0);
            if filled > 0.0 {
                p.rounded(
                    Rect::new(x, 0.0, filled, height),
                    radius.min(filled / 2.0),
                    color,
                );
            }
        }
    });
}

pub fn kv_row(ui: &mut Ui<'_>, key: &str, value: impl Display) {
    ui.row().w_fill().gap(8).items_start().children(|ui| {
        ui.text(key).text_sm().muted().w(64.0).line_height(20.0);
        ui.text(value)
            .text_sm()
            .w_fill()
            .line_height(20.0)
            .selectable();
    });
}

pub fn section_label(ui: &mut Ui<'_>, title: &str) {
    ui.text(title)
        .text_sm()
        .font_semibold()
        .muted()
        .letter_spacing(0.4);
}

pub fn search_input<'u, 'a>(ui: &'u mut Ui<'a>, value: &'u mut String, placeholder: &str) -> bool {
    ui.text_input(value)
        .placeholder(placeholder)
        .icon(IconName::Search)
        .clearable()
        .small()
        .w_fill()
        .response()
        .changed()
}
