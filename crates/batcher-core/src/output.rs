use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, thiserror::Error)]
pub enum OutputError {
    #[error("输出文件已存在，需要覆盖授权: {0}")]
    Exists(PathBuf),
    #[error("临时输出文件不存在: {0}")]
    MissingTemp(PathBuf),
    #[error("输出提交失败: {0}")]
    Io(#[from] std::io::Error),
}

static SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// 输出提交器：ffmpeg 先写同目录临时文件，成功后再原子提交到最终路径。
/// 默认禁止覆盖；覆盖授权只对下一次提交生效（单次 attempt）。
pub struct OutputCommit {
    final_path: PathBuf,
    overwrite: bool,
    authorized: bool,
}

impl OutputCommit {
    pub fn new(final_path: impl Into<PathBuf>, overwrite: bool) -> Self {
        Self {
            final_path: final_path.into(),
            overwrite,
            authorized: false,
        }
    }

    pub fn final_path(&self) -> &Path {
        &self.final_path
    }

    /// 允许本次 attempt 覆盖已有输出；提交后自动失效。
    pub fn authorize_overwrite(&mut self) {
        self.authorized = true;
    }

    /// 输出目录只在真正执行时才创建。
    pub fn prepare_parent(&self) -> Result<(), OutputError> {
        if let Some(parent) = self.final_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        Ok(())
    }

    /// 同目录临时文件名，避免跨文件系统 rename 失败。
    ///
    /// 临时名必须保留最终输出的扩展名：ffmpeg 靠扩展名推断封装格式，
    /// 以 `.tmp` 结尾会让真实转码直接失败。
    pub fn temp_path(&self) -> PathBuf {
        let parent = self
            .final_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let stem = self
            .final_path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "output".into());
        let extension = self
            .final_path
            .extension()
            .map(|e| e.to_string_lossy().into_owned());
        let seq = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let name = match extension {
            Some(extension) => format!(".batcher-{stem}-{}-{seq}.{extension}", std::process::id()),
            None => format!(".batcher-{stem}-{}-{seq}.tmp", std::process::id()),
        };
        parent.join(name)
    }

    /// 把临时文件提交为最终输出。
    pub fn commit(&mut self, temp: &Path) -> Result<(), OutputError> {
        if !temp.exists() {
            return Err(OutputError::MissingTemp(temp.to_path_buf()));
        }
        if self.final_path.exists() && !self.overwrite && !self.authorized {
            return Err(OutputError::Exists(self.final_path.clone()));
        }
        self.prepare_parent()?;
        if self.final_path.exists() {
            std::fs::remove_file(&self.final_path)?;
        }
        std::fs::rename(temp, &self.final_path)?;
        self.authorized = false;
        Ok(())
    }

    pub fn cleanup(temp: &Path) {
        let _ = std::fs::remove_file(temp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("batcher-core-output-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn writes_temp_then_commits_to_final() {
        let dir = temp_dir("commit");
        let final_path = dir.join("out.mp4");
        let mut commit = OutputCommit::new(&final_path, false);
        commit.prepare_parent().unwrap();
        let temp = commit.temp_path();
        std::fs::write(&temp, b"video").unwrap();
        commit.commit(&temp).unwrap();
        assert_eq!(std::fs::read(&final_path).unwrap(), b"video");
        assert!(!temp.exists());
    }

    #[test]
    fn refuses_overwrite_without_authorization() {
        let dir = temp_dir("exists");
        let final_path = dir.join("out.mp4");
        std::fs::write(&final_path, b"old").unwrap();
        let mut commit = OutputCommit::new(&final_path, false);
        let temp = commit.temp_path();
        std::fs::write(&temp, b"new").unwrap();
        assert!(matches!(commit.commit(&temp), Err(OutputError::Exists(_))));
        assert_eq!(std::fs::read(&final_path).unwrap(), b"old");
        assert!(temp.exists(), "failed commit keeps temp for cleanup");
    }

    #[test]
    fn overwrite_authorization_is_single_attempt() {
        let dir = temp_dir("auth");
        let final_path = dir.join("out.mp4");
        std::fs::write(&final_path, b"old").unwrap();
        let mut commit = OutputCommit::new(&final_path, false);
        commit.authorize_overwrite();
        let temp = commit.temp_path();
        std::fs::write(&temp, b"new").unwrap();
        commit.commit(&temp).unwrap();
        assert_eq!(std::fs::read(&final_path).unwrap(), b"new");

        let temp2 = commit.temp_path();
        std::fs::write(&temp2, b"another").unwrap();
        assert!(matches!(commit.commit(&temp2), Err(OutputError::Exists(_))));
        assert_eq!(std::fs::read(&final_path).unwrap(), b"new");
    }

    #[test]
    fn overwrite_flag_allows_commit() {
        let dir = temp_dir("flag");
        let final_path = dir.join("out.mp4");
        std::fs::write(&final_path, b"old").unwrap();
        let mut commit = OutputCommit::new(&final_path, true);
        let temp = commit.temp_path();
        std::fs::write(&temp, b"new").unwrap();
        commit.commit(&temp).unwrap();
        assert_eq!(std::fs::read(&final_path).unwrap(), b"new");
    }

    /// ffmpeg 靠扩展名推断封装格式，临时名必须保留最终输出的扩展名。
    #[test]
    fn temp_path_keeps_the_final_extension() {
        let dir = temp_dir("ext");
        let commit = OutputCommit::new(dir.join("out.mp4"), false);
        let temp = commit.temp_path();
        assert_eq!(temp.extension().and_then(|e| e.to_str()), Some("mp4"));
        assert_eq!(temp.parent(), Some(dir.as_path()));

        let no_ext = OutputCommit::new(dir.join("output"), false);
        assert_eq!(
            no_ext.temp_path().extension().and_then(|e| e.to_str()),
            Some("tmp")
        );
    }
}
