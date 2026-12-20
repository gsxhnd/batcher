use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sea_orm::{
    ActiveModelTrait, ConnectionTrait, Database, DatabaseConnection, DbErr, EntityTrait, Set,
};
use tokio::runtime::Runtime;

use crate::model::{Preset, PresetList, Task};

pub const DB_FILE: &str = "batcher.db";

/// 默认数据目录：优先 `BATCHER_DATA_DIR`，否则用户目录下的 `.config/batcher`（多平台统一）。
/// 数据库、shell 配置等程序产出文件都放这里。
pub fn default_data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("BATCHER_DATA_DIR") {
        return PathBuf::from(dir);
    }
    home_config_dir()
}

fn home_config_dir() -> PathBuf {
    home::home_dir()
        .map(|home| home.join(".config").join("batcher"))
        .unwrap_or_else(|| PathBuf::from("./.config/batcher"))
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("数据库错误: {0}")]
    Db(#[from] DbErr),
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON 编解码错误: {0}")]
    Json(#[from] serde_json::Error),
    #[error("无法创建异步运行时: {0}")]
    Runtime(String),
}

/// SeaORM 实体：业务对象序列化成 JSON 存在 payload 列，便于 Task/Preset 继续演化。
mod entity {
    use sea_orm::entity::prelude::*;

    pub mod task {
        use super::*;

        #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
        #[sea_orm(table_name = "tasks")]
        pub struct Model {
            #[sea_orm(primary_key, auto_increment = false)]
            pub id: String,
            pub payload: String,
        }

        #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
        pub enum Relation {}

        impl ActiveModelBehavior for ActiveModel {}
    }

    pub mod preset {
        use super::*;

        #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
        #[sea_orm(table_name = "presets")]
        pub struct Model {
            #[sea_orm(primary_key, auto_increment = false)]
            pub id: String,
            pub payload: String,
        }

        #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
        pub enum Relation {}

        impl ActiveModelBehavior for ActiveModel {}
    }

    pub mod meta {
        use super::*;

        #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
        #[sea_orm(table_name = "meta")]
        pub struct Model {
            #[sea_orm(primary_key, auto_increment = false)]
            pub name: String,
            pub value: String,
        }

        #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
        pub enum Relation {}

        impl ActiveModelBehavior for ActiveModel {}
    }
}

use entity::{meta, preset, task};

fn sqlite_url(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let encoded = raw
        .replace('%', "%25")
        .replace('?', "%3F")
        .replace('#', "%23")
        .replace(' ', "%20");
    format!("sqlite://{encoded}?mode=rwc")
}

/// SeaORM（SQLite 驱动）的同步包装层。
///
/// TUI 是同步事件循环，这里用一个专用 tokio runtime 把 SeaORM 的异步 API
/// 阻塞成同步调用；业务代码因此不需要感知 async。
pub struct Store {
    rt: Runtime,
    db: DatabaseConnection,
    path: PathBuf,
    warnings: Mutex<Vec<String>>,
}

impl Store {
    /// 打开指定路径的 SQLite 数据库文件（不存在时自动创建）。
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let absolute = if path.is_absolute() {
            path.clone()
        } else {
            std::env::current_dir()?.join(&path)
        };
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| StoreError::Runtime(e.to_string()))?;
        let db = rt.block_on(async {
            let db = Database::connect(sqlite_url(&absolute)).await?;
            db.execute_unprepared(
                "CREATE TABLE IF NOT EXISTS tasks (
                    id TEXT PRIMARY KEY NOT NULL,
                    payload TEXT NOT NULL
                )",
            )
            .await?;
            db.execute_unprepared(
                "CREATE TABLE IF NOT EXISTS presets (
                    id TEXT PRIMARY KEY NOT NULL,
                    payload TEXT NOT NULL
                )",
            )
            .await?;
            db.execute_unprepared(
                "CREATE TABLE IF NOT EXISTS meta (
                    name TEXT PRIMARY KEY NOT NULL,
                    value TEXT NOT NULL
                )",
            )
            .await?;
            Ok::<_, DbErr>(db)
        })?;
        Ok(Self {
            rt,
            db,
            path,
            warnings: Mutex::new(Vec::new()),
        })
    }

    /// 在指定数据目录下打开 batcher.db；默认目录见 default_data_dir()。
    pub fn open_dir(dir: impl AsRef<Path>) -> Result<Self, StoreError> {
        Self::open(dir.as_ref().join(DB_FILE))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 显式关闭数据库并释放文件锁，之后同一路径可以再次打开。
    pub fn close(&self) -> Result<(), StoreError> {
        self.rt.block_on(async {
            self.db.close_by_ref().await?;
            Ok(())
        })
    }

    /// 打开和读取时记录的问题（损坏记录、旧预设导入失败等），同一提示只记录一次。
    pub fn warnings(&self) -> Vec<String> {
        self.warnings
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    fn add_warning(&self, message: impl Into<String>) {
        let message = message.into();
        if let Ok(mut guard) = self.warnings.lock() {
            if !guard.contains(&message) {
                guard.push(message);
            }
        }
    }

    pub fn save_task(&self, task_data: &Task) -> Result<(), StoreError> {
        let payload = serde_json::to_string(task_data)?;
        let id = task_data.id.clone();
        self.rt.block_on(async {
            match task::Entity::find_by_id(id.clone()).one(&self.db).await? {
                Some(_) => {
                    task::ActiveModel {
                        id: Set(id),
                        payload: Set(payload),
                    }
                    .update(&self.db)
                    .await?;
                }
                None => {
                    task::ActiveModel {
                        id: Set(id),
                        payload: Set(payload),
                    }
                    .insert(&self.db)
                    .await?;
                }
            }
            Ok::<_, DbErr>(())
        })?;
        Ok(())
    }

    pub fn list_tasks(&self) -> Result<Vec<Task>, StoreError> {
        let rows = self
            .rt
            .block_on(async { task::Entity::find().all(&self.db).await })?;
        let mut tasks = Vec::new();
        for row in rows {
            match serde_json::from_str::<Task>(&row.payload) {
                Ok(task) if !task.id.trim().is_empty() => tasks.push(task),
                Ok(_) => self.add_warning("跳过缺少 id 的损坏任务记录"),
                Err(error) => self.add_warning(format!("跳过无法解析的损坏任务记录: {error}")),
            }
        }
        tasks.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(tasks)
    }

    pub fn delete_task(&self, id: &str) -> Result<(), StoreError> {
        self.rt.block_on(async {
            task::Entity::delete_by_id(id.to_string())
                .exec(&self.db)
                .await?;
            Ok::<_, DbErr>(())
        })?;
        Ok(())
    }

    pub fn save_presets(&self, presets: &[Preset]) -> Result<(), StoreError> {
        let payload = serde_json::to_string(&PresetList {
            list: presets.to_vec(),
        })?;
        self.rt.block_on(async {
            match preset::Entity::find_by_id("list".to_string())
                .one(&self.db)
                .await?
            {
                Some(_) => {
                    preset::ActiveModel {
                        id: Set("list".to_string()),
                        payload: Set(payload),
                    }
                    .update(&self.db)
                    .await?;
                }
                None => {
                    preset::ActiveModel {
                        id: Set("list".to_string()),
                        payload: Set(payload),
                    }
                    .insert(&self.db)
                    .await?;
                }
            }
            Ok::<_, DbErr>(())
        })?;
        Ok(())
    }

    fn presets_record(&self) -> Result<Option<Vec<Preset>>, StoreError> {
        let row = self.rt.block_on(async {
            preset::Entity::find_by_id("list".to_string())
                .one(&self.db)
                .await
        })?;
        let Some(row) = row else {
            return Ok(None);
        };
        match serde_json::from_str::<PresetList>(&row.payload) {
            Ok(record) => Ok(Some(record.list)),
            Err(error) => {
                self.add_warning(format!("预设记录无法解析: {error}"));
                Ok(Some(Vec::new()))
            }
        }
    }

    pub fn load_presets(&self) -> Result<Vec<Preset>, StoreError> {
        Ok(self.presets_record()?.unwrap_or_default())
    }

    /// 首次启动时的预设准备：
    /// - 已有预设记录：保持原样（只补写迁移标记）；
    /// - 否则尝试导入 presets/advance_presets.json；
    /// - 旧文件不存在或为空：写入内置预设；
    /// - 旧文件损坏：记录警告并改用内置预设。
    pub fn initialize_presets(&self, data_dir: &Path) -> Result<Vec<Preset>, StoreError> {
        let imported = self.get_meta("presetsImported")?.is_some();
        if let Some(list) = self.presets_record()? {
            if !imported {
                self.set_meta("presetsImported", "1")?;
            }
            return Ok(list);
        }
        let mut list = Vec::new();
        if !imported {
            let path = data_dir.join("presets").join("advance_presets.json");
            match load_legacy_presets(&path) {
                Ok(legacy) => list = legacy,
                Err(error) => {
                    self.add_warning(format!("旧预设文件无法导入，已改用内置预设: {error}"))
                }
            }
        }
        if list.is_empty() {
            list = crate::presets::builtin_presets();
        }
        self.save_presets(&list)?;
        self.set_meta("presetsImported", "1")?;
        Ok(list)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<(), StoreError> {
        let key = key.to_string();
        let value = value.to_string();
        self.rt.block_on(async {
            match meta::Entity::find_by_id(key.clone()).one(&self.db).await? {
                Some(_) => {
                    meta::ActiveModel {
                        name: Set(key),
                        value: Set(value),
                    }
                    .update(&self.db)
                    .await?;
                }
                None => {
                    meta::ActiveModel {
                        name: Set(key),
                        value: Set(value),
                    }
                    .insert(&self.db)
                    .await?;
                }
            }
            Ok::<_, DbErr>(())
        })?;
        Ok(())
    }

    pub fn get_meta(&self, key: &str) -> Result<Option<String>, StoreError> {
        let row = self.rt.block_on(async {
            meta::Entity::find_by_id(key.to_string())
                .one(&self.db)
                .await
        })?;
        Ok(row.map(|record| record.value))
    }
}

pub fn load_legacy_presets(path: &Path) -> Result<Vec<Preset>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("读取旧预设 {}: {error}", path.display())),
    };
    parse_legacy_presets(&text)
}

fn parse_legacy_presets(text: &str) -> Result<Vec<Preset>, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|error| format!("解析旧预设失败: {error}"))?;
    let array = value
        .as_array()
        .ok_or_else(|| "旧预设文件不是 JSON 数组".to_string())?;
    let mut seen = HashSet::new();
    let mut presets = Vec::new();
    for (index, item) in array.iter().enumerate() {
        let (name, args) = match item {
            serde_json::Value::String(args) => (String::new(), args.clone()),
            serde_json::Value::Object(map) => (
                map.get("name")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string(),
                map.get("args")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string(),
            ),
            _ => return Err(format!("第 {} 条旧预设格式无效", index + 1)),
        };
        let args = args.trim().to_string();
        if args.is_empty() || !seen.insert(args.clone()) {
            continue;
        }
        let name = name.trim();
        let mut preset = Preset::new(
            format!("legacy-{}", index + 1),
            if name.is_empty() {
                format!("旧预设 {}", index + 1)
            } else {
                name.to_string()
            },
        );
        preset.description = args.clone();
        apply_legacy_args(&mut preset, &args);
        presets.push(preset);
    }
    Ok(presets)
}

fn apply_legacy_args(preset: &mut Preset, args: &str) {
    let tokens: Vec<&str> = args.split_whitespace().collect();
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index];
        let next = tokens.get(index + 1).copied();
        match token {
            "-c" => {
                if let Some(value) = next {
                    if value == "copy" {
                        preset.codec = "copy".into();
                        preset.audio = "copy".into();
                    }
                    index += 2;
                    continue;
                }
            }
            "-c:v" | "-vcodec" => {
                if let Some(value) = next {
                    preset.codec = value.to_string();
                    index += 2;
                    continue;
                }
            }
            "-preset" => {
                if let Some(value) = next {
                    preset.speed = value.to_string();
                    index += 2;
                    continue;
                }
            }
            "-crf" | "-cq" => {
                if let Some(value) = next {
                    if let Ok(crf) = value.parse() {
                        preset.crf = crf;
                    }
                    index += 2;
                    continue;
                }
            }
            "-c:a" | "-acodec" => {
                if let Some(value) = next {
                    preset.audio = match value {
                        "copy" => "copy".into(),
                        "aac" => "aac192".into(),
                        other => other.to_string(),
                    };
                    index += 2;
                    continue;
                }
            }
            "-an" => preset.audio = "none".into(),
            _ => {}
        }
        index += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{LogLevel, LogLine, Status, Subtask};

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("batcher-core-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_task(id: &str) -> Task {
        let mut task = Task::new(id, "测试任务", "测试队列");
        task.status = Status::Queued;
        task.output = "result/test.mp4".into();
        task.source = "/videos/test.mp4".into();
        task.subtasks = vec![Subtask {
            name: "test.mp4".into(),
            status: Status::Queued,
            progress: 0.0,
            duration: "—".into(),
        }];
        task.command = vec!["ffmpeg".into(), "-i".into(), "/videos/test.mp4".into()];
        task.logs = vec![LogLine {
            time: "12:00:00".into(),
            level: LogLevel::Info,
            text: "已加入队列".into(),
        }];
        task
    }

    #[test]
    fn tasks_round_trip_and_persist_across_reopen() {
        let dir = temp_dir("tasks");
        let path = dir.join(DB_FILE);
        {
            let store = Store::open(&path).unwrap();
            store.save_task(&sample_task("task-1")).unwrap();
            store.save_task(&sample_task("task-2")).unwrap();
            let tasks = store.list_tasks().unwrap();
            assert_eq!(tasks.len(), 2);
            assert_eq!(tasks[0].id, "task-1");
            store.delete_task("task-1").unwrap();
            assert_eq!(store.list_tasks().unwrap().len(), 1);
            store.close().unwrap();
        }
        {
            let store = Store::open(&path).unwrap();
            let tasks = store.list_tasks().unwrap();
            assert_eq!(tasks.len(), 1);
            assert_eq!(tasks[0].id, "task-2");
        }
    }

    #[test]
    fn presets_and_meta_round_trip() {
        let dir = temp_dir("presets");
        let store = Store::open_dir(&dir).unwrap();
        let presets = crate::presets::builtin_presets();
        store.save_presets(&presets).unwrap();
        let loaded = store.load_presets().unwrap();
        assert_eq!(loaded.len(), presets.len());
        assert_eq!(loaded[0].name, "H.264 · 1080p 通用");

        store.set_meta("workspaceDir", "/videos").unwrap();
        assert_eq!(
            store.get_meta("workspaceDir").unwrap().as_deref(),
            Some("/videos")
        );
        assert_eq!(store.get_meta("missing").unwrap(), None);
    }

    #[test]
    fn empty_database_returns_empty_lists() {
        let dir = temp_dir("empty");
        let store = Store::open_dir(&dir).unwrap();
        assert!(store.list_tasks().unwrap().is_empty());
        assert!(store.load_presets().unwrap().is_empty());
    }

    #[test]
    fn default_data_dir_is_dot_config_batcher_under_home() {
        let dir = home_config_dir();
        assert!(
            dir.ends_with(Path::new(".config/batcher")),
            "默认数据目录应为用户目录下的 .config/batcher: {}",
            dir.display()
        );
        if let Some(home) = home::home_dir() {
            assert_eq!(dir, home.join(".config").join("batcher"));
        }
    }

    #[test]
    fn legacy_presets_are_imported_once_and_support_old_formats() {
        let dir = temp_dir("legacy");
        std::fs::create_dir_all(dir.join("presets")).unwrap();
        std::fs::write(
            dir.join("presets").join("advance_presets.json"),
            r#"[{"name":"旧 H.264","args":"-c:v libx264 -preset fast -crf 23 -c:a copy"}, "-c copy"]"#,
        )
        .unwrap();
        {
            let store = Store::open_dir(&dir).unwrap();
            let list = store.initialize_presets(&dir).unwrap();
            assert_eq!(list.len(), 2);
            assert_eq!(list[0].name, "旧 H.264");
            assert_eq!(list[0].codec, "libx264");
            assert_eq!(list[0].speed, "fast");
            assert_eq!(list[0].crf, 23.0);
            assert_eq!(list[1].codec, "copy");
            assert_eq!(
                store.get_meta("presetsImported").unwrap().as_deref(),
                Some("1")
            );
            store.close().unwrap();
        }
        {
            let store = Store::open_dir(&dir).unwrap();
            // 修改列表后再次初始化，不应被旧文件覆盖
            store
                .save_presets(&[Preset::new("custom", "自定义")])
                .unwrap();
            let list = store.initialize_presets(&dir).unwrap();
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].name, "自定义");
            store.close().unwrap();
        }
    }

    #[test]
    fn corrupt_legacy_presets_warn_and_fall_back_to_builtins() {
        let dir = temp_dir("legacy-bad");
        std::fs::create_dir_all(dir.join("presets")).unwrap();
        std::fs::write(
            dir.join("presets").join("advance_presets.json"),
            "{not json",
        )
        .unwrap();
        let store = Store::open_dir(&dir).unwrap();
        let list = store.initialize_presets(&dir).unwrap();
        assert!(list.iter().any(|preset| preset.builtin));
        assert!(
            store
                .warnings()
                .iter()
                .any(|w| w.contains("旧预设文件无法导入"))
        );
        store.close().unwrap();
    }

    #[test]
    fn corrupt_task_records_are_skipped_and_warnings_do_not_grow() {
        let dir = temp_dir("corrupt");
        let store = Store::open_dir(&dir).unwrap();
        store.save_task(&sample_task("good")).unwrap();
        store
            .rt
            .block_on(async {
                task::ActiveModel {
                    id: Set("broken".into()),
                    payload: Set("{broken".into()),
                }
                .insert(&store.db)
                .await?;
                Ok::<_, DbErr>(())
            })
            .unwrap();
        let first = store.list_tasks().unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].id, "good");
        let warning_count = store.warnings().len();
        assert!(warning_count >= 1);
        let _ = store.list_tasks().unwrap();
        let _ = store.list_tasks().unwrap();
        assert_eq!(
            store.warnings().len(),
            warning_count,
            "warnings must be deduplicated"
        );
        store.close().unwrap();
    }
}
