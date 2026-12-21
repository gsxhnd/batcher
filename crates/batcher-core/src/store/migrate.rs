//! 旧 KV 结构（`tasks(id, payload)` / `presets(id, payload)`）到关系型表结构的一次性迁移。
//!
//! 迁移在事务里完成：先把旧表的 payload 读进内存，再删掉旧表、建新表并逐条写入。
//! 事务失败会整体回滚，旧数据原样保留；成功后旧表不再存在，重复打开不会再次迁移。

use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, DbErr, Statement, TransactionTrait};

use crate::model::{Preset, PresetList, Task};

use super::rows::{push_warning, write_presets, write_task};
use super::schema::{CREATE_ALL, SCHEMA_VERSION};

/// 建表并把旧 KV 数据搬进新表。返回迁移过程中记录的问题。
pub async fn prepare(db: &DatabaseConnection) -> Result<Vec<String>, DbErr> {
    let mut warnings = Vec::new();
    let legacy_tasks = has_payload_column(db, "tasks").await?;
    let legacy_presets = has_payload_column(db, "presets").await?;
    if !legacy_tasks && !legacy_presets {
        create_schema(db).await?;
        set_version(db).await?;
        return Ok(warnings);
    }

    // 先把旧数据读出来：删表之后就读不到 payload 了。
    let task_payloads = if legacy_tasks {
        legacy_payloads(db, "tasks").await?
    } else {
        Vec::new()
    };
    let preset_payloads = if legacy_presets {
        legacy_payloads(db, "presets").await?
    } else {
        Vec::new()
    };

    let tx = db.begin().await?;
    if legacy_tasks {
        tx.execute_unprepared("DROP TABLE tasks").await?;
    }
    if legacy_presets {
        tx.execute_unprepared("DROP TABLE presets").await?;
    }
    for sql in CREATE_ALL {
        tx.execute_unprepared(sql).await?;
    }
    for payload in &task_payloads {
        match serde_json::from_str::<Task>(payload) {
            Ok(mut task) if !task.id.trim().is_empty() => {
                fold_single_command(&mut task);
                write_task(&tx, &task).await?;
            }
            Ok(_) => push_warning(&mut warnings, "跳过缺少 id 的损坏任务记录".to_string()),
            Err(error) => push_warning(
                &mut warnings,
                format!("跳过无法解析的损坏任务记录: {error}"),
            ),
        }
    }
    if legacy_presets {
        let mut presets: Vec<Preset> = Vec::new();
        for payload in &preset_payloads {
            match serde_json::from_str::<PresetList>(payload) {
                Ok(record) => presets.extend(record.list),
                Err(error) => push_warning(&mut warnings, format!("预设记录无法解析: {error}")),
            }
        }
        write_presets(&tx, &presets).await?;
        // 旧库存在预设记录：即使列表为空，也不再重新导入内置预设。
        tx.execute_raw(Statement::from_sql_and_values(
            DbBackend::Sqlite,
            "INSERT INTO meta (name, value) VALUES (?, ?)
             ON CONFLICT(name) DO UPDATE SET value = excluded.value",
            [
                sea_orm::Value::from("presetsSaved".to_string()),
                sea_orm::Value::from("1".to_string()),
            ],
        ))
        .await?;
    }
    tx.commit().await?;
    set_version(db).await?;
    Ok(warnings)
}

async fn create_schema<C: ConnectionTrait>(db: &C) -> Result<(), DbErr> {
    for sql in CREATE_ALL {
        db.execute_unprepared(sql).await?;
    }
    Ok(())
}

async fn set_version<C: ConnectionTrait>(db: &C) -> Result<(), DbErr> {
    db.execute_unprepared(&format!("PRAGMA user_version = {SCHEMA_VERSION}"))
        .await?;
    Ok(())
}

/// 判断表是否还是旧的 KV 结构（有 `payload` 列）。表不存在时同样返回 false。
async fn has_payload_column<C: ConnectionTrait>(db: &C, table: &str) -> Result<bool, DbErr> {
    let rows = db
        .query_all_raw(Statement::from_string(
            DbBackend::Sqlite,
            format!("PRAGMA table_info({table})"),
        ))
        .await?;
    let mut found = false;
    for row in rows {
        let name: String = row.try_get("", "name")?;
        found |= name == "payload";
    }
    Ok(found)
}

async fn legacy_payloads<C: ConnectionTrait>(db: &C, table: &str) -> Result<Vec<String>, DbErr> {
    let rows = db
        .query_all_raw(Statement::from_string(
            DbBackend::Sqlite,
            format!("SELECT payload FROM {table}"),
        ))
        .await?;
    rows.into_iter()
        .map(|row| row.try_get::<String>("", "payload"))
        .collect()
}

/// 旧记录只有 `command` 没有 `commands` 时补一条子任务，和 `Task::restore()` 的处理一致。
fn fold_single_command(task: &mut Task) {
    if !task.commands.is_empty() || task.command.is_empty() {
        return;
    }
    task.commands.push(task.command.clone());
    if task.outputs.is_empty() && !task.output.is_empty() {
        task.outputs.push(task.output.clone());
    }
}
