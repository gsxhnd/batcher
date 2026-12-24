use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::model::SubtitleGroup;

pub struct SubtitlePattern {
    pub suffix: String,
    pub language: String,
    pub title: String,
    pub default_track: bool,
}

/// 前缀与完整文件名按字符独立转换，避免大小写规则受后续扩展名影响。
fn lowercase(name: &str) -> String {
    name.chars().flat_map(char::to_lowercase).collect()
}

struct FileName {
    original: String,
    lower: String,
}

#[derive(Default)]
pub struct SubtitleLookup {
    names: Vec<FileName>,
    stems: HashSet<String>,
}

impl SubtitleLookup {
    fn read(dir: &Path) -> Self {
        let mut names: Vec<_> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_file())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .map(|original| FileName {
                lower: lowercase(&original),
                original,
            })
            .collect();
        names.sort_unstable_by(|a, b| a.lower.cmp(&b.lower));
        Self {
            names,
            stems: HashSet::new(),
        }
    }

    /// 排序后同一前缀的文件相邻，每个视频只需检查自己的候选文件。
    fn with_prefix(&self, prefix: &str) -> &[FileName] {
        let start = self
            .names
            .partition_point(|name| name.lower.as_str() < prefix);
        let rest = &self.names[start..];
        let count = rest.partition_point(|name| name.lower.starts_with(prefix));
        &rest[..count]
    }

    fn matches_tagged(&self, name: &str, prefix: &str, tail: &str) -> bool {
        let Some(marker) = name
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(tail))
        else {
            return false;
        };
        // 例如存在 a.part.mkv 时，a.part.zh.srt 不能被 a.mkv 选中。
        !marker.is_empty()
            && !marker
                .match_indices('.')
                .map(|(index, _)| index)
                .chain([marker.len()])
                .any(|index| self.stems.contains(&name[..prefix.len() + index]))
    }
}

pub fn subtitle_lookups(inputs: &[PathBuf]) -> HashMap<PathBuf, SubtitleLookup> {
    let mut dirs = HashMap::new();
    for input in inputs {
        let dir = input.parent().unwrap_or_else(|| Path::new("."));
        let lookup = dirs
            .entry(dir.to_path_buf())
            .or_insert_with(|| SubtitleLookup::read(dir));
        if let Some(stem) = input.file_stem() {
            lookup.stems.insert(lowercase(&stem.to_string_lossy()));
        }
    }
    dirs
}

/// 优先使用精确文件名。带标记的候选不能占用更长文件名的视频的字幕。
pub fn resolve_subtitles_for_video(
    video: &Path,
    groups: &[SubtitlePattern],
    lookup: &SubtitleLookup,
) -> (Vec<SubtitleGroup>, Vec<String>) {
    let dir = video.parent().unwrap_or_else(|| Path::new("."));
    let Some(stem) = video.file_stem().map(|stem| stem.to_string_lossy()) else {
        return (Vec::new(), Vec::new());
    };
    let prefix = format!("{}.", lowercase(&stem));
    let names = lookup.with_prefix(&prefix);
    let mut resolved = Vec::new();
    let mut notes = Vec::new();
    for group in groups {
        let suffix = &group.suffix;
        let exact = format!("{stem}.{suffix}");
        let tail = format!(".{suffix}");
        let chosen = if let Some(file) = names.iter().find(|name| name.original == exact) {
            Some(file)
        } else {
            let mut candidates = names.iter().filter(|name| {
                name.original.eq_ignore_ascii_case(&exact)
                    || lookup.matches_tagged(&name.lower, &prefix, &tail)
            });
            let first = candidates.next();
            if candidates.next().is_some() {
                notes.push(format!("{stem} 的字幕 {suffix} 匹配到多个文件，已跳过"));
                continue;
            }
            first
        };
        if let Some(file) = chosen {
            resolved.push(SubtitleGroup {
                subtitle: dir.join(&file.original),
                font: PathBuf::new(),
                language: group.language.clone(),
                default_track: group.default_track,
                title: group.title.clone(),
            });
        } else {
            notes.push(format!("未找到 {exact}，已跳过该字幕"));
        }
    }
    (resolved, notes)
}
