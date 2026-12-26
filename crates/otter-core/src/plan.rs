use std::path::Path;

use crate::command::{PlannedJob, finish_plan, input_paths};
use crate::model::{LogLevel, Status, Subtask, Task};

pub mod subtitle;
mod video;

pub use video::VideoBatch;

/// 已校验过输出路径的任务计划。界面可以补充标题、摘要和表单快照。
pub struct TaskPlan {
    jobs: Vec<PlannedJob>,
    notes: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum PlanError {
    #[error("任务没有可执行的子任务")]
    Empty,
    #[error("{0}")]
    Output(String),
}

impl TaskPlan {
    pub fn new(mut jobs: Vec<PlannedJob>, notes: Vec<String>) -> Result<Self, PlanError> {
        if jobs.is_empty() {
            return Err(PlanError::Empty);
        }
        finish_plan(&mut jobs).map_err(PlanError::Output)?;
        Ok(Self { jobs, notes })
    }

    pub fn into_task(self, mut task: Task, initial_duration: &str) -> Task {
        task.commands.clear();
        task.outputs.clear();
        task.subtasks.clear();
        task.attempts.clear();
        for job in self.jobs {
            let input = input_paths(&job.argv)
                .next()
                .and_then(Path::file_name)
                .unwrap_or(job.output.as_os_str())
                .to_string_lossy();
            let name = if job.label.is_empty() {
                input.into_owned()
            } else {
                format!("{} · {input}", job.label)
            };
            task.subtasks.push(Subtask {
                name,
                status: Status::Queued,
                progress: 0.0,
                duration: initial_duration.to_owned(),
            });
            task.commands.push(job.argv);
            task.outputs.push(job.output.to_string_lossy().into_owned());
        }
        task.command = task.commands.first().cloned().unwrap_or_default();
        for note in self.notes {
            task.push_log(LogLevel::Warn, note);
        }
        task
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::command::build_track_job;
    use crate::media::{StreamInfo, StreamKind};
    use crate::test_support::temp_dir;

    #[test]
    fn duplicate_attachment_outputs_update_both_snapshot_and_command() {
        let dir = temp_dir("plan-dedup");
        let stream = StreamInfo {
            index: 2,
            kind: Some(StreamKind::Attachment),
            file_name: "font.ttf".into(),
            ..StreamInfo::default()
        };
        let jobs = ["season1/video.mkv", "season2/video.mkv"].map(|input| {
            build_track_job(PathBuf::from(input).as_path(), &stream, &dir, "").unwrap()
        });
        let plan = TaskPlan::new(jobs.into(), vec!["跳过缺失字幕".into()]).unwrap();
        let task = plan.into_task(Task::new("1", "提取", "提取"), "—");
        assert_eq!(task.total(), 2);
        assert!(task.outputs[0].ends_with("video.t2.ttf"));
        assert!(task.outputs[1].ends_with("video.t2-2.ttf"));
        for (argv, output) in task.commands.iter().zip(&task.outputs) {
            assert_eq!(&argv[crate::command::output_arg_index(argv)], output);
            assert_eq!(argv.last().unwrap(), "-");
        }
        assert_eq!(task.command, task.commands[0]);
        assert_eq!(task.logs[0].level, LogLevel::Warn);
    }

    #[test]
    fn rejects_an_output_hard_link_to_another_job_input() {
        let dir = temp_dir("plan-conflict");
        let input = dir.join("video.mkv");
        let alias = dir.join("alias.mkv");
        std::fs::write(&input, b"input").unwrap();
        std::fs::hard_link(&input, &alias).unwrap();
        let jobs = [
            (dir.join("other.mkv"), alias),
            (input.clone(), dir.join("out.mkv")),
        ]
        .map(|(source, output)| PlannedJob {
            argv: vec![
                "ffmpeg".into(),
                "-i".into(),
                source.to_string_lossy().into_owned(),
                output.to_string_lossy().into_owned(),
            ],
            output,
            label: String::new(),
            notes: Vec::new(),
        });
        assert!(matches!(
            TaskPlan::new(jobs.into(), Vec::new()),
            Err(PlanError::Output(_))
        ));
        assert_eq!(std::fs::read(input).unwrap(), b"input");
    }
}
