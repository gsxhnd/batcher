use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use cpui::Bitmap;

#[derive(Default)]
pub(super) struct FramePreview {
    worker: Option<Receiver<FrameResult>>,
    result: Option<FrameResult>,
    discard: bool,
}

struct FrameResult {
    path: PathBuf,
    bitmap: Option<Bitmap>,
}

impl FramePreview {
    pub(super) fn ready(&self, path: &Path) -> Option<Option<&Bitmap>> {
        self.result
            .as_ref()
            .filter(|frame| frame.path == path)
            .map(|frame| frame.bitmap.as_ref())
    }

    pub(super) fn is_pending(&self) -> bool {
        self.worker.is_some()
    }

    pub(super) fn invalidate(&mut self) {
        self.result = None;
        self.discard = self.is_pending();
    }

    pub(super) fn request(&mut self, path: &Path, duration: Option<f64>) {
        if self.is_pending() || self.ready(path).is_some() {
            return;
        }
        let path = path.to_path_buf();
        let (tx, rx) = mpsc::channel();
        self.worker = Some(rx);
        std::thread::spawn(move || {
            let seek = duration
                .filter(|value| value.is_finite() && *value > 0.0)
                .map_or(0.0, |seconds| (seconds * 0.1).min(30.0));
            let bitmap = read_frame(&path, seek).or_else(|| {
                if seek > 0.0 {
                    read_frame(&path, 0.0)
                } else {
                    None
                }
            });
            let _ = tx.send(FrameResult { path, bitmap });
        });
    }

    pub(super) fn drain(&mut self) {
        let Some(worker) = &self.worker else { return };
        match worker.try_recv() {
            Ok(result) => {
                if !self.discard {
                    self.result = Some(result);
                }
            }
            Err(TryRecvError::Disconnected) => {}
            Err(TryRecvError::Empty) => return,
        }
        self.worker = None;
        self.discard = false;
    }
}

fn read_frame(path: &Path, seek: f64) -> Option<Bitmap> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-ss", &format!("{seek:.3}"),
            "-threads", "1", "-i"])
        .arg(path)
        // 排除封面流；保持显示比例（包括非方形像素），用深色补边。
        .args(["-map", "0:V:0", "-frames:v", "1", "-filter_threads", "1", "-vf",
            "scale=w='if(gte(dar,16/9),640,max(2,2*trunc(360*dar/2)))':h='if(gte(dar,16/9),max(2,2*trunc(640/dar/2)),360)',setsar=1,pad=640:360:(ow-iw)/2:(oh-ih)/2:color=0x151719",
            "-c:v", "png", "-threads", "1", "-f", "image2pipe", "pipe:1"])
        .stderr(Stdio::null())
        .output().ok()?;
    output
        .status
        .success()
        .then(|| Bitmap::from_png(&output.stdout).ok())
        .flatten()
}
