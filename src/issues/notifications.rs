use crate::auth::time::format_timestamp;
use chrono::{DateTime, TimeDelta, Utc};
use sqlx::SqlitePool;

pub async fn expire(pool: &SqlitePool, now: DateTime<Utc>) -> Result<(), sqlx::Error> {
    let mut tx = crate::db::admitted_write(pool).await?;
    sqlx::query("DELETE FROM activity_notifications WHERE read_at<=? OR (read_at IS NULL AND created_at<=?)")
        .bind(format_timestamp(now-TimeDelta::days(30))).bind(format_timestamp(now-TimeDelta::days(90))).execute(&mut **tx).await?;
    tx.commit().await
}
