use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sea_orm::{
    ConnectionTrait, Database, DatabaseConnection, DbBackend, DbErr, Statement, TransactionTrait,
    Value,
};
use tokio::runtime::Runtime;

use crate::model::{Preset, Task};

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

mod legacy;
mod migrate;
mod rows;
mod schema;

pub use legacy::load_legacy_presets;

fn sqlite_url(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let encoded = raw
        .replace('%', "%25")
        .replace('?', "%3F")
        .replace('#', "%23")
        .replace(' ', "%20");
    format!("sqlite://{encoded}?mode=rwc")
}

/// 打开数据库时执行的连接级设置。
///
/// `foreign_keys` 让删除任务时级联清掉子表；WAL 让频繁保存进度时不阻塞读取。
const PRAGMAS: &[&str] = &[
    "PRAGMA foreign_keys = ON",
    "PRAGMA journal_mode = WAL",
    "PRAGMA synchronous = NORMAL",
    "PRAGMA busy_timeout = 5000",
];

/// SeaORM（SQLite 驱动）的同步包装层。
///
/// TUI 是同步事件循环，这里用一个专用 tokio runtime 把 SeaORM 的异步 API
/// 阻塞成同步调用；业务代码因此不需要感知 async。
///
/// 表结构见 `schema`：任务、子任务、尝试、日志、预设各一张表，
/// 旧 KV 库在打开时由 `migrate` 自动搬迁。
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
        let (db, warnings) = rt.block_on(async {
            let db = Database::connect(sqlite_url(&absolute)).await?;
            for pragma in PRAGMAS {
                db.execute_unprepared(pragma).await?;
            }
            let warnings = migrate::prepare(&db).await?;
            Ok::<_, DbErr>((db, warnings))
        })?;
        Ok(Self {
            rt,
            db,
            path,
            warnings: Mutex::new(warnings),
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
            rows::push_warning(&mut guard, message);
        }
    }

    fn merge_warnings(&self, found: Vec<String>) {
        for message in found {
            self.add_warning(message);
        }
    }

    pub fn save_task(&self, task_data: &Task) -> Result<(), StoreError> {
        self.rt.block_on(async {
            let tx = self.db.begin().await?;
            rows::write_task(&tx, task_data).await?;
            tx.commit().await?;
            Ok::<(), DbErr>(())
        })?;
        Ok(())
    }

    pub fn list_tasks(&self) -> Result<Vec<Task>, StoreError> {
        let (tasks, warnings) = self.rt.block_on(async {
            let mut warnings = Vec::new();
            let tasks = rows::read_tasks(&self.db, &mut warnings).await?;
            Ok::<_, DbErr>((tasks, warnings))
        })?;
        self.merge_warnings(warnings);
        Ok(tasks)
    }

    pub fn delete_task(&self, id: &str) -> Result<(), StoreError> {
        self.rt.block_on(async {
            self.db
                .execute_raw(Statement::from_sql_and_values(
                    DbBackend::Sqlite,
                    "DELETE FROM tasks WHERE id = ?",
                    [Value::from(id.to_string())],
                ))
                .await?;
            Ok::<(), DbErr>(())
        })?;
        Ok(())
    }

    pub fn save_presets(&self, presets: &[Preset]) -> Result<(), StoreError> {
        self.rt.block_on(async {
            let tx = self.db.begin().await?;
            rows::write_presets(&tx, presets).await?;
            Self::set_meta_on(&tx, "presetsSaved", "1").await?;
            tx.commit().await?;
            Ok::<(), DbErr>(())
        })?;
        Ok(())
    }

    pub fn load_presets(&self) -> Result<Vec<Preset>, StoreError> {
        let presets = self.rt.block_on(rows::read_presets(&self.db))?;
        Ok(presets)
    }

    /// 首次启动时的预设准备：
    /// - 库里已经有预设记录（包括用户主动清空）：保持原样；
    /// - 否则尝试导入 presets/advance_presets.json；
    /// - 旧文件不存在或为空：写入内置预设；
    /// - 旧文件损坏：记录警告并改用内置预设。
    pub fn initialize_presets(&self, data_dir: &Path) -> Result<Vec<Preset>, StoreError> {
        let imported = self.get_meta("presetsImported")?.is_some();
        if self.get_meta("presetsSaved")?.is_some() {
            let list = self.load_presets()?;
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
        self.rt.block_on(Self::set_meta_on(&self.db, key, value))?;
        Ok(())
    }

    async fn set_meta_on<C: ConnectionTrait>(db: &C, key: &str, value: &str) -> Result<(), DbErr> {
        db.execute_raw(Statement::from_sql_and_values(
            DbBackend::Sqlite,
            "INSERT INTO meta (name, value) VALUES (?, ?)
             ON CONFLICT(name) DO UPDATE SET value = excluded.value",
            [Value::from(key.to_string()), Value::from(value.to_string())],
        ))
        .await?;
        Ok(())
    }

    pub fn get_meta(&self, key: &str) -> Result<Option<String>, StoreError> {
        let row = self.rt.block_on(async {
            self.db
                .query_one_raw(Statement::from_sql_and_values(
                    DbBackend::Sqlite,
                    "SELECT value FROM meta WHERE name = ?",
                    [Value::from(key.to_string())],
                ))
                .await
        })?;
        Ok(row
            .map(|row| row.try_get::<String>("", "value"))
            .transpose()?)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Attempt, LogLevel, LogLine, PresetList, Status, Subtask};
    use crate::test_support::temp_dir;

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
        task.commands = vec![task.command.clone()];
        task.outputs = vec!["result/test.mp4".into()];
        task.logs = vec![LogLine {
            time: "12:00:00".into(),
            level: LogLevel::Info,
            text: "已加入队列".into(),
        }];
        task
    }

    /// 用旧的 KV 结构（id + payload）造一个库，用来验证迁移。
    fn legacy_database(path: &Path, tasks: &[(&str, &str)], presets: Option<&str>) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let db = Database::connect(sqlite_url(path)).await.unwrap();
            db.execute_unprepared(
                "CREATE TABLE tasks (id TEXT PRIMARY KEY NOT NULL, payload TEXT NOT NULL)",
            )
            .await
            .unwrap();
            db.execute_unprepared(
                "CREATE TABLE presets (id TEXT PRIMARY KEY NOT NULL, payload TEXT NOT NULL)",
            )
            .await
            .unwrap();
            db.execute_unprepared(
                "CREATE TABLE meta (name TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL)",
            )
            .await
            .unwrap();
            for (id, payload) in tasks {
                db.execute_raw(Statement::from_sql_and_values(
                    DbBackend::Sqlite,
                    "INSERT INTO tasks (id, payload) VALUES (?, ?)",
                    [
                        Value::from((*id).to_string()),
                        Value::from((*payload).to_string()),
                    ],
                ))
                .await
                .unwrap();
            }
            if let Some(payload) = presets {
                db.execute_raw(Statement::from_sql_and_values(
                    DbBackend::Sqlite,
                    "INSERT INTO presets (id, payload) VALUES (?, ?)",
                    [
                        Value::from("list".to_string()),
                        Value::from(payload.to_string()),
                    ],
                ))
                .await
                .unwrap();
            }
            db.close_by_ref().await.unwrap();
        });
    }

    fn table_names(store: &Store) -> Vec<String> {
        store.rt.block_on(async {
            let rows = store
                .db
                .query_all_raw(Statement::from_string(
                    DbBackend::Sqlite,
                    "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name",
                ))
                .await
                .unwrap();
            rows.into_iter()
                .map(|row| row.try_get::<String>("", "name").unwrap())
                .collect()
        })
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
            assert_eq!(tasks[0], sample_task("task-2"));
        }
    }

    #[test]
    fn subtasks_attempts_and_logs_round_trip() {
        let dir = temp_dir("children");
        let store = Store::open_dir(&dir).unwrap();
        let mut task = sample_task("task-children");
        task.subtasks.push(Subtask {
            name: "second.mkv".into(),
            status: Status::Failed,
            progress: 0.42,
            duration: "00:12".into(),
        });
        task.commands
            .push(vec!["ffmpeg".into(), "second.mkv".into()]);
        task.outputs.push("result/second.mkv".into());
        task.attempts = vec![
            vec![Attempt {
                status: Status::Failed,
                duration: "00:03".into(),
                logs: vec![LogLine {
                    time: "12:00:01".into(),
                    level: LogLevel::Error,
                    text: "ffmpeg 退出码 1".into(),
                }],
            }],
            Vec::new(),
        ];
        task.task_form = Some(serde_json::json!({"draft": {"convert": true}}));
        store.save_task(&task).unwrap();

        let loaded = store.list_tasks().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].attempts[0], task.attempts[0]);
        assert_eq!(loaded[0].attempts[0][0].logs[0].text, "ffmpeg 退出码 1");
        // 末尾的空尝试列表不写库，读回来等于没有记录。
        assert_eq!(loaded[0].attempts.len(), 1);
        let mut expected = task.clone();
        expected.attempts.truncate(1);
        assert_eq!(loaded[0], expected);

        store.delete_task("task-children").unwrap();
        let left = store.rt.block_on(async {
            let rows = store
                .db
                .query_all_raw(Statement::from_string(
                    DbBackend::Sqlite,
                    "SELECT (SELECT COUNT(*) FROM task_jobs) AS jobs,
                            (SELECT COUNT(*) FROM task_attempts) AS attempts,
                            (SELECT COUNT(*) FROM task_logs) AS logs",
                ))
                .await
                .unwrap();
            let row = rows.into_iter().next().unwrap();
            (
                row.try_get::<i64>("", "jobs").unwrap(),
                row.try_get::<i64>("", "attempts").unwrap(),
                row.try_get::<i64>("", "logs").unwrap(),
            )
        });
        assert_eq!(left, (0, 0, 0), "删除任务应级联清掉子表");
        store.close().unwrap();
    }

    #[test]
    fn large_task_keeps_order_and_rolls_back_on_a_late_log_error() {
        let store = Store::open_dir(temp_dir("batch-save")).unwrap();
        let mut task = sample_task("many");
        for i in 1..230 {
            let name = format!("电影 '{i}'.mkv");
            task.subtasks.push(Subtask {
                name: name.clone(),
                ..task.subtasks[0].clone()
            });
            task.commands.push(vec!["ffmpeg".into(), "-i".into(), name]);
            task.outputs.push(format!("result/{i}.mkv"));
        }
        for i in 1..500 {
            task.push_log(LogLevel::Info, format!("进度 {i}：'?,()'"));
        }
        task.attempts = vec![
            Vec::new(),
            vec![Attempt {
                status: Status::Failed,
                duration: "00:03".into(),
                logs: task.logs.clone(),
            }],
        ];
        store.save_task(&task).unwrap();
        let saved = store.list_tasks().unwrap();
        assert_eq!(saved, [task.clone()]);

        // 强制最后一批日志写入失败，主表和先写入的子表都必须回滚。
        store
            .rt
            .block_on(store.db.execute_unprepared(
                "CREATE TRIGGER fail_log BEFORE INSERT ON task_logs
             WHEN NEW.scope = -1 AND NEW.position = 499
             BEGIN SELECT RAISE(ABORT, '测试回滚'); END",
            ))
            .unwrap();
        task.title = "不应写入的新标题".into();
        task.remove_subtask(0);
        assert!(store.save_task(&task).is_err());
        assert_eq!(store.list_tasks().unwrap(), saved);
    }

    #[test]
    fn presets_and_meta_round_trip() {
        let dir = temp_dir("presets");
        let store = Store::open_dir(&dir).unwrap();
        let presets = crate::presets::builtin_presets();
        store.save_presets(&presets).unwrap();
        let loaded = store.load_presets().unwrap();
        assert_eq!(loaded, presets, "预设顺序与内容都应保持一致");
        assert_eq!(loaded[0].name, "H.264 · 1080p 通用");

        store.set_meta("workspaceDir", "/videos").unwrap();
        assert_eq!(
            store.get_meta("workspaceDir").unwrap().as_deref(),
            Some("/videos")
        );
        assert_eq!(store.get_meta("missing").unwrap(), None);
        store.close().unwrap();
    }

    #[test]
    fn empty_database_returns_empty_lists() {
        let dir = temp_dir("empty");
        let store = Store::open_dir(&dir).unwrap();
        assert!(store.list_tasks().unwrap().is_empty());
        assert!(store.load_presets().unwrap().is_empty());
        store.close().unwrap();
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
    fn clearing_presets_does_not_reimport_builtins() {
        let dir = temp_dir("presets-cleared");
        let store = Store::open_dir(&dir).unwrap();
        store.initialize_presets(&dir).unwrap();
        store.save_presets(&[]).unwrap();
        assert!(store.initialize_presets(&dir).unwrap().is_empty());
        store.close().unwrap();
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
    fn unreadable_columns_warn_once_without_dropping_the_task() {
        let dir = temp_dir("corrupt");
        let store = Store::open_dir(&dir).unwrap();
        store.save_task(&sample_task("good")).unwrap();
        store
            .rt
            .block_on(async {
                store
                    .db
                    .execute_raw(Statement::from_sql_and_values(
                        DbBackend::Sqlite,
                        "INSERT INTO tasks (id, title, queue, status, command)
                         VALUES (?, ?, ?, ?, ?)",
                        [
                            Value::from("broken".to_string()),
                            Value::from("损坏".to_string()),
                            Value::from("队列".to_string()),
                            Value::from("not-a-status".to_string()),
                            Value::from("{broken".to_string()),
                        ],
                    ))
                    .await?;
                Ok::<_, DbErr>(())
            })
            .unwrap();
        let first = store.list_tasks().unwrap();
        assert_eq!(first.len(), 2);
        let broken = first.iter().find(|task| task.id == "broken").unwrap();
        assert_eq!(broken.status, Status::Queued);
        assert!(broken.command.is_empty());
        let warning_count = store.warnings().len();
        assert!(warning_count >= 2);
        let _ = store.list_tasks().unwrap();
        let _ = store.list_tasks().unwrap();
        assert_eq!(
            store.warnings().len(),
            warning_count,
            "warnings must be deduplicated"
        );
        store.close().unwrap();
    }

    #[test]
    fn migrates_a_legacy_kv_database() {
        let dir = temp_dir("migrate");
        let path = dir.join(DB_FILE);
        let mut legacy = sample_task("old-1");
        legacy.command = vec!["ffmpeg".into(), "-i".into(), "old.mkv".into()];
        legacy.commands.clear();
        legacy.outputs.clear();
        legacy.subtasks.clear();
        legacy.logs.push(LogLine {
            time: "12:00:02".into(),
            level: LogLevel::Warn,
            text: "旧日志".into(),
        });
        let presets = PresetList {
            list: vec![Preset::new("custom", "迁移预设")],
        };
        legacy_database(
            &path,
            &[
                ("old-1", &serde_json::to_string(&legacy).unwrap()),
                ("broken", "{broken"),
            ],
            Some(&serde_json::to_string(&presets).unwrap()),
        );

        let store = Store::open(&path).unwrap();
        let tasks = store.list_tasks().unwrap();
        assert_eq!(tasks.len(), 1, "损坏记录应被跳过");
        let task = &tasks[0];
        assert_eq!(task.id, "old-1");
        assert_eq!(
            task.commands,
            vec![vec!["ffmpeg".to_string(), "-i".into(), "old.mkv".into()]],
            "只有 command 的旧记录应补出一条子任务"
        );
        assert_eq!(task.outputs, vec!["result/test.mp4".to_string()]);
        assert_eq!(task.subtasks.len(), 1);
        assert_eq!(task.logs.len(), 2);
        assert!(
            store
                .warnings()
                .iter()
                .any(|warning| warning.contains("损坏任务记录"))
        );

        assert_eq!(store.load_presets().unwrap(), presets.list);
        assert_eq!(
            store.initialize_presets(&dir).unwrap(),
            presets.list,
            "迁移后的预设不应被内置预设覆盖"
        );

        let tables = table_names(&store);
        for table in [
            "tasks",
            "task_jobs",
            "task_attempts",
            "task_logs",
            "presets",
            "meta",
        ] {
            assert!(tables.iter().any(|name| name == table), "缺少表 {table}");
        }
        assert_eq!(tables.len(), 6, "迁移后不应残留旧的 KV 表: {tables:?}");
        store.close().unwrap();

        // 再打开一次不应重复迁移
        let store = Store::open(&path).unwrap();
        assert_eq!(store.list_tasks().unwrap().len(), 1);
        assert_eq!(store.load_presets().unwrap().len(), 1);
        store.close().unwrap();
    }
}
