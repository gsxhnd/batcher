//! 关系型表结构。
//!
//! 旧版本把整个任务/预设列表序列化成 JSON 塞进 `payload` 列（KV 模式）。
//! 现在按实体拆表：任务、子任务（作业）、尝试、日志、预设各一张表，
//! 只有本身是列表或随版本演进的字段（ffmpeg argv、表单快照）保留 JSON 文本列。

/// 当前表结构版本，写入 `PRAGMA user_version`。
pub const SCHEMA_VERSION: i64 = 2;

/// 任务级日志在 `task_logs.scope` 里的取值；子任务日志用子任务序号。
pub const TASK_SCOPE: i64 = -1;

pub const CREATE_TASKS: &str = "CREATE TABLE IF NOT EXISTS tasks (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL DEFAULT '',
    queue TEXT NOT NULL DEFAULT '',
    summary TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'queued',
    elapsed TEXT NOT NULL DEFAULT '',
    speed TEXT NOT NULL DEFAULT '',
    source TEXT NOT NULL DEFAULT '',
    output TEXT NOT NULL DEFAULT '',
    command TEXT NOT NULL DEFAULT '[]',
    task_form TEXT
)";

pub const CREATE_TASK_JOBS: &str = "CREATE TABLE IF NOT EXISTS task_jobs (
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    name TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'queued',
    progress REAL NOT NULL DEFAULT 0,
    duration TEXT NOT NULL DEFAULT '',
    argv TEXT NOT NULL DEFAULT '[]',
    output TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (task_id, position)
)";

pub const CREATE_TASK_ATTEMPTS: &str = "CREATE TABLE IF NOT EXISTS task_attempts (
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    job_position INTEGER NOT NULL,
    attempt INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'queued',
    duration TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (task_id, job_position, attempt)
)";

pub const CREATE_TASK_LOGS: &str = "CREATE TABLE IF NOT EXISTS task_logs (
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    scope INTEGER NOT NULL,
    attempt INTEGER NOT NULL,
    position INTEGER NOT NULL,
    time TEXT NOT NULL DEFAULT '',
    level TEXT NOT NULL DEFAULT 'info',
    text TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (task_id, scope, attempt, position)
)";

pub const CREATE_PRESETS: &str = "CREATE TABLE IF NOT EXISTS presets (
    position INTEGER PRIMARY KEY NOT NULL,
    id TEXT NOT NULL,
    name TEXT NOT NULL DEFAULT '',
    description TEXT NOT NULL DEFAULT '',
    builtin INTEGER NOT NULL DEFAULT 0,
    codec TEXT NOT NULL DEFAULT '',
    crf REAL NOT NULL DEFAULT 0,
    speed TEXT NOT NULL DEFAULT '',
    resolution TEXT NOT NULL DEFAULT '',
    audio TEXT NOT NULL DEFAULT '',
    faststart INTEGER NOT NULL DEFAULT 1,
    metadata INTEGER NOT NULL DEFAULT 1,
    args TEXT NOT NULL DEFAULT '',
    command_args TEXT
)";

pub const CREATE_PRESETS_ID_INDEX: &str =
    "CREATE INDEX IF NOT EXISTS presets_id_idx ON presets (id)";

pub const CREATE_META: &str = "CREATE TABLE IF NOT EXISTS meta (
    name TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
)";

/// 建表语句，按依赖顺序执行。
pub const CREATE_ALL: &[&str] = &[
    CREATE_TASKS,
    CREATE_TASK_JOBS,
    CREATE_TASK_ATTEMPTS,
    CREATE_TASK_LOGS,
    CREATE_PRESETS,
    CREATE_PRESETS_ID_INDEX,
    CREATE_META,
];
