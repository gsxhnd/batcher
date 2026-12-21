mod options;
mod preset;
mod task;

pub use options::{ExtractOption, SubtitleGroup, VideoBatchOption};
pub use preset::{Preset, PresetList};
pub use task::{Attempt, LogLevel, LogLine, Status, Subtask, Task, now_string};

fn default_true() -> bool {
    true
}
