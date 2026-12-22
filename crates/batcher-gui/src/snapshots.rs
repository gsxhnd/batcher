//! 离屏截图：把真实数据渲染成 BMP，供人工核对界面排版。
//!
//! 只在测试里编译。用法：
//!
//! ```text
//! cargo test -p batcher-gui snapshots -- --nocapture
//! ```
//!
//! 产物写到 `/tmp/gui-*.bmp`。

use std::path::{Path, PathBuf};
use std::process::Command;

use batcher_core::media;
use batcher_core::model::{LogLevel, LogLine, Status};
use batcher_core::store::Store;
use cpui::{App, Context, Offscreen, Theme, Ui, Window};

use crate::app::{EXTRACT_TASK, NEW_TASK, SHORTCUTS, Shell, empty_subtitle_group};
use crate::engine::{Engine, SubtitleSpec, TaskSource};
use crate::i18n::Lang;
use crate::model::Page;
use crate::settings;
use crate::views::settings::SettingsSection;

/// 用 ffmpeg 生成一个带音轨和字幕轨的小视频。
fn fixture_video(dir: &Path, name: &str, seconds: u32) -> PathBuf {
    let path = dir.join(name);
    let srt = dir.join("sub.srt");
    std::fs::write(
        &srt,
        format!(
            "1\n00:00:00,000 --> 00:00:0{},000\n测试字幕\n\n",
            seconds.min(9)
        ),
    )
    .unwrap();
    let status = Command::new("ffmpeg")
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            &format!("testsrc=size=1280x720:rate=24:duration={seconds}"),
            "-f",
            "lavfi",
            "-i",
            &format!("sine=frequency=440:duration={seconds}"),
            "-i",
            srt.to_str().unwrap(),
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-c:s",
            "mov_text",
            "-shortest",
            path.to_str().unwrap(),
        ])
        .status()
        .expect("ffmpeg 应当可用");
    assert!(status.success(), "生成 {name} 失败");
    path
}

fn write_bmp(path: &Path, width: u32, height: u32, pixels: &[u32]) {
    let row = (width * 3).div_ceil(4) * 4;
    let data_size = row * height;
    let mut out = Vec::with_capacity(54 + data_size as usize);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(54 + data_size).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&data_size.to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for y in (0..height).rev() {
        let mut written = 0;
        for x in 0..width {
            let pixel = pixels[(y * width + x) as usize];
            out.push((pixel & 0xff) as u8);
            out.push(((pixel >> 8) & 0xff) as u8);
            out.push(((pixel >> 16) & 0xff) as u8);
            written += 3;
        }
        while written < row {
            out.push(0);
            written += 1;
        }
    }
    std::fs::write(path, out).unwrap();
}

/// 渲染一帧并写成 BMP。
fn render(shell: &mut Shell, theme: Theme, name: &str) {
    render_at_size(shell, theme, name, 1180.0, 760.0);
}

fn render_at_size(shell: &mut Shell, theme: Theme, name: &str, width: f32, height: f32) {
    let mut target = Offscreen::new(width, height, 2.0).expect("离屏渲染目标");
    let mut ctx = Context::new(theme);
    ctx.frame(&mut target, shell);
    let snapshot = target.snapshot();
    let path = std::env::temp_dir().join(format!("gui-{name}.bmp"));
    write_bmp(&path, snapshot.width, snapshot.height, &snapshot.pixels);
    println!(
        "wrote {} ({}x{})",
        path.display(),
        snapshot.width,
        snapshot.height
    );
}

/// 带一个已打开弹窗的外壳。`App` 要求 `'static`，所以这里持有所有权。
struct WithDialog {
    shell: Shell,
    key: &'static str,
}

impl App for WithDialog {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.open_dialog(self.key);
        self.shell.ui(ui);
    }

    fn close_requested(&mut self, window: Window) -> bool {
        self.shell.close_requested(window)
    }
}

fn render_dialog(shell: Shell, theme: Theme, key: &'static str, name: &str) {
    render_dialog_sized(shell, theme, key, name, 760.0);
}

/// 表单很长时用更高的窗口渲染，才能在一张图里看全所有分区。
fn render_dialog_sized(shell: Shell, theme: Theme, key: &'static str, name: &str, height: f32) {
    let mut target = Offscreen::new(1180.0, height, 2.0).expect("离屏渲染目标");
    let mut ctx = Context::new(theme);
    let mut app = WithDialog { shell, key };
    // 弹窗状态在帧末生效，滑入动画要跑完才会停在最终位置。
    for _ in 0..40 {
        ctx.frame(&mut target, &mut app);
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
    let snapshot = target.snapshot();
    let path = std::env::temp_dir().join(format!("gui-{name}.bmp"));
    write_bmp(&path, snapshot.width, snapshot.height, &snapshot.pixels);
    println!(
        "wrote {} ({}x{})",
        path.display(),
        snapshot.width,
        snapshot.height
    );
}

fn build_shell() -> Shell {
    build_shell_with(true)
}

fn build_shell_with(with_tasks: bool) -> Shell {
    let root = std::env::temp_dir().join(format!("batcher-gui-snap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let data = root.join("data");
    let workspace = root.join("workspace");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::create_dir_all(workspace.join("result")).unwrap();

    // 不读用户自己的 shell 配置。
    unsafe {
        std::env::set_var("BATCHER_SHELL_CONFIG", root.join("shell.conf"));
    }

    fixture_video(&workspace, "ep01.mp4", 3);
    fixture_video(&workspace, "ep02.mp4", 4);
    fixture_video(&workspace, "ep03.mp4", 5);
    // 一个产物文件，用来验证「产物」标记。
    std::fs::copy(
        workspace.join("ep01.mp4"),
        workspace.join("result/ep01-out.mp4"),
    )
    .unwrap();

    let store = Store::open_dir(&data).unwrap();
    let mut engine = Engine::new(store);
    assert!(engine.set_workspace_dir(&workspace));

    if !with_tasks {
        let files = engine.files.clone();
        for path in files {
            if let Ok(info) = media::probe(&path) {
                engine.probes.insert(path, info);
            }
        }
        return Shell::new(engine);
    }

    let subtitle = SubtitleSpec {
        same_name: false,
        suffix: String::new(),
        file: workspace.join("sub.srt"),
        language: "zho".into(),
        title: "简体中文".into(),
        default_track: true,
    };
    let first = engine
        .create_task(
            TaskSource::Path(workspace.to_str().unwrap()),
            workspace.join("result").to_str().unwrap(),
            "电影批处理",
            0,
            true,
            vec![subtitle],
            false,
            Vec::new(),
            false,
        )
        .unwrap();
    engine
        .create_task(
            TaskSource::Path(workspace.join("ep02.mp4").to_str().unwrap()),
            workspace.join("result").to_str().unwrap(),
            "纪录片",
            1,
            false,
            Vec::new(),
            false,
            Vec::new(),
            false,
        )
        .unwrap();

    // 伪造一个「执行到一半」的状态，让截图里能看到进度、速度和日志。
    if let Some(task) = engine.tasks.iter_mut().find(|task| task.id == first) {
        task.status = Status::Running;
        task.speed = "3.42x".into();
        task.elapsed = "00:12:41".into();
        for (index, sub) in task.subtasks.iter_mut().enumerate() {
            match index {
                0 => {
                    sub.status = Status::Done;
                    sub.progress = 1.0;
                    sub.duration = "00:03:12".into();
                }
                1 => {
                    sub.status = Status::Running;
                    sub.progress = 0.62;
                    sub.duration = "00:02:18".into();
                }
                _ => {}
            }
        }
        task.logs = vec![
            LogLine {
                time: "12:41:02".into(),
                level: LogLevel::Command,
                text: "ffmpeg -hide_banner -i ep02.mp4 -map 0:v:0 -c:v libx265 …".into(),
            },
            LogLine {
                time: "12:41:03".into(),
                level: LogLevel::Info,
                text: "开始执行子任务 2/3".into(),
            },
            LogLine {
                time: "12:42:19".into(),
                level: LogLevel::Ok,
                text: "ep01.mp4 已提交输出".into(),
            },
            LogLine {
                time: "12:43:51".into(),
                level: LogLevel::Warn,
                text: "字幕轨没有语言标签，按原顺序封装".into(),
            },
        ];
    }
    // 第二个任务标成失败，验证失败态的呈现。
    if let Some(task) = engine.tasks.get_mut(1) {
        task.status = Status::Failed;
        task.speed = "—".into();
        task.elapsed = "00:01:02".into();
        if let Some(sub) = task.subtasks.first_mut() {
            sub.status = Status::Failed;
            sub.progress = 0.31;
        }
        task.logs.push(LogLine {
            time: "12:44:10".into(),
            level: LogLevel::Error,
            text: "ffmpeg 退出码 1：输出目录不可写".into(),
        });
    }

    // 探测缓存直接填好，截图里就能看到流清单。
    let files = engine.files.clone();
    for path in files {
        if let Ok(info) = media::probe(&path) {
            engine.probes.insert(path, info);
        }
    }

    Shell::new(engine)
}

#[test]
fn snapshots_render_every_page() {
    let mut shell = build_shell();
    let (light, dark) = settings::themes(&shell.settings);

    shell.page = Page::Queue;
    shell.detail_tab = 0;
    render(&mut shell, dark, "queue-subtasks-dark");

    shell.detail_tab = 1;
    render(&mut shell, dark, "queue-command-dark");

    shell.detail_tab = 2;
    render(&mut shell, dark, "queue-logs-dark");

    shell.detail_tab = 0;
    render(&mut shell, light, "queue-light");
    shell.selected_task = 1;
    shell.detail_tab = 2;
    render(&mut shell, dark, "queue-failed-dark");
    shell.selected_task = 0;
    shell.detail_tab = 0;

    shell.page = Page::Workspace;
    let preview_file = shell.files[0].path.clone();
    shell.ws_cursor = Some(0);
    shell
        .files
        .iter_mut()
        .take(2)
        .for_each(|file| file.selected = true);
    shell.engine.request_preview(&preview_file);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while shell.engine.preview(&preview_file).is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
        shell.engine.drain();
    }
    assert!(matches!(shell.engine.preview(&preview_file), Some(Some(_))));
    render(&mut shell, dark, "workspace-dark");
    render(&mut shell, light, "workspace-light");

    shell.page = Page::Presets;
    render(&mut shell, dark, "presets-dark");

    shell.page = Page::Settings;
    render(&mut shell, dark, "settings-dark");

    // 主题画廊：切换预设后重新生成主题，核对整套配色与选中态。
    shell.settings.theme_preset = 1;
    let (_, ocean_dark) = settings::themes(&shell.settings);
    render(&mut shell, ocean_dark, "settings-theme-ocean-dark");
    shell.page = Page::Queue;
    render(&mut shell, ocean_dark, "queue-theme-ocean-dark");
    shell.page = Page::Settings;
    shell.settings.theme_preset = 6;
    let (bamboo_light, _) = settings::themes(&shell.settings);
    render(&mut shell, bamboo_light, "settings-theme-bamboo-light");
    shell.settings.theme_preset = 0;
    shell.settings.lang = Lang::En;
    render_at_size(&mut shell, light, "settings-light-en-min", 1000.0, 640.0);
    shell.settings_section = SettingsSection::Workflow;
    render_at_size(&mut shell, light, "settings-workflow-en-min", 1000.0, 640.0);
    shell.page = Page::Queue;
    render_at_size(&mut shell, dark, "queue-dark-en-min", 1000.0, 640.0);
    shell.page = Page::Workspace;
    shell.settings.show_products = false;
    render_at_size(
        &mut shell,
        light,
        "workspace-light-no-outputs",
        1000.0,
        640.0,
    );
    shell.settings.font_size = 20;
    let (_, large_type) = settings::themes(&shell.settings);
    render_at_size(
        &mut shell,
        large_type,
        "workspace-large-type",
        1000.0,
        640.0,
    );
    shell.page = Page::Queue;
    render_at_size(&mut shell, large_type, "queue-large-type", 1000.0, 640.0);
    shell.settings.font_size = 13;
    shell.settings.lang = Lang::Zh;

    shell.page = Page::Queue;
    shell.detail_tab = 0;
    let mut empty = build_shell_with(false);
    empty.page = Page::Queue;
    render(&mut empty, dark, "empty-queue-dark");
    empty.page = Page::Workspace;
    render(&mut empty, dark, "empty-workspace-dark");

    shell.draft.checked_files = shell
        .files
        .iter()
        .filter(|file| file.selected)
        .map(|file| file.path.clone())
        .collect();
    render_dialog(shell, dark, NEW_TASK, "new-task-dark");
    let mut extract = build_shell();
    extract.extract.source = extract.files[0].path.to_string_lossy().into_owned();
    render_dialog(extract, dark, EXTRACT_TASK, "extract-dark");
    render_dialog(build_shell(), dark, SHORTCUTS, "shortcuts-dark");

    // 新建任务表单：展开字幕与字体，核对多条字幕流和字体清单的排版。
    let mut form = build_shell_with(false);
    let workspace = form.engine.workspace_dir.clone();
    let fonts = workspace.join("fonts");
    std::fs::create_dir_all(&fonts).unwrap();
    for name in [
        "SourceHanSansSC-Regular.otf",
        "SourceHanSansTC-Regular.otf",
        "NotoSans-Regular.ttf",
    ] {
        std::fs::write(fonts.join(name), b"font").unwrap();
    }
    form.draft.source = workspace.to_string_lossy().into_owned();
    form.draft.output = workspace.join("result").to_string_lossy().into_owned();
    form.draft.add_subtitle = true;
    let mut group = empty_subtitle_group();
    group.suffix = "zh.srt".into();
    group.default = true;
    let mut traditional = empty_subtitle_group();
    traditional.language = 1;
    traditional.suffix = "zh-Hant.srt".into();
    form.draft.groups = vec![group, traditional];
    form.draft.add_fonts = true;
    form.draft.fonts_dir = fonts.to_string_lossy().into_owned();
    render_dialog_sized(
        form,
        dark,
        NEW_TASK,
        "new-task-subtitles-fonts-dark",
        1500.0,
    );
}
