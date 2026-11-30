use sqlx::{Sqlite, Transaction};
use uuid::Uuid;

pub async fn purge_expired(
    pool: &sqlx::SqlitePool,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<usize, sqlx::Error> {
    let mut tx = crate::db::admitted_write(pool).await?;
    let days: i64 = sqlx::query_scalar("SELECT days FROM trash_retention WHERE id=1")
        .fetch_one(&mut **tx)
        .await?;
    let cutoff = crate::auth::time::format_timestamp(now - chrono::TimeDelta::days(days));
    let timestamp = crate::auth::time::format_timestamp(now);
    let rows:Vec<(String,String,i64)>=sqlx::query_as("SELECT i.project_id,i.id,i.issue_number FROM issues i JOIN projects p ON p.id=i.project_id WHERE p.archived_at IS NULL AND i.trashed_at <= ? AND NOT EXISTS (SELECT 1 FROM jobs j JOIN outbox_events o ON o.id=j.source_outbox_event_id WHERE o.issue_id=i.id) ORDER BY i.trashed_at,i.id LIMIT 32").bind(cutoff).fetch_all(&mut **tx).await?;
    let mut count = 0;
    for (project, id, number) in rows {
        if purge(&mut tx, &project, &id, number, None, &timestamp).await? {
            count += 1;
        }
    }
    tx.commit().await?;
    Ok(count)
}

pub(crate) async fn audit(
    tx: &mut Transaction<'_, Sqlite>,
    project: &str,
    number: i64,
    operation: &str,
    actor: Option<&str>,
    timestamp: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO issue_trash_audit(id,project_id,issue_number,operation,actor_user_id,occurred_at) VALUES(?,?,?,?,?,?)")
        .bind(Uuid::now_v7().to_string()).bind(project).bind(number).bind(operation).bind(actor).bind(timestamp).execute(&mut **tx).await?;
    Ok(())
}

/// Keep immutable idempotency receipts and the project's issue-number counter.
/// An outbox envelope still referenced by a job prevents purge until resolved.
pub(crate) async fn purge(
    tx: &mut Transaction<'_, Sqlite>,
    project: &str,
    id: &str,
    number: i64,
    actor: Option<&str>,
    timestamp: &str,
) -> Result<bool, sqlx::Error> {
    let referenced:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM jobs j JOIN outbox_events o ON o.id=j.source_outbox_event_id WHERE o.project_id=? AND o.issue_id=?)").bind(project).bind(id).fetch_one(&mut **tx).await?;
    if referenced {
        return Ok(false);
    }
    for statement in [
        "DELETE FROM issue_comment_events WHERE project_id=? AND issue_id=?",
        "DELETE FROM issue_comments WHERE project_id=? AND issue_id=?",
        "DELETE FROM issue_events WHERE project_id=? AND issue_id=?",
        "DELETE FROM outbox_events WHERE project_id=? AND issue_id=?",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .bind(project)
            .bind(id)
            .execute(&mut **tx)
            .await?;
    }
    sqlx::query("DELETE FROM issues WHERE project_id=? AND id=? AND trashed_at IS NOT NULL")
        .bind(project)
        .bind(id)
        .execute(&mut **tx)
        .await?;
    audit(tx, project, number, "purge", actor, timestamp).await?;
    Ok(true)
}
