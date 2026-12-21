use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use batcher_core::command::{
    PlannedJob, build_extract_command, plan_batch_target, plan_directory_batch,
};
use batcher_core::media;
use batcher_core::model::{ExtractOption, LogLevel, SubtitleGroup, Task, VideoBatchOption};
use batcher_core::plan::TaskPlan;
use batcher_core::plan::subtitle::{
    SubtitlePattern, resolve_subtitles_for_video, subtitle_lookups,
};

use super::Engine;

/// 一条字幕流的配置：同名匹配或直接指定文件。
pub struct SubtitleSpec {
    /// 按「视频同名 + 后缀」在视频所在目录匹配字幕文件。
    pub same_name: bool,
    /// 同名匹配用的后缀，例如 `srt`、`zh.srt`。
    pub suffix: String,
    /// 不勾选同名时直接指定的字幕文件。
    pub file: PathBuf,
    pub language: String,
    pub title: String,
    pub default_track: bool,
}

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
        add_subtitle: bool,
        subtitles: Vec<SubtitleSpec>,
        add_fonts: bool,
        font_files: Vec<PathBuf>,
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

        let subtitles = if add_subtitle {
            validate_subtitles(&subtitles)?;
            subtitles
        } else {
            Vec::new()
        };
        if add_fonts {
            if font_files.is_empty() {
                return Err("字体目录里没有 ttf/otf/ttc 字体".into());
            }
            if let Some(input) = inputs.iter().find(|input| !supports_fonts(input)) {
                return Err(format!(
                    "内嵌字体只支持 mkv/mka 容器，{} 不是",
                    input
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| input.to_string_lossy().into_owned())
                ));
            }
        }

        // 同名匹配按视频逐个解析；指定文件的字幕对整批生效。
        let patterns: Vec<SubtitlePattern> = subtitles
            .iter()
            .filter(|spec| spec.same_name)
            .map(|spec| SubtitlePattern {
                suffix: spec.suffix.clone(),
                language: spec.language.clone(),
                title: spec.title.clone(),
                default_track: spec.default_track,
            })
            .collect();
        let explicit: Vec<SubtitleGroup> = subtitles
            .iter()
            .filter(|spec| !spec.same_name)
            .map(|spec| SubtitleGroup {
                subtitle: spec.file.clone(),
                font: PathBuf::new(),
                language: spec.language.clone(),
                default_track: spec.default_track,
                title: spec.title.clone(),
            })
            .collect();
        let lookups = if patterns.is_empty() {
            HashMap::new()
        } else {
            subtitle_lookups(&inputs)
        };
        // 多个输入或需要探测原有附件时按目录语义逐个规划。
        let directory_plan = inputs.len() > 1 || add_fonts;

        let mut jobs = Vec::new();
        let mut notes = Vec::new();
        for input in &inputs {
            let mut template = VideoBatchOption::new(input.clone(), output.clone(), preset.clone());
            template.overwrite = overwrite;
            template.add_subtitle = add_subtitle;
            template.add_fonts = add_fonts;
            template.font_files = font_files.clone();
            let mut groups = explicit.clone();
            if !patterns.is_empty()
                && let Some(lookup) = lookups.get(input.parent().unwrap_or_else(|| Path::new(".")))
            {
                let (resolved, missing) = resolve_subtitles_for_video(input, &patterns, lookup);
                groups.extend(resolved);
                notes.extend(missing);
            }
            template.subtitles = groups;
            let single = std::slice::from_ref(input);
            let (main_jobs, skipped) = if directory_plan {
                plan_directory_batch(&template, single, &output)?
            } else {
                plan_batch_target(&template, single, &output)?
            };
            jobs.extend(main_jobs);
            notes.extend(skipped);
        }

        let group_count = subtitles.len();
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
            "{} 个视频 · {} · 字幕 {} 条 · 字体 {} 个",
            inputs.len(),
            preset.name,
            group_count,
            if add_fonts { font_files.len() } else { 0 }
        );
        task.source = source.to_string_lossy().into_owned();
        task.output = output.to_string_lossy().into_owned();
        let mut task = plan.into_task(task, "—");
        task.push_log(
            LogLevel::Info,
            format!(
                "已创建任务，{} 个输入，{group_count} 条字幕，{} 个字体",
                inputs.len(),
                if add_fonts { font_files.len() } else { 0 }
            ),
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

/// 校验字幕表单：至少一条、后缀或文件可用、最多一条默认轨。
fn validate_subtitles(subtitles: &[SubtitleSpec]) -> Result<(), String> {
    if subtitles.is_empty() {
        return Err("请至少添加一条字幕".into());
    }
    let mut defaults = 0;
    for (index, spec) in subtitles.iter().enumerate() {
        let row = index + 1;
        defaults += usize::from(spec.default_track);
        if spec.same_name {
            let suffix = spec.suffix.trim().trim_start_matches('.');
            if suffix.is_empty() {
                return Err(format!("字幕 {row} 需要填写后缀，例如 srt"));
            }
            if suffix.contains(['/', '\\']) {
                return Err(format!("字幕 {row} 的后缀不能包含路径分隔符"));
            }
        } else if !spec.file.is_file() {
            return Err(format!(
                "字幕 {row} 的文件不存在：{}",
                spec.file.to_string_lossy()
            ));
        }
    }
    if defaults > 1 {
        return Err("最多只能有一条默认字幕".into());
    }
    Ok(())
}

/// 只有 mkv/mka 容器能带附件流。
fn supports_fonts(input: &Path) -> bool {
    input
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mkv") || ext.eq_ignore_ascii_case("mka"))
}
