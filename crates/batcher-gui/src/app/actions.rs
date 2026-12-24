use batcher_core::model::{Preset, Status};

use crate::model::Page;

use super::Shell;

impl Shell {
    /// 选中指定任务并回到队列页。
    pub(super) fn select_task(&mut self, id: &str) {
        if let Some(index) = self.engine.tasks.iter().position(|task| task.id == id) {
            self.selected_task = index;
        }
        self.queue_filter = 0;
        self.queue_query.clear();
        self.detail_tab = 0;
        self.page = Page::Queue;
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
