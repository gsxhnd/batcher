use crate::app::App;
use crate::ui::theme::{ACCENT, ERR, FAINT, MUTED, OK, SELECT_BG, TEXT};
use crate::ui::widgets::{
    centered_lines, danger_panel, field_line, fit, kv, pad, panel, split_panes, wrap_command,
};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, List, ListItem, ListState, Paragraph, Wrap};

pub(super) fn render_presets(frame: &mut Frame, app: &App, area: Rect) {
    let (list_area, detail_area) = split_panes(area, 40);

    // 列表行：类别符 + 名称（定宽补齐）+ 类型标记，标记列因此对齐。
    let inner = list_area.width.saturating_sub(2) as usize;
    let tag_w = 8;
    let name_room = inner.saturating_sub(2 + tag_w).max(6);
    let items: Vec<ListItem> = app
        .presets
        .iter()
        .map(|preset| {
            ListItem::new(Line::from(vec![
                Span::styled(
                    if preset.builtin { "◆ " } else { "◇ " },
                    Style::default().fg(if preset.builtin { ACCENT } else { MUTED }),
                ),
                Span::styled(
                    pad(&fit(&preset.name, name_room), name_room),
                    Style::default().fg(TEXT),
                ),
                Span::styled(
                    if preset.builtin {
                        " 内置"
                    } else {
                        " 自定义"
                    },
                    Style::default().fg(if preset.builtin { FAINT } else { OK }),
                ),
            ]))
        })
        .collect();
    let mut state = ListState::default();
    if !app.presets.is_empty() {
        state.select(Some(app.preset_selected.min(app.presets.len() - 1)));
    }
    let list = List::new(items)
        .block(panel(
            &format!("转码预设 · {} 个", app.presets.len()),
            false,
        ))
        .highlight_style(Style::default().bg(SELECT_BG).add_modifier(Modifier::BOLD))
        .highlight_symbol("▎");
    frame.render_stateful_widget(list, list_area, &mut state);

    let width = detail_area.width.saturating_sub(2);
    let mut lines = vec![];
    if let Some(preset) = app.presets.get(app.preset_selected) {
        lines.push(Line::from(Span::styled(
            fit(&preset.name, width as usize),
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        )));
        lines.push(Line::from(Span::styled(
            fit(&preset.description, width as usize),
            Style::default().fg(MUTED),
        )));
        lines.push(Line::from(""));
        lines.extend(
            wrap_command(&batcher_core::preset_args(preset), width)
                .into_iter()
                .map(Line::from),
        );
        lines.push(kv(
            "类型",
            if preset.builtin {
                "内置"
            } else {
                "自定义"
            },
            width,
        ));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "a 新建  c 复制  e 编辑  d 删除  J/K 排序",
            Style::default().fg(FAINT),
        )));
    } else {
        lines.push(Line::from(Span::styled(
            "暂无预设。按 a 新建。",
            Style::default().fg(MUTED),
        )));
    }
    frame.render_widget(
        Paragraph::new(lines)
            .block(panel("预设详情", true))
            .wrap(Wrap { trim: true }),
        detail_area,
    );
}

pub(super) fn render_preset_edit(frame: &mut Frame, app: &App) {
    let area = centered_lines(85, 8, frame.area());
    frame.render_widget(Clear, area);
    let width = area.width.saturating_sub(2);
    let fields = [
        ("预设名称", app.preset_draft.name.as_str()),
        ("说明", app.preset_draft.description.as_str()),
        ("FFmpeg 参数", app.preset_draft.args.as_str()),
    ];
    let mut lines = vec![Line::from("")];
    for (index, (label, value)) in fields.iter().enumerate() {
        lines.push(field_line(
            index,
            app.preset_draft.field,
            label,
            value,
            width,
        ));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Tab 切换字段 · Ctrl+S 保存 · Esc 取消",
        Style::default().fg(FAINT),
    )));
    frame.render_widget(
        Paragraph::new(lines)
            .block(panel("编辑预设", true))
            .wrap(Wrap { trim: true }),
        area,
    );
}

pub(super) fn render_confirm_preset(frame: &mut Frame, app: &App) {
    let area = centered_lines(50, 4, frame.area());
    frame.render_widget(Clear, area);
    let title = app
        .presets
        .get(app.preset_selected)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "预设".into());
    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled("确认删除预设 ", Style::default().fg(TEXT)),
            Span::styled(
                format!("「{}」", fit(&title, 24)),
                Style::default().fg(ERR).add_modifier(Modifier::BOLD),
            ),
            Span::styled("？", Style::default().fg(TEXT)),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "Enter / y 确认 · n / Esc 取消",
            Style::default().fg(FAINT),
        )),
    ];
    frame.render_widget(
        Paragraph::new(lines)
            .block(danger_panel("删除预设"))
            .wrap(Wrap { trim: true }),
        area,
    );
}
