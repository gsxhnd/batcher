use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;

use crate::output::OutputCommit;

#[derive(Debug, Clone)]
pub enum QueueEvent {
    Started {
        task_id: String,
    },
    CommandStarted {
        task_id: String,
        index: usize,
        total: usize,
    },
    /// 一条命令的实时进度。`fraction` 在总时长未知时为 `None`，
    /// 此时界面只能展示已处理时长与速度。
    Progress {
        task_id: String,
        index: usize,
        fraction: Option<f32>,
        out_time: f64,
        speed: Option<f64>,
    },
    CommandFinished {
        task_id: String,
        index: usize,
        total: usize,
    },
    Log {
        task_id: String,
        line: String,
    },
    Finished {
        task_id: String,
    },
    Failed {
        task_id: String,
        message: String,
    },
    Cancelled {
        task_id: String,
    },
}

/// 一条待执行的命令。带 output 时，argv 最后一个参数会被替换为同目录临时文件，
/// 进程成功后由 OutputCommit 提交到最终输出路径。
#[derive(Debug, Clone)]
pub struct QueueJob {
    pub argv: Vec<String>,
    pub output: Option<PathBuf>,
    pub overwrite: bool,
    /// 输入媒体总时长（秒）。提供后进度事件才能给出百分比。
    pub duration: Option<f64>,
    probe_input: bool,
}

impl QueueJob {
    pub fn command(argv: Vec<String>) -> Self {
        Self {
            argv,
            output: None,
            overwrite: false,
            duration: None,
            probe_input: false,
        }
    }

    pub fn with_output(argv: Vec<String>, output: PathBuf, overwrite: bool) -> Self {
        Self {
            argv,
            output: Some(output),
            overwrite,
            duration: None,
            probe_input: false,
        }
    }

    /// 附带输入总时长，用于把 ffmpeg 的 out_time 换算成百分比。
    pub fn with_duration(mut self, duration: Option<f64>) -> Self {
        self.duration = duration.filter(|value| value.is_finite() && *value > 0.0);
        self
    }

    /// 在执行线程探测输入时长，避免阻塞 TUI 的按键和重绘。
    pub fn with_input_probe(mut self) -> Self {
        self.probe_input = true;
        self
    }
}

pub struct RunHandle {
    pub task_id: String,
    stop: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
    join: Option<JoinHandle<()>>,
}

impl RunHandle {
    /// 请求停止当前进程，并等待 worker 线程退出。
    pub fn stop(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.stop.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.child.lock()
            && let Some(child) = guard.as_mut()
        {
            let _ = child.kill();
        }
    }

    pub fn is_running(&self) -> bool {
        self.join
            .as_ref()
            .map(|handle| !handle.is_finished())
            .unwrap_or(false)
    }

    pub fn join(mut self) {
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for RunHandle {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.stop.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.child.lock()
            && let Some(child) = guard.as_mut()
        {
            let _ = child.kill();
        }
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

/// 启动单条 argv（不经过 shell），兼容旧调用。
pub fn spawn(
    task_id: impl Into<String>,
    argv: Vec<String>,
    events: mpsc::Sender<QueueEvent>,
) -> RunHandle {
    spawn_jobs(task_id, vec![QueueJob::command(argv)], events)
}

/// ffmpeg `-progress` 输出的一个进度快照。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Progress {
    /// 已处理的媒体时长（秒）。
    pub out_time: f64,
    /// 输入总时长（秒），未知时为 `None`。
    pub duration: Option<f64>,
    /// 处理速度倍率，未知时为 `None`。
    pub speed: Option<f64>,
    /// 当前帧率，未知时为 `None`。
    pub fps: Option<f64>,
    /// 已写出的字节数。
    pub total_size: Option<u64>,
    /// `progress=end`。
    pub done: bool,
}

impl Progress {
    /// 完成比例；总时长未知时返回 `None`。
    pub fn fraction(&self) -> Option<f32> {
        let duration = self.duration?;
        if duration <= 0.0 {
            return None;
        }
        Some((self.out_time / duration).clamp(0.0, 1.0) as f32)
    }
}

/// 解析 `-progress` 的 key=value 行：以 `progress=continue|end` 结束一个进度块。
#[derive(Debug, Default)]
pub struct ProgressParser {
    duration: Option<f64>,
    current: Progress,
}

impl ProgressParser {
    pub fn new(duration: Option<f64>) -> Self {
        let duration = duration.filter(|value| value.is_finite() && *value > 0.0);
        Self {
            duration,
            current: Progress {
                duration,
                ..Progress::default()
            },
        }
    }

    /// 处理一行；返回一个完整进度块时返回 `Some`。
    /// 不是进度键的行（普通日志）返回 `None`，调用方按日志处理。
    pub fn handle(&mut self, line: &str) -> Option<Progress> {
        let (key, value) = line.split_once('=')?;
        if !is_progress_key(key) {
            return None;
        }
        let value = value.trim();
        match key {
            // out_time_ms 实际也是微秒，命名有历史问题，只用 out_time_us。
            "out_time_us" | "out_time_ms" => {
                if let Ok(micros) = value.parse::<i64>()
                    && micros > 0
                {
                    self.current.out_time = micros as f64 / 1_000_000.0;
                }
            }
            "speed" => self.current.speed = parse_positive(value.trim_end_matches('x')),
            "fps" => self.current.fps = parse_positive(value),
            "total_size" => self.current.total_size = value.parse::<u64>().ok().filter(|v| *v > 0),
            "progress" => {
                self.current.done = value == "end";
                let snapshot = self.current;
                self.current = Progress {
                    duration: self.duration,
                    ..Progress::default()
                };
                return Some(snapshot);
            }
            _ => {}
        }
        None
    }
}

fn is_progress_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn parse_positive(raw: &str) -> Option<f64> {
    raw.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value > 0.0)
}

fn is_ffmpeg(program: &str) -> bool {
    std::path::Path::new(program)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .map(|stem| stem.eq_ignore_ascii_case("ffmpeg"))
        .unwrap_or(false)
}

/// 顺次执行多个子任务命令；任一失败即停止后续命令。
pub fn spawn_jobs(
    task_id: impl Into<String>,
    jobs: Vec<QueueJob>,
    events: mpsc::Sender<QueueEvent>,
) -> RunHandle {
    let task_id = task_id.into();
    let stop = Arc::new(AtomicBool::new(false));
    let cancelled = Arc::new(AtomicBool::new(false));
    let child_slot: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));
    let worker_stop = Arc::clone(&stop);
    let worker_cancelled = Arc::clone(&cancelled);
    let worker_child = Arc::clone(&child_slot);
    let worker_id = task_id.clone();

    let join = std::thread::spawn(move || {
        if jobs.is_empty() {
            let _ = events.send(QueueEvent::Failed {
                task_id: worker_id,
                message: "命令参数为空".into(),
            });
            return;
        }
        if worker_stop.load(Ordering::SeqCst) {
            let _ = events.send(QueueEvent::Cancelled { task_id: worker_id });
            return;
        }
        let total = jobs.len();
        let _ = events.send(QueueEvent::Started {
            task_id: worker_id.clone(),
        });

        for (index, job) in jobs.into_iter().enumerate() {
            if worker_stop.load(Ordering::SeqCst) {
                let _ = events.send(QueueEvent::Cancelled { task_id: worker_id });
                return;
            }
            if job.argv.len() < 2 {
                let _ = events.send(QueueEvent::Failed {
                    task_id: worker_id,
                    message: format!("第 {} 条命令参数为空", index + 1),
                });
                return;
            }
            let job_duration = job.duration.or_else(|| {
                if !job.probe_input {
                    return None;
                }
                crate::command::input_paths(&job.argv)
                    .next()
                    .and_then(|path| crate::media::probe(path).ok())
                    .and_then(|info| info.duration)
            });
            let mut argv = job.argv;
            let mut commit = job
                .output
                .map(|output| OutputCommit::new(output, job.overwrite));
            let mut temp_path: Option<PathBuf> = None;
            if let Some(commit) = &mut commit {
                if !job.overwrite && commit.final_path().symlink_metadata().is_ok() {
                    let _ = events.send(QueueEvent::Failed {
                        task_id: worker_id,
                        message: crate::output::OutputError::Exists(
                            commit.final_path().to_path_buf(),
                        )
                        .to_string(),
                    });
                    return;
                }
                if let Err(error) = commit.prepare_parent() {
                    let _ = events.send(QueueEvent::Failed {
                        task_id: worker_id,
                        message: error.to_string(),
                    });
                    return;
                }
                let output_index = crate::command::output_arg_index(&argv);
                let temp = match commit.reserve_temp() {
                    Ok(temp) => temp,
                    Err(error) => {
                        let _ = events.send(QueueEvent::Failed {
                            task_id: worker_id,
                            message: error.to_string(),
                        });
                        return;
                    }
                };
                argv[output_index] = temp.to_string_lossy().into_owned();
                if is_ffmpeg(&argv[0]) {
                    // 这里只覆盖本次独占创建的临时文件；正式文件仍由提交器保护。
                    if let Some(flag) = argv
                        .iter_mut()
                        .take_while(|arg| arg.as_str() != "-i")
                        .find(|arg| arg.as_str() == "-n")
                    {
                        *flag = "-y".into();
                    } else {
                        argv.insert(1, "-y".into());
                    }
                }
                temp_path = Some(temp);
            }

            let _ = events.send(QueueEvent::CommandStarted {
                task_id: worker_id.clone(),
                index,
                total,
            });

            // 只有 ffmpeg 才注入 -progress；其它程序（如测试里的 sh）保持原样。
            let wants_progress = is_ffmpeg(&argv[0]);
            let mut command = Command::new(&argv[0]);
            if wants_progress {
                command.arg("-progress").arg("pipe:1").arg("-nostats");
            }
            let child = command
                .args(&argv[1..])
                .stdin(Stdio::null())
                .stdout(if wants_progress {
                    Stdio::piped()
                } else {
                    Stdio::null()
                })
                .stderr(Stdio::piped())
                .spawn();
            let mut child = match child {
                Ok(child) => child,
                Err(error) => {
                    if let Some(temp) = &temp_path {
                        OutputCommit::cleanup(temp);
                    }
                    let _ = events.send(QueueEvent::Failed {
                        task_id: worker_id,
                        message: format!("无法启动进程: {error}"),
                    });
                    return;
                }
            };
            let stderr = child.stderr.take();
            let stdout = child.stdout.take();
            {
                let mut guard = worker_child.lock().unwrap();
                if worker_stop.load(Ordering::SeqCst) {
                    let _ = child.kill();
                }
                *guard = Some(child);
            }

            // stderr 单独线程读取，避免与 stdout 进度互相阻塞。
            let stderr_reader = stderr.map(|stderr| {
                let events = events.clone();
                let task_id = worker_id.clone();
                let stop = Arc::clone(&worker_stop);
                std::thread::spawn(move || {
                    for line in BufReader::new(stderr).lines() {
                        if stop.load(Ordering::SeqCst) {
                            break;
                        }
                        match line {
                            Ok(line) => {
                                let line = line.trim().to_string();
                                if !line.is_empty() {
                                    let _ = events.send(QueueEvent::Log {
                                        task_id: task_id.clone(),
                                        line,
                                    });
                                }
                            }
                            Err(_) => break,
                        }
                    }
                })
            });

            if let Some(stdout) = stdout {
                let mut parser = ProgressParser::new(job_duration);
                for line in BufReader::new(stdout).lines() {
                    if worker_stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(line) = line else { break };
                    let line = line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    if let Some(progress) = parser.handle(line) {
                        let _ = events.send(QueueEvent::Progress {
                            task_id: worker_id.clone(),
                            index,
                            fraction: progress.fraction(),
                            out_time: progress.out_time,
                            speed: progress.speed,
                        });
                    }
                }
            }

            if let Some(reader) = stderr_reader {
                let _ = reader.join();
            }

            // 等待进程结束时不长时间持有锁，停止请求仍能调用 kill。
            let status = loop {
                let result = worker_child
                    .lock()
                    .unwrap()
                    .as_mut()
                    .map(|child| child.try_wait());
                match result {
                    Some(Ok(None)) => std::thread::sleep(std::time::Duration::from_millis(10)),
                    Some(Ok(Some(status))) => break Ok(status),
                    Some(Err(error)) => break Err(error),
                    None => break Err(std::io::Error::other("进程句柄丢失")),
                }
            };

            if worker_cancelled.load(Ordering::SeqCst) {
                if let Some(temp) = &temp_path {
                    OutputCommit::cleanup(temp);
                }
                let _ = events.send(QueueEvent::Cancelled { task_id: worker_id });
                return;
            }

            match status {
                Ok(status) if status.success() => {
                    if let (Some(commit), Some(temp)) = (&mut commit, &temp_path) {
                        if let Err(error) = commit.commit(temp) {
                            OutputCommit::cleanup(temp);
                            let _ = events.send(QueueEvent::Failed {
                                task_id: worker_id,
                                message: error.to_string(),
                            });
                            return;
                        }
                    }
                    let _ = events.send(QueueEvent::CommandFinished {
                        task_id: worker_id.clone(),
                        index,
                        total,
                    });
                }
                Ok(status) => {
                    if let Some(temp) = &temp_path {
                        OutputCommit::cleanup(temp);
                    }
                    let _ = events.send(QueueEvent::Failed {
                        task_id: worker_id,
                        message: format!(
                            "第 {} 条命令退出码 {}",
                            index + 1,
                            status.code().unwrap_or(-1)
                        ),
                    });
                    return;
                }
                Err(error) => {
                    if let Some(temp) = &temp_path {
                        OutputCommit::cleanup(temp);
                    }
                    let _ = events.send(QueueEvent::Failed {
                        task_id: worker_id,
                        message: format!("等待进程失败: {error}"),
                    });
                    return;
                }
            }
        }

        let _ = events.send(QueueEvent::Finished { task_id: worker_id });
    });

    RunHandle {
        task_id,
        stop,
        cancelled,
        child: child_slot,
        join: Some(join),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_parser_reads_out_time_speed_and_completion() {
        let mut parser = ProgressParser::new(Some(100.0));
        assert_eq!(parser.handle("frame=120"), None);
        assert_eq!(parser.handle("out_time_us=25000000"), None);
        assert_eq!(parser.handle("speed=2.5x"), None);
        assert_eq!(parser.handle("total_size=1024"), None);
        let snapshot = parser.handle("progress=continue").expect("block completes");
        assert_eq!(snapshot.out_time, 25.0);
        assert_eq!(snapshot.speed, Some(2.5));
        assert_eq!(snapshot.total_size, Some(1024));
        assert!(!snapshot.done);
        assert_eq!(snapshot.fraction(), Some(0.25));

        // 下一个块从干净状态开始。
        assert_eq!(parser.handle("out_time_us=50000000"), None);
        let snapshot = parser.handle("progress=end").expect("block completes");
        assert_eq!(snapshot.out_time, 50.0);
        assert!(snapshot.done);
        assert_eq!(snapshot.speed, None);
    }

    #[test]
    fn progress_fraction_is_unknown_without_duration() {
        let mut parser = ProgressParser::new(None);
        assert_eq!(parser.handle("out_time_us=10000000"), None);
        let snapshot = parser.handle("progress=continue").expect("block completes");
        assert_eq!(snapshot.fraction(), None);
        assert_eq!(snapshot.out_time, 10.0);
    }

    #[test]
    fn progress_parser_ignores_non_progress_lines() {
        let mut parser = ProgressParser::new(Some(10.0));
        assert_eq!(parser.handle("ffmpeg version 7.0"), None);
        assert_eq!(parser.handle(""), None);
        assert_eq!(parser.handle("progress"), None);
    }

    #[test]
    fn only_ffmpeg_gets_progress_injection() {
        assert!(is_ffmpeg("ffmpeg"));
        assert!(is_ffmpeg("/opt/homebrew/bin/ffmpeg"));
        assert!(!is_ffmpeg("sh"));
        assert!(!is_ffmpeg("/usr/bin/ffprobe"));
    }

    fn collect(events: mpsc::Receiver<QueueEvent>) -> Vec<QueueEvent> {
        let mut result = Vec::new();
        while let Ok(event) = events.try_recv() {
            result.push(event);
        }
        result
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("batcher-core-queue-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn successful_process_reports_started_and_finished() {
        let (tx, rx) = mpsc::channel();
        let handle = spawn(
            "task-1",
            vec!["sh".into(), "-c".into(), "echo hello".into()],
            tx,
        );
        handle.join();
        let events = collect(rx);
        assert!(matches!(events.first(), Some(QueueEvent::Started { .. })));
        assert!(matches!(events.last(), Some(QueueEvent::Finished { .. })));
    }

    #[test]
    fn failing_process_reports_failure_with_exit_code() {
        let (tx, rx) = mpsc::channel();
        let handle = spawn(
            "task-2",
            vec!["sh".into(), "-c".into(), "echo boom >&2; exit 2".into()],
            tx,
        );
        handle.join();
        let events = collect(rx);
        assert!(
            matches!(events.last(), Some(QueueEvent::Failed { message, .. }) if message.contains('2'))
        );
    }

    #[test]
    fn stop_kills_a_running_process_and_reports_cancelled() {
        let (tx, rx) = mpsc::channel();
        let handle = spawn(
            "task-3",
            vec!["sh".into(), "-c".into(), "sleep 5".into()],
            tx,
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
        handle.stop();
        handle.join();
        let events = collect(rx);
        assert!(
            events
                .iter()
                .any(|event| matches!(event, QueueEvent::Started { .. }))
        );
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, QueueEvent::Finished { .. }))
        );
        assert!(
            events
                .iter()
                .any(|event| matches!(event, QueueEvent::Cancelled { .. }))
        );
    }

    #[test]
    fn multiple_jobs_run_sequentially_and_report_each_command() {
        let (tx, rx) = mpsc::channel();
        let jobs = vec![
            QueueJob::command(vec!["sh".into(), "-c".into(), "echo first".into()]),
            QueueJob::command(vec!["sh".into(), "-c".into(), "echo second".into()]),
        ];
        let handle = spawn_jobs("multi", jobs, tx);
        handle.join();
        let events = collect(rx);
        let started: Vec<usize> = events
            .iter()
            .filter_map(|event| match event {
                QueueEvent::CommandStarted { index, total, .. } => {
                    assert_eq!(*total, 2);
                    Some(*index)
                }
                _ => None,
            })
            .collect();
        let finished: Vec<usize> = events
            .iter()
            .filter_map(|event| match event {
                QueueEvent::CommandFinished { index, .. } => Some(*index),
                _ => None,
            })
            .collect();
        assert_eq!(started, vec![0, 1]);
        assert_eq!(finished, vec![0, 1]);
        assert!(matches!(events.last(), Some(QueueEvent::Finished { .. })));
    }

    #[test]
    fn output_job_writes_temp_and_commits_after_success() {
        let dir = temp_dir("commit");
        let final_path = dir.join("result").join("out.txt");
        let argv = vec![
            "sh".into(),
            "-c".into(),
            "printf hello > \"$1\"".into(),
            "sh".into(),
            "PLACEHOLDER".into(),
        ];
        let (tx, rx) = mpsc::channel();
        let handle = spawn_jobs(
            "out-ok",
            vec![QueueJob::with_output(
                argv.clone(),
                final_path.clone(),
                false,
            )],
            tx,
        );
        handle.join();
        let events = collect(rx);
        assert!(matches!(events.last(), Some(QueueEvent::Finished { .. })));
        assert_eq!(std::fs::read(&final_path).unwrap(), b"hello");
        let leftovers: Vec<_> = std::fs::read_dir(final_path.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "temp file must be renamed away");
    }

    #[test]
    fn output_job_refuses_overwrite_without_authorization_and_cleans_temp() {
        let dir = temp_dir("exists");
        let final_path = dir.join("out.txt");
        std::fs::write(&final_path, b"old").unwrap();
        let argv = vec![
            "sh".into(),
            "-c".into(),
            "printf new > \"$1\"".into(),
            "sh".into(),
            "PLACEHOLDER".into(),
        ];
        let (tx, rx) = mpsc::channel();
        let handle = spawn_jobs(
            "out-exists",
            vec![QueueJob::with_output(argv, final_path.clone(), false)],
            tx,
        );
        handle.join();
        let events = collect(rx);
        assert!(matches!(
            events.last(),
            Some(QueueEvent::Failed { message, .. }) if message.contains("覆盖授权")
        ));
        assert_eq!(std::fs::read(&final_path).unwrap(), b"old");
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "failed job must clean temp file");
    }

    #[test]
    fn output_job_with_overwrite_flag_replaces_existing() {
        let dir = temp_dir("overwrite");
        let final_path = dir.join("out.txt");
        std::fs::write(&final_path, b"old").unwrap();
        let argv = vec![
            "sh".into(),
            "-c".into(),
            "printf new > \"$1\"".into(),
            "sh".into(),
            "PLACEHOLDER".into(),
        ];
        let (tx, rx) = mpsc::channel();
        let handle = spawn_jobs(
            "out-overwrite",
            vec![QueueJob::with_output(argv, final_path.clone(), true)],
            tx,
        );
        handle.join();
        let events = collect(rx);
        assert!(matches!(events.last(), Some(QueueEvent::Finished { .. })));
        assert_eq!(std::fs::read(&final_path).unwrap(), b"new");
    }

    /// 端到端：真实 ffmpeg 转码，断言收到进度事件并成功提交输出。
    /// 没有 ffmpeg 时跳过，避免在没有工具链的环境里失败。
    #[test]
    fn real_ffmpeg_run_reports_progress_and_commits_output() {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            eprintln!("跳过：未找到 ffmpeg");
            return;
        }
        let dir = temp_dir("real-ffmpeg");
        let input = dir.join("in.mp4");
        let generated = Command::new("ffmpeg")
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x240:rate=25:duration=4",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&input)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("生成测试素材");
        assert!(generated.success(), "生成测试素材失败");

        let info = crate::media::probe(&input).expect("探测测试素材");
        let duration = info.duration.expect("素材应有时长");
        assert!(duration > 0.0);

        let final_path = dir.join("result").join("out.mp4");
        let argv = vec![
            "ffmpeg".into(),
            "-hide_banner".into(),
            "-nostdin".into(),
            "-y".into(),
            "-i".into(),
            input.to_string_lossy().into_owned(),
            "-c:v".into(),
            "libx264".into(),
            "-preset".into(),
            "ultrafast".into(),
            "-pix_fmt".into(),
            "yuv420p".into(),
            "PLACEHOLDER".into(),
        ];
        let (tx, rx) = mpsc::channel();
        let handle = spawn_jobs(
            "real",
            vec![
                QueueJob::with_output(argv, final_path.clone(), true).with_duration(Some(duration)),
            ],
            tx,
        );
        handle.join();
        let events = collect(rx);

        let progress: Vec<&QueueEvent> = events
            .iter()
            .filter(|event| matches!(event, QueueEvent::Progress { .. }))
            .collect();
        assert!(
            !progress.is_empty(),
            "真实 ffmpeg 运行应产生进度事件，实际事件: {events:?}"
        );
        let last_fraction = events.iter().rev().find_map(|event| match event {
            QueueEvent::Progress { fraction, .. } => *fraction,
            _ => None,
        });
        if let Some(fraction) = last_fraction {
            assert!(
                (0.0..=1.0).contains(&fraction),
                "进度比例应在 0..=1，实际 {fraction}"
            );
        }
        assert!(
            matches!(events.last(), Some(QueueEvent::Finished { .. })),
            "任务应以 Finished 结束，实际: {events:?}"
        );
        assert!(final_path.exists(), "输出文件应已提交");
        assert!(std::fs::metadata(&final_path).unwrap().len() > 0);
    }
}
