use std::fs;
use std::path::PathBuf;

use super::*;
use batcher_core::command::PlannedJob;
use batcher_core::model::Status;
use batcher_core::plan::TaskPlan;

fn test_engine(name: &str) -> (Engine, PathBuf) {
    let root = std::env::temp_dir().join(format!("batcher-gui-{name}-{}", std::process::id()));
    let store = Store::open_dir(&root).unwrap();
    (Engine::new(store), root)
}

#[test]
fn rejects_gui_batch_and_extraction_that_would_overwrite_the_source() {
    let (mut engine, dir) = test_engine("planning-conflict");
    let input = dir.join("source.mkv");
    fs::write(&input, b"video").unwrap();
    let path = input.to_str().unwrap();
    let batch_error = engine
        .create_task(path, path, "任务", 0, Vec::new(), true)
        .unwrap_err();
    let extract_error = engine
        .create_extract_task(path, path, true, false, false, true)
        .unwrap_err();
    assert!(batch_error.contains("输出与输入是同一个文件"));
    assert!(extract_error.contains("输出与输入是同一个文件"));
    assert!(engine.store.list_tasks().unwrap().is_empty());
    assert_eq!(fs::read(input).unwrap(), b"video");
}

#[test]
fn resumes_at_the_second_command_and_leaves_the_completed_subtask_untouched() {
    let (mut engine, dir) = test_engine("resume-offset");
    let done = dir.join("done.mkv");
    let pending = dir.join("pending.mkv");
    fs::write(&done, "原有输出".as_bytes()).unwrap();
    let jobs = [&done, &pending].map(|output| {
        let mut argv = vec![
            "ffmpeg",
            "-hide_banner",
            "-nostdin",
            "-n",
            "-f",
            "lavfi",
            "-i",
            "color=size=16x16:rate=10",
            "-t",
            "0.2",
            "-c:v",
            "ffv1",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
        argv.push(output.to_string_lossy().into_owned());
        PlannedJob {
            argv,
            output: output.clone(),
            label: String::new(),
            notes: Vec::new(),
        }
    });
    let plan = TaskPlan::new(jobs.into(), Vec::new()).unwrap();
    let mut task = plan.into_task(Task::new("resume", "恢复", "队列"), "—");
    task.status = Status::Paused;
    task.subtasks[0].status = Status::Done;
    task.subtasks[0].progress = 1.0;
    task.subtasks[0].duration = "12:34".into();
    let completed = task.subtasks[0].clone();
    engine.tasks = vec![task];
    engine.start("resume").unwrap();
    while engine.runs.contains_key("resume") {
        let event = engine
            .events_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        engine.apply_event(event);
    }
    let task = engine.task("resume").unwrap();
    assert_eq!(task.status, Status::Done);
    assert_eq!(task.subtasks[0], completed);
    assert_eq!(task.command, task.commands[1]);
    assert!(pending.is_file());
    assert_eq!(fs::read(done).unwrap(), "原有输出".as_bytes());
}
