use std::fs;
use std::path::PathBuf;

use super::*;
use crate::model::{ExtractDraft, FormSnapshot, SubtitleDraft, TaskDraft};
use batcher_core::command::PlannedJob;
use batcher_core::model::Status;
use batcher_core::plan::TaskPlan;

fn test_engine(name: &str) -> (Engine, PathBuf) {
    let root = std::env::temp_dir().join(format!("batcher-gui-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let store = Store::open_dir(&root).unwrap();
    (Engine::new(store), root)
}

fn same_name(suffix: &str, default: bool) -> SubtitleDraft {
    SubtitleDraft {
        suffix: suffix.into(),
        default,
        ..crate::app::empty_subtitle_group()
    }
}

#[test]
fn rejects_gui_batch_and_extraction_that_would_overwrite_the_source() {
    let (mut engine, dir) = test_engine("planning-conflict");
    let input = dir.join("source.mkv");
    fs::write(&input, b"video").unwrap();
    let path = input.to_str().unwrap();
    let mut batch = TaskDraft::new(path, path);
    batch.overwrite = true;
    let batch_error = engine.save_task(&batch, None).unwrap_err();

    fs::create_dir(dir.join("result")).unwrap();
    fs::hard_link(&input, extract_output(&input)).unwrap();
    let mut extract = ExtractDraft::new(path);
    extract.overwrite = true;
    let extract_error = engine.save_extract_task(&extract, None).unwrap_err();
    assert!(batch_error.contains("输出与输入是同一个文件"));
    assert!(extract_error.contains("输出与输入是同一个文件"));
    assert!(engine.store.list_tasks().unwrap().is_empty());
    assert_eq!(fs::read(input).unwrap(), b"video");
}

#[test]
fn same_name_subtitles_resolve_per_video_and_fonts_are_attached() {
    let (mut engine, dir) = test_engine("subtitle-fonts");
    let output = dir.join("result");
    fs::create_dir_all(&output).unwrap();
    for name in ["ep01.mkv", "ep02.mkv"] {
        fs::write(dir.join(name), b"video").unwrap();
        fs::write(dir.join(name.replace(".mkv", ".zh.srt")), b"sub").unwrap();
    }
    let fonts = dir.join("fonts");
    fs::create_dir_all(&fonts).unwrap();
    fs::write(fonts.join("SourceHan.otf"), b"font").unwrap();

    let mut draft = TaskDraft::new(dir.to_str().unwrap(), output.to_str().unwrap());
    draft.add_subtitle = true;
    draft.groups.push(same_name("zh.srt", true));
    draft.add_fonts = true;
    draft.fonts_dir = fonts.to_string_lossy().into_owned();
    draft.sync_fonts(&fonts);
    let id = engine.save_task(&draft, None).unwrap();
    let task = engine.task(&id).unwrap();
    assert_eq!(task.commands.len(), 2);
    for (command, stem) in task.commands.iter().zip(["ep01", "ep02"]) {
        let subtitle = dir.join(format!("{stem}.zh.srt"));
        assert!(
            command
                .windows(2)
                .any(|pair| pair[0] == "-i" && pair[1] == subtitle.to_string_lossy()),
            "{stem} 应该带上自己的同名字幕"
        );
        assert!(command.windows(2).any(|pair| pair[0] == "-attach"));
        assert!(command.iter().any(|arg| arg == "title=简体中文"));
    }
}

#[test]
fn subtitle_and_font_options_are_validated() {
    let (mut engine, dir) = test_engine("subtitle-validation");
    let input = dir.join("clip.mkv");
    fs::write(&input, b"video").unwrap();
    let source = dir.to_str().unwrap();
    let output = dir.join("result");
    let output = output.to_str().unwrap();

    let mut draft = TaskDraft::new(source, output);
    draft.add_subtitle = true;
    let no_subtitle = engine.save_task(&draft, None).unwrap_err();
    assert!(no_subtitle.contains("至少添加一条字幕"));

    draft.groups = vec![same_name("", false)];
    let empty_suffix = engine.save_task(&draft, None).unwrap_err();
    assert!(empty_suffix.contains("后缀"));

    draft.groups = vec![same_name("zh.srt", true), same_name("zh-Hant.srt", true)];
    let two_defaults = engine.save_task(&draft, None).unwrap_err();
    assert!(two_defaults.contains("默认字幕"));

    draft.add_subtitle = false;
    draft.add_fonts = true;
    let missing_font = engine.save_task(&draft, None).unwrap_err();
    assert!(missing_font.contains("字体"));

    let mp4 = dir.join("clip.mp4");
    fs::write(&mp4, b"video").unwrap();
    draft.source = mp4.to_string_lossy().into_owned();
    draft.font_files = vec![dir.join("SourceHan.otf")];
    let wrong_container = engine.save_task(&draft, None).unwrap_err();
    assert!(wrong_container.contains("mkv/mka"));
    assert!(engine.store.list_tasks().unwrap().is_empty());
}

#[test]
fn resumes_at_the_second_command_and_leaves_the_completed_subtask_untouched() {
    let (mut engine, dir) = test_engine("resume-offset");
    let done = dir.join("done.mkv");
    let pending = dir.join("pending.mkv");
    fs::write(&done, "原有输出".as_bytes()).unwrap();
    let jobs = [lavfi_job(&done), lavfi_job(&pending)];
    let plan = TaskPlan::new(jobs.into(), Vec::new()).unwrap();
    let mut task = plan.into_task(Task::new("resume", "恢复", "队列"), "—");
    task.status = Status::Paused;
    task.subtasks[0].status = Status::Done;
    task.subtasks[0].progress = 1.0;
    task.subtasks[0].duration = "12:34".into();
    let completed = task.subtasks[0].clone();
    engine.tasks = vec![task];
    engine.start("resume").unwrap();
    pump(&mut engine, "resume");
    let task = engine.task("resume").unwrap();
    assert_eq!(task.status, Status::Done);
    assert_eq!(task.subtasks[0], completed);
    assert_eq!(task.command, task.commands[1]);
    assert!(pending.is_file());
    assert_eq!(fs::read(done).unwrap(), "原有输出".as_bytes());
}

#[test]
fn workspace_loads_only_root_until_directory_expands() {
    let (mut engine, dir) = test_engine("lazy-workspace");
    let clips = dir.join("clips");
    let nested = clips.join("nested");
    fs::create_dir_all(&nested).unwrap();
    fs::create_dir_all(dir.join("node_modules/pkg")).unwrap();
    fs::write(dir.join("a.mp4"), b"").unwrap();
    fs::write(clips.join("b.mkv"), b"").unwrap();
    fs::write(nested.join("c.mov"), b"").unwrap();
    fs::write(dir.join("node_modules/pkg/skip.mp4"), b"").unwrap();

    assert!(engine.set_workspace_dir(&dir));
    assert_eq!(engine.files, vec![dir.join("a.mp4")]);
    let root = engine.workspace_dirs.get(&dir).unwrap();
    assert_eq!(root.dirs, vec![clips.clone()]);
    assert_eq!(root.files, vec![dir.join("a.mp4")]);
    assert!(!engine.files.contains(&clips.join("b.mkv")));

    assert!(engine.load_workspace_dir(&clips));
    assert_eq!(engine.files, vec![dir.join("a.mp4"), clips.join("b.mkv")]);
    assert!(!engine.files.contains(&nested.join("c.mov")));
    assert!(!engine.load_workspace_dir(&clips));

    assert!(engine.load_workspace_dir(&nested));
    assert!(engine.files.contains(&nested.join("c.mov")));

    engine.delete_workspace_file(&clips.join("b.mkv")).unwrap();
    assert!(!engine.files.contains(&clips.join("b.mkv")));
    assert!(
        !engine
            .workspace_dirs
            .get(&clips)
            .unwrap()
            .files
            .contains(&clips.join("b.mkv"))
    );
}

#[test]
fn checked_sources_enqueue_only_the_list_even_across_directories() {
    let (mut engine, dir) = test_engine("checked-inputs");
    let nested = dir.join("nested");
    fs::create_dir(&nested).unwrap();
    let files = [dir.join("selected.mkv"), nested.join("also-selected.mkv")];
    for file in files
        .iter()
        .cloned()
        .chain([dir.join("unchecked.mkv"), nested.join("unchecked.mkv")])
    {
        fs::write(file, b"video").unwrap();
    }
    let output = dir.join("output.v1");
    let mut draft = TaskDraft::new(dir.to_str().unwrap(), output.to_str().unwrap());
    draft.checked_files = files.to_vec();
    let id = engine.save_task(&draft, None).unwrap();
    let stored = engine.store.list_tasks().unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].id, id);
    assert_eq!(stored[0].commands.len(), files.len());
    for (argv, input) in stored[0].commands.iter().zip(&files) {
        assert!(
            argv.windows(2)
                .any(|pair| pair[0] == "-i" && pair[1] == input.to_string_lossy())
        );
        assert!(PathBuf::from(argv.last().unwrap()).starts_with(&output));
    }
    fs::remove_file(&files[1]).unwrap();
    let error = engine.save_task(&draft, None).unwrap_err();
    assert!(error.contains("also-selected.mkv"));
    assert_eq!(engine.store.list_tasks().unwrap().len(), 1);
}

/// 一条用 lavfi 生成 0.2 秒视频的命令，输出路径是最后一个参数。
fn lavfi_job(output: &std::path::Path) -> PlannedJob {
    let mut argv = [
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
        output: output.to_path_buf(),
        label: String::new(),
        notes: Vec::new(),
    }
}

/// 等后台队列把事件都回报完。
fn pump(engine: &mut Engine, id: &str) {
    while engine.runs.contains_key(id) {
        let event = engine
            .events_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        engine.apply_event(event);
    }
}

#[test]
fn rerun_resets_every_subtask_and_overwrites_existing_outputs() {
    let (mut engine, dir) = test_engine("rerun");
    let outputs = [dir.join("first.mkv"), dir.join("second.mkv")];
    for output in &outputs {
        fs::write(output, "原有输出".as_bytes()).unwrap();
    }
    let jobs = outputs.iter().map(|output| lavfi_job(output)).collect();
    let plan = TaskPlan::new(jobs, Vec::new()).unwrap();
    let mut task = plan.into_task(Task::new("rerun", "重跑", "队列"), "—");
    task.status = Status::Done;
    for sub in &mut task.subtasks {
        sub.status = Status::Done;
        sub.progress = 1.0;
        sub.duration = "12:34".into();
    }
    engine.tasks = vec![task];

    engine.rerun("rerun").unwrap();
    pump(&mut engine, "rerun");

    let task = engine.task("rerun").unwrap();
    assert_eq!(task.status, Status::Done);
    assert!(task.logs.iter().any(|line| line.text.contains("重新执行")));
    // 已经完成的子任务也重跑了一遍：旧输出被覆盖，旧耗时不再保留。
    for output in &outputs {
        assert_ne!(fs::read(output).unwrap(), "原有输出".as_bytes());
    }
    assert!(
        task.subtasks.iter().all(|sub| sub.status == Status::Done
            && sub.progress == 1.0
            && sub.duration != "12:34")
    );
}

#[test]
fn rerun_and_update_refuse_while_the_task_is_running() {
    let (mut engine, dir) = test_engine("rerun-busy");
    let output = dir.join("busy.mkv");
    let plan = TaskPlan::new(vec![lavfi_job(&output)], Vec::new()).unwrap();
    engine.tasks = vec![plan.into_task(Task::new("busy", "运行中", "队列"), "—")];
    engine.start("busy").unwrap();
    assert!(engine.is_running("busy"));
    assert!(engine.rerun("busy").unwrap_err().contains("已在执行"));
    let draft = TaskDraft::new(dir.to_str().unwrap(), "");
    let update = engine.save_task(&draft, Some("busy"));
    assert!(update.unwrap_err().contains("正在执行"));

    engine.stop("busy");
    pump(&mut engine, "busy");
    assert!(!engine.is_running("busy"));
}

#[test]
fn update_task_keeps_the_id_and_resets_progress() {
    let (mut engine, dir) = test_engine("update-task");
    fs::write(dir.join("a.mkv"), b"video").unwrap();
    let output = dir.join("result");
    let source = dir.to_str().unwrap();
    let mut draft = TaskDraft::new(source, output.to_str().unwrap());
    draft.queue_name = "原任务".into();
    draft.preset = usize::MAX;
    let id = engine.save_task(&draft, None).unwrap();
    let original = engine.store.list_tasks().unwrap().remove(0);
    let snapshot = original.task_form.as_ref().unwrap();
    assert_eq!(snapshot["gui"]["preset"], engine.presets[0].id);
    assert_eq!(snapshot["gui"]["queue_name"], "原任务");
    {
        let task = engine.task_mut(&id).unwrap();
        task.status = Status::Done;
        for sub in &mut task.subtasks {
            sub.status = Status::Done;
            sub.progress = 1.0;
        }
    }

    draft.queue_name = "新任务".into();
    engine.save_task(&draft, Some(&id)).unwrap();
    assert_eq!(engine.tasks.len(), 1);
    let task = engine.task(&id).unwrap();
    assert_eq!(task.queue, "新任务");
    assert!(task.title.contains("新任务"));
    assert_eq!(task.status, Status::Queued);
    assert!(
        task.subtasks
            .iter()
            .all(|sub| sub.status == Status::Queued && sub.progress == 0.0)
    );
    let stored = engine.store.list_tasks().unwrap();
    assert_eq!(stored, engine.tasks);
    assert_eq!(
        stored[0].task_form.as_ref().unwrap()["gui"]["queue_name"],
        "新任务"
    );
    assert!(engine.save_task(&draft, Some("missing")).is_err());
}

#[test]
fn update_extract_task_keeps_the_id() {
    let (mut engine, dir) = test_engine("update-extract");
    let source = dir.join("clip.mkv");
    fs::write(&source, b"video").unwrap();
    let mut draft = ExtractDraft::new(source.to_str().unwrap());
    let id = engine.save_extract_task(&draft, None).unwrap();
    draft.audio = false;
    draft.subtitle = false;
    draft.overwrite = true;
    engine.save_extract_task(&draft, Some(&id)).unwrap();

    assert_eq!(engine.tasks.len(), 1);
    let task = engine.task(&id).unwrap();
    assert_eq!(task.status, Status::Queued);
    assert_eq!(task.commands.len(), 1);
    assert!(task.command.iter().any(|arg| arg == "0:v?"));
    assert!(
        !task
            .command
            .iter()
            .any(|arg| arg == "0:a?" || arg == "0:s?")
    );
    let stored = engine.store.list_tasks().unwrap();
    assert_eq!(stored, engine.tasks);
    assert_eq!(
        FormSnapshot::from_task_form(stored[0].task_form.as_ref().unwrap()),
        Some(FormSnapshot::Extract(draft))
    );
}

#[test]
fn invalid_edit_preserves_the_saved_plan_and_form() {
    let (mut engine, dir) = test_engine("invalid-edit");
    fs::write(dir.join("a.mkv"), b"video").unwrap();
    let mut draft = TaskDraft::new(dir.to_str().unwrap(), "");
    let id = engine.save_task(&draft, None).unwrap();
    let original = engine.store.list_tasks().unwrap();
    draft.add_subtitle = true;
    assert!(engine.save_task(&draft, Some(&id)).is_err());
    assert_eq!(engine.tasks, original);
    assert_eq!(engine.store.list_tasks().unwrap(), original);
}
