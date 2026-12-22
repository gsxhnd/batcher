use std::path::{Path, PathBuf};

use batcher_core::media::{self, scan_dir};

use super::{Engine, ProbeResult};

impl Engine {
    /// 回到工作区根目录：清空目录缓存，只读取根目录的一层内容。
    pub fn rescan_workspace(&mut self) {
        self.files.clear();
        self.workspace_dirs.clear();
        self.probe_generation = self.probe_generation.wrapping_add(1);
        let root = self.workspace_dir.clone();
        self.load_workspace_dir(&root);
        self.probes.clear();
        self.probe_errors.clear();
        self.frame_preview.invalidate();
    }

    /// 读取一个目录的直接子项；重复调用已加载目录不会再次访问磁盘。
    pub fn load_workspace_dir(&mut self, dir: &Path) -> bool {
        if self.workspace_dirs.contains_key(dir) {
            return false;
        }
        let listing = scan_dir(dir).unwrap_or_default();
        self.files.extend(listing.files.iter().cloned());
        self.files.sort();
        self.files.dedup();
        self.workspace_dirs.insert(dir.to_path_buf(), listing);
        true
    }

    /// 删除工作区里的单个文件，并清掉探测缓存后刷新它所在目录。
    pub fn delete_workspace_file(&mut self, path: &Path) -> Result<(), String> {
        if !path.is_file() {
            return Err(format!("文件不存在：{}", path.display()));
        }
        std::fs::remove_file(path).map_err(|error| format!("删除文件失败：{error}"))?;
        self.probes.remove(path);
        self.probe_generation = self.probe_generation.wrapping_add(1);
        self.frame_preview.invalidate();
        self.probe_errors.remove(path);
        self.files.retain(|loaded| loaded != path);
        if let Some(parent) = path.parent()
            && self.workspace_dirs.contains_key(parent)
        {
            self.workspace_dirs.remove(parent);
            self.load_workspace_dir(parent);
        }
        Ok(())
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
        if self.probing.len() >= 4
            || self.probes.contains_key(path)
            || self.probe_errors.contains_key(path)
            || self.probing.iter().any(|p| p == path)
        {
            return;
        }
        let path = path.to_path_buf();
        self.probing.push(path.clone());
        let tx = self.probe_tx.clone();
        let generation = self.probe_generation;
        std::thread::spawn(move || {
            let info = media::probe(&path).map_err(|error| error.to_string());
            let _ = tx.send(ProbeResult {
                path,
                info,
                generation,
            });
        });
    }

    pub fn request_preview(&mut self, path: &Path) {
        if let Some(info) = self.probes.get(path) {
            self.frame_preview.request(path, info.duration);
        }
    }

    pub fn preview(&self, path: &Path) -> Option<Option<&cpui::Bitmap>> {
        self.frame_preview.ready(path)
    }

    pub(super) fn drain_probes(&mut self) {
        self.frame_preview.drain();
        while let Ok(result) = self.probe_rx.try_recv() {
            self.probing.retain(|path| *path != result.path);
            // 文件可能在探测期间被删除或换目录，结果直接丢掉。
            if result.generation != self.probe_generation || !self.files.contains(&result.path) {
                continue;
            }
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
