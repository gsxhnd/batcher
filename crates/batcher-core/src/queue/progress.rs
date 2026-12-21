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
