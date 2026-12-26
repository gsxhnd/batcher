use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use crate::command::input_paths;
use crate::output::OutputCommit;

use super::{ProgressParser, QueueEvent, QueueJob, RunHandle};

pub(super) fn is_ffmpeg(program: &str) -> bool {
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
                input_paths(&job.argv)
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
                    if let (Some(commit), Some(temp)) = (&mut commit, &temp_path)
                        && let Err(error) = commit.commit(temp)
                    {
                        OutputCommit::cleanup(temp);
                        let _ = events.send(QueueEvent::Failed {
                            task_id: worker_id,
                            message: error.to_string(),
                        });
                        return;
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
