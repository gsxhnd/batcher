use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::command::{BatchTarget, PlannedJob, main_job};
use crate::media;
use crate::model::VideoBatchOption;

use super::subtitle::{
    SubtitleLookup, SubtitlePattern, resolve_subtitles_for_video, subtitle_lookups,
};

/// 两端共用的主视频规划器。逐个生成命令，方便在同一视频后紧跟逐轨提取任务。
pub struct VideoBatch {
    template: VideoBatchOption,
    patterns: Vec<SubtitlePattern>,
    lookups: HashMap<PathBuf, SubtitleLookup>,
    fixed_subtitles: usize,
    single_file: bool,
}

impl VideoBatch {
    pub fn new(
        template: VideoBatchOption,
        inputs: &[PathBuf],
        patterns: Vec<SubtitlePattern>,
        target: BatchTarget,
    ) -> Self {
        let lookups = if patterns.is_empty() {
            HashMap::new()
        } else {
            subtitle_lookups(inputs)
        };
        Self {
            fixed_subtitles: template.subtitles.len(),
            single_file: target.is_single_file(inputs, &template.output),
            template,
            patterns,
            lookups,
        }
    }

    pub fn plan_video(&mut self, input: &Path, notes: &mut Vec<String>) -> PlannedJob {
        // 手选字幕适用于整批，同名匹配结果只属于当前视频。
        let template = &mut self.template;
        template.subtitles.truncate(self.fixed_subtitles);
        let dir = input.parent().unwrap_or_else(|| Path::new("."));
        if let Some(lookup) = self.lookups.get(dir) {
            let (groups, missing) = resolve_subtitles_for_video(input, &self.patterns, lookup);
            template.subtitles.extend(groups);
            notes.extend(missing);
        }
        let info = template
            .add_fonts
            .then(|| media::probe(input).ok())
            .flatten();
        main_job(
            template,
            input,
            &template.output,
            self.single_file,
            info.as_ref(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::input_paths;
    use crate::model::{Preset, SubtitleGroup};
    use crate::test_support::temp_dir;

    #[test]
    fn fixed_subtitles_persist_but_matches_are_local_to_each_video() {
        let dir = temp_dir("batch-subtitles");
        let inputs = ["a", "a.part", "b", "c", "c.part", "d", "ΟΣ"]
            .map(|stem| dir.join(format!("{stem}.mkv")));
        for name in [
            "a.srt",
            "a.en.srt",
            "a.part.zh.srt",
            "b.en.srt",
            "b.fr.srt",
            "c.part.zh.srt",
            "D.SRT",
            "ΟΣ.srt",
        ] {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        let mut template =
            VideoBatchOption::new(&inputs[0], dir.join("result"), Preset::new("p", "预设"));
        template.add_subtitle = true;
        template.subtitles.push(SubtitleGroup {
            subtitle: dir.join("fixed.ass"),
            font: PathBuf::new(),
            language: "chi".into(),
            title: String::new(),
            default_track: true,
        });
        let pattern = SubtitlePattern {
            suffix: "srt".into(),
            language: "eng".into(),
            title: String::new(),
            default_track: false,
        };
        let mut batch = VideoBatch::new(template, &inputs, vec![pattern], BatchTarget::Directory);
        let mut notes = Vec::new();
        for (video, matched) in inputs.iter().zip([
            Some("a.srt"),
            Some("a.part.zh.srt"),
            None,
            None,
            Some("c.part.zh.srt"),
            Some("D.SRT"),
            Some("ΟΣ.srt"),
        ]) {
            let job = batch.plan_video(video, &mut notes);
            let mut expected = vec![video.clone(), dir.join("fixed.ass")];
            expected.extend(matched.map(|name| dir.join(name)));
            assert_eq!(input_paths(&job.argv).collect::<Vec<_>>(), expected);
        }
        assert_eq!(
            notes,
            [
                "b 的字幕 srt 匹配到多个文件，已跳过",
                "未找到 c.srt，已跳过该字幕"
            ]
        );
    }

    #[test]
    fn dotted_directory_is_distinct_from_a_single_file_target() {
        let inputs = [PathBuf::from("clip.mp4")];
        let output = temp_dir("batch-target").join("output.v1");
        for (target, expected) in [
            (BatchTarget::Auto, output.clone()),
            (BatchTarget::Directory, output.join("clip.mp4")),
        ] {
            let template = VideoBatchOption::new(&inputs[0], &output, Preset::new("p", "预设"));
            let mut batch = VideoBatch::new(template, &inputs, Vec::new(), target);
            assert_eq!(
                batch.plan_video(&inputs[0], &mut Vec::new()).output,
                expected
            );
        }
    }
}
