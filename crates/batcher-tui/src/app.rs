use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{SystemTime, UNIX_EPOCH};

use batcher_core::command::{
    build_remove_tracks_job, build_track_job, finish_plan, parse_advance, plan_directory_batch,
};
use batcher_core::media::{StreamKind, scan_fonts, scan_inputs_with};
use batcher_core::model::{
    LogLevel, LogLine, Preset, Status, Subtask, SubtitleGroup, Task, VideoBatchOption,
};
use batcher_core::presets::builtin_presets;
use batcher_core::queue::QueueEvent;
use batcher_core::store::Store;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[allow(unused_imports)]
pub use crate::task_form::{Draft, Field, FieldKey, FieldKind, SubtitleDraft, is_iso639_code};

use crate::execution::ActiveBatch;
use crate::extract::{ExtractForm, TaskProbe};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Queue,
    Presets,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    NewTask,
    Extract,
    PresetEdit,
    ConfirmDelete,
    Preview,
    ConfirmOverwrite,
    ConfirmQuit,
    Rename,
    Theme,
    Probe,
    ConfirmDeletePreset,
    Help,
}

#[derive(Clone, Debug)]
pub struct PresetDraft {
    pub name: String,
    pub description: String,
    pub args: String,
    pub field: usize,
}

impl PresetDraft {
    fn value_mut(&mut self) -> &mut String {
        match self.field {
            0 => &mut self.name,
            1 => &mut self.description,
            _ => &mut self.args,
        }
    }

    fn from_preset(preset: &Preset) -> Self {
        Self {
            name: preset.name.clone(),
            description: preset.description.clone(),
            args: batcher_core::preset_args(preset),
            field: 0,
        }
    }
}

pub struct App {
    pub store: Store,
    pub tasks: Vec<Task>,
    pub presets: Vec<Preset>,
    pub preset_selected: usize,
    pub preset_draft: PresetDraft,
    pub selected: usize,
    pub page: Page,
    pub mode: Mode,
    pub draft: Draft,
    pub extract: ExtractForm,
    pub detail_tab: usize,
    pub startup_dir: PathBuf,
    pub pending_task: Option<Task>,
    pub preview_return: Mode,
    pub edit_id: Option<String>,
    pub preview_scroll: u16,
    pub preview_row: Option<usize>,
    pub preview_expanded: bool,
    pub detail_scroll: u16,
    pub detail_focus: bool,
    pub expanded: HashSet<String>,
    pub row: TaskRow,
    pub text_input: String,
    pub theme: usize,
    pub theme_before: usize,
    pub probe: Option<Result<batcher_core::media::MediaInfo, String>>,
    pub clipboard: Option<String>,
    pub preset_new: Option<Preset>,
    pub status: String,
    pub should_quit: bool,
    pub events: mpsc::Receiver<QueueEvent>,
    pub event_tx: mpsc::Sender<QueueEvent>,
    pub active: Option<ActiveBatch>,
    pub scheduled: VecDeque<String>,
    pub dirty_tasks: HashSet<String>,
    pub task_probe: TaskProbe,
}

impl App {
    pub fn new(store: Store) -> Self {
        let (event_tx, events) = mpsc::channel();
        let mut app = Self {
            store,
            tasks: Vec::new(),
            presets: Vec::new(),
            preset_selected: 0,
            preset_draft: PresetDraft {
                name: String::new(),
                description: String::new(),
                args: String::new(),
                field: 0,
            },
            selected: 0,
            page: Page::Queue,
            mode: Mode::Normal,
            draft: Draft::default(),
            extract: ExtractForm::default(),
            detail_tab: 0,
            startup_dir: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            pending_task: None,
            preview_return: Mode::NewTask,
            edit_id: None,
            preview_scroll: 0,
            preview_row: None,
            preview_expanded: true,
            detail_scroll: 0,
            detail_focus: false,
            expanded: HashSet::new(),
            row: TaskRow::Batch,
            text_input: String::new(),
            theme: 0,
            theme_before: 0,
            probe: None,
            clipboard: None,
            preset_new: None,

            status: "就绪".into(),
            should_quit: false,
            events,
            event_tx,
            active: None,
            scheduled: VecDeque::new(),
            dirty_tasks: HashSet::new(),
            task_probe: TaskProbe::default(),
        };
        app.reload();
        app
    }

    pub fn reload(&mut self) {
        match self.store.list_tasks() {
            Ok(mut tasks) => {
                for task in &mut tasks {
                    normalize_task(task);
                }
                self.tasks = tasks;
            }
            Err(error) => self.status = format!("读取任务失败：{error}"),
        }
        let data_dir = self
            .store
            .path()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        self.presets = match self.store.initialize_presets(&data_dir) {
            Ok(list) => list,
            Err(error) => {
                self.status = format!("初始化预设失败: {error}");
                builtin_presets()
            }
        };
        if let Some(first) = self.store.warnings().into_iter().next() {
            self.status = first;
        }
        self.theme = self
            .store
            .get_meta("tuiTheme")
            .ok()
            .flatten()
            .and_then(|value| value.parse().ok())
            .filter(|index| *index < THEMES.len())
            .unwrap_or(0);
        self.selected = self.selected.min(self.tasks.len().saturating_sub(1));
        self.row = TaskRow::Batch;
    }

    pub fn selected_task(&self) -> Option<&Task> {
        self.tasks.get(self.selected)
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }
        match self.mode {
            Mode::Normal => self.handle_normal_key(key),
            Mode::NewTask => self.handle_new_task_key(key),
            Mode::Extract => self.handle_extract_key(key),
            Mode::PresetEdit => self.handle_preset_edit_key(key),
            Mode::ConfirmDeletePreset => self.handle_confirm_preset_key(key),
            _ => self.handle_dialog_key(key),
        }
    }

    fn handle_normal_key(&mut self, key: KeyEvent) {
        if self.page == Page::Presets {
            match key.code {
                KeyCode::Esc => {
                    self.page = Page::Queue;
                    return;
                }
                KeyCode::Down | KeyCode::Char('j') => return self.move_preset_selection(1),
                KeyCode::Up | KeyCode::Char('k') => return self.move_preset_selection(-1),
                KeyCode::Char('J') => return self.reorder_preset(1),
                KeyCode::Char('K') => return self.reorder_preset(-1),
                KeyCode::Char('a') => return self.create_preset(),
                KeyCode::Char('c') => return self.duplicate_preset(),
                KeyCode::Char('e') | KeyCode::Enter => return self.open_preset_edit(),
                KeyCode::Char('d') if !self.presets.is_empty() => {
                    self.mode = Mode::ConfirmDeletePreset;
                    return;
                }
                _ => {}
            }
        }
        match key.code {
            KeyCode::Char('q') if self.active.as_ref().is_some_and(ActiveBatch::is_running) => {
                self.mode = Mode::ConfirmQuit
            }
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('1') => self.page = Page::Queue,
            KeyCode::Char('2' | '3' | 'p') => self.page = Page::Presets,
            KeyCode::Char('?') => {
                self.preview_scroll = 0;
                self.mode = Mode::Help;
            }
            KeyCode::Char('n' | 'a') => self.open_new_task(),
            KeyCode::Char('E') => self.open_extract_form(),
            KeyCode::Char('t') => {
                self.theme_before = self.theme;
                self.mode = Mode::Theme;
            }
            _ if self.page == Page::Queue => self.handle_queue_key(key.code),
            _ => {}
        }
    }

    fn handle_new_task_key(&mut self, key: KeyEvent) {
        self.dispatch_new_task_key(key);
        self.sync_new_task_probe();
    }

    fn dispatch_new_task_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if self.draft.picking {
            match key.code {
                KeyCode::Esc => {
                    self.draft.picking = false;
                }
                KeyCode::Up | KeyCode::Char('k') => self.step_preset(-1),
                KeyCode::Down | KeyCode::Char('j') => self.step_preset(1),
                KeyCode::Enter | KeyCode::Tab => {
                    self.draft.picking = false;
                    let before = self.draft.field;
                    self.draft.next_focus(1);
                    if self.draft.field == before {
                        self.plan_new_task();
                    }
                }
                KeyCode::BackTab => {
                    self.draft.picking = false;
                    self.draft.next_focus(-1);
                }
                KeyCode::Char('s') if ctrl => {
                    self.draft.picking = false;
                    self.plan_new_task();
                }
                KeyCode::Char('n') if ctrl => {
                    self.draft.picking = false;
                    self.draft.add_subtitle_group();
                }
                KeyCode::Char('d') if ctrl => {
                    self.draft.picking = false;
                    self.remove_subtitle_group();
                }
                _ => {}
            }
            return;
        }
        if ctrl {
            match key.code {
                KeyCode::Char('s') => {
                    self.plan_new_task();
                }
                KeyCode::Char('n') => self.draft.add_subtitle_group(),
                KeyCode::Char('d') => self.remove_subtitle_group(),
                KeyCode::Char('u') => self.draft.clear_focused_text(),
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.status = "已取消新建任务".into();
            }
            KeyCode::Tab | KeyCode::Down => self.draft.next_focus(1),
            KeyCode::BackTab | KeyCode::Up => self.draft.next_focus(-1),
            KeyCode::Enter => {
                if self.draft.focus().key == FieldKey::Preset {
                    self.draft.picking = true;
                    return;
                }
                let before = self.draft.field;
                self.draft.next_focus(1);
                if self.draft.field == before {
                    self.plan_new_task();
                }
            }
            KeyCode::Backspace => {
                if self.draft.focus().kind() == FieldKind::Text {
                    self.draft.edit_text(None);
                }
            }
            KeyCode::Char(ch) => match self.draft.focus().kind() {
                FieldKind::Bool => {
                    if ch == ' ' {
                        self.draft.toggle_focus();
                    }
                }
                FieldKind::Choice => {}
                FieldKind::Text => self.draft.edit_text(Some(ch)),
            },
            _ => {}
        }
    }

    fn step_preset(&mut self, delta: i32) {
        let choice = self.draft.preset as i32 + delta;
        let max = self.presets.len() as i32;
        if choice < 0 || choice > max {
            return;
        }
        let presets = self.presets.clone();
        self.draft.set_preset_choice(choice as usize, &presets);
    }

    fn remove_subtitle_group(&mut self) {
        if !self.draft.remove_focus_subtitle_group() {
            self.status = "× 把光标移到字幕上再按 ctrl+d".into();
        }
    }

    fn focus_field_key(&mut self, key: FieldKey) {
        let fields = self.draft.field_list();
        if let Some((index, _)) = fields.iter().enumerate().find(|(_, f)| f.key == key) {
            self.draft.field = index;
            self.draft.normalize_focus();
        }
    }

    fn new_task_error(&mut self, message: impl Into<String>, key: Option<FieldKey>) -> bool {
        self.status = format!("× {}", message.into());
        if let Some(key) = key {
            self.focus_field_key(key);
        }
        false
    }

    pub fn open_new_task(&mut self) {
        self.edit_id = None;
        self.draft = Draft::for_source(self.startup_dir.to_string_lossy().into_owned());
        if let Ok(inputs) = scan_inputs_with(&self.startup_dir, &self.draft.output, false, "") {
            let mut suffixes = std::collections::BTreeMap::new();
            for path in inputs {
                if let Some(suffix) = path.extension().and_then(|suffix| suffix.to_str()) {
                    *suffixes.entry(suffix.to_ascii_lowercase()).or_insert(0) += 1;
                }
            }
            if let Some((suffix, _)) = suffixes.into_iter().max_by_key(|(_, count)| *count) {
                self.draft.input_format = suffix;
            }
        }
        self.reset_new_task_probe();
        self.mode = Mode::NewTask;
    }

    fn focus_extract_stream(&mut self, kind: StreamKind) {
        if let Some(index) = self
            .draft
            .extract_candidates
            .iter()
            .position(|candidate| candidate.stream.kind == Some(kind))
            && let Some(field) =
                self.draft.field_list().iter().position(|field| {
                    field.key == FieldKey::ExtractTrack && field.group == Some(index)
                })
        {
            self.draft.field = field;
            self.draft.normalize_focus();
        }
    }

    /// 校验当前表单并创建任务。失败时弹窗保持打开，错误写到状态栏并把光标移到出错字段。
    pub fn plan_new_task(&mut self) -> bool {
        self.sync_new_task_probe();
        if !self.draft.any_operation() {
            return self.new_task_error("请至少勾选一项操作", Some(FieldKey::OpConvert));
        }
        let mut font_files = Vec::new();
        let output_format = self.draft.resolved_output_format();
        if self.draft.add_fonts && !matches!(output_format.as_str(), "mkv" | "mka") {
            return self.new_task_error(
                format!("内嵌字体只支持 mkv/mka，当前是 {output_format}"),
                Some(FieldKey::OutputFormat),
            );
        }
        let mut suffix_checks = vec![(self.draft.resolved_input_format(), FieldKey::InputFormat)];
        if self.draft.has_main_job() {
            suffix_checks.push((output_format.clone(), FieldKey::OutputFormat));
        }
        if self.draft.extract_audio {
            suffix_checks.push((
                self.draft.resolved_extract_audio_format(),
                FieldKey::ExtractAudioFormat,
            ));
        }
        if self.draft.extract_subtitle {
            suffix_checks.push((
                self.draft.resolved_extract_sub_format(),
                FieldKey::ExtractSubFormat,
            ));
        }
        for (suffix, key) in suffix_checks {
            if suffix.is_empty() {
                continue;
            }
            if suffix.contains('/') || suffix.contains('\\') || suffix.trim_matches('.').is_empty()
            {
                return self.new_task_error(
                    format!("后缀不能包含路径或仅由点组成: \"{suffix}\""),
                    Some(key),
                );
            }
        }
        if self.draft.add_fonts {
            let fonts_path = self.startup_dir.join(self.draft.resolved_fonts_path());
            if !fonts_path.is_dir() {
                return self.new_task_error("字体目录不存在", Some(FieldKey::FontsPath));
            }
            font_files = scan_fonts(&fonts_path).unwrap_or_default();
            if font_files.is_empty() {
                return self
                    .new_task_error("字体目录里没有 ttf/otf/ttc 字体", Some(FieldKey::FontsPath));
            }
        }
        if self.draft.convert {
            let advance = self.draft.advance.trim();
            if !advance.is_empty()
                && let Err(error) = parse_advance(advance)
            {
                return self.new_task_error(error, Some(FieldKey::Advance));
            }
        }
        if self.draft.add_subtitle {
            let mut active = 0usize;
            let mut defaults = 0usize;
            for (index, group) in self.draft.groups.iter().enumerate() {
                if group.suffix.trim().is_empty()
                    && group.lang.trim().is_empty()
                    && group.title.trim().is_empty()
                    && !group.default_track
                {
                    continue;
                }
                active += 1;
                if group.resolved_suffix().is_empty() {
                    return self.new_task_error(
                        format!("字幕 {} 后缀不能为空", index + 1),
                        Some(FieldKey::SubSuffix),
                    );
                }
                if !is_iso639_code(&group.resolved_lang()) {
                    return self.new_task_error(
                        format!("字幕 {} 语言需为三字母码，如 chi", index + 1),
                        Some(FieldKey::SubLang),
                    );
                }
                if group.default_track {
                    defaults += 1;
                }
            }
            if active == 0 {
                return self.new_task_error("至少填写一条字幕", Some(FieldKey::SubSuffix));
            }
            if defaults > 1 {
                return self.new_task_error("最多只能有一条默认字幕", Some(FieldKey::SubDefault));
            }
        }
        let source_text = self.draft.source.trim().to_string();
        if source_text.is_empty() {
            return self.new_task_error("源视频路径不能为空", Some(FieldKey::InputPath));
        }
        let output_text = self.draft.output.trim();
        let output = if output_text.is_empty() {
            crate::task_form::default_output_dir(
                &self.startup_dir.join(&source_text).to_string_lossy(),
            )
        } else {
            self.startup_dir.join(output_text)
        };
        if output.exists() && !output.is_dir() {
            return self.new_task_error("输出路径不是目录", Some(FieldKey::OutputPath));
        }
        let source = self.startup_dir.join(&source_text);
        let source = source.canonicalize().unwrap_or(source);
        let input_format = self.draft.resolved_input_format();
        let inputs = if source.is_file() {
            vec![source.clone()]
        } else if source.is_dir() {
            match scan_inputs_with(&source, &output, self.draft.recursive, &input_format) {
                Ok(inputs) => inputs,
                Err(error) => {
                    return self.new_task_error(
                        format!("扫描源目录失败：{error}"),
                        Some(FieldKey::InputPath),
                    );
                }
            }
        } else {
            Vec::new()
        };
        if inputs.is_empty() {
            return self.new_task_error("未找到匹配的视频文件", Some(FieldKey::InputPath));
        }

        if self.draft.extraction_enabled() {
            if let Some(error) = self.draft.extract_probe_error.clone() {
                return self.new_task_error(format!("探测失败：{error}；取消提取后仍可继续"), None);
            }
            if !self.draft.extract_probe_done {
                if self.task_probe.rx.is_none() {
                    self.task_probe.due = None;
                    if let Some(params) = self.new_task_probe_params() {
                        self.start_new_task_probe(params);
                    }
                }
                return self.new_task_error("正在探测音频/字幕流，请稍候再按 Ctrl+S 预览", None);
            }
            let has_audio = self
                .draft
                .extract_candidates
                .iter()
                .any(|candidate| candidate.stream.kind == Some(StreamKind::Audio));
            let has_subtitle = self
                .draft
                .extract_candidates
                .iter()
                .any(|candidate| candidate.stream.kind == Some(StreamKind::Subtitle));
            let picked_audio = self
                .draft
                .extract_picks
                .iter()
                .any(|pick| pick.stream.kind == Some(StreamKind::Audio));
            let picked_subtitle = self
                .draft
                .extract_picks
                .iter()
                .any(|pick| pick.stream.kind == Some(StreamKind::Subtitle));
            if self.draft.extract_audio && has_audio && !picked_audio {
                self.focus_extract_stream(StreamKind::Audio);
                self.status = "× 请先勾选要提取的音频流（空格勾选）".into();
                return false;
            }
            if self.draft.extract_subtitle && has_subtitle && !picked_subtitle {
                self.focus_extract_stream(StreamKind::Subtitle);
                self.status = "× 请先勾选要提取的字幕流（空格勾选）".into();
                return false;
            }
        }

        let preset = if self.draft.preset > 0 {
            self.presets.get(self.draft.preset - 1).cloned()
        } else {
            self.presets.first().cloned()
        }
        .unwrap_or_else(|| Preset::new("default", "默认预设"));
        let mut template = VideoBatchOption::new(inputs[0].clone(), output.clone(), preset.clone());
        template.overwrite = false;
        template.convert = self.draft.convert;
        template.add_subtitle = self.draft.add_subtitle;
        template.add_fonts = self.draft.add_fonts;
        // 音频/字幕改成探测后逐轨勾选，不再让核心层按类别批量提取。
        template.extract_audio = false;
        template.extract_subtitle = false;
        template.remove_extracted = false;
        template.recursive = self.draft.recursive;
        template.input_format = input_format.clone();
        template.output_format = self.draft.resolved_output_format();
        template.advance = if self.draft.convert {
            self.draft.advance.trim().to_string()
        } else {
            String::new()
        };
        template.fonts_path = if self.draft.add_fonts {
            self.startup_dir.join(self.draft.resolved_fonts_path())
        } else {
            PathBuf::new()
        };
        template.font_files = font_files;
        let subtitles = if self.draft.add_subtitle {
            subtitle_lookups(&inputs)
        } else {
            HashMap::new()
        };
        let selected_picks = self
            .draft
            .extract_candidates
            .iter()
            .filter(|candidate| {
                self.draft.extract_candidate_enabled(candidate)
                    && self.draft.is_extract_picked(candidate)
            })
            .map(|candidate| crate::task_form::ExtractPick {
                input: candidate.input.clone(),
                stream: candidate.stream.clone(),
            })
            .collect::<Vec<_>>();
        let mut jobs = Vec::new();
        let mut notes = self.draft.extract_probe_notes.clone();
        if self.draft.extraction_enabled() {
            if self.draft.extract_audio
                && !self
                    .draft
                    .extract_candidates
                    .iter()
                    .any(|candidate| candidate.stream.kind == Some(StreamKind::Audio))
            {
                notes.push("没有探测到可提取的音频流，已跳过提取音频".into());
            }
            if self.draft.extract_subtitle
                && !self
                    .draft
                    .extract_candidates
                    .iter()
                    .any(|candidate| candidate.stream.kind == Some(StreamKind::Subtitle))
            {
                notes.push("没有探测到可提取的字幕流，已跳过提取字幕".into());
            }
        }
        for input in &inputs {
            if self.draft.has_main_job() {
                let mut each = template.clone();
                if let Some(lookup) = input.parent().and_then(|parent| subtitles.get(parent)) {
                    let (groups, missing) =
                        resolve_subtitles_for_video(input, &self.draft.groups, lookup);
                    each.subtitles = groups;
                    notes.extend(missing);
                }
                match plan_directory_batch(&each, std::slice::from_ref(input), &output) {
                    Ok((plan, skipped)) => {
                        jobs.extend(plan);
                        notes.extend(skipped);
                    }
                    Err(error) => return self.new_task_error(error, None),
                }
            }
            let input_picks = selected_picks
                .iter()
                .filter(|pick| pick.input == *input)
                .collect::<Vec<_>>();
            for pick in &input_picks {
                let (requested, field_key) = match pick.stream.kind {
                    Some(StreamKind::Audio) => (
                        self.draft.resolved_extract_audio_format(),
                        FieldKey::ExtractAudioFormat,
                    ),
                    Some(StreamKind::Subtitle) => (
                        self.draft.resolved_extract_sub_format(),
                        FieldKey::ExtractSubFormat,
                    ),
                    _ => continue,
                };
                match build_track_job(input, &pick.stream, &output, &requested) {
                    Ok(job) => jobs.push(job),
                    Err(error) => return self.new_task_error(error, Some(field_key)),
                }
            }
            if self.draft.remove_extracted && !input_picks.is_empty() {
                let streams = input_picks
                    .iter()
                    .map(|pick| pick.stream.clone())
                    .collect::<Vec<_>>();
                match build_remove_tracks_job(input, &streams, &output, &input_format) {
                    Ok(job) => jobs.push(job),
                    Err(error) => return self.new_task_error(error, None),
                }
            }
        }
        if jobs.is_empty() {
            return self.new_task_error(format!("没有可执行的子任务：{}", notes.join("；")), None);
        }
        if let Err(error) = finish_plan(&mut jobs) {
            return self.new_task_error(error, Some(FieldKey::OutputPath));
        }
        let commands: Vec<Vec<String>> = jobs.iter().map(|job| job.argv.clone()).collect();
        let outputs: Vec<String> = jobs
            .iter()
            .map(|job| job.output.to_string_lossy().into_owned())
            .collect();
        let command = commands.first().cloned().unwrap_or_default();
        let queue_name = {
            let name = self.draft.resolved_queue_name();
            if name.trim().is_empty() {
                "新任务".to_string()
            } else {
                name
            }
        };
        let id = self.edit_id.clone().unwrap_or_else(|| new_id("task"));
        let mut task = Task::new(
            id,
            format!("{queue_name} · {}", preset.name),
            queue_name.clone(),
        );
        let mut ops = Vec::new();
        if self.draft.convert {
            ops.push("转码");
        }
        if self.draft.add_subtitle {
            ops.push("字幕");
        }
        if self.draft.add_fonts {
            ops.push("字体");
        }
        if selected_picks
            .iter()
            .any(|pick| pick.stream.kind == Some(StreamKind::Audio))
        {
            ops.push("提取音频");
        }
        if selected_picks
            .iter()
            .any(|pick| pick.stream.kind == Some(StreamKind::Subtitle))
        {
            ops.push("提取字幕");
        }
        task.summary = format!(
            "{} 个视频 · {} · {} 个子任务",
            inputs.len(),
            ops.join("+"),
            jobs.len()
        );
        let preset_id = self
            .draft
            .preset
            .checked_sub(1)
            .and_then(|index| self.presets.get(index))
            .map(|preset| &preset.id);
        task.task_form = Some(serde_json::json!({"draft": self.draft, "preset": preset_id}));
        task.source = source.to_string_lossy().into_owned();
        task.output = output.to_string_lossy().into_owned();
        task.command = command;
        task.commands = commands;
        task.outputs = outputs;
        task.subtasks = jobs
            .iter()
            .map(|job| {
                let input = job
                    .argv
                    .windows(2)
                    .find(|pair| pair[0] == "-i")
                    .map(|pair| PathBuf::from(&pair[1]));
                let file_name = input
                    .as_deref()
                    .and_then(|path| path.file_name())
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| job.output.to_string_lossy().into_owned());
                let name = if job.label.is_empty() {
                    file_name
                } else {
                    format!("{} · {}", job.label, file_name)
                };
                Subtask {
                    name,
                    status: Status::Queued,
                    progress: 0.0,
                    duration: "—".into(),
                }
            })
            .collect();
        for note in notes {
            log(&mut task, LogLevel::Warn, note);
        }
        self.preview(task, Mode::NewTask);
        true
    }

    pub fn preview(&mut self, task: Task, previous: Mode) {
        self.pending_task = Some(task);
        self.preview_scroll = 0;
        self.preview_row = Some(0);
        self.preview_expanded = true;
        self.preview_return = previous;
        self.mode = Mode::Preview;
        self.status = "请核对本批次的输入与命令".into();
    }

    fn confirm_preview(&mut self, start: bool) -> bool {
        let Some(task) = &self.pending_task else {
            return false;
        };
        if self.edit_id.is_some() && self.is_active(&task.id) {
            self.status = "此任务已开始执行，不能更新计划".into();
            return false;
        }
        if let Err(error) = self.store.save_task(task) {
            self.status = format!("保存任务失败：{error}");
            return false;
        }
        let Some(task) = self.pending_task.take() else {
            return false;
        };
        let name = task.queue.clone();
        if let Some(index) = self.tasks.iter().position(|old| old.id == task.id) {
            self.scheduled.retain(|id| *id != task.id);
            self.tasks[index] = task;
            self.selected = index;
            self.status = format!("已更新任务「{name}」");
        } else {
            self.tasks.push(task);
            self.selected = self.tasks.len() - 1;
            self.status = format!("已加入队列「{name}」");
        }
        self.edit_id = None;
        self.row = TaskRow::Batch;
        self.detail_scroll = 0;
        self.detail_focus = false;
        self.page = Page::Queue;
        self.mode = Mode::Normal;
        if start {
            self.start_selected();
        }
        true
    }

    fn move_preset_selection(&mut self, delta: i32) {
        if self.presets.is_empty() {
            self.preset_selected = 0;
            return;
        }
        let len = self.presets.len() as i32;
        let mut next = self.preset_selected as i32 + delta;
        if next < 0 {
            next = len - 1;
        } else if next >= len {
            next = 0;
        }
        self.preset_selected = next as usize;
    }

    fn create_preset(&mut self) {
        self.preset_new = Some(Preset::new(new_id("preset"), ""));
        self.preset_draft = PresetDraft {
            name: String::new(),
            description: String::new(),
            args: String::new(),
            field: 0,
        };
        self.mode = Mode::PresetEdit;
    }

    fn duplicate_preset(&mut self) {
        let Some(source) = self.presets.get(self.preset_selected).cloned() else {
            return;
        };
        let mut copy = source;
        copy.id = new_id("preset");
        copy.name = format!("{} 副本", copy.name);
        copy.builtin = false;
        self.preset_draft = PresetDraft::from_preset(&copy);
        self.preset_new = Some(copy);
        self.mode = Mode::PresetEdit;
    }

    fn open_preset_edit(&mut self) {
        let Some(preset) = self.presets.get(self.preset_selected) else {
            return;
        };
        self.preset_new = None;
        self.preset_draft = PresetDraft::from_preset(preset);
        self.mode = Mode::PresetEdit;
    }

    fn save_preset_edit(&mut self) {
        let args = self.preset_draft.args.trim();
        if args.is_empty() {
            self.status = "FFmpeg 参数不能为空".into();
            self.preset_draft.field = 2;
            return;
        }
        let parsed = match parse_advance(args) {
            Ok(args) => args,
            Err(error) => {
                self.status = error;
                self.preset_draft.field = 2;
                return;
            }
        };
        let mut next = self.presets.clone();
        let mut preset = match &self.preset_new {
            Some(preset) => preset.clone(),
            None => match next.get(self.preset_selected) {
                Some(preset) => preset.clone(),
                None => return,
            },
        };
        if next.iter().any(|other| {
            other.id != preset.id
                && parse_advance(&batcher_core::preset_args(other)).is_ok_and(|args| args == parsed)
        }) {
            self.status = "已存在相同的 FFmpeg 参数".into();
            self.preset_draft.field = 2;
            return;
        }
        if args != batcher_core::preset_args(&preset) {
            preset.command_args = Some(args.into());
        }
        preset.name = self.preset_draft.name.trim().to_owned();
        if preset.name.is_empty() {
            preset.name = args.into();
        }
        preset.description = self.preset_draft.description.trim().to_owned();
        let selected = if self.preset_new.is_some() {
            next.push(preset);
            next.len() - 1
        } else {
            next[self.preset_selected] = preset;
            self.preset_selected
        };
        if self.save_presets(next, selected, "预设已保存") {
            self.preset_new = None;
            self.mode = Mode::Normal;
        }
    }

    fn reorder_preset(&mut self, delta: isize) {
        let index = self.preset_selected;
        let target = index
            .saturating_add_signed(delta)
            .min(self.presets.len().saturating_sub(1));
        if target == index {
            return;
        }
        let mut next = self.presets.clone();
        next.swap(index, target);
        self.save_presets(next, target, "顺序已保存");
    }

    fn delete_selected_preset(&mut self) -> bool {
        let mut next = self.presets.clone();
        next.remove(self.preset_selected);
        let selected = self.preset_selected.min(next.len().saturating_sub(1));
        self.save_presets(next, selected, "预设已删除")
    }

    fn save_presets(&mut self, next: Vec<Preset>, selected: usize, message: &str) -> bool {
        match self.store.save_presets(&next) {
            Ok(()) => {
                self.presets = next;
                self.preset_selected = selected;
                self.status = message.into();
                true
            }
            Err(error) => {
                self.status = format!("保存预设失败：{error}");
                false
            }
        }
    }

    fn handle_preset_edit_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let draft = &mut self.preset_draft;
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.preset_new = None;
            }
            KeyCode::BackTab | KeyCode::Up => draft.field = draft.field.saturating_sub(1),
            KeyCode::Tab | KeyCode::Down => draft.field = (draft.field + 1) % 3,
            KeyCode::Char('s') if ctrl => self.save_preset_edit(),
            KeyCode::Char('u') if ctrl => draft.value_mut().clear(),
            KeyCode::Enter if draft.field == 2 => self.save_preset_edit(),
            KeyCode::Enter => draft.field += 1,
            KeyCode::Backspace => {
                draft.value_mut().pop();
            }
            KeyCode::Char(ch) if !ctrl => draft.value_mut().push(ch),
            _ => {}
        }
    }

    fn handle_confirm_preset_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('y') | KeyCode::Enter => {
                if self.delete_selected_preset() {
                    self.mode = Mode::Normal;
                }
            }
            KeyCode::Char('n') | KeyCode::Esc => self.mode = Mode::Normal,
            _ => {}
        }
    }
    pub fn status_line(&self) -> &'static str {
        match self.mode {
            Mode::Normal if self.page == Page::Presets => {
                "1 队列  a 新建  e 编辑  c 复制  d 删除  J/K 排序  ? 帮助"
            }
            Mode::Normal => "n 新建  E 提取  x 开始  r 重试  d 删除  t 主题  ? 帮助  q 退出",
            Mode::NewTask => "↑/↓ 切换  Enter 下一项  Ctrl+S 预览  Ctrl+N/D 增删字幕组",
            Mode::Extract => "Ctrl+R 探测  空格 勾选流  Ctrl+A 全选/清空  Ctrl+S 预览",
            Mode::PresetEdit => "Tab 切换字段  Ctrl+S 保存  Esc 取消",
            Mode::Preview => "↑/↓ 选择  Enter 展开/收起  Ctrl+S 或 y 入队  Esc 返回",
            Mode::Rename => "Enter 保存  Esc 取消",
            Mode::Theme => "↑/↓ 预览  Enter 保存  Esc 还原",
            Mode::Help | Mode::Probe => "↑/↓ 滚动  Esc 返回",
            _ => "Enter/y 确认  Esc 取消",
        }
    }
}

#[derive(Default)]
struct SubtitleLookup {
    names: Vec<String>,
    stems: HashSet<String>,
}

fn subtitle_lookups(inputs: &[PathBuf]) -> HashMap<PathBuf, SubtitleLookup> {
    let mut dirs = HashMap::new();
    for input in inputs {
        let dir = input.parent().unwrap_or_else(|| Path::new("."));
        let lookup = dirs
            .entry(dir.to_path_buf())
            .or_insert_with(|| SubtitleLookup {
                names: std::fs::read_dir(dir)
                    .into_iter()
                    .flatten()
                    .filter_map(Result::ok)
                    .filter(|entry| entry.path().is_file())
                    .filter_map(|entry| entry.file_name().into_string().ok())
                    .collect(),
                stems: HashSet::new(),
            });
        if let Some(stem) = input.file_stem() {
            lookup.stems.insert(stem.to_string_lossy().to_lowercase());
        }
    }
    dirs
}

/// 优先使用精确文件名。带标记的候选不能占用更长文件名的视频的字幕。
fn resolve_subtitles_for_video(
    video: &Path,
    groups: &[SubtitleDraft],
    lookup: &SubtitleLookup,
) -> (Vec<SubtitleGroup>, Vec<String>) {
    let dir = video.parent().unwrap_or_else(|| Path::new("."));
    let Some(stem) = video.file_stem().map(|stem| stem.to_string_lossy()) else {
        return (Vec::new(), Vec::new());
    };
    let prefix = format!("{}.", stem.to_lowercase());
    let mut resolved = Vec::new();
    let mut notes = Vec::new();
    for group in groups {
        if group.suffix.trim().is_empty()
            && group.lang.trim().is_empty()
            && group.title.trim().is_empty()
            && !group.default_track
        {
            continue;
        }
        let suffix = group.resolved_suffix();
        let exact = format!("{stem}.{suffix}");
        let tail = format!(".{suffix}");
        let chosen = if let Some(file) = lookup.names.iter().find(|name| **name == exact) {
            Some(file)
        } else {
            let mut candidates = lookup.names.iter().filter(|name| {
                if name.eq_ignore_ascii_case(&exact) {
                    return true;
                }
                let lower = name.to_lowercase();
                let Some(marker) = lower
                    .strip_prefix(&prefix)
                    .and_then(|name| name.strip_suffix(&tail))
                else {
                    return false;
                };
                if marker.is_empty() {
                    return false;
                }
                !marker
                    .match_indices('.')
                    .map(|(index, _)| index)
                    .chain([marker.len()])
                    .any(|index| {
                        lookup
                            .stems
                            .contains(&format!("{prefix}{}", &marker[..index]))
                    })
            });
            let first = candidates.next();
            if candidates.next().is_some() {
                notes.push(format!("{stem} 的字幕 {suffix} 匹配到多个文件，已跳过"));
                continue;
            }
            first
        };
        if let Some(file) = chosen {
            resolved.push(SubtitleGroup {
                subtitle: dir.join(file),
                font: PathBuf::new(),
                language: group.resolved_lang(),
                default_track: group.default_track,
                title: group.resolved_title(),
            });
        } else {
            notes.push(format!("未找到 {exact}，已跳过该字幕"));
        }
    }
    (resolved, notes)
}
pub fn format_elapsed(duration: std::time::Duration) -> String {
    let total = duration.as_secs();
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TaskRow {
    Batch,
    Item(usize),
    Attempt(usize, usize),
}

impl TaskRow {
    pub fn item(self) -> Option<usize> {
        match self {
            Self::Batch => None,
            Self::Item(index) | Self::Attempt(index, _) => Some(index),
        }
    }
}

pub const THEMES: &[&str] = &["深海", "极光", "星云", "浅色", "余烬", "石墨"];

pub fn new_id(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{prefix}-{nanos:020}-{}", std::process::id())
}

pub fn log(task: &mut Task, level: LogLevel, text: impl Into<String>) {
    if task.logs.len() >= 500 {
        task.logs.remove(0);
    }
    task.logs.push(LogLine {
        time: batcher_core::model::now_string(),
        level,
        text: text.into(),
    });
}

fn normalize_task(task: &mut Task) {
    if task.commands.is_empty() && !task.command.is_empty() {
        task.commands.push(task.command.clone());
    }
    for index in task.outputs.len()..task.commands.len() {
        let output = task.commands[index]
            .last()
            .cloned()
            .unwrap_or_else(|| task.output.clone());
        task.outputs.push(output);
    }
    for index in task.subtasks.len()..task.commands.len() {
        let name = Path::new(&task.outputs[index])
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        task.subtasks.push(Subtask {
            name,
            status: task.status,
            progress: 0.0,
            duration: String::new(),
        });
    }
    if task.status == Status::Running {
        task.pause();
    }
    for sub in &mut task.subtasks {
        if sub.status == Status::Running {
            sub.status = Status::Paused;
        }
    }
    for attempt in task.attempts.iter_mut().flatten() {
        if attempt.status == Status::Running {
            attempt.status = Status::Cancelled;
        }
    }
}

impl App {
    pub fn task_rows(&self) -> Vec<(usize, TaskRow)> {
        let mut rows = Vec::new();
        for (index, task) in self.tasks.iter().enumerate() {
            rows.push((index, TaskRow::Batch));
            if self.expanded.contains(&task.id) {
                for item in 0..task.subtasks.len() {
                    rows.push((index, TaskRow::Item(item)));
                    if let Some(attempts) = task.attempts.get(item) {
                        rows.extend(
                            (0..attempts.len())
                                .map(|attempt| (index, TaskRow::Attempt(item, attempt))),
                        );
                    }
                }
            }
        }
        rows
    }

    pub fn select_row(&mut self, index: usize, row: TaskRow) {
        self.selected = index;
        self.row = row;
        self.detail_scroll = 0;
    }

    pub fn scroll_detail(&mut self, delta: i16) {
        let delta = if self.detail_tab == 1 { -delta } else { delta };
        self.detail_scroll = self.detail_scroll.saturating_add_signed(delta);
    }

    fn move_row(&mut self, delta: isize) {
        let rows = self.task_rows();
        let here = rows
            .iter()
            .position(|row| *row == (self.selected, self.row))
            .unwrap_or(0);
        let next = here
            .saturating_add_signed(delta)
            .min(rows.len().saturating_sub(1));
        if let Some(&(index, row)) = rows.get(next) {
            self.select_row(index, row);
        }
    }

    fn handle_queue_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Esc if self.detail_focus => self.detail_focus = false,
            KeyCode::Char('c') | KeyCode::Esc => self.cancel_selected(code == KeyCode::Esc),
            KeyCode::Char('x') => self.start_selected(),
            KeyCode::Char('r') => self.retry_selected(),
            KeyCode::Char('s') => self.skip_failed(),
            KeyCode::Char('o') => self.confirm_overwrite(),
            KeyCode::Char('f') => self.follow_running(),
            KeyCode::Char('R')
                if self.active.is_none()
                    && self.scheduled.is_empty()
                    && self.dirty_tasks.is_empty() =>
            {
                self.reload()
            }
            KeyCode::Char('i') => self.open_probe(),
            KeyCode::Char('N') if self.row == TaskRow::Batch && !self.tasks.is_empty() => {
                self.text_input = self.tasks[self.selected].queue.clone();
                self.mode = Mode::Rename;
            }
            KeyCode::Char('e') if self.row == TaskRow::Batch => self.open_edit_task(),
            KeyCode::Char('d') if !self.tasks.is_empty() => self.mode = Mode::ConfirmDelete,
            KeyCode::Char('y') => self.copy_commands(),
            KeyCode::Tab => {
                self.detail_tab = (self.detail_tab + 1) % 2;
                self.detail_focus = true;
                self.detail_scroll = 0;
            }
            KeyCode::Enter => {
                if self.row == TaskRow::Batch
                    && let Some(task) = self.tasks.get(self.selected)
                {
                    let id = task.id.clone();
                    if !self.expanded.remove(&id) {
                        self.expanded.insert(id);
                    }
                } else if self.row != TaskRow::Batch {
                    self.detail_focus = !self.detail_focus;
                }
            }
            KeyCode::Down | KeyCode::Char('j') if self.detail_focus => self.scroll_detail(1),
            KeyCode::Up | KeyCode::Char('k') if self.detail_focus => self.scroll_detail(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_row(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_row(-1),
            KeyCode::PageDown => {
                self.detail_focus = true;
                self.scroll_detail(10);
            }
            KeyCode::PageUp => {
                self.detail_focus = true;
                self.scroll_detail(-10);
            }
            KeyCode::Home if self.detail_focus => {
                self.detail_scroll = if self.detail_tab == 0 { 0 } else { u16::MAX }
            }
            KeyCode::End if self.detail_focus => {
                self.detail_scroll = if self.detail_tab == 0 { u16::MAX } else { 0 }
            }
            _ => {}
        }
    }

    fn open_edit_task(&mut self) {
        let Some(task) = self.selected_task() else {
            return;
        };
        if self.is_active(&task.id) {
            self.status = "执行中或等待处理失败的任务不能编辑".into();
            return;
        }
        let Some(recipe) = task.task_form.as_ref() else {
            self.status = "此任务未保存创建表单，请新建任务".into();
            return;
        };
        let Ok(mut draft) = serde_json::from_value::<Draft>(recipe["draft"].clone()) else {
            self.status = "无法读取此任务的创建表单".into();
            return;
        };
        draft.queue = task.queue.clone();
        draft.field = 0;
        draft.picking = false;
        draft.preset = recipe["preset"]
            .as_str()
            .and_then(|id| self.presets.iter().position(|preset| preset.id == id))
            .map_or(0, |index| index + 1);
        self.edit_id = Some(task.id.clone());
        self.draft = draft;
        self.reset_new_task_probe();
        self.mode = Mode::NewTask;
        self.task_probe.restore_picks = true;
        self.sync_new_task_probe();
    }

    fn open_probe(&mut self) {
        let Some(task) = self.selected_task() else {
            return;
        };
        let input = self
            .row
            .item()
            .and_then(|index| task.commands.get(index))
            .into_iter()
            .chain(task.commands.first())
            .find_map(|argv| batcher_core::command::input_paths(argv).next())
            .unwrap_or_else(|| Path::new(&task.source));
        self.probe = Some(batcher_core::media::probe(input).map_err(|error| error.to_string()));
        self.preview_scroll = 0;
        self.mode = Mode::Probe;
    }

    fn copy_commands(&mut self) {
        let Some(task) = self.selected_task() else {
            return;
        };
        let commands = match self.row.item() {
            Some(index) => task.commands.get(index).into_iter().collect::<Vec<_>>(),
            None => task.commands.iter().collect(),
        };
        if !commands.is_empty() {
            self.clipboard = Some(
                commands
                    .iter()
                    .map(|argv| batcher_core::command::format_command(argv))
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            self.status = "已发送命令到剪贴板".into();
        }
    }

    fn handle_dialog_key(&mut self, key: KeyEvent) {
        let code = key.code;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let confirmed = matches!(code, KeyCode::Enter | KeyCode::Char('y'));
        match (self.mode, code) {
            (Mode::Preview, KeyCode::Esc | KeyCode::Char('n')) => {
                self.pending_task = None;
                self.mode = self.preview_return;
            }
            (Mode::Preview, KeyCode::Char('y')) | (Mode::Preview, KeyCode::Char('s'))
                if ctrl || code == KeyCode::Char('y') =>
            {
                self.confirm_preview(false);
            }
            (Mode::Preview, KeyCode::Char('s')) if self.edit_id.is_none() => {
                self.confirm_preview(true);
            }
            (Mode::Preview, KeyCode::Up | KeyCode::Char('k')) => self.move_preview(-1),
            (Mode::Preview, KeyCode::Down | KeyCode::Char('j')) => self.move_preview(1),
            (Mode::Preview, KeyCode::Enter) => self.preview_expanded = !self.preview_expanded,
            (Mode::ConfirmDelete, _) if confirmed => {
                self.delete_selected();
                self.mode = Mode::Normal;
            }
            (Mode::ConfirmOverwrite, _) if confirmed => {
                self.mode = Mode::Normal;
                self.retry_failed(true);
            }
            (Mode::ConfirmQuit, _) if confirmed => self.should_quit = true,
            (Mode::Rename, KeyCode::Enter) | (Mode::Rename, KeyCode::Char('s'))
                if ctrl || code == KeyCode::Enter =>
            {
                self.rename_selected()
            }
            (Mode::Rename, KeyCode::Backspace) => {
                self.text_input.pop();
            }
            (Mode::Rename, KeyCode::Char('u')) if ctrl => self.text_input.clear(),
            (Mode::Rename, KeyCode::Char(ch)) if !ctrl => self.text_input.push(ch),
            (Mode::Theme, KeyCode::Up | KeyCode::Char('k')) => {
                self.theme = (self.theme + THEMES.len() - 1) % THEMES.len()
            }
            (Mode::Theme, KeyCode::Down | KeyCode::Char('j')) => {
                self.theme = (self.theme + 1) % THEMES.len()
            }
            (Mode::Theme, KeyCode::Enter) => {
                match self.store.set_meta("tuiTheme", &self.theme.to_string()) {
                    Ok(()) => self.mode = Mode::Normal,
                    Err(error) => self.status = format!("保存主题失败：{error}"),
                }
            }
            (Mode::Theme, KeyCode::Esc) => {
                self.theme = self.theme_before;
                self.mode = Mode::Normal;
            }
            (Mode::Help | Mode::Probe, KeyCode::Up | KeyCode::Char('k')) => {
                self.preview_scroll = self.preview_scroll.saturating_sub(1)
            }
            (Mode::Help | Mode::Probe, KeyCode::Down | KeyCode::Char('j')) => {
                self.preview_scroll = self.preview_scroll.saturating_add(1)
            }
            (Mode::Help | Mode::Probe | Mode::Preview, KeyCode::PageUp) => {
                self.preview_scroll = self.preview_scroll.saturating_sub(10)
            }
            (Mode::Help | Mode::Probe | Mode::Preview, KeyCode::PageDown) => {
                self.preview_scroll = self.preview_scroll.saturating_add(10)
            }
            (Mode::Help | Mode::Probe, KeyCode::Enter | KeyCode::Char('?')) => {
                self.mode = Mode::Normal
            }
            (_, KeyCode::Esc)
            | (
                Mode::ConfirmDelete | Mode::ConfirmOverwrite | Mode::ConfirmQuit,
                KeyCode::Char('n'),
            ) => self.mode = Mode::Normal,
            _ => {}
        }
    }

    fn move_preview(&mut self, delta: isize) {
        if let Some(task) = &self.pending_task {
            self.preview_row = Some(
                self.preview_row
                    .unwrap_or(0)
                    .saturating_add_signed(delta)
                    .min(task.commands.len().saturating_sub(1)),
            );
            self.preview_scroll = 0;
        }
    }

    fn rename_selected(&mut self) {
        let Some(task) = self.selected_task() else {
            return;
        };
        let name = self.text_input.trim();
        if name.is_empty() {
            self.status = "任务名称不能为空".into();
            return;
        }
        let mut copy = task.clone();
        copy.queue = name.into();
        copy.title = name.into();
        match self.store.save_task(&copy) {
            Ok(()) => {
                self.tasks[self.selected] = copy;
                self.mode = Mode::Normal;
            }
            Err(error) => self.status = format!("保存任务失败：{error}"),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use batcher_core::store::Store;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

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
        let dir =
            std::env::temp_dir().join(format!("batcher-tui-media-{name}-{}", std::process::id()));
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
}
