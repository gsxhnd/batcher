use super::*;
use crate::task_form::{FieldKey, SubtitleDraft};
use batcher_core::model::{Status, Subtask};
use batcher_core::store::Store;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use std::path::Path;

fn temp_store(name: &str) -> Store {
    let dir = std::env::temp_dir().join(format!("batcher-tui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Store::open_dir(&dir).unwrap()
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::CONTROL)
}

fn media_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("batcher-tui-media-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.mp4"), b"").unwrap();
    dir
}

fn open_convert_task(app: &mut App, dir: &std::path::Path, queue: &str) {
    app.handle_key(key(KeyCode::Char('n')));
    app.draft.source = dir.to_string_lossy().into_owned();
    app.draft.output = dir.join("result").to_string_lossy().into_owned();
    app.draft.queue = queue.into();
    app.draft.convert = true;
}

fn field_pos(app: &App, key: FieldKey) -> usize {
    app.draft
        .field_list()
        .iter()
        .position(|field| field.key == key)
        .unwrap()
}

fn field_pos_group(app: &App, key: FieldKey, group: usize) -> usize {
    app.draft
        .field_list()
        .iter()
        .position(|field| field.key == key && field.group == Some(group))
        .unwrap()
}

fn fake_stream(
    index: i64,
    kind: batcher_core::media::StreamKind,
    codec: &str,
) -> batcher_core::media::StreamInfo {
    batcher_core::media::StreamInfo {
        index,
        kind: Some(kind),
        codec: codec.into(),
        ..Default::default()
    }
}

fn install_task_probe(app: &mut App, candidates: Vec<crate::task_form::ExtractCandidate>) {
    app.draft.extract_candidates = candidates;
    app.draft.extract_probe_done = true;
    app.draft.extract_probe_pending = false;
    app.draft.extract_probe_error = None;
    app.draft.extract_probe_notes.clear();
    app.task_probe.key = app.new_task_probe_key();
}

fn render_text(app: &App, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| crate::ui::render(frame, app))
        .unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

#[test]
fn render_draws_navigation_and_task_list() {
    let app = App::new(temp_store("render"));
    let backend = TestBackend::new(120, 40);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| crate::ui::render(frame, &app))
        .unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(compact.contains("任务队列"), "header missing: {text}");
    assert!(compact.contains("任务列表"), "task list missing: {text}");
    assert!(compact.contains("状态"), "status bar missing: {text}");
    assert!(compact.contains("就绪"), "status text missing: {text}");
}

/// 面板竖边框必须落在同一列，否则线框会错位。
#[test]
fn render_keeps_panel_borders_aligned() {
    for (width, height) in [(80u16, 24u16), (120, 40), (160, 48)] {
        let app = App::new(temp_store(&format!("align-{width}")));
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| crate::ui::render(frame, &app))
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        let mut expected: Option<Vec<u16>> = None;
        // 顶部 3 行是整宽标题栏，最后一行是状态栏，中间才是正文面板。
        for y in 3..height.saturating_sub(1) {
            if buffer[(0, y)].symbol() != "\u{2502}" {
                continue;
            }
            let columns: Vec<u16> = (0..width)
                .filter(|x| buffer[(*x, y)].symbol() == "\u{2502}")
                .collect();
            let text: String = (0..width).map(|x| buffer[(x, y)].symbol()).collect();
            match &expected {
                None => expected = Some(columns),
                Some(first) => assert_eq!(
                    &columns, first,
                    "边框列在第 {y} 行错位（{width}x{height}）：{text}"
                ),
            }
        }
        assert!(expected.is_some(), "{width}x{height} 没有渲染出面板");
    }
}

#[test]
fn new_task_flow_creates_a_persisted_task() {
    let dir = media_dir("create");
    let mut app = App::new(temp_store("create"));
    open_convert_task(&mut app, &dir, "集成测试");
    assert_eq!(app.mode, Mode::NewTask);
    app.handle_key(ctrl(KeyCode::Char('s')));
    assert_eq!(app.mode, Mode::Preview);
    assert!(app.store.list_tasks().unwrap().is_empty());
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.mode, Mode::NewTask);
    assert_eq!(app.draft.queue, "集成测试");
    app.handle_key(ctrl(KeyCode::Char('s')));
    app.handle_key(key(KeyCode::Char('y')));
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.tasks.len(), 1);
    assert_eq!(app.tasks[0].queue, "集成测试");
    assert!(app.tasks[0].outputs[0].ends_with("a.mkv"));
    let stored = app.store.list_tasks().unwrap();
    assert_eq!(stored.len(), 1);
}

#[test]
fn delete_flow_removes_task_from_store() {
    let dir = media_dir("delete");
    let mut app = App::new(temp_store("delete"));
    open_convert_task(&mut app, &dir, "删除测试");
    assert!(app.plan_new_task());
    assert!(app.confirm_preview(false));
    assert_eq!(app.tasks.len(), 1);
    app.handle_key(key(KeyCode::Char('d')));
    assert_eq!(app.mode, Mode::ConfirmDelete);
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.tasks.is_empty());
    assert!(app.store.list_tasks().unwrap().is_empty());
}

#[test]
fn shortcuts_switch_pages_and_show_help() {
    let mut app = App::new(temp_store("keys"));
    app.handle_key(key(KeyCode::Char('2')));

    assert_eq!(app.page, Page::Presets);
    app.handle_key(key(KeyCode::Char('?')));
    assert_eq!(app.mode, Mode::Help);
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.mode, Mode::Normal);
}
#[test]
fn subtitle_groups_are_merged_into_one_command() {
    let dir = media_dir("subtitle");
    std::fs::write(dir.join("a.ass"), b"").unwrap();
    std::fs::write(dir.join("a.eng.srt"), b"").unwrap();
    let fonts = dir.join("fonts");
    std::fs::create_dir_all(&fonts).unwrap();
    std::fs::write(fonts.join("demo.ttf"), b"").unwrap();
    let mut app = App::new(temp_store("subtitle"));
    open_convert_task(&mut app, &dir, "字幕组");
    app.draft.add_subtitle = true;
    app.draft.add_fonts = true;
    app.draft.fonts_path = fonts.to_string_lossy().into_owned();
    app.draft.groups[0].suffix = "ass".into();
    app.draft.groups[0].lang = "chi".into();
    app.draft.groups[0].title = "简体中文".into();
    app.draft.groups[0].default_track = true;
    app.draft.groups.push(SubtitleDraft {
        suffix: "srt".into(),
        lang: "eng".into(),
        title: "English".into(),
        default_track: false,
    });
    assert!(app.plan_new_task());
    assert!(app.confirm_preview(false));
    assert_eq!(app.tasks.len(), 1);
    let command = app.tasks[0].command.join(" ");
    assert!(command.contains("a.ass"), "{command}");
    assert!(command.contains("a.eng.srt"), "{command}");
    assert!(command.contains("-attach"), "{command}");
    assert!(command.contains("demo.ttf"), "{command}");
    assert!(command.contains("language=chi"), "{command}");
    assert!(command.contains("title=简体中文"), "{command}");
    assert!(command.contains("language=eng"), "{command}");
}

#[test]
fn preset_management_creates_edits_and_deletes_custom_presets() {
    let mut app = App::new(temp_store("preset-manage"));
    app.page = Page::Presets;
    let initial = app.presets.len();
    app.handle_key(key(KeyCode::Char('a')));
    assert_eq!(app.presets.len(), initial);
    assert_eq!(app.mode, Mode::PresetEdit);
    app.preset_draft.name = "自定义测试预设".into();
    app.preset_draft.description = "测试说明".into();
    app.preset_draft.args = "-c:v libx264 -c:a copy -crf 25".into();
    app.handle_key(ctrl(KeyCode::Char('s')));
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.presets[app.preset_selected].name, "自定义测试预设");
    let stored = app.store.load_presets().unwrap();
    assert!(stored.iter().any(|p| p.name == "自定义测试预设"));
    app.handle_key(key(KeyCode::Char('d')));
    assert_eq!(app.mode, Mode::ConfirmDeletePreset);
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.presets.len(), initial);
}

#[test]
fn batch_task_creates_one_command_and_output_per_video() {
    let dir = std::env::temp_dir().join(format!("batcher-tui-batch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.mp4"), b"").unwrap();
    std::fs::write(dir.join("b.mp4"), b"").unwrap();
    let mut app = App::new(temp_store("batch-store"));
    open_convert_task(&mut app, &dir, "多文件批次");
    assert!(app.plan_new_task());
    assert!(app.confirm_preview(false));
    assert_eq!(app.tasks.len(), 1);
    let task = &app.tasks[0];
    assert_eq!(task.subtasks.len(), 2);
    assert_eq!(task.commands.len(), 2);
    assert_eq!(task.outputs.len(), 2);
    assert!(
        task.commands[0]
            .windows(2)
            .any(|w| w[0] == "-i" && w[1].ends_with("a.mp4"))
    );
    assert!(
        task.commands[1]
            .windows(2)
            .any(|w| w[0] == "-i" && w[1].ends_with("b.mp4"))
    );
    assert_ne!(task.outputs[0], task.outputs[1]);
}

#[test]
fn new_task_modal_contains_old_form_fields_and_header() {
    let mut app = App::new(temp_store("task-modal-fields"));
    app.handle_key(key(KeyCode::Char('n')));
    assert_eq!(app.mode, Mode::NewTask);
    let keys: Vec<FieldKey> = app.draft.field_list().iter().map(|f| f.key).collect();
    for expected in [
        FieldKey::OpConvert,
        FieldKey::OpSubtitle,
        FieldKey::OpFonts,
        FieldKey::OpExtractAudio,
        FieldKey::OpExtractSubtitle,
        FieldKey::BatchName,
        FieldKey::InputPath,
        FieldKey::InputFormat,
        FieldKey::Recursive,
        FieldKey::OutputPath,
    ] {
        assert!(keys.contains(&expected), "表单缺少字段 {expected:?}");
    }
    // 没有勾选转码时，预设和高级参数不出现，也不在字段清单里。
    assert!(!keys.contains(&FieldKey::Preset));
    assert!(!keys.contains(&FieldKey::Advance));
    assert!(!keys.contains(&FieldKey::OutputFormat));
    let top = render_text(&app, 120, 40);
    let whole: String = top.chars().filter(|c| !c.is_whitespace()).collect();
    let compact = &whole[whole.find("新建任务").unwrap()..];
    assert!(compact.contains("先勾选要做的事"), "{top}");
    assert!(compact.contains("视频转码"), "{top}");
    assert!(compact.contains("添加字幕"), "{top}");
    assert!(compact.contains("添加字体"), "{top}");
    assert!(compact.contains("提取音频"), "{top}");
    assert!(compact.contains("提取字幕"), "{top}");
    assert!(compact.contains("源与输出"), "{top}");
    assert!(compact.contains("ctrl+s"), "{top}");
    assert!(!compact.contains("转码预设"), "{top}");
    assert!(!compact.contains("高级参数"), "{top}");

    // 勾选转码后才显示转码区和输出后缀。
    app.draft.convert = true;
    app.draft.normalize_focus();
    let keys: Vec<FieldKey> = app.draft.field_list().iter().map(|f| f.key).collect();
    assert!(keys.contains(&FieldKey::OutputFormat));
    assert!(keys.contains(&FieldKey::Preset));
    assert!(keys.contains(&FieldKey::Advance));
    app.draft.field = field_pos(&app, FieldKey::Preset);
    let mid = render_text(&app, 120, 40);
    let compact: String = mid.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(compact.contains("转码预设"), "{mid}");
    assert!(compact.contains("高级参数"), "{mid}");

    // 勾选字体/字幕/提取后，各分区在表单里展开。
    app.draft.add_fonts = true;
    app.draft.add_subtitle = true;
    app.draft.extract_audio = true;
    app.draft.extract_subtitle = true;
    app.draft.field = field_pos_group(&app, FieldKey::SubSuffix, 0);
    let bottom = render_text(&app, 120, 40);
    let compact: String = bottom.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(compact.contains("字幕后缀"), "{bottom}");
    assert!(compact.contains("默认字幕流"), "{bottom}");
    assert!(compact.contains("ctrl+s"), "快捷键提示固定在底部: {bottom}");
}

#[test]
fn empty_selection_is_rejected_and_modal_stays_open() {
    let mut app = App::new(temp_store("task-empty"));
    app.handle_key(key(KeyCode::Char('n')));
    app.handle_key(ctrl(KeyCode::Char('s')));
    assert_eq!(app.mode, Mode::NewTask);
    assert!(app.status.contains("至少勾选一项操作"), "{}", app.status);
    assert!(app.tasks.is_empty());
}

#[test]
fn task_defaults_follow_source_and_fonts_defaults_to_fonts() {
    let mut app = App::new(temp_store("task-defaults"));
    app.handle_key(key(KeyCode::Char('n')));
    assert_eq!(app.draft.input_format, "mp4");
    assert_eq!(app.draft.output_format, "mkv");
    assert_eq!(app.draft.resolved_fonts_path(), "fonts");
    assert_eq!(app.draft.resolved_extract_audio_format(), "m4a");
    assert!(app.draft.output.ends_with("result"));
    app.draft.field = field_pos(&app, FieldKey::InputPath);
    app.draft.edit_text(Some('/'));
    app.draft.source = "/videos/show".into();
    app.draft.edit_text(Some(' '));
    app.draft.edit_text(None);
    assert!(app.draft.output.ends_with("result"));
    assert!(
        app.draft.resolved_queue_name().contains("show")
            || !app.draft.resolved_queue_name().is_empty()
    );
    app.draft.field = field_pos(&app, FieldKey::OutputPath);
    app.draft.output = "/custom/out".into();
    app.draft.edit_text(Some(' '));
    app.draft.edit_text(None);
    app.draft.source = "/videos/other".into();
    app.draft.sync_defaults();
    assert_eq!(app.draft.output, "/custom/out");
}

#[test]
fn preset_pick_lists_manual_input_and_presets_and_updates_advance() {
    let mut app = App::new(temp_store("task-preset"));
    app.handle_key(key(KeyCode::Char('n')));
    app.draft.convert = true;
    app.draft.normalize_focus();
    app.draft.field = field_pos(&app, FieldKey::Preset);
    app.handle_key(key(KeyCode::Enter));
    assert!(app.draft.picking);
    let text: String = render_text(&app, 120, 40)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    assert!(text.contains("手动输入"), "{text}");
    assert!(text.contains("H.264"), "{text}");
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.draft.preset, 1);
    assert!(app.draft.advance.contains("-c:v"), "{}", app.draft.advance);
    app.handle_key(key(KeyCode::Esc));
    assert!(!app.draft.picking);
    assert_eq!(app.mode, Mode::NewTask);
    app.handle_key(key(KeyCode::Enter));
    assert!(app.draft.picking);
    app.handle_key(key(KeyCode::Enter));
    assert!(!app.draft.picking);
    assert_eq!(app.draft.focus().key, FieldKey::Advance);
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.draft.preset, 1, "预设选择保留");
}

#[test]
fn subtitle_groups_collapse_and_ctrl_d_removes_focused_group() {
    let mut app = App::new(temp_store("task-subgroups"));
    app.handle_key(key(KeyCode::Char('n')));
    app.draft.add_subtitle = true;
    app.draft.field = field_pos(&app, FieldKey::OpConvert);
    app.handle_key(ctrl(KeyCode::Char('n')));
    assert_eq!(app.draft.groups.len(), 2);
    assert_eq!(app.draft.focus().key, FieldKey::SubSuffix);
    app.draft.field = 0;
    app.draft.field = field_pos_group(&app, FieldKey::SubSuffix, 0);
    let shown: String = render_text(&app, 120, 40)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    assert!(shown.contains("▾字幕1"), "{shown}");
    assert!(shown.contains("默认字幕流"), "{shown}");
    assert!(shown.contains("▸字幕2"), "{shown}");
    app.draft.field = field_pos(&app, FieldKey::OpConvert);
    app.handle_key(ctrl(KeyCode::Char('d')));
    assert_eq!(app.draft.groups.len(), 2, "光标不在字幕组时不删除");
    assert!(app.status.contains("ctrl+d"), "{}", app.status);
    app.draft.field = field_pos_group(&app, FieldKey::SubSuffix, 1);
    app.handle_key(ctrl(KeyCode::Char('d')));
    assert_eq!(app.draft.groups.len(), 1, "只删除光标所在字幕组");
}

#[test]
fn task_extract_audio_and_subtitle_and_remove_generate_separate_jobs() {
    let raw_dir = media_dir("task-extract");
    let dir = raw_dir.canonicalize().unwrap();
    let mut app = App::new(temp_store("task-extract-store"));
    app.handle_key(key(KeyCode::Char('n')));
    app.draft.source = dir.to_string_lossy().into_owned();
    app.draft.output = dir.join("result").to_string_lossy().into_owned();
    app.draft.extract_audio = true;
    app.draft.extract_subtitle = true;
    app.draft.remove_extracted = true;
    app.draft.extract_sub_format = "srt".into();
    let input = dir.join("a.mp4");
    install_task_probe(
        &mut app,
        vec![
            crate::task_form::ExtractCandidate {
                input: input.clone(),
                stream: fake_stream(1, batcher_core::media::StreamKind::Audio, "aac"),
            },
            crate::task_form::ExtractCandidate {
                input: input.clone(),
                stream: fake_stream(2, batcher_core::media::StreamKind::Subtitle, "subrip"),
            },
            crate::task_form::ExtractCandidate {
                input: input.clone(),
                stream: fake_stream(3, batcher_core::media::StreamKind::Audio, "opus"),
            },
            crate::task_form::ExtractCandidate {
                input: input.clone(),
                stream: fake_stream(4, batcher_core::media::StreamKind::Subtitle, "ass"),
            },
        ],
    );
    // 探测到流但还没有勾选时，不允许直接创建任务。
    assert!(!app.plan_new_task());
    assert_eq!(app.mode, Mode::NewTask);
    assert!(app.status.contains("音频流"), "{}", app.status);
    assert_eq!(app.draft.focus().key, FieldKey::ExtractTrack);

    // 只提取勾选的第一条音频和第一条字幕。
    app.draft.field = field_pos_group(&app, FieldKey::ExtractTrack, 0);
    app.draft.toggle_focus();
    app.draft.field = field_pos_group(&app, FieldKey::ExtractTrack, 1);
    app.draft.toggle_focus();
    assert!(
        app.draft
            .is_extract_picked(&app.draft.extract_candidates[0])
    );
    assert!(
        app.draft
            .is_extract_picked(&app.draft.extract_candidates[1])
    );
    assert!(
        !app.draft
            .is_extract_picked(&app.draft.extract_candidates[2])
    );
    assert!(
        !app.draft
            .is_extract_picked(&app.draft.extract_candidates[3])
    );
    assert!(app.plan_new_task());
    assert!(app.confirm_preview(false));
    let task = &app.tasks[0];
    assert_eq!(task.subtasks.len(), 3);
    assert!(task.subtasks[0].name.contains("提取音频 #1"));
    assert!(task.subtasks[1].name.contains("提取字幕 #2"));
    assert!(task.subtasks[2].name.contains("去轨道"));
    let cmds = task
        .commands
        .iter()
        .map(|argv| argv.join(" "))
        .collect::<Vec<_>>()
        .join(" | ");
    assert!(cmds.contains("-map 0:1"), "{cmds}");
    assert!(cmds.contains("-map 0:2"), "{cmds}");
    assert!(!cmds.contains("-map 0:3"), "{cmds}");
    assert!(!cmds.contains("-map 0:4"), "{cmds}");
    assert!(cmds.contains("-map 0 -map -0:1 -map -0:2"), "{cmds}");
    assert!(!cmds.contains("-0:3"), "{cmds}");
    assert!(!cmds.contains("-0:4"), "{cmds}");
    assert!(task.outputs.iter().any(|o| o.ends_with("a.a1.m4a")));
    assert!(task.outputs.iter().any(|o| o.ends_with("a.s2.srt")));
    assert!(task.outputs.iter().any(|o| o.ends_with("a.mp4")));
}

#[test]
fn each_video_is_followed_by_its_own_selected_tracks_in_probe_order() {
    use crate::task_form::ExtractCandidate;
    use batcher_core::media::StreamKind;

    let dir = media_dir("mixed-batch").canonicalize().unwrap();
    std::fs::write(dir.join("b.mp4"), b"").unwrap();
    let mut app = App::new(temp_store("mixed-batch"));
    open_convert_task(&mut app, &dir, "混合任务");
    app.draft.extract_audio = true;
    app.draft.remove_extracted = true;
    let track = |name: &str, index| ExtractCandidate {
        input: dir.join(name),
        stream: fake_stream(index, StreamKind::Audio, "aac"),
    };
    install_task_probe(
        &mut app,
        vec![
            track("a.mp4", 1),
            track("a.mp4", 2),
            track("b.mp4", 1),
            track("b.mp4", 2),
        ],
    );
    for index in [3, 1, 0] {
        app.draft.toggle_extract_candidate(index);
    }
    assert!(app.plan_new_task() && app.confirm_preview(false));
    let outputs: Vec<_> = app.tasks[0]
        .outputs
        .iter()
        .map(|path| Path::new(path).file_name().unwrap().to_str().unwrap())
        .collect();
    assert_eq!(
        outputs,
        [
            "a.mkv", "a.a1.m4a", "a.a2.m4a", "a.mp4", "b.mkv", "b.a2.m4a", "b.mp4"
        ]
    );
    let last = app.tasks[0].commands.last().unwrap();
    assert!(last.iter().any(|arg| arg == "-0:2"));
    assert!(!last.iter().any(|arg| arg == "-0:1"));
}

#[test]
fn task_validation_reports_invalid_advance_and_subtitles() {
    let dir = media_dir("task-validate");
    let mut app = App::new(temp_store("task-validate-store"));
    open_convert_task(&mut app, &dir, "校验");
    app.draft.advance = "-c:v libx264 \"unclosed".into();
    assert!(!app.plan_new_task());
    assert_eq!(app.mode, Mode::NewTask);
    assert!(app.status.contains("引号"), "{}", app.status);
    app.draft.advance = "-y".into();
    assert!(!app.plan_new_task());
    assert!(app.status.contains("不允许"), "{}", app.status);
    app.draft.advance.clear();
    app.draft.add_subtitle = true;
    app.draft.groups[0].lang = "zh".into();
    assert!(!app.plan_new_task());
    assert!(app.status.contains("三字母码"), "{}", app.status);
}

#[test]
fn recursive_option_controls_nested_scan() {
    let dir = media_dir("task-recursive");
    let nested = dir.join("nested");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::write(nested.join("b.mp4"), b"").unwrap();
    let mut app = App::new(temp_store("task-recursive-store"));
    open_convert_task(&mut app, &dir, "非递归");
    assert!(!app.draft.recursive);
    assert!(app.plan_new_task());
    assert!(app.confirm_preview(false));
    assert_eq!(app.tasks[0].subtasks.len(), 1);
    let mut app = App::new(temp_store("task-recursive-store2"));
    open_convert_task(&mut app, &dir, "递归");
    app.draft.recursive = true;
    assert!(app.plan_new_task());
    assert!(app.confirm_preview(false));
    assert_eq!(app.tasks[0].subtasks.len(), 2);
}
#[test]
fn tui_uses_launch_directory_and_has_no_workspace_page() {
    let store = temp_store("startup-dir");
    store.set_meta("workspaceDir", "/gui-only").unwrap();
    let mut app = App::new(store);
    let launch_dir = std::env::current_dir().unwrap();
    app.handle_key(key(KeyCode::Char('n')));
    assert_eq!(Path::new(&app.draft.source), launch_dir);
    app.handle_key(key(KeyCode::Esc));
    app.handle_key(key(KeyCode::Char('E')));
    assert_eq!(Path::new(&app.extract.source), launch_dir);
    app.handle_key(key(KeyCode::Esc));
    assert!(!render_text(&app, 100, 30).contains("工作区"));
}

#[test]
fn edit_replaces_existing_task_after_confirmation() {
    let dir = media_dir("edit");
    let mut app = App::new(temp_store("edit"));
    open_convert_task(&mut app, &dir, "原名称");
    assert!(app.plan_new_task() && app.confirm_preview(false));
    let id = app.tasks[0].id.clone();
    app.handle_key(key(KeyCode::Char('e')));
    assert_eq!(app.mode, Mode::NewTask);
    app.draft.queue = "已编辑".into();
    app.handle_key(ctrl(KeyCode::Char('s')));
    assert_eq!(app.tasks[0].queue, "原名称");
    app.handle_key(key(KeyCode::Char('y')));
    let tasks = app.store.list_tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].id, id);
    assert_eq!(tasks[0].queue, "已编辑");
}

#[test]
#[cfg(unix)]
fn failed_item_blocks_next_batch_and_overwrite_resumes_after_completed_items() {
    let dir = media_dir("overwrite-queue");
    let mut app = App::new(temp_store("overwrite-queue"));
    let output = dir.join("existing.txt");
    std::fs::write(&output, "existing").unwrap();
    let make_task = |name: &str, files: &[PathBuf]| {
        let mut task = Task::new(name, name, name);
        for output in files {
            task.commands.push(vec![
                "sh".into(),
                "-c".into(),
                "printf done > \"$1\"".into(),
                "sh".into(),
                output.to_string_lossy().into_owned(),
            ]);
            task.outputs.push(output.to_string_lossy().into_owned());
            task.subtasks.push(Subtask {
                name: output.display().to_string(),
                status: Status::Queued,
                progress: 0.0,
                duration: String::new(),
            });
        }
        task.command = task.commands[0].clone();
        task
    };
    app.tasks = vec![
        make_task("first", &[dir.join("completed.txt"), output.clone()]),
        make_task("second", &[dir.join("later.txt")]),
    ];
    app.start_selected();
    app.selected = 1;
    app.start_selected();
    assert_eq!(app.tasks[1].status, Status::Queued);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.tasks[0].status != Status::Paused && std::time::Instant::now() < deadline {
        app.drain_events();
        std::thread::yield_now();
    }
    assert_eq!(app.tasks[0].status, Status::Paused);
    assert_eq!(app.tasks[0].subtasks[0].status, Status::Done);
    assert_eq!(app.tasks[1].status, Status::Queued);
    assert_eq!(std::fs::read_to_string(&output).unwrap(), "existing");
    app.selected = 0;
    app.handle_key(key(KeyCode::Char('o')));
    assert_eq!(app.mode, Mode::ConfirmOverwrite);
    app.handle_key(key(KeyCode::Enter));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.tasks[1].status != Status::Done && std::time::Instant::now() < deadline {
        app.drain_events();
        std::thread::yield_now();
    }
    assert_eq!(app.tasks[0].status, Status::Done);
    assert_eq!(app.tasks[1].status, Status::Done);
    assert_eq!(std::fs::read_to_string(&output).unwrap(), "done");
    assert_eq!(app.tasks[0].attempts[0].len(), 1);
    assert_eq!(
        app.tasks[0].attempts[1]
            .iter()
            .map(|attempt| attempt.status)
            .collect::<Vec<_>>(),
        [Status::Failed, Status::Done]
    );
    app.close().unwrap();
}
#[test]
fn changing_extract_source_invalidates_probe_and_disabled_kind_picks() {
    let raw_dir = media_dir("task-extract-invalidate");
    let dir = raw_dir.canonicalize().unwrap();
    let mut app = App::new(temp_store("task-extract-invalidate-store"));
    app.handle_key(key(KeyCode::Char('n')));
    app.draft.source = dir.to_string_lossy().into_owned();
    app.draft.output = dir.join("result").to_string_lossy().into_owned();
    app.draft.extract_audio = true;
    app.draft.extract_subtitle = true;
    let input = dir.join("a.mp4");
    install_task_probe(
        &mut app,
        vec![
            crate::task_form::ExtractCandidate {
                input: input.clone(),
                stream: fake_stream(1, batcher_core::media::StreamKind::Audio, "aac"),
            },
            crate::task_form::ExtractCandidate {
                input,
                stream: fake_stream(2, batcher_core::media::StreamKind::Subtitle, "subrip"),
            },
        ],
    );
    app.draft.toggle_extract_candidate(0);
    app.draft.toggle_extract_candidate(1);
    assert_eq!(app.draft.extract_picks.len(), 2);
    // 取消勾选「提取字幕」只清掉字幕选择，音频选择保留。
    app.draft.field = field_pos(&app, FieldKey::OpExtractSubtitle);
    app.draft.toggle_focus();
    assert!(!app.draft.extract_subtitle);
    assert_eq!(app.draft.extract_picks.len(), 1);
    assert_eq!(
        app.draft.extract_picks[0].stream.kind,
        Some(batcher_core::media::StreamKind::Audio)
    );
    // 换源后旧的探测结果与勾选失效，等待重新探测。
    let other = media_dir("task-extract-other");
    app.draft.source = other.to_string_lossy().into_owned();
    app.tick();
    assert!(app.draft.extract_candidates.is_empty());
    assert!(app.draft.extract_picks.is_empty());
    assert!(app.draft.extract_probe_pending);
    assert!(!app.draft.extract_probe_done);
    app.task_probe.due = None;
}
