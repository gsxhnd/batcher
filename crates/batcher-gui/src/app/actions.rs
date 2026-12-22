use std::path::PathBuf;

use batcher_core::model::{Preset, Status};

use crate::engine::{SubtitleSpec, TaskSource};
use crate::model::{Page, language_code, language_title};

use super::Shell;

impl Shell {
    /// 把表单内容交给 engine 建任务；按设置决定是否立即开始。
    pub(super) fn enqueue_from_draft(&mut self, ui: &mut cpui::Ui<'_>) -> Result<bool, String> {
        let subtitles: Vec<SubtitleSpec> = self
            .draft
            .groups
            .iter()
            .map(|group| {
                let title = group.title.trim();
                SubtitleSpec {
                    same_name: group.same_name,
                    suffix: group.suffix.trim().trim_start_matches('.').to_string(),
                    file: PathBuf::from(group.file.trim()),
                    language: language_code(group.language).to_string(),
                    title: if title.is_empty() {
                        language_title(group.language).to_string()
                    } else {
                        title.to_string()
                    },
                    default_track: group.default,
                }
            })
            .collect();
        let font_files = if self.draft.add_fonts {
            self.draft.font_files.clone()
        } else {
            Vec::new()
        };
        let source = if self.draft.checked_files.is_empty() {
            TaskSource::Path(&self.draft.source)
        } else {
            TaskSource::Checked {
                workspace: &self.draft.source,
                files: &self.draft.checked_files,
            }
        };
        let id = self.engine.create_task(
            source,
            &self.draft.output,
            &self.draft.queue_name,
            self.draft.preset,
            self.draft.add_subtitle,
            subtitles,
            self.draft.add_fonts,
            font_files,
            self.draft.overwrite,
        )?;
        self.selected_task = self.engine.tasks.len().saturating_sub(1);
        self.queue_filter = 0;
        self.queue_query.clear();
        self.detail_tab = 0;
        self.page = Page::Queue;
        Ok(self.start_added_task(ui, &id))
    }

    pub(super) fn enqueue_extract(&mut self, ui: &mut cpui::Ui<'_>) -> Result<bool, String> {
        let id = self.engine.create_extract_task(
            &self.extract.source,
            "",
            self.extract.video,
            self.extract.audio,
            self.extract.subtitle,
            self.extract.overwrite,
        )?;
        self.selected_task = self.engine.tasks.len().saturating_sub(1);
        self.detail_tab = 0;
        self.page = Page::Queue;
        self.queue_filter = 0;
        self.queue_query.clear();
        Ok(self.start_added_task(ui, &id))
    }

    fn start_added_task(&mut self, ui: &mut cpui::Ui<'_>, id: &str) -> bool {
        if !self.settings.auto_start {
            return false;
        }
        match self.engine.start(id) {
            Ok(()) => true,
            Err(error) => {
                let lang = self.settings.lang;
                ui.toast(crate::tf!(
                    lang,
                    "已入队，但启动失败：{error}",
                    "Queued, but could not start: {error}"
                ))
                .danger();
                false
            }
        }
    }

    /// 预设页：新建一条自定义预设。
    pub fn create_preset(&mut self) {
        let id = format!("custom-{}", self.engine.presets.len() + 1);
        let mut preset = Preset::new(id, "自定义预设");
        preset.description = "自定义转码配置".into();
        self.engine.presets.push(preset);
        self.selected_preset = self.engine.presets.len().saturating_sub(1);
        let _ = self.engine.save_presets();
    }

    /// 预设页：复制当前选中的预设。
    pub fn duplicate_selected_preset(&mut self) {
        let Some(source) = self.engine.presets.get(self.selected_preset).cloned() else {
            return;
        };
        let mut copy = source;
        copy.id = format!("{}-copy-{}", copy.id, self.engine.presets.len());
        copy.name = format!("{} 副本", copy.name);
        copy.builtin = false;
        self.engine.presets.push(copy);
        self.selected_preset = self.engine.presets.len().saturating_sub(1);
        let _ = self.engine.save_presets();
    }

    /// 预设页：把选中的内置预设恢复为默认值。
    pub fn reset_selected_preset(&mut self) {
        let Some(preset) = self.engine.presets.get(self.selected_preset) else {
            return;
        };
        let Some(original) = batcher_core::presets::builtin_presets()
            .into_iter()
            .find(|p| p.id == preset.id)
        else {
            return;
        };
        self.engine.presets[self.selected_preset] = original;
        let _ = self.engine.save_presets();
    }

    /// 任务详情里的主操作按钮。
    pub fn task_primary_action(&mut self, task_id: &str) {
        let status = self.engine.task(task_id).map(|task| task.status);
        match status {
            Some(Status::Running) => self.engine.stop(task_id),
            Some(_) => {
                if let Err(error) = self.engine.start(task_id) {
                    self.form_error = error;
                }
            }
            None => {}
        }
    }
}
