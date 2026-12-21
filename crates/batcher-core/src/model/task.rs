use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum Status {
    #[default]
    Queued,
    Running,
    Paused,
    Done,
    Failed,
    Skipped,
    Cancelled,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Queued => "等待中",
            Status::Running => "执行中",
            Status::Paused => "已暂停",
            Status::Done => "已完成",
            Status::Failed => "失败",
            Status::Skipped => "已跳过",
            Status::Cancelled => "已取消",
        }
    }

    pub fn marker(self) -> char {
        match self {
            Status::Queued => '○',
            Status::Running => '▶',
            Status::Paused => '‖',
            Status::Done => '✓',
            Status::Failed => '✗',
            Status::Skipped => '−',
            Status::Cancelled => '×',
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Subtask {
    pub name: String,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub progress: f32,
    #[serde(default)]
    pub duration: String,
}

impl Subtask {
    pub fn fraction(&self) -> f32 {
        match self.status {
            Status::Done | Status::Skipped => 1.0,
            Status::Queued => 0.0,
            _ => self.progress.clamp(0.0, 1.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum LogLevel {
    #[default]
    Info,
    Ok,
    Warn,
    Error,
    Command,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LogLine {
    pub time: String,
    #[serde(default)]
    pub level: LogLevel,
    pub text: String,
}

impl LogLine {
    pub fn new(level: LogLevel, text: impl Into<String>) -> Self {
        Self {
            time: now_string(),
            level,
            text: text.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Attempt {
    pub status: Status,
    pub duration: String,
    pub logs: Vec<LogLine>,
}

impl Attempt {
    pub fn push_log(&mut self, level: LogLevel, text: impl Into<String>) {
        push_log(&mut self.logs, level, text);
    }
}

fn push_log(logs: &mut Vec<LogLine>, level: LogLevel, text: impl Into<String>) {
    const MAX_LOGS: usize = 500;
    let overflow = logs.len().saturating_sub(MAX_LOGS - 1);
    logs.drain(..overflow);
    logs.push(LogLine::new(level, text));
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub queue: String,
    pub summary: String,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub elapsed: String,
    #[serde(default)]
    pub speed: String,
    pub output: String,
    pub source: String,
    #[serde(default)]
    pub subtasks: Vec<Subtask>,
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub commands: Vec<Vec<String>>,
    #[serde(default)]
    pub outputs: Vec<String>,
    #[serde(default)]
    pub logs: Vec<LogLine>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attempts: Vec<Vec<Attempt>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_form: Option<serde_json::Value>,
}

impl Task {
    pub fn new(id: impl Into<String>, title: impl Into<String>, queue: impl Into<String>) -> Self {
        let id = id.into();
        Self {
            title: title.into(),
            queue: queue.into(),
            summary: String::new(),
            status: Status::Queued,
            elapsed: "—".into(),
            speed: "—".into(),
            output: String::new(),
            source: String::new(),
            subtasks: Vec::new(),
            command: Vec::new(),
            commands: Vec::new(),
            outputs: Vec::new(),
            logs: Vec::new(),
            attempts: Vec::new(),
            task_form: None,
            id,
        }
    }

    pub fn push_log(&mut self, level: LogLevel, text: impl Into<String>) {
        push_log(&mut self.logs, level, text);
    }

    pub fn remove_subtask(&mut self, index: usize) -> bool {
        if index >= self.commands.len()
            || index >= self.outputs.len()
            || index >= self.subtasks.len()
        {
            return false;
        }
        self.commands.remove(index);
        self.outputs.remove(index);
        self.subtasks.remove(index);
        if index < self.attempts.len() {
            self.attempts.remove(index);
        }
        self.command = self.commands.first().cloned().unwrap_or_default();
        if self.commands.is_empty() {
            self.status = Status::Cancelled;
        }
        true
    }

    /// 补全旧快照，并将上次未结束的执行恢复为暂停状态。
    pub fn restore(&mut self) {
        if self.commands.is_empty() && !self.command.is_empty() {
            self.commands.push(self.command.clone());
            if self.outputs.is_empty() && !self.output.is_empty() {
                self.outputs.push(self.output.clone());
            }
        }
        for index in self.outputs.len()..self.commands.len() {
            let output = self.commands[index]
                .get(crate::command::output_arg_index(&self.commands[index]))
                .cloned()
                .unwrap_or_else(|| self.output.clone());
            self.outputs.push(output);
        }
        for index in self.subtasks.len()..self.commands.len() {
            let name = Path::new(&self.outputs[index])
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            self.subtasks.push(Subtask {
                name,
                status: self.status,
                progress: 0.0,
                duration: String::new(),
            });
        }
        if self.status == Status::Running {
            self.pause();
        }
        for sub in &mut self.subtasks {
            if sub.status == Status::Running {
                sub.status = Status::Paused;
            }
        }
        for attempt in self.attempts.iter_mut().flatten() {
            if attempt.status == Status::Running {
                attempt.status = Status::Cancelled;
            }
        }
    }

    pub fn total(&self) -> usize {
        self.subtasks.len()
    }

    pub fn done(&self) -> usize {
        self.subtasks
            .iter()
            .filter(|s| s.status == Status::Done)
            .count()
    }

    pub fn failed(&self) -> usize {
        self.subtasks
            .iter()
            .filter(|s| s.status == Status::Failed)
            .count()
    }

    pub fn progress(&self) -> f32 {
        if self.subtasks.is_empty() {
            return 0.0;
        }
        let sum: f32 = self.subtasks.iter().map(Subtask::fraction).sum();
        (sum / self.subtasks.len() as f32).clamp(0.0, 1.0)
    }

    pub fn current(&self) -> Option<&Subtask> {
        self.subtasks
            .iter()
            .find(|s| matches!(s.status, Status::Running | Status::Failed))
            .or_else(|| self.subtasks.first())
    }

    pub fn start(&mut self) {
        self.status = Status::Running;
        if let Some(sub) = self
            .subtasks
            .iter_mut()
            .find(|s| matches!(s.status, Status::Queued | Status::Failed | Status::Paused))
        {
            sub.status = Status::Running;
            sub.progress = sub.progress.clamp(0.0, 1.0).max(0.05);
        }
    }

    pub fn pause(&mut self) {
        if self.status == Status::Running {
            self.status = Status::Paused;
            if let Some(sub) = self
                .subtasks
                .iter_mut()
                .find(|s| s.status == Status::Running)
            {
                sub.status = Status::Paused;
            }
        }
    }

    pub fn finish(&mut self) {
        self.status = Status::Done;
        for sub in &mut self.subtasks {
            if !matches!(
                sub.status,
                Status::Failed | Status::Skipped | Status::Cancelled
            ) {
                sub.status = Status::Done;
                sub.progress = 1.0;
            }
        }
    }

    pub fn fail(&mut self, message: impl Into<String>) {
        self.status = Status::Failed;
        if let Some(subtask) = self
            .subtasks
            .iter_mut()
            .find(|subtask| subtask.status == Status::Running)
        {
            subtask.status = Status::Failed;
        }
        self.push_log(LogLevel::Error, message);
    }
}

pub fn now_string() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let hour = (secs / 3600) % 24;
    let minute = (secs / 60) % 60;
    let second = secs % 60;
    format!("{hour:02}:{minute:02}:{second:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_legacy_single_command_task_without_rescheduling_it() {
        let mut task: Task = serde_json::from_value(serde_json::json!({
            "id": "old", "title": "旧任务", "queue": "等待", "summary": "逐轨提取",
            "status": "running", "source": "video.mkv", "output": "font.ttf",
            "command": ["ffmpeg", "-dump_attachment:2", "font.ttf", "-i", "video.mkv", "-f", "null", "-"]
        })).unwrap();
        task.restore();
        assert_eq!(task.commands, [task.command.clone()]);
        assert_eq!(task.outputs, ["font.ttf"]);
        assert_eq!(task.status, Status::Paused);
        assert_eq!(task.subtasks[0].status, Status::Paused);
    }
}
