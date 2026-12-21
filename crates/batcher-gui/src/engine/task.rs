use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use batcher_core::command::{PlannedJob, build_extract_command, plan_batch_target};
use batcher_core::media;
use batcher_core::model::{ExtractOption, LogLevel, SubtitleGroup, Task, VideoBatchOption};
use batcher_core::plan::TaskPlan;

use super::Engine;

impl Engine {
    fn next_id() -> String {
        format!(
            "task-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        )
    }

    /// 用表单内容创建转码任务并落库。返回新任务 id。
    #[allow(clippy::too_many_arguments)]
    pub fn create_task(
        &mut self,
        source: &str,
        output: &str,
        queue_name: &str,
        preset_index: usize,
        groups: Vec<SubtitleGroup>,
        overwrite: bool,
    ) -> Result<String, String> {
        let source = PathBuf::from(source.trim());
        if source.as_os_str().is_empty() {
            return Err("请填写源目录或文件".into());
        }
        let output = PathBuf::from(if output.trim().is_empty() {
            "result"
        } else {
            output.trim()
        });
        if !source.is_file() && !source.is_dir() {
            return Err(format!("源路径不存在或不是文件/目录：{}", source.display()));
        }
        // 目录源会跳过输出目录下的产物。
        let inputs = media::scan_inputs(&source, &output)
            .map_err(|error| format!("扫描源目录失败：{error}"))?;
        if inputs.is_empty() {
            return Err(format!("{} 下没有找到视频文件", source.display()));
        }
        let preset = self
            .presets
            .get(preset_index)
            .cloned()
            .or_else(|| self.presets.first().cloned())
            .ok_or_else(|| "没有可用预设".to_string())?;

        let mut template = VideoBatchOption::new(inputs[0].clone(), output.clone(), preset.clone());
        template.overwrite = overwrite;
        let group_count = groups.len();
        template.subtitles = groups;
        let (jobs, notes) = plan_batch_target(&template, &inputs, &output)?;
        let plan = TaskPlan::new(jobs, notes).map_err(|error| error.to_string())?;

        let queue_name = if queue_name.trim().is_empty() {
            source
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "新任务".into())
        } else {
            queue_name.trim().to_string()
        };
        let id = Self::next_id();
        let mut task = Task::new(
            id.clone(),
            format!("{queue_name} · {}", preset.name),
            queue_name,
        );
        task.summary = format!(
            "{} 个视频 · {} · 字幕 {} 组",
            inputs.len(),
            preset.name,
            group_count
        );
        task.source = source.to_string_lossy().into_owned();
        task.output = output.to_string_lossy().into_owned();
        let mut task = plan.into_task(task, "—");
        task.push_log(
            LogLevel::Info,
            format!("已创建任务，{} 个输入，{group_count} 组字幕", inputs.len()),
        );
        self.enqueue(task)
    }

    /// 创建提取任务（只重新封装，不重新编码）。
    pub fn create_extract_task(
        &mut self,
        source: &str,
        output: &str,
        video: bool,
        audio: bool,
        subtitle: bool,
        overwrite: bool,
    ) -> Result<String, String> {
        let source = PathBuf::from(source.trim());
        if !source.is_file() {
            return Err(format!("源文件不存在: {}", source.display()));
        }
        if !video && !audio && !subtitle {
            return Err("至少选择一种要提取的流".into());
        }
        let name = source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "extracted".into());
        let stem = source
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "extracted".into());
        let output = if output.trim().is_empty() {
            source
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join("result")
                .join(format!("{stem}.mkv"))
        } else {
            PathBuf::from(output.trim())
        };

        let mut option = ExtractOption::new(source.clone(), output.clone());
        option.video = video;
        option.audio = audio;
        option.subtitle = subtitle;
        option.overwrite = overwrite;
        let job = PlannedJob {
            output: output.clone(),
            argv: build_extract_command(&option),
            label: String::new(),
            notes: Vec::new(),
        };
        let plan = TaskPlan::new(vec![job], Vec::new()).map_err(|error| error.to_string())?;

        let id = Self::next_id();
        let mut task = Task::new(id.clone(), format!("提取 · {name}"), "提取任务");
        task.summary = "提取视频/音频/字幕 · 不重新编码".into();
        task.source = source.to_string_lossy().into_owned();
        task.output = output.to_string_lossy().into_owned();
        let mut task = plan.into_task(task, "—");
        task.push_log(LogLevel::Info, "已创建提取任务，等待执行");
        self.enqueue(task)
    }

    fn enqueue(&mut self, task: Task) -> Result<String, String> {
        self.store
            .save_task(&task)
            .map_err(|error| format!("保存任务失败：{error}"))?;
        let id = task.id.clone();
        self.tasks.push(task);
        self.status = format!("已创建任务 {id}");
        Ok(id)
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
