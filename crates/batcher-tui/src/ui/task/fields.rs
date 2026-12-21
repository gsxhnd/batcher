use crate::task_form::{Draft, FieldKey};
use crate::ui::theme::{ACCENT, BAR_BG, CMD, FAINT, MUTED, OK, TEXT};
use crate::ui::widgets::{dw, fit, pad};
use batcher_core::media::StreamKind;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

pub(super) fn task_modal_area(area: Rect) -> Rect {
    let width = area.width.saturating_sub(10).clamp(40, 72).min(area.width);
    let content_h = if area.height > 0 {
        area.height.saturating_sub(10).clamp(12, 20)
    } else {
        20
    };
    let height = (content_h + 2).min(area.height);
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
}

pub(super) fn source_has_text(value: &str) -> bool {
    !value.trim().is_empty()
}

fn task_field_value(draft: &Draft, key: FieldKey, group: Option<usize>) -> (String, String) {
    // 返回（显示值，空值时的灰色占位提示）。
    match key {
        FieldKey::BatchName => {
            if source_has_text(&draft.queue) {
                (draft.queue.clone(), String::new())
            } else {
                let placeholder = {
                    let name = crate::task_form::default_batch_name(&draft.source);
                    if name.is_empty() {
                        "留空则用源目录名".into()
                    } else {
                        name
                    }
                };
                (String::new(), placeholder)
            }
        }
        FieldKey::InputPath => (draft.source.clone(), String::new()),
        FieldKey::InputFormat => (draft.input_format.clone(), "mp4".into()),
        FieldKey::OutputPath => (draft.output.clone(), String::new()),
        FieldKey::OutputFormat => (draft.output_format.clone(), "mkv".into()),
        FieldKey::Advance => (
            draft.advance.clone(),
            "例如: -c:v libx265 -crf 26 -c:a copy".into(),
        ),
        FieldKey::FontsPath => (draft.fonts_path.clone(), "fonts".into()),
        FieldKey::ExtractAudioFormat => (draft.extract_audio_format.clone(), "m4a".into()),
        FieldKey::ExtractSubFormat => (
            draft.extract_sub_format.clone(),
            "留空则跟随源视频后缀".into(),
        ),
        FieldKey::SubSuffix => {
            if let Some(group) = group.and_then(|g| draft.groups.get(g)) {
                (group.suffix.clone(), "ass".into())
            } else {
                (String::new(), "ass".into())
            }
        }
        FieldKey::SubLang => {
            if let Some(group) = group.and_then(|g| draft.groups.get(g)) {
                (group.lang.clone(), "chi".into())
            } else {
                (String::new(), "chi".into())
            }
        }
        FieldKey::SubTitle => {
            if let Some(group) = group.and_then(|g| draft.groups.get(g)) {
                (group.title.clone(), "简体中文".into())
            } else {
                (String::new(), "简体中文".into())
            }
        }
        _ => (String::new(), String::new()),
    }
}

fn task_field_extra(draft: &Draft, field: crate::task_form::Field) -> &'static str {
    match field.key {
        FieldKey::OpConvert => "重新编码，勾选后显示转码选项",
        FieldKey::OpSubtitle => "封装外挂字幕，新字幕排在原字幕之前",
        FieldKey::OpFonts => "把字体文件夹里的字体打进容器",
        FieldKey::OpExtractAudio => "把视频里的音轨原样复制成独立文件，不重编码",
        FieldKey::OpExtractSubtitle => "把视频里的字幕原样复制成独立文件，不重编码",
        FieldKey::Recursive => "space 勾选后扫描输入目录下的全部子目录",
        FieldKey::ExtractAudioFormat => "aac 用 m4a/mp4，pcm 用 mkv",
        FieldKey::ExtractSubFormat => "留空跟随源视频后缀最稳妥",
        FieldKey::RemoveExtracted => {
            if draft.remove_extracted {
                "勾选后额外生成一份去掉该轨道的视频，原视频不动"
            } else {
                ""
            }
        }
        FieldKey::SubDefault => "同一任务里只能有一条",
        _ => "",
    }
}

pub(super) fn task_field_line(
    draft: &Draft,
    index: usize,
    field: crate::task_form::Field,
    width: usize,
) -> Line<'static> {
    let focused = index == draft.field;
    let lead = if focused { "▌ " } else { "  " };
    let label_style = if focused {
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(TEXT)
    };
    let label = pad(field.label(), 14);
    let mut spans = vec![
        Span::styled(lead.to_string(), Style::default().fg(ACCENT)),
        Span::styled(label, label_style),
    ];
    let extra = task_field_extra(draft, field);
    match field.kind() {
        crate::task_form::FieldKind::Bool => {
            let checked = match field.key {
                FieldKey::OpConvert => draft.convert,
                FieldKey::OpSubtitle => draft.add_subtitle,
                FieldKey::OpFonts => draft.add_fonts,
                FieldKey::OpExtractAudio => draft.extract_audio,
                FieldKey::OpExtractSubtitle => draft.extract_subtitle,
                FieldKey::Recursive => draft.recursive,
                FieldKey::RemoveExtracted => draft.remove_extracted,
                FieldKey::SubDefault => field
                    .group
                    .and_then(|g| draft.groups.get(g))
                    .map(|group| group.default_track)
                    .unwrap_or(false),
                _ => false,
            };
            spans.push(Span::styled(
                if checked { "[✔]" } else { "[ ]" },
                Style::default().fg(if checked { OK } else { FAINT }),
            ));
            if !extra.is_empty() {
                spans.push(Span::styled(
                    format!("  {extra}"),
                    Style::default().fg(if focused { TEXT } else { MUTED }),
                ));
            }
        }
        crate::task_form::FieldKind::Choice => {
            let text = if field.key == FieldKey::Preset {
                if draft.preset == 0 {
                    "手动输入".to_string()
                } else {
                    format!("预设 #{}", draft.preset)
                }
            } else {
                String::new()
            };
            spans.push(Span::styled(text, Style::default().fg(CMD)));
            spans.push(Span::styled(
                if draft.picking {
                    "  ↑/↓ 选择"
                } else {
                    "  enter 选择"
                },
                Style::default().fg(MUTED),
            ));
        }
        crate::task_form::FieldKind::Text => {
            let (value, placeholder) = task_field_value(draft, field.key, field.group);
            if !value.is_empty() {
                spans.push(Span::styled(
                    format!("› {value}"),
                    Style::default().fg(TEXT),
                ));
            } else {
                spans.push(Span::styled(
                    format!("› {placeholder}"),
                    Style::default().fg(FAINT),
                ));
            }
            if !extra.is_empty() {
                spans.push(Span::styled(
                    format!("  {extra}"),
                    Style::default().fg(MUTED),
                ));
            }
        }
    }
    let text: String = spans.iter().map(|span| span.content.as_ref()).collect();
    let fitted = fit(&text, width);
    if dw(&text) <= width {
        // 没被截断时保留彩色 span（超宽时退回复刻纯文本，避免整行折行）。
        Line::from(spans)
    } else {
        Line::from(Span::styled(fitted, Style::default().fg(TEXT)))
    }
}

pub(super) fn extract_track_line(
    draft: &Draft,
    index: usize,
    field: crate::task_form::Field,
    width: usize,
) -> Line<'static> {
    let Some(candidate) = field
        .group
        .and_then(|group| draft.extract_candidates.get(group))
    else {
        return Line::from("");
    };
    let focused = index == draft.field;
    let checked = draft.is_extract_picked(candidate);
    let kind = candidate.stream.kind.unwrap_or(StreamKind::Other);
    let file = candidate
        .input
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    let mut details = Vec::new();
    let headline = candidate.stream.headline();
    if !headline.is_empty() {
        details.push(headline);
    }
    let spec = candidate.stream.spec_line();
    if !spec.is_empty() {
        details.push(spec);
    }
    let meta = candidate.stream.meta_line();
    if !meta.is_empty() {
        details.push(meta);
    }
    let detail = details.join(" · ");
    let lead = if focused { "▌ " } else { "  " };
    let check = if checked { "[✔] " } else { "[ ] " };
    let title = format!("{} #{} ", kind.label(), candidate.stream.index);
    let body = format!("{file} · {detail}");
    let plain = format!("{lead}{check}{title}{body}");
    if dw(&plain) <= width {
        Line::from(vec![
            Span::styled(lead, Style::default().fg(ACCENT)),
            Span::styled(check, Style::default().fg(if checked { OK } else { FAINT })),
            Span::styled(
                title,
                Style::default()
                    .fg(if focused { ACCENT } else { TEXT })
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                body,
                Style::default().fg(if focused { TEXT } else { MUTED }),
            ),
        ])
    } else {
        Line::from(Span::styled(
            fit(&plain, width),
            Style::default().fg(if focused { ACCENT } else { TEXT }),
        ))
    }
}

pub(super) fn task_modal_chips(draft: &Draft) -> Line<'static> {
    let mut spans = Vec::new();
    spans.push(Span::raw("  "));
    let items = [
        ("转码", draft.convert),
        ("字幕", draft.add_subtitle),
        ("字体", draft.add_fonts),
        ("提取音频", draft.extract_audio),
        ("提取字幕", draft.extract_subtitle),
    ];
    for (index, (label, on)) in items.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw(" "));
        }
        let style = if *on {
            Style::default()
                .fg(Color::Black)
                .bg(OK)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(MUTED).bg(BAR_BG)
        };
        spans.push(Span::styled(format!(" {label} "), style));
    }
    Line::from(spans)
}

pub(super) fn task_modal_summary(draft: &Draft) -> String {
    let mut parts = Vec::new();
    if draft.convert {
        parts.push("转码");
    }
    if draft.add_subtitle {
        parts.push("字幕");
    }
    if draft.add_fonts {
        parts.push("字体");
    }
    if draft.extract_audio {
        parts.push("提取音频");
    }
    if draft.extract_subtitle {
        parts.push("提取字幕");
    }
    let mut summary = if parts.is_empty() {
        "先勾选要做的事，路径和输出都在这一页".to_string()
    } else {
        let mut summary = format!("这次会做：{}", parts.join("、"));
        if draft.add_subtitle {
            summary.push_str(&format!("，{} 组字幕", draft.groups.len()));
        }
        if draft.extraction_enabled() {
            if !draft.extract_probe_done {
                summary.push_str("；正在探测音频/字幕流");
            } else if draft.extract_probe_error.is_none() {
                let selected = draft
                    .extract_candidates
                    .iter()
                    .filter(|candidate| {
                        draft.extract_candidate_enabled(candidate)
                            && draft.is_extract_picked(candidate)
                    })
                    .count();
                summary.push_str(&format!("，已选 {selected} 条轨道"));
            }
        }
        summary
    };
    if draft.remove_extracted && draft.extraction_enabled() {
        summary.push_str("；并在输出目录额外生成去掉所选轨道的视频，原视频不动");
    }
    summary
}
