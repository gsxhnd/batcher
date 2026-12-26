//! 行与模型之间的映射：任务拆成 tasks / task_jobs / task_attempts / task_logs 四张表。
//!
//! 只有本身是列表或随版本演进的字段保留 JSON 文本列：
//! - `tasks.command`、`task_jobs.argv`：ffmpeg 参数列表；
//! - `tasks.task_form`：GUI / TUI 表单快照，结构跟随界面版本。

use std::collections::HashMap;

use sea_orm::{ConnectionTrait, DbBackend, DbErr, Statement, Value};

use crate::model::{Attempt, LogLevel, LogLine, Preset, Status, Subtask, Task};

use super::schema::TASK_SCOPE;

const UPSERT_TASK: &str = "INSERT INTO tasks
        (id, title, queue, summary, status, elapsed, speed, source, output, command, task_form)
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
     ON CONFLICT(id) DO UPDATE SET
        title = excluded.title,
        queue = excluded.queue,
        summary = excluded.summary,
        status = excluded.status,
        elapsed = excluded.elapsed,
        speed = excluded.speed,
        source = excluded.source,
        output = excluded.output,
        command = excluded.command,
        task_form = excluded.task_form";

const INSERT_JOB: &str = "INSERT INTO task_jobs
        (task_id, position, name, status, progress, duration, argv, output)";

const INSERT_ATTEMPT: &str =
    "INSERT INTO task_attempts (task_id, job_position, attempt, status, duration)";

const INSERT_LOG: &str = "INSERT INTO task_logs
        (task_id, scope, attempt, position, time, level, text)";

const INSERT_PRESET: &str = "INSERT INTO presets
        (position, id, name, description, builtin, codec, crf, speed, resolution, audio,
         faststart, metadata, args, command_args)";

/// 每条语句最多绑定 900 个参数，兼容变量上限为 999 的 SQLite。
/// SQL 只拼接固定表头和占位符，所有行数据都通过参数绑定。
async fn insert_rows<const N: usize>(
    db: &impl ConnectionTrait,
    insert: &'static str,
    mut rows: impl Iterator<Item = [Value; N]>,
) -> Result<(), DbErr> {
    let placeholders = format!("({})", ["?"; N].join(","));
    loop {
        let values: Vec<_> = rows.by_ref().take(900 / N).flatten().collect();
        if values.is_empty() {
            return Ok(());
        }
        let groups = vec![placeholders.as_str(); values.len() / N].join(",");
        let sql = format!("{insert} VALUES {groups}");
        db.execute_raw(Statement::from_sql_and_values(
            DbBackend::Sqlite,
            sql,
            values,
        ))
        .await?;
    }
}

/// 旧快照的子任务、命令、输出可能不等长，按最长列表补齐缺失列。
fn job_rows(task: &Task) -> impl Iterator<Item = [Value; 8]> {
    let len = task
        .subtasks
        .len()
        .max(task.commands.len())
        .max(task.outputs.len());
    (0..len).map(|index| {
        let sub = task.subtasks.get(index);
        let argv = task
            .commands
            .get(index)
            .map(Vec::as_slice)
            .unwrap_or_default();
        [
            Value::from(task.id.as_str()),
            Value::from(index as i64),
            Value::from(sub.map_or("", |s| s.name.as_str())),
            Value::from(status_text(sub.map(|s| s.status).unwrap_or_default())),
            Value::from(f64::from(sub.map_or(0.0, |s| s.progress))),
            Value::from(sub.map_or("", |s| s.duration.as_str())),
            Value::from(json_text(argv)),
            Value::from(task.outputs.get(index).map_or("", String::as_str)),
        ]
    })
}

fn status_text(status: Status) -> String {
    serde_json::to_value(status)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_else(|| "queued".to_string())
}

fn status_from(text: &str) -> Option<Status> {
    serde_json::from_value(serde_json::Value::String(text.to_string())).ok()
}

fn level_text(level: LogLevel) -> String {
    serde_json::to_value(level)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_else(|| "info".to_string())
}

fn level_from(text: &str) -> Option<LogLevel> {
    serde_json::from_value(serde_json::Value::String(text.to_string())).ok()
}

fn json_text(value: &[String]) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "[]".to_string())
}

/// 写入一个任务：先 upsert 主表，再整批替换子表。
///
/// 调用方负责事务；`save_task` 与迁移共用这一个入口。
pub async fn write_task<C: ConnectionTrait>(db: &C, task: &Task) -> Result<(), DbErr> {
    db.execute_raw(Statement::from_sql_and_values(
        DbBackend::Sqlite,
        UPSERT_TASK,
        [
            Value::from(task.id.clone()),
            Value::from(task.title.clone()),
            Value::from(task.queue.clone()),
            Value::from(task.summary.clone()),
            Value::from(status_text(task.status)),
            Value::from(task.elapsed.clone()),
            Value::from(task.speed.clone()),
            Value::from(task.source.clone()),
            Value::from(task.output.clone()),
            Value::from(json_text(&task.command)),
            Value::from(
                task.task_form
                    .as_ref()
                    .map(|form| serde_json::to_string(form).unwrap_or_else(|_| "null".into())),
            ),
        ],
    ))
    .await?;

    for sql in [
        "DELETE FROM task_jobs WHERE task_id = ?",
        "DELETE FROM task_attempts WHERE task_id = ?",
        "DELETE FROM task_logs WHERE task_id = ?",
    ] {
        db.execute_raw(Statement::from_sql_and_values(
            DbBackend::Sqlite,
            sql,
            [Value::from(task.id.clone())],
        ))
        .await?;
    }

    insert_rows(db, INSERT_JOB, job_rows(task)).await?;
    for (scope, attempts) in task.attempts.iter().enumerate() {
        let scope = scope as i64;
        let records = attempts.iter().enumerate().map(|(attempt, record)| {
            [
                Value::from(task.id.as_str()),
                Value::from(scope),
                Value::from(attempt as i64),
                Value::from(status_text(record.status)),
                Value::from(record.duration.as_str()),
            ]
        });
        insert_rows(db, INSERT_ATTEMPT, records).await?;
        for (attempt, record) in attempts.iter().enumerate() {
            write_logs(db, &task.id, scope, attempt as i64, &record.logs).await?;
        }
    }
    write_logs(db, &task.id, TASK_SCOPE, TASK_SCOPE, &task.logs).await
}

async fn write_logs<C: ConnectionTrait>(
    db: &C,
    task_id: &str,
    scope: i64,
    attempt: i64,
    logs: &[LogLine],
) -> Result<(), DbErr> {
    let rows = logs.iter().enumerate().map(|(position, log)| {
        [
            Value::from(task_id),
            Value::from(scope),
            Value::from(attempt),
            Value::from(position as i64),
            Value::from(log.time.as_str()),
            Value::from(level_text(log.level)),
            Value::from(log.text.as_str()),
        ]
    });
    insert_rows(db, INSERT_LOG, rows).await
}

/// 整批替换预设列表，`position` 保留界面上的顺序。
pub async fn write_presets<C: ConnectionTrait>(db: &C, presets: &[Preset]) -> Result<(), DbErr> {
    db.execute_raw(Statement::from_string(
        DbBackend::Sqlite,
        "DELETE FROM presets",
    ))
    .await?;
    let rows = presets.iter().enumerate().map(|(position, preset)| {
        [
            Value::from(position as i64),
            Value::from(preset.id.clone()),
            Value::from(preset.name.clone()),
            Value::from(preset.description.clone()),
            Value::from(i64::from(preset.builtin)),
            Value::from(preset.codec.clone()),
            Value::from(preset.crf),
            Value::from(preset.speed.clone()),
            Value::from(preset.resolution.clone()),
            Value::from(preset.audio.clone()),
            Value::from(i64::from(preset.faststart)),
            Value::from(i64::from(preset.metadata)),
            Value::from(preset.args.clone()),
            Value::from(preset.command_args.clone()),
        ]
    });
    insert_rows(db, INSERT_PRESET, rows).await
}

/// 读出全部任务，按 id 排序（与旧 KV 模式一致）。
///
/// `attempts` 按子任务序号还原：中间没有尝试的子任务补空列表，
/// 末尾的空列表不会写库，因此读回来可能比 `subtasks` 短（等同于「没有尝试记录」）。
pub async fn read_tasks<C: ConnectionTrait>(
    db: &C,
    warnings: &mut Vec<String>,
) -> Result<Vec<Task>, DbErr> {
    let rows = db
        .query_all_raw(Statement::from_string(
            DbBackend::Sqlite,
            "SELECT id, title, queue, summary, status, elapsed, speed, source, output, command, task_form
             FROM tasks",
        ))
        .await?;
    let mut tasks: HashMap<String, Task> = HashMap::new();
    for row in rows {
        let id: String = row.try_get("", "id")?;
        let status_text: String = row.try_get("", "status")?;
        let command: String = row.try_get("", "command")?;
        let task_form: Option<String> = row.try_get_nullable("", "task_form")?;
        let status = status_from(&status_text).unwrap_or_else(|| {
            push_warning(
                warnings,
                format!("任务 {id} 的状态 {status_text} 无法识别，按等待中处理"),
            );
            Status::Queued
        });
        let command = serde_json::from_str::<Vec<String>>(&command).unwrap_or_else(|error| {
            push_warning(warnings, format!("任务 {id} 的命令无法解析: {error}"));
            Vec::new()
        });
        let task_form = task_form.and_then(|raw| {
            serde_json::from_str::<serde_json::Value>(&raw)
                .map_err(|error| {
                    push_warning(warnings, format!("任务 {id} 的表单快照无法解析: {error}"));
                })
                .ok()
        });
        let task = Task {
            id: id.clone(),
            title: row.try_get("", "title")?,
            queue: row.try_get("", "queue")?,
            summary: row.try_get("", "summary")?,
            status,
            elapsed: row.try_get("", "elapsed")?,
            speed: row.try_get("", "speed")?,
            source: row.try_get("", "source")?,
            output: row.try_get("", "output")?,
            command,
            commands: Vec::new(),
            outputs: Vec::new(),
            subtasks: Vec::new(),
            logs: Vec::new(),
            attempts: Vec::new(),
            task_form,
        };
        tasks.insert(id, task);
    }

    let job_rows = db
        .query_all_raw(Statement::from_string(
            DbBackend::Sqlite,
            "SELECT task_id, position, name, status, progress, duration, argv, output
             FROM task_jobs ORDER BY task_id, position",
        ))
        .await?;
    for row in job_rows {
        let task_id: String = row.try_get("", "task_id")?;
        let Some(task) = tasks.get_mut(&task_id) else {
            continue;
        };
        let status_text: String = row.try_get("", "status")?;
        let argv: String = row.try_get("", "argv")?;
        let progress: f64 = row.try_get("", "progress")?;
        let argv = serde_json::from_str::<Vec<String>>(&argv).unwrap_or_else(|error| {
            push_warning(
                warnings,
                format!("任务 {task_id} 的子任务命令无法解析: {error}"),
            );
            Vec::new()
        });
        task.subtasks.push(Subtask {
            name: row.try_get("", "name")?,
            status: status_from(&status_text).unwrap_or_default(),
            progress: progress as f32,
            duration: row.try_get("", "duration")?,
        });
        task.commands.push(argv);
        task.outputs.push(row.try_get("", "output")?);
    }

    let attempt_rows = db
        .query_all_raw(Statement::from_string(
            DbBackend::Sqlite,
            "SELECT task_id, job_position, attempt, status, duration
             FROM task_attempts ORDER BY task_id, job_position, attempt",
        ))
        .await?;
    for row in attempt_rows {
        let task_id: String = row.try_get("", "task_id")?;
        let Some(task) = tasks.get_mut(&task_id) else {
            continue;
        };
        let position: i64 = row.try_get("", "job_position")?;
        let index = position.max(0) as usize;
        if task.attempts.len() <= index {
            task.attempts.resize_with(index + 1, Vec::new);
        }
        let status: String = row.try_get("", "status")?;
        task.attempts[index].push(Attempt {
            status: status_from(&status).unwrap_or_default(),
            duration: row.try_get("", "duration")?,
            logs: Vec::new(),
        });
    }

    let log_rows = db
        .query_all_raw(Statement::from_string(
            DbBackend::Sqlite,
            "SELECT task_id, scope, attempt, time, level, text
             FROM task_logs ORDER BY task_id, scope, attempt, position",
        ))
        .await?;
    for row in log_rows {
        let task_id: String = row.try_get("", "task_id")?;
        let scope: i64 = row.try_get("", "scope")?;
        let attempt: i64 = row.try_get("", "attempt")?;
        let level_text: String = row.try_get("", "level")?;
        let log = LogLine {
            time: row.try_get("", "time")?,
            level: level_from(&level_text).unwrap_or_default(),
            text: row.try_get("", "text")?,
        };
        let Some(task) = tasks.get_mut(&task_id) else {
            continue;
        };
        if scope == TASK_SCOPE {
            task.logs.push(log);
        } else if let Some(record) = task
            .attempts
            .get_mut(scope as usize)
            .and_then(|list| list.get_mut(attempt.max(0) as usize))
        {
            record.logs.push(log);
        }
    }

    let mut list: Vec<Task> = tasks.into_values().collect();
    list.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(list)
}

/// 读出预设列表，按 `position` 排序。
pub async fn read_presets<C: ConnectionTrait>(db: &C) -> Result<Vec<Preset>, DbErr> {
    let rows = db
        .query_all_raw(Statement::from_string(
            DbBackend::Sqlite,
            "SELECT id, name, description, builtin, codec, crf, speed, resolution, audio,
                    faststart, metadata, args, command_args
             FROM presets ORDER BY position",
        ))
        .await?;
    let mut presets = Vec::with_capacity(rows.len());
    for row in rows {
        let id: String = row.try_get("", "id")?;
        let builtin: i64 = row.try_get("", "builtin")?;
        let faststart: i64 = row.try_get("", "faststart")?;
        let metadata: i64 = row.try_get("", "metadata")?;
        let crf: f64 = row.try_get("", "crf")?;
        let command_args: Option<String> = row.try_get_nullable("", "command_args")?;
        presets.push(Preset {
            id,
            name: row.try_get("", "name")?,
            description: row.try_get("", "description")?,
            builtin: builtin != 0,
            codec: row.try_get("", "codec")?,
            crf,
            speed: row.try_get("", "speed")?,
            resolution: row.try_get("", "resolution")?,
            audio: row.try_get("", "audio")?,
            faststart: faststart != 0,
            metadata: metadata != 0,
            args: row.try_get("", "args")?,
            command_args: command_args.filter(|args| !args.is_empty()),
        });
    }
    Ok(presets)
}

/// 同一提示只记录一次，避免重复读库时警告越堆越多。
pub fn push_warning(warnings: &mut Vec<String>, message: String) {
    if !warnings.contains(&message) {
        warnings.push(message);
    }
}
