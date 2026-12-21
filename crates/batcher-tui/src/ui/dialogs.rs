use crate::app::{App, THEMES};
use crate::ui::theme::{ERR, FAINT, MUTED, SELECT_BG, TEXT, WARN};
use crate::ui::widgets::{
    centered_lines, danger_panel, fit, kv, pad, panel, split_panes, stream_lines, wrap_command,
};
use batcher_core::command::format_command;
use batcher_core::media::{format_bitrate, format_size};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, List, ListItem, ListState, Paragraph, Wrap};

pub(super) fn render_preview(frame: &mut Frame, app: &App) {
    let Some(task) = &app.pending_task else {
        return;
    };
    let area = centered_lines(92, frame.area().height.saturating_sub(4), frame.area());
    frame.render_widget(Clear, area);
    let title = if app.edit_id.is_some() {
        "确认更新任务"
    } else {
        "确认入队"
    };
    let block = panel(title, true);
    let layout = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .split(block.inner(area));
    frame.render_widget(block, area);
    let width = layout[0].width as usize;
    let header = format!(
        "{} · {} 条命令 · {} 条提示",
        task.queue,
        task.commands.len(),
        task.logs.len()
    );
    frame.render_widget(Paragraph::new(fit(&header, width)), layout[0]);
    let (list, detail) = split_panes(layout[1], 40);
    let selected = app.preview_row.unwrap_or(0);
    let mut state = ListState::default().with_selected(Some(selected));
    let items: Vec<_> = task
        .subtasks
        .iter()
        .enumerate()
        .map(|(index, task)| ListItem::new(format!("{:>3} {}", index + 1, task.name)))
        .collect();
    frame.render_stateful_widget(
        List::new(items)
            .block(panel("子任务", true))
            .highlight_symbol("▸ ")
            .highlight_style(Style::default().bg(SELECT_BG)),
        list,
        &mut state,
    );
    let mut lines = Vec::new();
    let room = detail.width.saturating_sub(2);
    if let Some(argv) = task.commands.get(selected) {
        for path in batcher_core::command::input_paths(argv) {
            lines.extend(
                wrap_command(&format!("输入：{}", path.display()), room)
                    .into_iter()
                    .map(Line::from),
            );
        }
        lines.extend(
            wrap_command(&format!("输出：{}", task.outputs[selected]), room)
                .into_iter()
                .map(Line::from),
        );
        if app.preview_expanded {
            lines.push(Line::from(""));
            lines.extend(
                wrap_command(&format_command(argv), room)
                    .into_iter()
                    .map(|line| Line::styled(line, Style::default().fg(WARN))),
            );
        }
    }
    for note in &task.logs {
        lines.extend(
            wrap_command(&format!("提示：{}", note.text), room)
                .into_iter()
                .map(Line::from),
        );
    }
    let scroll = app.preview_scroll.min(
        lines
            .len()
            .saturating_sub(detail.height.saturating_sub(2) as usize) as u16,
    );
    frame.render_widget(
        Paragraph::new(lines)
            .scroll((scroll, 0))
            .block(panel("输入、输出与命令", false)),
        detail,
    );
    let hint = if app.edit_id.is_some() {
        "Ctrl+S/y 更新 · Esc 返回"
    } else {
        "Ctrl+S/y 入队 · s 入队并开始 · Esc 返回"
    };
    frame.render_widget(Paragraph::new(hint), layout[2]);
}

pub(super) fn render_simple_dialog(frame: &mut Frame, title: &str, text: &str) {
    let area = centered_lines(78, 8, frame.area());
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(text)
            .wrap(Wrap { trim: false })
            .block(panel(title, true)),
        area,
    );
}

pub(super) fn render_probe(frame: &mut Frame, app: &App) {
    let area = centered_lines(85, frame.area().height.saturating_sub(4), frame.area());
    frame.render_widget(Clear, area);
    let width = area.width.saturating_sub(2);
    let mut lines = Vec::new();
    match &app.probe {
        Some(Ok(info)) => {
            lines.push(kv("容器", info.format.clone(), width));
            lines.push(kv("时长", info.duration_text(), width));
            lines.push(kv("大小", format_size(info.size), width));
            lines.push(kv("码率", format_bitrate(info.bit_rate), width));
            lines.extend(stream_lines(info, width));
        }
        Some(Err(error)) => lines.push(Line::from(error.clone())),
        None => {}
    }
    let scroll = app.preview_scroll.min(
        lines
            .len()
            .saturating_sub(area.height.saturating_sub(2) as usize) as u16,
    );
    frame.render_widget(
        Paragraph::new(lines)
            .scroll((scroll, 0))
            .block(panel("媒体信息", true)),
        area,
    );
}

pub(super) fn render_theme(frame: &mut Frame, app: &App) {
    let area = centered_lines(50, THEMES.len() as u16 + 3, frame.area());
    frame.render_widget(Clear, area);
    let items: Vec<_> = THEMES.iter().map(|theme| ListItem::new(*theme)).collect();
    let mut state = ListState::default().with_selected(Some(app.theme));
    frame.render_stateful_widget(
        List::new(items)
            .highlight_symbol("▸ ")
            .highlight_style(Style::default().bg(SELECT_BG))
            .block(panel("主题 · ↑/↓ 预览 · Enter 保存", true)),
        area,
        &mut state,
    );
}
pub(super) fn render_confirm(frame: &mut Frame, app: &App) {
    let area = centered_lines(50, 5, frame.area());
    frame.render_widget(Clear, area);
    let (kind, title) = app.selected_task().map_or(("任务", ""), |task| {
        match app.row.item().and_then(|index| task.subtasks.get(index)) {
            Some(item) => ("子任务", item.name.as_str()),
            None => ("主任务", task.title.as_str()),
        }
    });
    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled(format!("确认删除{kind} "), Style::default().fg(TEXT)),
            Span::styled(
                format!("「{}」", fit(title, 24)),
                Style::default().fg(ERR).add_modifier(Modifier::BOLD),
            ),
            Span::styled("？", Style::default().fg(TEXT)),
        ]),
        Line::from(Span::styled(
            "已生成的输出文件不会被删除。",
            Style::default().fg(MUTED),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "Enter / y 确认 · n / Esc 取消",
            Style::default().fg(FAINT),
        )),
    ];
    frame.render_widget(
        Paragraph::new(lines)
            .block(danger_panel(&format!("删除{kind}")))
            .wrap(Wrap { trim: true }),
        area,
    );
}

pub(super) fn render_help(frame: &mut Frame, app: &App) {
    let area = centered_lines(86, 26, frame.area());
    frame.render_widget(Clear, area);
    let rows = [
        (
            "n / a",
            "新建批处理，默认使用启动目录；提取音频/字幕先探测再勾选具体轨道",
        ),
        ("E", "逐轨提取；Ctrl+R 探测，空格勾选，Ctrl+A 全选或清空"),
        (
            "Ctrl+S",
            "打开入队预览；y 仅入队，s 入队并开始，Esc 返回修改",
        ),
        ("1 / 2 / p", "任务队列 / 转码预设"),
        ("x / c", "开始等待任务 / 取消当前任务；暂停时 x 中止"),
        (
            "r / s / o",
            "失败后重试 / 跳过 / 确认覆盖一次；主任务 r 重试余下项",
        ),
        ("N / e", "重命名 / 编辑主任务"),
        ("d", "删除主任务或子任务"),
        ("Enter / f", "展开主任务与执行记录 / 定位当前子任务"),
        ("y / i", "复制命令 / 查看源文件的媒体信息"),
        ("Tab", "切换命令与日志焦点；↑/↓ 或滚轮滚动，Esc 返回列表"),
        ("鼠标", "左键选中行，右键查看输出；拖选文字可复制"),
        ("t", "切换主题，实时预览并保存"),
        ("q / Ctrl+C", "退出 / 中止并退出"),
    ];
    let width = area.width.saturating_sub(2);
    let mut lines = Vec::new();
    for (key, text) in rows {
        lines.extend(
            wrap_command(&format!("{} {text}", pad(key, 15)), width)
                .into_iter()
                .map(Line::from),
        );
    }
    let scroll = app.preview_scroll.min(
        lines
            .len()
            .saturating_sub(area.height.saturating_sub(2) as usize) as u16,
    );
    frame.render_widget(
        Paragraph::new(lines)
            .scroll((scroll, 0))
            .block(panel("快捷键 · Esc 返回", true)),
        area,
    );
}
