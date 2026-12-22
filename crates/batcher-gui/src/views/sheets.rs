//! 新建任务与提取任务的侧边表单。

mod extract;
pub(crate) mod path;
mod task;

pub use extract::extract_form;
pub use task::new_task_form;

pub enum SheetAction {
    None,
    Cancel,
    Submit,
}

use crate::components::divider;
use crate::i18n::{Lang, tr};
use cpui::{IconName, Ui};

fn render_form_error(ui: &mut Ui<'_>, form_error: &str) {
    let t = ui.theme();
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
}

fn sheet_footer(
    ui: &mut Ui<'_>,
    lang: Lang,
    hint: &str,
    submit_label: &str,
    icon: IconName,
) -> SheetAction {
    let mut action = SheetAction::None;
    divider(ui);
    ui.row()
        .w_fill()
        .pt(14)
        .gap(8)
        .items_center()
        .justify_between()
        .children(|ui| {
            ui.text(hint)
                .text_sm()
                .muted()
                .w_fill()
                .truncate()
                .tooltip(hint);
            ui.row().gap(8).items_center().children(|ui| {
                if ui.button(tr(lang, "取消", "Cancel")).outline().clicked() {
                    action = SheetAction::Cancel;
                }
                if ui.button(submit_label).icon(icon).primary().clicked() {
                    action = SheetAction::Submit;
                }
            });
        });
    action
}
