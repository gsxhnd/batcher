use std::collections::HashMap;
use std::path::{Path, PathBuf};

use batcher_core::command::{
    build_remove_tracks_job, build_track_job, parse_advance, plan_directory_batch,
};
use batcher_core::media::{StreamInfo, StreamKind, scan_fonts, scan_inputs_with};
use batcher_core::model::{Preset, Task, VideoBatchOption};
use batcher_core::plan::TaskPlan;
use batcher_core::plan::subtitle::{
    SubtitlePattern, resolve_subtitles_for_video, subtitle_lookups,
};

use crate::app::{App, Mode, new_id};
use crate::task_form::{Draft, FieldKey, is_iso639_code};

struct PreparedInputs {
    source: PathBuf,
    output: PathBuf,
    videos: Vec<PathBuf>,
    fonts: Vec<PathBuf>,
}

impl App {
    /// 校验表单并打开预览；出错时保留表单内容和焦点。
    pub fn plan_new_task(&mut self) -> bool {
        self.sync_new_task_probe();
        let inputs = match self.prepare_inputs() {
            Ok(prepared) => prepared,
            Err((field, message)) => return self.new_task_error(message, Some(field)),
        };
        if !self.check_extract_selection() {
            return false;
        }
        match self.build_task(inputs) {
            Ok(task) => {
                self.preview(task, Mode::NewTask);
                true
            }
            Err((field, error)) => self.new_task_error(error, field),
        }
    }

    fn prepare_inputs(&self) -> Result<PreparedInputs, (FieldKey, String)> {
        let draft = &self.draft;
        if !draft.any_operation() {
            return Err((FieldKey::OpConvert, "请至少勾选一项操作".into()));
        }
        let output_format = draft.resolved_output_format();
        if draft.add_fonts && !matches!(output_format.as_str(), "mkv" | "mka") {
            return Err((
                FieldKey::OutputFormat,
                format!("内嵌字体只支持 mkv/mka，当前是 {output_format}"),
            ));
        }
        draft.validate_suffixes(&output_format)?;
        let fonts = if draft.add_fonts {
            let path = self.startup_dir.join(draft.resolved_fonts_path());
            if !path.is_dir() {
                return Err((FieldKey::FontsPath, "字体目录不存在".into()));
            }
            let files = scan_fonts(&path)
                .map_err(|error| (FieldKey::FontsPath, format!("扫描字体目录失败：{error}")))?;
            if files.is_empty() {
                return Err((
                    FieldKey::FontsPath,
                    "字体目录里没有 ttf/otf/ttc 字体".into(),
                ));
            }
            files
        } else {
            Vec::new()
        };
        if draft.convert {
            parse_advance(&draft.advance).map_err(|error| (FieldKey::Advance, error))?;
        }
        if draft.add_subtitle {
            draft.validate_subtitles()?;
        }
        let Some((source, output)) = draft.source_and_output(&self.startup_dir) else {
            return Err((FieldKey::InputPath, "源视频路径不能为空".into()));
        };
        if output.exists() && !output.is_dir() {
            return Err((FieldKey::OutputPath, "输出路径不是目录".into()));
        }
        if !source.is_file() && !source.is_dir() {
            return Err((FieldKey::InputPath, "未找到匹配的视频文件".into()));
        }
        let inputs = scan_inputs_with(
            &source,
            &output,
            draft.recursive,
            &draft.resolved_input_format(),
        )
        .map_err(|error| (FieldKey::InputPath, format!("扫描源目录失败：{error}")))?;
        if inputs.is_empty() {
            return Err((FieldKey::InputPath, "未找到匹配的视频文件".into()));
        }
        Ok(PreparedInputs {
            source,
            output,
            videos: inputs,
            fonts,
        })
    }

    fn check_extract_selection(&mut self) -> bool {
        if !self.draft.extraction_enabled() {
            return true;
        }
        if let Some(error) = &self.draft.extract_probe_error {
            return self.new_task_error(format!("探测失败：{error}；取消提取后仍可继续"), None);
        }
        if !self.draft.extract_probe_done {
            self.flush_new_task_probe();
            return self.new_task_error("正在探测音频/字幕流，请稍候再按 Ctrl+S 预览", None);
        }
        for (enabled, kind) in [
            (self.draft.extract_audio, StreamKind::Audio),
            (self.draft.extract_subtitle, StreamKind::Subtitle),
        ] {
            if enabled
                && self.draft.has_extract_candidate(kind)
                && !self
                    .draft
                    .extract_picks
                    .iter()
                    .any(|pick| pick.stream.kind == Some(kind))
            {
                self.focus_extract_stream(kind);
                return self.new_task_error(
                    format!("请先勾选要提取的{}流（空格勾选）", kind.label()),
                    None,
                );
            }
        }
        true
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

    fn build_task(&self, prepared: PreparedInputs) -> Result<Task, (Option<FieldKey>, String)> {
        let PreparedInputs {
            source,
            output,
            videos,
            fonts,
        } = prepared;
        let draft = &self.draft;
        let preset_id = draft
            .preset
            .checked_sub(1)
            .and_then(|index| self.presets.get(index));
        let preset = if draft.preset == 0 {
            self.presets.first()
        } else {
            preset_id
        }
        .cloned()
        .unwrap_or_else(|| Preset::new("default", "默认预设"));
        let queue_name = draft.resolved_queue_name();
        let queue_name = if queue_name.trim().is_empty() {
            "新任务".into()
        } else {
            queue_name
        };
        let id = self.edit_id.clone().unwrap_or_else(|| new_id("task"));
        let mut task = Task::new(id, format!("{queue_name} · {}", preset.name), queue_name);
        task.task_form =
            Some(serde_json::json!({"draft": draft, "preset": preset_id.map(|preset| &preset.id)}));
        task.source = source.to_string_lossy().into_owned();
        task.output = output.to_string_lossy().into_owned();

        let mut template = VideoBatchOption::new(&videos[0], &output, preset);
        template.convert = draft.convert;
        template.add_subtitle = draft.add_subtitle;
        template.add_fonts = draft.add_fonts;
        template.advance = draft.advance.trim().to_owned();
        template.font_files = fonts;
        template.output_format = draft.resolved_output_format();

        let (plan, audio, subtitles) = draft.plan_jobs(template, &videos)?;
        let mut task = plan.into_task(task, "—");
        let operations: Vec<_> = [
            (draft.convert, "转码"),
            (draft.add_subtitle, "字幕"),
            (draft.add_fonts, "字体"),
            (audio, "提取音频"),
            (subtitles, "提取字幕"),
        ]
        .into_iter()
        .filter_map(|(enabled, label)| enabled.then_some(label))
        .collect();
        task.summary = format!(
            "{} 个视频 · {} · {} 个子任务",
            videos.len(),
            operations.join("+"),
            task.total()
        );
        Ok(task)
    }
}

impl Draft {
    fn validate_suffixes(&self, output_format: &str) -> Result<(), (FieldKey, String)> {
        for (enabled, key, suffix) in [
            (true, FieldKey::InputFormat, self.resolved_input_format()),
            (
                self.has_main_job(),
                FieldKey::OutputFormat,
                output_format.to_owned(),
            ),
            (
                self.extract_audio,
                FieldKey::ExtractAudioFormat,
                self.resolved_extract_audio_format(),
            ),
            (
                self.extract_subtitle,
                FieldKey::ExtractSubFormat,
                self.resolved_extract_sub_format(),
            ),
        ] {
            if enabled
                && !suffix.is_empty()
                && (suffix.contains(['/', '\\']) || suffix.trim_matches('.').is_empty())
            {
                return Err((key, format!("后缀不能包含路径或仅由点组成: \"{suffix}\"")));
            }
        }
        Ok(())
    }

    fn validate_subtitles(&self) -> Result<(), (FieldKey, String)> {
        let mut active = 0;
        let mut defaults = 0;
        for (index, group) in self
            .groups
            .iter()
            .enumerate()
            .filter(|(_, group)| !group.is_empty())
        {
            active += 1;
            defaults += usize::from(group.default_track);
            if !is_iso639_code(&group.resolved_lang()) {
                return Err((
                    FieldKey::SubLang,
                    format!("字幕 {} 语言需为三字母码，如 chi", index + 1),
                ));
            }
        }
        if active == 0 {
            return Err((FieldKey::SubSuffix, "至少填写一条字幕".into()));
        }
        if defaults > 1 {
            return Err((FieldKey::SubDefault, "最多只能有一条默认字幕".into()));
        }
        Ok(())
    }

    fn has_extract_candidate(&self, kind: StreamKind) -> bool {
        self.extract_candidates
            .iter()
            .any(|candidate| candidate.stream.kind == Some(kind))
    }

    fn plan_jobs(
        &self,
        mut template: VideoBatchOption,
        inputs: &[PathBuf],
    ) -> Result<(TaskPlan, bool, bool), (Option<FieldKey>, String)> {
        let output = template.output.clone();
        let lookups = if self.add_subtitle {
            subtitle_lookups(inputs)
        } else {
            HashMap::new()
        };
        let patterns: Vec<_> = self
            .groups
            .iter()
            .filter(|group| !group.is_empty())
            .map(|group| SubtitlePattern {
                suffix: group.resolved_suffix(),
                language: group.resolved_lang(),
                title: group.resolved_title(),
                default_track: group.default_track,
            })
            .collect();
        let mut jobs = Vec::new();
        let mut notes = self.extract_probe_notes.clone();
        for (enabled, kind) in [
            (self.extract_audio, StreamKind::Audio),
            (self.extract_subtitle, StreamKind::Subtitle),
        ] {
            if enabled && !self.has_extract_candidate(kind) {
                notes.push(format!(
                    "没有探测到可提取的{}流，已跳过提取{}",
                    kind.label(),
                    kind.label()
                ));
            }
        }
        let mut selected = HashMap::<&Path, Vec<&StreamInfo>>::new();
        for candidate in &self.extract_candidates {
            if self.extract_candidate_enabled(candidate) && self.is_extract_picked(candidate) {
                selected
                    .entry(&candidate.input)
                    .or_default()
                    .push(&candidate.stream);
            }
        }
        let mut audio = false;
        let mut subtitles = false;
        let audio_format = self.resolved_extract_audio_format();
        let subtitle_format = self.resolved_extract_sub_format();
        let input_format = self.resolved_input_format();
        for input in inputs {
            if self.has_main_job() {
                if let Some(lookup) = lookups.get(input.parent().unwrap_or_else(|| Path::new(".")))
                {
                    let (groups, missing) = resolve_subtitles_for_video(input, &patterns, lookup);
                    template.subtitles = groups;
                    notes.extend(missing);
                } else {
                    template.subtitles.clear();
                }
                let (main_jobs, skipped) =
                    plan_directory_batch(&template, std::slice::from_ref(input), &output)
                        .map_err(|error| (None, error))?;
                jobs.extend(main_jobs);
                notes.extend(skipped);
            }
            let Some(streams) = selected.get(input.as_path()) else {
                continue;
            };
            for stream in streams {
                let (suffix, field) = match stream.kind {
                    Some(StreamKind::Audio) => {
                        audio = true;
                        (&audio_format, FieldKey::ExtractAudioFormat)
                    }
                    Some(StreamKind::Subtitle) => {
                        subtitles = true;
                        (&subtitle_format, FieldKey::ExtractSubFormat)
                    }
                    _ => continue,
                };
                jobs.push(
                    build_track_job(input, stream, &output, suffix)
                        .map_err(|error| (Some(field), error))?,
                );
            }
            if self.remove_extracted {
                let streams: Vec<_> = streams.iter().map(|stream| (*stream).clone()).collect();
                jobs.push(
                    build_remove_tracks_job(input, &streams, &output, &input_format)
                        .map_err(|error| (None, error))?,
                );
            }
        }
        if jobs.is_empty() {
            return Err((None, format!("没有可执行的子任务：{}", notes.join("；"))));
        }
        let plan = TaskPlan::new(jobs, notes)
            .map_err(|error| (Some(FieldKey::OutputPath), error.to_string()))?;
        Ok((plan, audio, subtitles))
    }
}
