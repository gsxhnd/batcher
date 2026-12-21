use std::path::{Path, PathBuf};

use batcher_core::media::{self, scan_videos};

use super::{Engine, ProbeResult};

impl Engine {
    pub fn rescan_workspace(&mut self) {
        self.files = scan_videos(&self.workspace_dir).unwrap_or_default();
        self.probes.retain(|path, _| self.files.contains(path));
        self.probe_errors
            .retain(|path, _| self.files.contains(path));
    }

    pub fn set_workspace_dir(&mut self, dir: impl Into<PathBuf>) -> bool {
        let dir = dir.into();
        if !dir.is_dir() {
            self.status = format!("目录不存在: {}", dir.display());
            return false;
        }
        self.workspace_dir = dir;
        let _ = self
            .store
            .set_meta("workspaceDir", &self.workspace_dir.to_string_lossy());
        self.probes.clear();
        self.probe_errors.clear();
        self.rescan_workspace();
        true
    }

    /// 命中缓存直接返回；未命中则在后台线程起 ffprobe，结果经 `drain` 回到界面。
    pub fn request_probe(&mut self, path: &Path) {
        if self.probes.contains_key(path)
            || self.probe_errors.contains_key(path)
            || self.probing.iter().any(|p| p == path)
        {
            return;
        }
        let path = path.to_path_buf();
        self.probing.push(path.clone());
        let tx = self.probe_tx.clone();
        std::thread::spawn(move || {
            let info = media::probe(&path).map_err(|error| error.to_string());
            let _ = tx.send(ProbeResult { path, info });
        });
    }

    pub fn is_probing(&self, path: &Path) -> bool {
        self.probing.iter().any(|p| p == path)
    }

    pub(super) fn drain_probes(&mut self) {
        while let Ok(result) = self.probe_rx.try_recv() {
            self.probing.retain(|path| *path != result.path);
            match result.info {
                Ok(info) => {
                    self.probes.insert(result.path, info);
                }
                Err(error) => {
                    self.probe_errors.insert(result.path, error);
                }
            }
        }
    }
}
