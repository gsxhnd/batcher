use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use batcher_core::command::{BatchTarget, PlannedJob, build_extract_command};
use batcher_core::model::{ExtractOption, LogLevel, Preset, SubtitleGroup, Task, VideoBatchOption};
use batcher_core::plan::subtitle::SubtitlePattern;
use batcher_core::plan::{TaskPlan, VideoBatch};

use super::Engine;
use super::source::{expand_home, extract_output, task_inputs, task_output};
use crate::model::{ExtractDraft, FormSnapshot, TaskDraft, language_code, language_title};

impl Engine {
    pub fn save_task(
        &mut self,
        draft: &TaskDraft,
        edit_id: Option<&str>,
    ) -> Result<String, String> {
        self.submit(edit_id, |id, presets| draft.build_task(id, presets))
    }

    pub fn save_extract_task(
        &mut self,
        draft: &ExtractDraft,
        edit_id: Option<&str>,
    ) -> Result<String, String> {
        self.submit(edit_id, |id, _| draft.build_task(id))
    }

    /// 修改前先检查任务状态。命令与表单快照一次落库，成功后再替换内存中的任务。
    fn submit(
        &mut self,
        edit_id: Option<&str>,
        build: impl FnOnce(String, &[Preset]) -> Result<Task, String>,
    ) -> Result<String, String> {
        let (id, index) = if let Some(id) = edit_id {
            let index = self
                .tasks
                .iter()
                .position(|task| task.id == id)
                .ok_or_else(|| "任务不存在".to_string())?;
            if self.is_running(id) {
                return Err("任务正在执行，无法修改".into());
            }
            (id.to_owned(), Some(index))
        } else {
            (Self::next_id(), None)
        };
        let task = build(id.clone(), &self.presets)?;
        self.store
            .save_task(&task)
            .map_err(|error| format!("保存任务失败：{error}"))?;
        if let Some(index) = index {
            self.tasks[index] = task;
            self.status = format!("已更新任务 {id}");
        } else {
            self.tasks.push(task);
            self.status = format!("已创建任务 {id}");
        }
        Ok(id)
    }

    fn next_id() -> String {
        format!(
            "task-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        )
    }

    pub fn delete(&mut self, task_id: &str) -> Result<(), String> {
        self.stop(task_id);
        self.store
            .delete_task(task_id)
            .map_err(|error| format!("删除任务失败：{error}"))?;
        self.tasks.retain(|task| task.id != task_id);
        if let Some(run) = self.runs.remove(task_id) {
            run.handle.stop();
            run.handle.join();
        }
        self.status = format!("已删除任务 {task_id}");
        Ok(())
    }

    pub fn rename(&mut self, task_id: &str, title: &str) -> Result<(), String> {
        let title = title.trim();
        if title.is_empty() {
            return Err("任务名称不能为空".into());
        }
        let Some(task) = self.task_mut(task_id) else {
            return Err("任务不存在".into());
        };
        task.title = title.to_string();
        self.persist(task_id);
        self.status = format!("已重命名为「{title}」");
        Ok(())
    }
}

impl TaskDraft {
    fn build_task(&self, id: String, presets: &[Preset]) -> Result<Task, String> {
        let source = expand_home(&self.source);
        if source.as_os_str().is_empty() {
            return Err("请填写源目录或文件".into());
        }
        let output = task_output(&source, &self.output);
        let inputs = task_inputs(&source, &output, &self.checked_files)?;
        let Some(first) = inputs.first() else {
            return Err(format!("{} 下没有找到视频文件", source.display()));
        };
        let preset = presets
            .get(self.preset)
            .or_else(|| presets.first())
            .ok_or_else(|| "没有可用预设".to_string())?;
        let mut template = VideoBatchOption::new(first, &output, preset.clone());
        template.overwrite = self.overwrite;
        template.add_subtitle = self.add_subtitle;
        template.add_fonts = self.add_fonts;
        let patterns = self.prepare_subtitles(&mut template)?;
        if self.add_fonts {
            self.validate_fonts(&inputs)?;
            template.font_files.clone_from(&self.font_files);
        }
        let subtitle_count = patterns.len() + template.subtitles.len();
        let font_count = template.font_files.len();
        let target = if self.add_fonts || !self.checked_files.is_empty() {
            BatchTarget::Directory
        } else {
            BatchTarget::Auto
        };
        let mut batch = VideoBatch::new(template, &inputs, patterns, target);
        let mut notes = Vec::new();
        let jobs = inputs
            .iter()
            .map(|input| batch.plan_video(input, &mut notes))
            .collect();
        let plan = TaskPlan::new(jobs, notes).map_err(|error| error.to_string())?;

        let queue_name = match self.queue_name.trim() {
            "" => source
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "新任务".into()),
            name => name.to_owned(),
        };
        let mut task = Task::new(id, format!("{queue_name} · {}", preset.name), queue_name);
        task.summary = format!(
            "{} 个视频 · {} · 字幕 {subtitle_count} 条 · 字体 {font_count} 个",
            inputs.len(),
            preset.name
        );
        task.source = source.to_string_lossy().into_owned();
        task.output = output.to_string_lossy().into_owned();
        task.task_form = Some(FormSnapshot::from_task_draft(self, &preset.id).to_task_form()?);
        let mut task = plan.into_task(task, "—");
        task.push_log(
            LogLevel::Info,
            format!(
                "已创建任务，{} 个输入，{subtitle_count} 条字幕，{font_count} 个字体",
                inputs.len()
            ),
        );
        Ok(task)
    }

    /// 指定文件的字幕直接加入模板；同名字幕只保留规则，由每个视频单独匹配。
    fn prepare_subtitles(
        &self,
        template: &mut VideoBatchOption,
    ) -> Result<Vec<SubtitlePattern>, String> {
        let mut patterns = Vec::new();
        if !self.add_subtitle {
            return Ok(patterns);
        }
        if self.groups.is_empty() {
            return Err("请至少添加一条字幕".into());
        }
        for (index, group) in self.groups.iter().enumerate() {
            let row = index + 1;
            let language = language_code(group.language).to_string();
            let title = match group.title.trim() {
                "" => language_title(group.language),
                title => title,
            }
            .to_string();
            if group.same_name {
                let suffix = group.suffix.trim().trim_start_matches('.');
                if suffix.is_empty() {
                    return Err(format!("字幕 {row} 需要填写后缀，例如 srt"));
                }
                if suffix.contains(['/', '\\']) {
                    return Err(format!("字幕 {row} 的后缀不能包含路径分隔符"));
                }
                patterns.push(SubtitlePattern {
                    suffix: suffix.to_owned(),
                    language,
                    title,
                    default_track: group.default,
                });
            } else {
                let subtitle = PathBuf::from(group.file.trim());
                if !subtitle.is_file() {
                    return Err(format!("字幕 {row} 的文件不存在：{}", subtitle.display()));
                }
                template.subtitles.push(SubtitleGroup {
                    subtitle,
                    font: PathBuf::new(),
                    language,
                    title,
                    default_track: group.default,
                });
            }
        }
        if self.groups.iter().filter(|group| group.default).count() > 1 {
            return Err("最多只能有一条默认字幕".into());
        }
        Ok(patterns)
    }

    fn validate_fonts(&self, inputs: &[PathBuf]) -> Result<(), String> {
        if self.font_files.is_empty() {
            return Err("字体目录里没有 ttf/otf/ttc 字体".into());
        }
        if let Some(input) = inputs.iter().find(|input| !supports_fonts(input)) {
            let name = input
                .file_name()
                .unwrap_or(input.as_os_str())
                .to_string_lossy();
            return Err(format!("内嵌字体只支持 mkv/mka 容器，{name} 不是"));
        }
        Ok(())
    }
}

impl ExtractDraft {
    fn build_task(&self, id: String) -> Result<Task, String> {
        let source = expand_home(&self.source);
        if !source.is_file() {
            return Err(format!("源文件不存在: {}", source.display()));
        }
        if !self.video && !self.audio && !self.subtitle {
            return Err("至少选择一种要提取的流".into());
        }
        let mut option = ExtractOption::new(&source, extract_output(&source));
        option.video = self.video;
        option.audio = self.audio;
        option.subtitle = self.subtitle;
        option.overwrite = self.overwrite;
        let job = PlannedJob {
            argv: build_extract_command(&option),
            output: option.output,
            label: String::new(),
            notes: Vec::new(),
        };
        let name = source
            .file_name()
            .map_or_else(|| "extracted".into(), |n| n.to_string_lossy());
        let mut task = Task::new(id, format!("提取 · {name}"), "提取任务");
        task.summary = "提取视频/音频/字幕 · 不重新编码".into();
        task.source = source.to_string_lossy().into_owned();
        task.output = job.output.to_string_lossy().into_owned();
        task.task_form = Some(FormSnapshot::Extract(self.clone()).to_task_form()?);
        let plan = TaskPlan::new(vec![job], Vec::new()).map_err(|error| error.to_string())?;
        let mut task = plan.into_task(task, "—");
        task.push_log(LogLevel::Info, "提取任务已就绪，等待执行");
        Ok(task)
    }
}

fn supports_fonts(input: &Path) -> bool {
    input
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mkv") || ext.eq_ignore_ascii_case("mka"))
}
