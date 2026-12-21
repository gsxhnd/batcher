use crate::app::App;
use crate::extract::FIELD_LABELS;
use crate::task_form::{FieldKey, field_index};
use crate::ui::theme::{ACCENT, BORDER, CMD, ERR, FAINT, MUTED, TEXT, WARN};
use crate::ui::widgets::{centered_lines, field_line, fit, pad, panel};
use batcher_core::media::StreamKind;
use fields::{
    extract_track_line, task_field_line, task_modal_area, task_modal_chips, task_modal_summary,
};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Clear, Paragraph, Wrap};

mod fields;

pub(super) fn render_new_task(frame: &mut Frame, app: &App) {
    let area = task_modal_area(frame.area());
    frame.render_widget(Clear, area);
    let draft = &app.draft;
    let fields = draft.field_list();
    let inner_w = area.width.saturating_sub(2) as usize;
    let rule: String = "─".repeat(inner_w.saturating_sub(4).max(4));
    let mut content: Vec<(Option<usize>, Line<'static>)> = Vec::new();
    let head = |title: &str, note: &str| -> Line<'static> {
        Line::from(vec![
            Span::styled(
                format!("  {title}"),
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                if note.is_empty() {
                    String::new()
                } else {
                    format!("  {note}")
                },
                Style::default().fg(MUTED),
            ),
        ])
    };
    let add_head = |content: &mut Vec<(Option<usize>, Line<'static>)>, title: &str, note: &str| {
        content.push((None, Line::from("")));
        content.push((
            None,
            Line::from(Span::styled(
                format!("  {}", rule),
                Style::default().fg(BORDER),
            )),
        ));
        content.push((None, head(title, note)));
    };

    let add_fields = |content: &mut Vec<_>, group, keys: &[FieldKey]| {
        for &key in keys {
            if let Some(index) = field_index(&fields, key, group) {
                content.push((
                    Some(index),
                    task_field_line(draft, index, fields[index], inner_w),
                ));
            }
        }
    };

    add_head(&mut content, "操作", "可以同时勾选，一次 ffmpeg 做完");
    add_fields(
        &mut content,
        None,
        &[
            FieldKey::OpConvert,
            FieldKey::OpSubtitle,
            FieldKey::OpFonts,
            FieldKey::OpExtractAudio,
            FieldKey::OpExtractSubtitle,
        ],
    );
    add_head(
        &mut content,
        "源与输出",
        "默认只扫描第一层，勾选递归后扫描全部子目录；输出留空则写到源目录下的 result",
    );
    add_fields(
        &mut content,
        None,
        &[
            FieldKey::BatchName,
            FieldKey::InputPath,
            FieldKey::InputFormat,
            FieldKey::Recursive,
            FieldKey::OutputPath,
            FieldKey::OutputFormat,
        ],
    );

    // 没有勾选转码时不显示转码区（预设和高级参数也不在字段清单里）。
    if draft.convert {
        add_head(
            &mut content,
            "转码",
            "enter 展开预设列表，也可以直接改高级参数",
        );
        for key in [FieldKey::Preset, FieldKey::Advance] {
            let Some(idx) = field_index(&fields, key, None) else {
                continue;
            };
            let field = fields[idx];
            let line = if key == FieldKey::Preset {
                let labels = draft.preset_labels(&app.presets);
                let selected = labels
                    .get(draft.preset)
                    .cloned()
                    .unwrap_or_else(|| "手动输入".into());
                let hint = if draft.picking {
                    "↑/↓ 选择"
                } else {
                    "enter 选择"
                };
                let text = format!(
                    "{} {}  {}  {}",
                    if idx == draft.field { "▌ " } else { "  " },
                    pad(field.label(), 14),
                    selected,
                    hint
                );
                Line::from(Span::styled(
                    fit(&text, inner_w),
                    Style::default().fg(if idx == draft.field { ACCENT } else { TEXT }),
                ))
            } else {
                task_field_line(draft, idx, field, inner_w)
            };
            content.push((Some(idx), line));
            if key != FieldKey::Preset {
                continue;
            }
            if idx == draft.field && draft.picking {
                let labels = draft.preset_labels(&app.presets);
                const WINDOW: usize = 7;
                let start = draft
                    .preset
                    .saturating_sub(WINDOW / 2)
                    .min(labels.len().saturating_sub(WINDOW));
                let end = (start + WINDOW).min(labels.len());
                for (i, label) in labels.iter().enumerate().take(end).skip(start) {
                    let text = if i == draft.preset {
                        format!("    ▸ {label}")
                    } else {
                        format!("      {label}")
                    };
                    content.push((
                        Some(idx),
                        Line::from(Span::styled(
                            fit(&text, inner_w),
                            Style::default().fg(if i == draft.preset { ACCENT } else { MUTED }),
                        )),
                    ));
                }
            }
            let choice_args = if draft.preset > 0 {
                app.presets
                    .get(draft.preset - 1)
                    .map(batcher_core::preset_args)
                    .unwrap_or_default()
            } else {
                String::new()
            };
            if choice_args.trim().is_empty() {
                content.push((
                    Some(idx),
                    Line::from(Span::styled(
                        fit("    当前是手动输入，创建时使用下面的高级参数", inner_w),
                        Style::default().fg(MUTED),
                    )),
                ));
            } else {
                content.push((
                    Some(idx),
                    Line::from(Span::styled("    参数预览", Style::default().fg(MUTED))),
                ));
                for part in choice_args.split_whitespace() {
                    content.push((
                        Some(idx),
                        Line::from(Span::styled(
                            fit(&format!("      {part}"), inner_w),
                            Style::default().fg(CMD),
                        )),
                    ));
                }
            }
        }
    }

    if draft.add_fonts {
        add_head(
            &mut content,
            "字体",
            "留空使用 fonts；目录里的字体都会作为附件写入",
        );
        add_fields(&mut content, None, &[FieldKey::FontsPath]);
    }

    if draft.extraction_enabled() {
        add_head(
            &mut content,
            "提取",
            "先探测源文件，再勾选要提取的音频/字幕流；只做流复制，不重编码",
        );
        add_fields(
            &mut content,
            None,
            &[
                FieldKey::ExtractAudioFormat,
                FieldKey::ExtractSubFormat,
                FieldKey::RemoveExtracted,
            ],
        );

        let info_line = |text: String, color: Color| {
            Line::from(Span::styled(
                format!("  {}", fit(&text, inner_w.saturating_sub(4))),
                Style::default().fg(color),
            ))
        };
        if draft.source.trim().is_empty() {
            content.push((
                None,
                info_line("填写源路径后自动探测音频/字幕流".into(), MUTED),
            ));
        } else if let Some(error) = &draft.extract_probe_error {
            content.push((None, info_line(format!("探测失败：{error}"), ERR)));
        } else if !draft.extract_probe_done || draft.extract_probe_pending {
            content.push((None, info_line("正在探测音频/字幕流…".into(), WARN)));
        }
        if draft.extract_probe_done && draft.extract_probe_error.is_none() {
            for note in &draft.extract_probe_notes {
                content.push((None, info_line(format!("部分文件探测失败：{note}"), WARN)));
            }
            let has_audio = draft
                .extract_candidates
                .iter()
                .any(|candidate| candidate.stream.kind == Some(StreamKind::Audio));
            let has_subtitle = draft
                .extract_candidates
                .iter()
                .any(|candidate| candidate.stream.kind == Some(StreamKind::Subtitle));
            let mut missing = Vec::new();
            if draft.extract_audio && !has_audio {
                missing.push("未探测到可提取的音频流");
            }
            if draft.extract_subtitle && !has_subtitle {
                missing.push("未探测到可提取的字幕流");
            }
            if !missing.is_empty() {
                content.push((None, info_line(missing.join("；"), MUTED)));
            }
            let track_fields = fields
                .iter()
                .copied()
                .enumerate()
                .filter(|(_, field)| field.key == FieldKey::ExtractTrack)
                .collect::<Vec<_>>();
            if !track_fields.is_empty() {
                let selected = track_fields
                    .iter()
                    .filter(|(_, field)| {
                        field
                            .group
                            .and_then(|group| draft.extract_candidates.get(group))
                            .is_some_and(|candidate| draft.is_extract_picked(candidate))
                    })
                    .count();
                let color = if selected == 0 { WARN } else { MUTED };
                content.push((
                    None,
                    info_line(
                        format!(
                            "已选择 {}/{} 条 · 空格勾选要提取的轨道",
                            selected,
                            track_fields.len()
                        ),
                        color,
                    ),
                ));
                for (idx, field) in track_fields {
                    content.push((Some(idx), extract_track_line(draft, idx, field, inner_w)));
                }
            }
        }
    }

    if draft.add_subtitle {
        add_head(
            &mut content,
            "字幕",
            "语言用三字母码，例如 chi / eng；最多一条默认字幕",
        );
        if draft.groups.is_empty() {
            content.push((
                None,
                Line::from(Span::styled(
                    "  还没有字幕组，按 ctrl+n 添加",
                    Style::default().fg(MUTED),
                )),
            ));
        }
        let focused_group = draft.focused_group(&fields);
        for (group_idx, group) in draft.groups.iter().enumerate() {
            let open = focused_group == Some(group_idx);
            let suffix_idx = field_index(&fields, FieldKey::SubSuffix, Some(group_idx));
            if !open {
                let mut text = format!(
                    "  ▸ 字幕 {}  .{}  {}  {}",
                    group_idx + 1,
                    group.resolved_suffix(),
                    group.resolved_lang(),
                    group.resolved_title()
                );
                if group.default_track {
                    text.push_str("  默认");
                }
                content.push((
                    suffix_idx,
                    Line::from(Span::styled(
                        fit(&text, inner_w),
                        Style::default().fg(MUTED),
                    )),
                ));
                continue;
            }
            content.push((
                None,
                Line::from(Span::styled(
                    format!("  ▾ 字幕 {}", group_idx + 1),
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                )),
            ));
            add_fields(
                &mut content,
                Some(group_idx),
                &[
                    FieldKey::SubSuffix,
                    FieldKey::SubLang,
                    FieldKey::SubTitle,
                    FieldKey::SubDefault,
                ],
            );
        }
    }

    let header_lines = vec![
        task_modal_chips(draft),
        Line::from(Span::styled(
            fit(&format!("  {}", task_modal_summary(draft)), inner_w),
            Style::default().fg(MUTED),
        )),
    ];
    let hint = if draft.picking {
        "↑/↓ 选择预设 · enter 确定 · esc 返回"
    } else if draft.extraction_enabled() {
        "↑/↓ 切换 · 空格 勾选操作或提取流 · ctrl+s 预览命令"
    } else {
        "↑/↓ 切换 · enter 下一项 · ctrl+s 预览命令 · ctrl+n / ctrl+d 增删字幕"
    };
    let mut footer_lines = vec![Line::from(Span::styled(
        fit(&format!("  {hint}"), inner_w),
        Style::default().fg(FAINT),
    ))];
    if app.status.starts_with("× ") {
        footer_lines.push(Line::styled(
            fit(&app.status, inner_w),
            Style::default().fg(ERR),
        ));
    }
    let inner_h = area.height.saturating_sub(2) as usize;
    let pinned = header_lines.len() + footer_lines.len();
    let window = inner_h.saturating_sub(pinned).max(1);
    let focus_at = content
        .iter()
        .position(|(field, _)| *field == Some(draft.field))
        .unwrap_or(0);
    let start = if content.len() <= window {
        0
    } else {
        focus_at
            .saturating_sub(window / 2)
            .min(content.len() - window)
    };
    let end = (start + window).min(content.len());
    let title = if app.edit_id.is_some() {
        "编辑任务"
    } else {
        "新建任务"
    };
    let title = format!("{title}  {}-{} / {}", start + 1, end, content.len());
    let mut lines: Vec<Line> = header_lines;
    lines.extend(
        content
            .into_iter()
            .skip(start)
            .take(end - start)
            .map(|(_, line)| line),
    );
    lines.extend(footer_lines);
    frame.render_widget(
        Paragraph::new(Text::from(lines)).block(panel(&title, true)),
        area,
    );
}

pub(super) fn render_extract(frame: &mut Frame, app: &App) {
    let area = centered_lines(90, frame.area().height.saturating_sub(4), frame.area());
    frame.render_widget(Clear, area);
    let block = panel("逐轨提取", true);
    let inner = block.inner(area);
    let width = inner.width;
    let form = &app.extract;
    let mut lines: Vec<_> = FIELD_LABELS
        .iter()
        .zip(form.values())
        .enumerate()
        .map(|(index, (label, value))| field_line(index, form.focus, label, &value, width))
        .collect();
    lines.extend(form.tracks.iter().enumerate().map(|(index, track)| {
        let name = track.path.file_name().unwrap_or_default().to_string_lossy();
        let marker = if form.focus == index + FIELD_LABELS.len() {
            "▶"
        } else {
            " "
        };
        let kind = track.stream.kind.unwrap_or(StreamKind::Other);
        Line::from(fit(
            &format!(
                "{marker} [{}] {name} · #{} {} · {} · {}",
                if track.checked { "×" } else { " " },
                track.stream.index,
                kind.label(),
                track.stream.headline(),
                track.stream.meta_line()
            ),
            width as usize,
        ))
    }));
    let layout = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(2),
    ])
    .split(inner);
    let count = form.tracks.iter().filter(|track| track.checked).count();
    let note = if form.probing() {
        "正在探测…"
    } else {
        form.notes
            .last()
            .map_or("在流清单中按空格选择", String::as_str)
    };
    frame.render_widget(block, area);
    frame.render_widget(
        Paragraph::new(fit(
            &format!("已勾选 {count}/{} 条 · {note}", form.tracks.len()),
            width as usize,
        )),
        layout[0],
    );
    let scroll = form
        .focus
        .saturating_sub(layout[1].height.saturating_sub(1) as usize);
    frame.render_widget(Paragraph::new(lines).scroll((scroll as u16, 0)), layout[1]);
    frame.render_widget(
        Paragraph::new(app.status_line()).wrap(Wrap { trim: true }),
        layout[2],
    );
}
