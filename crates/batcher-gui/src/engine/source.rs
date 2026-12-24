use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use batcher_core::media;

/// 勾选文件时只检查这份清单，避免重新扫描把未勾选的文件带进批次。
pub(super) fn task_inputs<'a>(
    source: &Path,
    output: &Path,
    checked: &'a [PathBuf],
) -> Result<Cow<'a, [PathBuf]>, String> {
    if !checked.is_empty() {
        if let Some(missing) = checked.iter().find(|path| !path.is_file()) {
            return Err(format!("勾选的源文件已不存在：{}", missing.display()));
        }
        return Ok(Cow::Borrowed(checked));
    }
    if !source.is_file() && !source.is_dir() {
        return Err(format!("源路径不存在或不是文件/目录：{}", source.display()));
    }
    media::scan_inputs(source, output)
        .map(Cow::Owned)
        .map_err(|error| format!("扫描源目录失败：{error}"))
}

pub(crate) fn expand_home(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        return home_dir().unwrap_or_else(|| PathBuf::from("~"));
    }
    if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
        && let Some(home) = home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(trimmed)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// 输入数量仅供表单预览；提交仍重新检查实际输入与输出冲突。
#[derive(Default)]
pub struct SourceCount {
    request: Option<(String, String)>,
    receiver: Option<Receiver<Option<usize>>>,
    count: Option<usize>,
}

impl SourceCount {
    pub fn update(&mut self, source: &str, output: &str) -> Option<usize> {
        if let Some(receiver) = &self.receiver {
            match receiver.try_recv() {
                Ok(count) => self.count = count,
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => self.count = None,
            }
            self.receiver = None;
        }
        if self
            .request
            .as_ref()
            .is_some_and(|(last_source, last_output)| {
                last_source == source && last_output == output
            })
        {
            return self.count;
        }
        let (source, output) = (source.to_owned(), output.to_owned());
        self.request = Some((source.clone(), output.clone()));
        self.count = None;
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        std::thread::spawn(move || {
            let source = expand_home(&source);
            let output = task_output(&source, &output);
            let count = task_inputs(&source, &output, &[])
                .ok()
                .map(|files| files.len());
            let _ = sender.send(count);
        });
        None
    }

    pub fn is_pending(&self) -> bool {
        self.receiver.is_some()
    }
}

pub(super) fn task_output(source: &Path, output: &str) -> PathBuf {
    let path = if !output.trim().is_empty() {
        expand_home(output)
    } else if source.is_dir() {
        source.join("result")
    } else {
        source
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("result")
    };
    // 目录扫描和实际执行应指向同一个输出目录。
    std::path::absolute(&path).unwrap_or(path)
}

pub(crate) fn extract_output(source: &Path) -> PathBuf {
    let stem = source
        .file_stem()
        .map_or_else(|| "extracted".into(), |part| part.to_string_lossy());
    source
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("result")
        .join(format!("{stem}.mkv"))
}
