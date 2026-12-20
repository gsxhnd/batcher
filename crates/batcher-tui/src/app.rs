use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use batcher_core::command::{build_batch_plan, build_extract_command, parse_advance};
use batcher_core::media::{self, MediaInfo, scan_fonts, scan_inputs_with, scan_videos};
use batcher_core::model::{
    ExtractOption, LogLevel, LogLine, Preset, Status, Subtask, SubtitleGroup, Task,
    VideoBatchOption,
};
use batcher_core::presets::builtin_presets;
use batcher_core::queue::{self, QueueEvent, QueueJob, RunHandle};
use batcher_core::store::Store;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[allow(unused_imports)]
pub use crate::task_form::{Draft, Field, FieldKey, FieldKind, SubtitleDraft, is_iso639_code};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Queue,
    Workspace,
    Presets,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    NewTask,
    Extract,
    PresetEdit,
    ConfirmDelete,
    ConfirmDeletePreset,
    Help,
}

#[derive(Clone, Debug)]
pub struct ExtractForm {
    pub source: String,
    pub output: String,
    pub field: usize,
}

impl ExtractForm {
    fn for_file(path: &Path) -> Self {
        let name = path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "extracted".into());
        Self {
            source: path.to_string_lossy().into_owned(),
            output: format!("result/{name}.mkv"),
            field: 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PresetDraft {
    pub name: String,
    pub description: String,
    pub field: usize,
}

impl PresetDraft {
    fn from_preset(preset: &Preset) -> Self {
        Self {
            name: preset.name.clone(),
            description: preset.description.clone(),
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
    pub workspace_dir: PathBuf,
    pub workspace_files: Vec<PathBuf>,
    pub workspace_selected: usize,
    pub workspace_info: Option<MediaInfo>,
    pub workspace_probe_error: Option<String>,
    pub status: String,
    pub should_quit: bool,
    pub events: mpsc::Receiver<QueueEvent>,
    pub event_tx: mpsc::Sender<QueueEvent>,
    pub runs: HashMap<String, RunHandle>,
    /// 运行中任务的开始时刻，用来算总耗时。
    pub started_at: HashMap<String, Instant>,
    /// 扫描工作区时缓存的文件大小，渲染时不再碰磁盘。
    pub workspace_sizes: HashMap<PathBuf, u64>,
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
                field: 0,
            },
            selected: 0,
            page: Page::Queue,
            mode: Mode::Normal,
            draft: Draft::default(),
            extract: ExtractForm {
                source: String::new(),
                output: String::new(),
                field: 0,
            },
            detail_tab: 0,
            workspace_dir: PathBuf::from("."),
            workspace_files: Vec::new(),
            workspace_selected: 0,
            workspace_info: None,
            workspace_probe_error: None,
            status: "就绪".into(),
            should_quit: false,
            events,
            event_tx,
            runs: HashMap::new(),
            started_at: HashMap::new(),
            workspace_sizes: HashMap::new(),
        };
        app.reload();
        app
    }

    pub fn reload(&mut self) {
        self.tasks = self.store.list_tasks().unwrap_or_default();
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
        self.workspace_dir = self
            .store
            .get_meta("workspaceDir")
            .ok()
            .flatten()
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        self.refresh_workspace();
        if self.selected >= self.tasks.len() {
            self.selected = self.tasks.len().saturating_sub(1);
        }
    }

    pub fn refresh_workspace(&mut self) {
        self.workspace_files = scan_videos(&self.workspace_dir).unwrap_or_default();
        // 大小在扫描时一次性读出来，渲染热路径不碰磁盘。
        self.workspace_sizes = self
            .workspace_files
            .iter()
            .filter_map(|path| {
                std::fs::metadata(path)
                    .ok()
                    .map(|meta| (path.clone(), meta.len()))
            })
            .collect();
        if self.workspace_selected >= self.workspace_files.len() {
            self.workspace_selected = self.workspace_files.len().saturating_sub(1);
        }
        self.update_workspace_info();
    }

    /// 扫描时缓存的文件大小。
    pub fn file_size(&self, path: &Path) -> Option<u64> {
        self.workspace_sizes.get(path).copied()
    }

    /// 位于输出目录（`<工作区>/result`）下的产物：只能查看，不能作为任务源。
    pub fn is_product(&self, path: &Path) -> bool {
        path.starts_with(self.workspace_dir.join("result"))
    }

    /// 每个事件循环调用一次：给运行中的任务刷新总耗时。
    pub fn tick(&mut self) {
        for task in &mut self.tasks {
            if task.status != Status::Running {
                continue;
            }
            if let Some(started) = self.started_at.get(&task.id) {
                task.elapsed = format_elapsed(started.elapsed());
            }
        }
    }

    /// 结束计时并返回最终耗时文本。
    fn take_elapsed(&mut self, task_id: &str) -> Option<String> {
        self.started_at
            .remove(task_id)
            .map(|started| format_elapsed(started.elapsed()))
    }

    pub fn update_workspace_info(&mut self) {
        self.workspace_info = None;
        self.workspace_probe_error = None;
        let Some(path) = self.workspace_files.get(self.workspace_selected).cloned() else {
            return;
        };
        match media::probe(&path) {
            Ok(info) => self.workspace_info = Some(info),
            Err(error) => self.workspace_probe_error = Some(error.to_string()),
        }
    }

    fn move_workspace_selection(&mut self, delta: i32) {
        if self.workspace_files.is_empty() {
            self.workspace_selected = 0;
            return;
        }
        let len = self.workspace_files.len() as i32;
        let mut next = self.workspace_selected as i32 + delta;
        if next < 0 {
            next = len - 1;
        } else if next >= len {
            next = 0;
        }
        self.workspace_selected = next as usize;
        self.update_workspace_info();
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
            Mode::ConfirmDelete => self.handle_confirm_key(key),
            Mode::ConfirmDeletePreset => self.handle_confirm_preset_key(key),
            Mode::Help => {
                if matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q')) {
                    self.mode = Mode::Normal;
                }
            }
        }
    }

    fn handle_normal_key(&mut self, key: KeyEvent) {
        if self.page == Page::Workspace {
            match key.code {
                KeyCode::Down | KeyCode::Char('j') => {
                    self.move_workspace_selection(1);
                    return;
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    self.move_workspace_selection(-1);
                    return;
                }
                KeyCode::Enter => {
                    self.update_workspace_info();
                    self.status = "已重新探测选中文件".into();
                    return;
                }
                KeyCode::Char('e') => {
                    self.open_extract_form();
                    return;
                }
                _ => {}
            }
        }
        if self.page == Page::Presets {
            match key.code {
                KeyCode::Down | KeyCode::Char('j') => {
                    self.move_preset_selection(1);
                    return;
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    self.move_preset_selection(-1);
                    return;
                }
                KeyCode::Char('a') => {
                    self.create_preset();
                    return;
                }
                KeyCode::Char('c') => {
                    self.duplicate_preset();
                    return;
                }
                KeyCode::Char('e') => {
                    self.open_preset_edit();
                    return;
                }
                KeyCode::Char('d') => {
                    if self
                        .presets
                        .get(self.preset_selected)
                        .map(|p| !p.builtin)
                        .unwrap_or(false)
                    {
                        self.mode = Mode::ConfirmDeletePreset;
                    } else {
                        self.status = "内置预设不可删除".into();
                    }
                    return;
                }
                _ => {}
            }
        }
        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('1') => self.page = Page::Queue,
            KeyCode::Char('2') => self.page = Page::Workspace,
            KeyCode::Char('3') => self.page = Page::Presets,
            KeyCode::Char('?') => self.mode = Mode::Help,
            KeyCode::Char('n') => self.open_new_task(),
            KeyCode::Char('d') if !self.tasks.is_empty() => self.mode = Mode::ConfirmDelete,
            KeyCode::Char('x') => self.start_selected(),
            KeyCode::Char('p') => self.pause_selected(),
            KeyCode::Char('r') => {
                self.reload();
                self.status = "已从数据库重新加载".into();
            }
            KeyCode::Tab => self.detail_tab = (self.detail_tab + 1) % 3,
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
            _ => {}
        }
    }

    fn handle_new_task_key(&mut self, key: KeyEvent) {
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
                        self.save_new_task();
                    }
                }
                KeyCode::BackTab => {
                    self.draft.picking = false;
                    self.draft.next_focus(-1);
                }
                KeyCode::Char('s') if ctrl => {
                    self.draft.picking = false;
                    self.save_new_task();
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
                    self.save_new_task();
                }
                KeyCode::Char('n') => self.draft.add_subtitle_group(),
                KeyCode::Char('d') => self.remove_subtitle_group(),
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
                    self.save_new_task();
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
        let source = self.workspace_dir.to_string_lossy().into_owned();
        self.draft = Draft::for_source(source);
        self.mode = Mode::NewTask;
    }

    /// 校验当前表单并创建任务。失败时弹窗保持打开，错误写到状态栏并把光标移到出错字段。
    pub fn save_new_task(&mut self) -> bool {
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
        let suffix_checks = [
            (self.draft.resolved_input_format(), FieldKey::InputFormat),
            (output_format.clone(), FieldKey::OutputFormat),
            (
                self.draft.resolved_extract_audio_format(),
                FieldKey::ExtractAudioFormat,
            ),
            (
                self.draft.resolved_extract_sub_format(),
                FieldKey::ExtractSubFormat,
            ),
        ];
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
            let fonts_path = PathBuf::from(self.draft.resolved_fonts_path());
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
            crate::task_form::default_output_dir(&source_text)
        } else {
            PathBuf::from(output_text)
        };
        if output.exists() && !output.is_dir() {
            return self.new_task_error("输出路径不是目录", Some(FieldKey::OutputPath));
        }
        let source = PathBuf::from(&source_text);
        let input_format = self.draft.resolved_input_format();
        let inputs = if source.is_file() {
            vec![source.clone()]
        } else if source.is_dir() {
            scan_inputs_with(&source, &output, self.draft.recursive, &input_format)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        if inputs.is_empty() {
            return self.new_task_error("未找到匹配的视频文件", Some(FieldKey::InputPath));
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
        template.extract_audio = self.draft.extract_audio;
        template.extract_subtitle = self.draft.extract_subtitle;
        template.recursive = self.draft.recursive;
        template.input_format = input_format.clone();
        template.output_format = self.draft.resolved_output_format();
        template.advance = if self.draft.convert {
            self.draft.advance.trim().to_string()
        } else {
            String::new()
        };
        template.fonts_path = if self.draft.add_fonts {
            PathBuf::from(self.draft.resolved_fonts_path())
        } else {
            PathBuf::new()
        };
        template.font_files = font_files;
        template.extract_audio_format = if self.draft.extract_audio {
            self.draft.resolved_extract_audio_format()
        } else {
            String::new()
        };
        template.extract_sub_format = if self.draft.extract_subtitle {
            self.draft.resolved_extract_sub_format()
        } else {
            String::new()
        };
        template.remove_extracted = self.draft.remove_extracted
            && (self.draft.extract_audio || self.draft.extract_subtitle);
        let mut jobs = Vec::new();
        for input in &inputs {
            let mut each = template.clone();
            each.input = input.clone();
            if self.draft.add_subtitle {
                each.subtitles = resolve_subtitles_for_video(input, &self.draft.groups);
            } else {
                each.subtitles.clear();
            }
            let plan = build_batch_plan(&each, std::slice::from_ref(input), &output);
            jobs.extend(plan);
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
        let id = format!(
            "task-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        );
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
        if self.draft.extract_audio {
            ops.push("提取音频");
        }
        if self.draft.extract_subtitle {
            ops.push("提取字幕");
        }
        task.summary = format!(
            "{} 个视频 · {} · {} 个子任务",
            inputs.len(),
            ops.join("+"),
            jobs.len()
        );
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
        let notes: Vec<String> = jobs
            .iter()
            .flat_map(|job| job.notes.iter().cloned())
            .collect();
        task.logs.push(LogLine {
            time: batcher_core::model::now_string(),
            level: LogLevel::Info,
            text: if notes.is_empty() {
                format!("已创建任务，包含 {} 个子任务", jobs.len())
            } else {
                format!(
                    "已创建任务：{}；{}",
                    format!("包含 {} 个子任务", jobs.len()),
                    notes.join("；")
                )
            },
        });
        let id = task.id.clone();
        if let Err(error) = self.store.save_task(&task) {
            return self.new_task_error(format!("保存任务失败: {error}"), None);
        }
        self.tasks.push(task);
        self.selected = self.tasks.len() - 1;
        self.page = Page::Queue;
        self.mode = Mode::Normal;
        self.status = format!("已创建任务 {id}");
        true
    }

    fn handle_extract_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.status = "已取消提取任务".into();
            }
            KeyCode::BackTab => self.extract.field = self.extract.field.saturating_sub(1),
            KeyCode::Tab => self.extract.field = (self.extract.field + 1) % 2,
            KeyCode::Enter => {
                if self.extract.field < 1 {
                    self.extract.field += 1;
                } else {
                    self.create_extract_task();
                    self.mode = Mode::Normal;
                }
            }
            KeyCode::Backspace => {
                if self.extract.field == 0 {
                    self.extract.source.pop();
                } else {
                    self.extract.output.pop();
                }
            }
            KeyCode::Char(ch) => {
                if self.extract.field == 0 {
                    self.extract.source.push(ch);
                } else {
                    self.extract.output.push(ch);
                }
            }
            _ => {}
        }
    }

    fn open_extract_form(&mut self) {
        let path = self
            .workspace_files
            .get(self.workspace_selected)
            .cloned()
            .unwrap_or_else(|| PathBuf::from(self.draft.source.trim()));
        self.extract = ExtractForm::for_file(&path);
        self.mode = Mode::Extract;
    }

    fn handle_confirm_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('y') | KeyCode::Enter => {
                self.delete_selected();
                self.mode = Mode::Normal;
            }
            KeyCode::Char('n') | KeyCode::Esc => self.mode = Mode::Normal,
            _ => {}
        }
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

    pub fn create_preset(&mut self) {
        let id = self
            .presets
            .iter()
            .map(|p| p.id.clone())
            .max()
            .unwrap_or_else(|| "p0".into());
        let id = format!("{}-custom", id);
        let mut preset = Preset::new(id, "自定义预设");
        preset.description = "自定义转码配置".into();
        self.presets.push(preset);
        self.preset_selected = self.presets.len() - 1;
        let _ = self.store.save_presets(&self.presets);
        self.status = "已新建自定义预设".into();
    }

    pub fn duplicate_preset(&mut self) {
        let Some(source) = self.presets.get(self.preset_selected).cloned() else {
            return;
        };
        let mut copy = source;
        copy.id = format!("{}-copy-{}", copy.id, self.presets.len());
        copy.name = format!("{} 副本", copy.name);
        copy.builtin = false;
        self.presets.push(copy);
        self.preset_selected = self.presets.len() - 1;
        let _ = self.store.save_presets(&self.presets);
        self.status = "已复制预设".into();
    }

    fn open_preset_edit(&mut self) {
        let Some(preset) = self.presets.get(self.preset_selected) else {
            return;
        };
        self.preset_draft = PresetDraft::from_preset(preset);
        self.mode = Mode::PresetEdit;
    }

    fn save_preset_edit(&mut self) {
        if let Some(preset) = self.presets.get_mut(self.preset_selected) {
            preset.name = self.preset_draft.name.trim().to_string();
            preset.description = self.preset_draft.description.trim().to_string();
            let _ = self.store.save_presets(&self.presets);
            self.status = "预设已保存".into();
        }
        self.mode = Mode::Normal;
    }

    fn delete_selected_preset(&mut self) {
        if self.presets.is_empty() {
            return;
        }
        let index = self.preset_selected.min(self.presets.len() - 1);
        if self.presets[index].builtin {
            self.status = "内置预设不可删除".into();
            return;
        }
        self.presets.remove(index);
        if self.preset_selected >= self.presets.len() {
            self.preset_selected = self.presets.len().saturating_sub(1);
        }
        let _ = self.store.save_presets(&self.presets);
        self.status = "预设已删除".into();
    }

    fn handle_preset_edit_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.status = "已取消编辑预设".into();
            }
            KeyCode::BackTab => self.preset_draft.field = self.preset_draft.field.saturating_sub(1),
            KeyCode::Tab => self.preset_draft.field = (self.preset_draft.field + 1) % 2,
            KeyCode::Enter => self.save_preset_edit(),
            KeyCode::Backspace => {
                if self.preset_draft.field == 0 {
                    self.preset_draft.name.pop();
                } else {
                    self.preset_draft.description.pop();
                }
            }
            KeyCode::Char(ch) => {
                if self.preset_draft.field == 0 {
                    self.preset_draft.name.push(ch);
                } else {
                    self.preset_draft.description.push(ch);
                }
            }
            _ => {}
        }
    }

    fn handle_confirm_preset_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('y') | KeyCode::Enter => {
                self.delete_selected_preset();
                self.mode = Mode::Normal;
            }
            KeyCode::Char('n') | KeyCode::Esc => self.mode = Mode::Normal,
            _ => {}
        }
    }

    fn move_selection(&mut self, delta: i32) {
        if self.tasks.is_empty() {
            self.selected = 0;
            return;
        }
        let len = self.tasks.len() as i32;
        let mut next = self.selected as i32 + delta;
        if next < 0 {
            next = len - 1;
        } else if next >= len {
            next = 0;
        }
        self.selected = next as usize;
    }

    /// 兼容旧调用：按当前表单内容创建任务（失败时弹窗保持打开）。
    #[allow(dead_code)]
    pub fn create_task_from_draft(&mut self) {
        self.save_new_task();
    }

    pub fn create_extract_task(&mut self) {
        let source = PathBuf::from(self.extract.source.trim());
        let output = PathBuf::from(self.extract.output.trim());
        let name = source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "extracted".into());
        let output = if output.as_os_str().is_empty() {
            PathBuf::from("result").join(format!("{name}.mkv"))
        } else {
            output
        };
        let mut option = ExtractOption::new(source.clone(), output.clone());
        option.video = true;
        option.audio = true;
        option.subtitle = true;
        let command = build_extract_command(&option);
        let id = format!(
            "task-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        );
        let mut task = Task::new(id, format!("提取 · {name}"), "提取任务");
        task.summary = "提取视频/音频/字幕 · 不重新编码".into();
        task.source = source.to_string_lossy().into_owned();
        task.output = output.to_string_lossy().into_owned();
        task.command = command.clone();
        task.commands = vec![command];
        task.outputs = vec![output.to_string_lossy().into_owned()];
        task.subtasks = vec![Subtask {
            name: name.clone(),
            status: Status::Queued,
            progress: 0.0,
            duration: "—".into(),
        }];
        task.logs.push(LogLine {
            time: batcher_core::model::now_string(),
            level: LogLevel::Info,
            text: "已创建提取任务，等待执行".into(),
        });
        let id = task.id.clone();
        if let Err(error) = self.store.save_task(&task) {
            self.status = format!("保存提取任务失败: {error}");
            return;
        }
        self.tasks.push(task);
        self.selected = self.tasks.len() - 1;
        self.page = Page::Queue;
        self.status = format!("已创建提取任务 {id}");
    }

    pub fn start_selected(&mut self) {
        let Some(index) = self.tasks.get(self.selected).map(|_| self.selected) else {
            return;
        };
        let task = &mut self.tasks[index];
        if task.command.is_empty() {
            self.status = "该任务没有可执行命令".into();
            return;
        }
        task.start();
        task.logs.push(LogLine {
            time: batcher_core::model::now_string(),
            level: LogLevel::Info,
            text: "已启动 ffmpeg 进程".into(),
        });
        let id = task.id.clone();
        let mut jobs: Vec<QueueJob> = Vec::new();
        if task.commands.is_empty() {
            let output = PathBuf::from(&task.output);
            let duration = media::probe(&task.source)
                .ok()
                .and_then(|info| info.duration);
            jobs.push(
                QueueJob::with_output(task.command.clone(), output, false).with_duration(duration),
            );
        } else {
            for (index, argv) in task.commands.iter().enumerate() {
                let output = task
                    .outputs
                    .get(index)
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from(&task.output));
                // 探测每个输入的时长，ffmpeg 的 out_time 才能换算成百分比。
                let duration = argv
                    .windows(2)
                    .find(|pair| pair[0] == "-i")
                    .map(|pair| PathBuf::from(&pair[1]))
                    .and_then(|path| media::probe(path).ok())
                    .and_then(|info| info.duration);
                let overwrite = argv.iter().any(|arg| arg == "-y");
                jobs.push(
                    QueueJob::with_output(argv.clone(), output, overwrite).with_duration(duration),
                );
            }
        }
        let _ = self.store.save_task(task);
        let handle = queue::spawn_jobs(id.clone(), jobs, self.event_tx.clone());
        self.started_at.insert(id.clone(), Instant::now());
        self.runs.insert(id, handle);
        self.status = format!("任务已启动（{} 条命令）", task.commands.len().max(1));
    }

    pub fn pause_selected(&mut self) {
        let Some(index) = self.tasks.get(self.selected).map(|_| self.selected) else {
            return;
        };
        let task = &mut self.tasks[index];
        task.pause();
        let id = task.id.clone();
        let _ = self.store.save_task(task);
        if let Some(run) = self.runs.remove(&id) {
            run.stop();
            run.join();
        }
        if let Some(elapsed) = self.take_elapsed(&id)
            && let Some(task) = self.tasks.get_mut(index)
        {
            task.elapsed = elapsed;
        }
        self.status = "任务已暂停".into();
    }

    pub fn delete_selected(&mut self) {
        if self.tasks.is_empty() {
            return;
        }
        let index = self.selected.min(self.tasks.len() - 1);
        let task = self.tasks.remove(index);
        self.started_at.remove(&task.id);
        if let Some(run) = self.runs.remove(&task.id) {
            run.stop();
            run.join();
        }
        let _ = self.store.delete_task(&task.id);
        if self.selected >= self.tasks.len() {
            self.selected = self.tasks.len().saturating_sub(1);
        }
        self.status = format!("已删除任务 {}", task.id);
    }

    pub fn drain_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                QueueEvent::Started { task_id } => {
                    self.started_at
                        .entry(task_id.clone())
                        .or_insert_with(Instant::now);
                    if let Some(task) = self.tasks.iter_mut().find(|t| t.id == task_id) {
                        task.status = Status::Running;
                    }
                }
                QueueEvent::CommandStarted {
                    task_id,
                    index,
                    total,
                } => {
                    if let Some(task) = self.tasks.iter_mut().find(|t| t.id == task_id) {
                        if let Some(sub) = task.subtasks.get_mut(index) {
                            sub.status = Status::Running;
                            sub.progress = sub.progress.max(0.02);
                        }
                        if let Some(argv) = task.commands.get(index) {
                            task.command = argv.clone();
                        }
                        task.logs.push(LogLine {
                            time: batcher_core::model::now_string(),
                            level: LogLevel::Info,
                            text: format!("开始执行子任务 {}/{}", index + 1, total),
                        });
                    }
                    self.status = format!("正在执行第 {}/{} 条命令", index + 1, total);
                }
                QueueEvent::Progress {
                    task_id,
                    index,
                    fraction,
                    out_time,
                    speed,
                } => {
                    if let Some(task) = self.tasks.iter_mut().find(|t| t.id == task_id) {
                        if let Some(sub) = task.subtasks.get_mut(index) {
                            sub.status = Status::Running;
                            if let Some(fraction) = fraction {
                                sub.progress = sub.progress.max(fraction);
                            }
                            sub.duration = format_elapsed(std::time::Duration::from_secs_f64(
                                out_time.max(0.0),
                            ));
                        }
                        if let Some(speed) = speed {
                            task.speed = format!("{speed:.2}x");
                        }
                    }
                }
                QueueEvent::CommandFinished { task_id, index, .. } => {
                    if let Some(task) = self.tasks.iter_mut().find(|t| t.id == task_id) {
                        if let Some(sub) = task.subtasks.get_mut(index) {
                            sub.status = Status::Done;
                            sub.progress = 1.0;
                        }
                        let _ = self.store.save_task(task);
                    }
                }
                QueueEvent::Log { task_id, line } => {
                    if let Some(task) = self.tasks.iter_mut().find(|t| t.id == task_id) {
                        if task.logs.len() > 500 {
                            let overflow = task.logs.len() - 500;
                            task.logs.drain(..overflow);
                        }
                        task.logs.push(LogLine {
                            time: batcher_core::model::now_string(),
                            level: LogLevel::Info,
                            text: line,
                        });
                    }
                }
                QueueEvent::Finished { task_id } => {
                    let elapsed = self.take_elapsed(&task_id);
                    if let Some(task) = self.tasks.iter_mut().find(|t| t.id == task_id) {
                        task.finish();
                        task.speed = "—".into();
                        if let Some(elapsed) = elapsed {
                            task.elapsed = elapsed;
                        }
                        let _ = self.store.save_task(task);
                    }
                    self.runs.remove(&task_id);
                    self.status = format!("任务 {task_id} 已完成");
                }
                QueueEvent::Failed { task_id, message } => {
                    let elapsed = self.take_elapsed(&task_id);
                    if let Some(task) = self.tasks.iter_mut().find(|t| t.id == task_id) {
                        task.fail(message);
                        task.speed = "—".into();
                        if let Some(elapsed) = elapsed {
                            task.elapsed = elapsed;
                        }
                        let _ = self.store.save_task(task);
                    }
                    self.runs.remove(&task_id);
                    self.status = format!("任务 {task_id} 失败");
                }
                QueueEvent::Cancelled { task_id } => {
                    let elapsed = self.take_elapsed(&task_id);
                    if let Some(task) = self.tasks.iter_mut().find(|t| t.id == task_id) {
                        if let Some(elapsed) = elapsed {
                            task.elapsed = elapsed;
                        }
                        if matches!(task.status, Status::Running | Status::Queued) {
                            task.status = Status::Paused;
                        }
                        for sub in &mut task.subtasks {
                            if sub.status == Status::Running {
                                sub.status = Status::Paused;
                            }
                        }
                        task.speed = "—".into();
                        let _ = self.store.save_task(task);
                    }
                    self.runs.remove(&task_id);
                    self.status = format!("任务 {task_id} 已取消");
                }
            }
        }
    }

    pub fn close(&mut self) {
        self.started_at.clear();
        for (_, run) in self.runs.drain() {
            run.stop();
            run.join();
        }
        let _ = self.store.close();
    }

    pub fn workspace_root_display(&self) -> String {
        self.workspace_dir.to_string_lossy().into_owned()
    }

    pub fn status_line(&self) -> String {
        match self.mode {
            Mode::Normal => {
                if self.page == Page::Workspace {
                    "j/k 选择文件  Enter 探测  e 提取任务  n 新建任务  r 刷新  ? 帮助  q 退出"
                        .into()
                } else if self.page == Page::Presets {
                    "a 新建预设  c 复制  e 编辑  d 删除自定义  j/k 选择  1/2/3 切页面  q 退出"
                        .into()
                } else {
                    "1/2/3 切换页面  n 新建任务  x 开始  p 暂停  d 删除  Tab 切换详情  r 刷新  ? 帮助  q 退出"
                        .into()
                }
            }
            Mode::NewTask => {
                "↑/↓ 切换 · enter 下一项 · ctrl+s 确认创建 · ctrl+n / ctrl+d 增删字幕".into()
            }
            Mode::Extract => "Tab 切换字段  Enter 创建提取任务  Esc 取消".into(),
            Mode::PresetEdit => "Tab 切换字段  Enter 保存  Esc 取消".into(),
            Mode::ConfirmDelete => "Enter/y 确认删除  n/Esc 取消".into(),
            Mode::ConfirmDeletePreset => "Enter/y 确认删除预设  n/Esc 取消".into(),
            Mode::Help => "Esc/Enter 返回".into(),
        }
    }
}

/// 按表单字幕组到视频同目录匹配字幕文件：
/// 优先 `<视频名>.<后缀>`，否则接受唯一的 `<视频名>.<标记>.<后缀>`；没匹配到就跳过。
fn resolve_subtitles_for_video(video: &Path, groups: &[SubtitleDraft]) -> Vec<SubtitleGroup> {
    let dir = video.parent().unwrap_or_else(|| Path::new("."));
    let stem = match video.file_stem() {
        Some(stem) => stem.to_string_lossy().into_owned(),
        None => return Vec::new(),
    };
    let entries: Vec<String> = std::fs::read_dir(dir)
        .map(|read| {
            read.filter_map(|entry| entry.ok())
                .filter(|entry| entry.path().is_file())
                .filter_map(|entry| entry.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    let mut result = Vec::new();
    for group in groups {
        if group.suffix.trim().is_empty()
            && group.lang.trim().is_empty()
            && group.title.trim().is_empty()
            && !group.default_track
        {
            continue;
        }
        let suffix = group.resolved_suffix();
        if suffix.is_empty() {
            continue;
        }
        let exact = format!("{stem}.{suffix}");
        let mut chosen: Option<String> = entries
            .iter()
            .find(|name| name.eq_ignore_ascii_case(&exact))
            .cloned();
        if chosen.is_none() {
            let prefix = format!("{}.", stem.to_lowercase());
            let tail = format!(".{}", suffix.to_lowercase());
            let mut matches = Vec::new();
            for name in &entries {
                let lower = name.to_lowercase();
                if let Some(rest) = lower.strip_prefix(&prefix)
                    && let Some(marker) = rest.strip_suffix(&tail)
                    && !marker.is_empty()
                    && !marker.contains('.')
                {
                    matches.push(name.clone());
                }
            }
            if matches.len() == 1 {
                chosen = matches.pop();
            }
        }
        if let Some(name) = chosen {
            result.push(SubtitleGroup {
                subtitle: dir.join(name),
                font: PathBuf::new(),
                language: group.resolved_lang(),
                default_track: group.default_track,
                title: group.resolved_title(),
            });
        }
    }
    result
}

pub fn relative_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// 把时长格式化成 `MM:SS` / `HH:MM:SS`。
pub fn format_elapsed(duration: std::time::Duration) -> String {
    let total = duration.as_secs();
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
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
        app.draft.output = "result".into();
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
        assert!(app.save_new_task());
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
        assert_eq!(app.page, Page::Workspace);
        app.handle_key(key(KeyCode::Char('3')));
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
        assert!(app.save_new_task());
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
    fn extract_flow_creates_copy_command() {
        let dir = std::env::temp_dir().join(format!("batcher-tui-extract-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("clip.mp4");
        std::fs::write(&file, b"").unwrap();
        let mut app = App::new(temp_store("extract"));
        app.workspace_files = vec![file.clone()];
        app.workspace_selected = 0;
        app.handle_key(key(KeyCode::Char('2')));
        app.handle_key(key(KeyCode::Char('e')));
        assert_eq!(app.mode, Mode::Extract);
        app.extract.field = 1;
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.tasks.len(), 1);
        let command = app.tasks[0].command.join(" ");
        assert!(command.contains("-c copy"), "{command}");
        assert!(command.contains("0:v?"), "{command}");
    }

    #[test]
    fn workspace_probe_field_is_populated_or_reports_error() {
        let dir = std::env::temp_dir().join(format!("batcher-tui-probe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("clip.mp4");
        std::fs::write(&file, b"").unwrap();
        let mut app = App::new(temp_store("probe-store"));
        app.workspace_dir = dir;
        app.refresh_workspace();
        assert_eq!(app.workspace_files.len(), 1);
        assert!(
            app.workspace_info.is_some() || app.workspace_probe_error.is_some(),
            "probe should succeed or report why it failed"
        );
    }

    #[test]
    fn preset_management_creates_edits_and_deletes_custom_presets() {
        let mut app = App::new(temp_store("preset-manage"));
        app.page = Page::Presets;
        let initial = app.presets.len();
        app.handle_key(key(KeyCode::Char('a')));
        assert_eq!(app.presets.len(), initial + 1);
        assert_eq!(app.preset_selected, initial);
        app.handle_key(key(KeyCode::Char('e')));
        assert_eq!(app.mode, Mode::PresetEdit);
        app.preset_draft.name = "自定义测试预设".into();
        app.preset_draft.description = "测试说明".into();
        app.handle_key(key(KeyCode::Enter));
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
    fn builtin_preset_cannot_be_deleted() {
        let mut app = App::new(temp_store("preset-builtin"));
        app.page = Page::Presets;
        app.preset_selected = 0;
        app.handle_key(key(KeyCode::Char('d')));
        assert_eq!(app.mode, Mode::Normal);
        assert!(app.status.contains("内置预设"));
    }

    #[test]
    fn workspace_page_renders_file_info_panel() {
        let dir =
            std::env::temp_dir().join(format!("batcher-tui-render-ws-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("clip.mp4");
        std::fs::write(&file, b"").unwrap();
        let mut app = App::new(temp_store("render-ws-store"));
        app.page = Page::Workspace;
        app.workspace_files = vec![file];
        app.workspace_selected = 0;
        app.workspace_info = Some(batcher_core::media::MediaInfo {
            duration: Some(42.0),
            width: Some(1920),
            height: Some(1080),
            video_codec: Some("h264".into()),
            audio_codec: Some("aac".into()),
            subtitle_count: 1,
            stream_count: 3,
            bit_rate: Some(24_800_000),
            format: "mov,mp4,m4a,3gp,3g2,mj2".into(),
            size: Some(130_000_000),
            streams: vec![
                batcher_core::media::StreamInfo {
                    index: 0,
                    kind: Some(batcher_core::media::StreamKind::Video),
                    codec: "h264".into(),
                    profile: "High".into(),
                    language: "und".into(),
                    width: Some(1920),
                    height: Some(1080),
                    frame_rate: Some(23.976),
                    pixel_format: "yuv420p".into(),
                    bit_depth: Some(8),
                    bit_rate: Some(23_000_000),
                    ..Default::default()
                },
                batcher_core::media::StreamInfo {
                    index: 1,
                    kind: Some(batcher_core::media::StreamKind::Audio),
                    codec: "aac".into(),
                    profile: "LC".into(),
                    language: "chi".into(),
                    channels: Some(2),
                    channel_layout: "stereo".into(),
                    sample_rate: Some(48_000),
                    sample_format: "fltp".into(),
                    bit_rate: Some(192_000),
                    default_track: true,
                    ..Default::default()
                },
                batcher_core::media::StreamInfo {
                    index: 2,
                    kind: Some(batcher_core::media::StreamKind::Subtitle),
                    codec: "mov_text".into(),
                    language: "chi".into(),
                    title: "简体中文".into(),
                    ..Default::default()
                },
            ],
        });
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
        assert!(compact.contains("文件信息"), "{text}");
        assert!(compact.contains("1920×1080"), "{text}");
        assert!(compact.contains("h264"), "{text}");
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
        assert!(app.save_new_task());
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
    fn queue_events_advance_subtasks_and_current_command() {
        let dir = std::env::temp_dir().join(format!("batcher-tui-events-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.mp4"), b"").unwrap();
        std::fs::write(dir.join("b.mp4"), b"").unwrap();
        let mut app = App::new(temp_store("events-store"));
        open_convert_task(&mut app, &dir, "事件测试");
        assert!(app.save_new_task());
        let task_id = app.tasks[0].id.clone();
        let second_command = app.tasks[0].commands[1].clone();
        app.event_tx
            .send(QueueEvent::CommandStarted {
                task_id: task_id.clone(),
                index: 0,
                total: 2,
            })
            .unwrap();
        app.drain_events();
        assert_eq!(app.tasks[0].subtasks[0].status, Status::Running);
        app.event_tx
            .send(QueueEvent::CommandFinished {
                task_id: task_id.clone(),
                index: 0,
                total: 2,
            })
            .unwrap();
        app.event_tx
            .send(QueueEvent::CommandStarted {
                task_id: task_id.clone(),
                index: 1,
                total: 2,
            })
            .unwrap();
        app.drain_events();
        assert_eq!(app.tasks[0].subtasks[0].status, Status::Done);
        assert_eq!(app.tasks[0].subtasks[1].status, Status::Running);
        assert_eq!(app.tasks[0].command, second_command);
        app.event_tx.send(QueueEvent::Finished { task_id }).unwrap();
        app.drain_events();
        assert_eq!(app.tasks[0].status, Status::Done);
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
            FieldKey::OutputFormat,
            FieldKey::Preset,
            FieldKey::Advance,
            FieldKey::FontsPath,
            FieldKey::ExtractAudioFormat,
            FieldKey::ExtractSubFormat,
            FieldKey::RemoveExtracted,
            FieldKey::SubSuffix,
        ] {
            assert!(keys.contains(&expected), "表单缺少字段 {expected:?}");
        }
        let top = render_text(&app, 120, 40);
        let compact: String = top.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(compact.contains("先勾选要做的事"), "{top}");
        assert!(compact.contains("视频转码"), "{top}");
        assert!(compact.contains("添加字幕"), "{top}");
        assert!(compact.contains("添加字体"), "{top}");
        assert!(compact.contains("提取音频"), "{top}");
        assert!(compact.contains("提取字幕"), "{top}");
        assert!(compact.contains("源与输出"), "{top}");
        assert!(compact.contains("ctrl+s"), "{top}");
        // 光标移到转码预设时滚动到转码区。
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
        app.draft.field = field_pos(&app, FieldKey::OpConvert);
        app.draft.field = field_pos(&app, FieldKey::SubSuffix);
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
        app.draft.field = crate::task_form::FIXED_FIELD_COUNT;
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
        app.draft.field = crate::task_form::FIXED_FIELD_COUNT + 4;
        app.handle_key(ctrl(KeyCode::Char('d')));
        assert_eq!(app.draft.groups.len(), 1, "只删除光标所在字幕组");
    }

    #[test]
    fn task_extract_audio_and_subtitle_and_remove_generate_separate_jobs() {
        let dir = media_dir("task-extract");
        let mut app = App::new(temp_store("task-extract-store"));
        app.handle_key(key(KeyCode::Char('n')));
        app.draft.source = dir.to_string_lossy().into_owned();
        app.draft.output = "result".into();
        app.draft.extract_audio = true;
        app.draft.extract_subtitle = true;
        app.draft.remove_extracted = true;
        app.draft.extract_sub_format = "srt".into();
        assert!(app.save_new_task());
        let task = &app.tasks[0];
        assert_eq!(task.subtasks.len(), 3);
        assert!(task.subtasks[0].name.contains("提取音频"));
        assert!(task.subtasks[1].name.contains("提取字幕"));
        assert!(task.subtasks[2].name.contains("去轨道"));
        let cmds = task
            .commands
            .iter()
            .map(|argv| argv.join(" "))
            .collect::<Vec<_>>()
            .join(" | ");
        assert!(cmds.contains("-map 0:a") || cmds.contains("0:a"), "{cmds}");
        assert!(cmds.contains("0:s"), "{cmds}");
        assert!(cmds.contains("-map -0:a"), "{cmds}");
        assert!(cmds.contains("-map -0:s"), "{cmds}");
        assert!(task.outputs.iter().any(|o| o.ends_with("a.m4a")));
        assert!(task.outputs.iter().any(|o| o.ends_with("a.srt")));
    }

    #[test]
    fn task_validation_reports_invalid_advance_and_subtitles() {
        let dir = media_dir("task-validate");
        let mut app = App::new(temp_store("task-validate-store"));
        open_convert_task(&mut app, &dir, "校验");
        app.draft.advance = "-c:v libx264 \"unclosed".into();
        assert!(!app.save_new_task());
        assert_eq!(app.mode, Mode::NewTask);
        assert!(app.status.contains("引号"), "{}", app.status);
        app.draft.advance = "-y".into();
        assert!(!app.save_new_task());
        assert!(app.status.contains("不允许"), "{}", app.status);
        app.draft.advance.clear();
        app.draft.add_subtitle = true;
        app.draft.groups[0].lang = "zh".into();
        assert!(!app.save_new_task());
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
        assert!(app.save_new_task());
        assert_eq!(app.tasks[0].subtasks.len(), 1);
        let mut app = App::new(temp_store("task-recursive-store2"));
        open_convert_task(&mut app, &dir, "递归");
        app.draft.recursive = true;
        assert!(app.save_new_task());
        assert_eq!(app.tasks[0].subtasks.len(), 2);
    }
}
