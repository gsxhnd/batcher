/// 把秒数格式化成 `HH:MM:SS`（不足一小时时为 `MM:SS`）。
pub fn format_duration(seconds: Option<f64>) -> String {
    let Some(seconds) = seconds.filter(|s| s.is_finite() && *s >= 0.0) else {
        return "—".into();
    };
    format_elapsed(std::time::Duration::from_secs(seconds.round() as u64))
}

/// 舍去不足一秒的部分，显示已运行时长。
pub fn format_elapsed(duration: std::time::Duration) -> String {
    let total = duration.as_secs();
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// 把字节数格式化成 `1.24 GB` / `642 MB` / `4 KB`。
pub fn format_size(bytes: Option<u64>) -> String {
    let Some(bytes) = bytes else {
        return "—".into();
    };
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

/// 把码率格式化成 `24.8 Mbps` / `192 kbps`。
pub fn format_bitrate(bits: Option<u64>) -> String {
    let Some(bits) = bits else {
        return "—".into();
    };
    if bits >= 1_000_000 {
        format!("{:.1} Mbps", bits as f64 / 1_000_000.0)
    } else {
        format!("{} kbps", bits / 1000)
    }
}
