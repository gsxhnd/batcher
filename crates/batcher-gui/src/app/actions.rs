use std::path::PathBuf;

use batcher_core::model::{Preset, Status};

use crate::engine::{SubtitleSpec, TaskSource};
use crate::model::{FormSnapshot, Page, TaskDraft, language_code, language_title};

use super::Shell;

/// 草稿里的字幕流转成 engine 的规格。
fn draft_subtitles(draft: &TaskDraft) -> Vec<SubtitleSpec> {
    draft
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
        .collect()
}

/// 草稿里要打包的字体；未勾选内嵌字体时为空。
fn draft_fonts(draft: &TaskDraft) -> Vec<PathBuf> {
    if draft.add_fonts {
        draft.font_files.clone()
    } else {
        Vec::new()
    }
}

/// 草稿的输入来源：有勾选文件时只处理勾选文件。
fn draft_source(draft: &TaskDraft) -> TaskSource<'_> {
    if draft.checked_files.is_empty() {
        TaskSource::Path(&draft.source)
    } else {
        TaskSource::Checked {
            workspace: &draft.source,
            files: &draft.checked_files,
        }
    }
}

impl Shell {
    /// 草稿实际会用到的预设 id（越界时回退到第一条）。
    fn draft_preset_id(&self) -> String {
        self.engine
            .presets
            .get(self.draft.preset)
            .or_else(|| self.engine.presets.first())
            .map(|preset| preset.id.clone())
            .unwrap_or_default()
    }

    /// 选中指定任务并回到队列页。
    fn select_task(&mut self, id: &str) {
        if let Some(index) = self.engine.tasks.iter().position(|task| task.id == id) {
            self.selected_task = index;
        }
        self.queue_filter = 0;
        self.queue_query.clear();
        self.detail_tab = 0;
        self.page = Page::Queue;
    }

    /// 把表单内容交给 engine 建任务；按设置决定是否立即开始。
    pub(super) fn enqueue_from_draft(&mut self, ui: &mut cpui::Ui<'_>) -> Result<bool, String> {
        let id = self.engine.create_task(
            draft_source(&self.draft),
            &self.draft.output,
            &self.draft.queue_name,
            self.draft.preset,
            self.draft.add_subtitle,
            draft_subtitles(&self.draft),
            self.draft.add_fonts,
            draft_fonts(&self.draft),
            self.draft.overwrite,
        )?;
        // 表单快照随任务落库，之后才能“修改任务”。
        let snapshot = FormSnapshot::from_task_draft(&self.draft, &self.draft_preset_id());
        self.engine.attach_form(&id, snapshot.to_task_form());
        self.select_task(&id);
        Ok(self.start_added_task(ui, &id))
    }

    /// 用表单内容替换正在修改的任务：沿用原 id，重新规划并重置进度，不会自动开始。
    pub(super) fn update_from_draft(&mut self) -> Result<(), String> {
        let Some(id) = self.edit_target.clone() else {
            return Err("没有正在修改的任务".into());
        };
        self.engine.update_task(
            &id,
            draft_source(&self.draft),
            &self.draft.output,
            &self.draft.queue_name,
            self.draft.preset,
            self.draft.add_subtitle,
            draft_subtitles(&self.draft),
            self.draft.add_fonts,
            draft_fonts(&self.draft),
            self.draft.overwrite,
        )?;
        let snapshot = FormSnapshot::from_task_draft(&self.draft, &self.draft_preset_id());
        self.engine.attach_form(&id, snapshot.to_task_form());
        self.select_task(&id);
        Ok(())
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
        let snapshot = FormSnapshot::from_extract_draft(&self.extract);
        self.engine.attach_form(&id, snapshot.to_task_form());
        self.select_task(&id);
        Ok(self.start_added_task(ui, &id))
    }

    /// 用表单内容替换正在修改的提取任务：沿用原 id 并重置进度，不会自动开始。
    pub(super) fn update_extract(&mut self) -> Result<(), String> {
        let Some(id) = self.edit_target.clone() else {
            return Err("没有正在修改的任务".into());
        };
        self.engine.update_extract_task(
            &id,
            &self.extract.source,
            "",
            self.extract.video,
            self.extract.audio,
            self.extract.subtitle,
            self.extract.overwrite,
        )?;
        let snapshot = FormSnapshot::from_extract_draft(&self.extract);
        self.engine.attach_form(&id, snapshot.to_task_form());
        self.select_task(&id);
        Ok(())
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
