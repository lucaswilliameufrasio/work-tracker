use super::{
    ApiError, BrowserState, authenticated_token,
    labels::{credentials, input, missing},
    malformed_query, no_store, session_error, storage_unavailable, unauthenticated,
};
use crate::auth::SessionToken;
use axum::{
    Router,
    extract::{Query, Request, State},
    response::Response,
    routing::{get, put},
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{Sqlite, Transaction};
use std::sync::Arc;
use uuid::Uuid;

pub(super) fn routes() -> Router<Arc<BrowserState>> {
    Router::new()
        .route("/api/v1/me/notifications", get(list))
        .route("/api/v1/me/notifications/read", put(mark))
}
pub(super) async fn recipient(
    state: &BrowserState,
    tx: &mut Transaction<'_, Sqlite>,
    token: &SessionToken,
) -> Result<String, ApiError> {
    Ok(state
        .sessions
        .authenticate_in_transaction(tx, token, Utc::now())
        .await
        .map_err(session_error)?
        .ok_or_else(unauthenticated)?
        .user_id()
        .to_owned())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Paging {
    before: Option<Uuid>,
}
#[derive(Serialize, sqlx::FromRow)]
struct Notification {
    id: String,
    project_id: String,
    issue_number: String,
    issue_key: String,
    title: String,
    kind: String,
    read: bool,
}
async fn list(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    let (parts, _) = request.into_parts();
    let token = authenticated_token(&state, &parts).await?;
    let before = Query::<Paging>::try_from_uri(&parts.uri)
        .map_err(|_| malformed_query())?
        .before
        .map(|id| id.to_string());
    let mut tx = state
        .database
        .pool()
        .begin()
        .await
        .map_err(|_| storage_unavailable())?;
    let user = recipient(&state, &mut tx, &token).await?;
    let unread:i64=sqlx::query_scalar("SELECT COUNT(*) FROM (SELECT 1 FROM visible_activity_notifications WHERE recipient_id=? AND read_at IS NULL LIMIT 100)").bind(&user).fetch_one(&mut *tx).await.map_err(|_|storage_unavailable())?;
    let mut items:Vec<Notification>=sqlx::query_as("SELECT n.event_id AS id,n.project_id,CAST(n.issue_number AS TEXT) AS issue_number,p.project_key||'-'||n.issue_number AS issue_key,n.title,n.kind,n.read_at IS NOT NULL AS read FROM visible_activity_notifications n JOIN projects p ON p.id=n.project_id WHERE n.recipient_id=? AND n.event_id<COALESCE(?,'~') ORDER BY n.event_id DESC LIMIT 21").bind(&user).bind(before).fetch_all(&mut *tx).await.map_err(|_|storage_unavailable())?;
    let next = if items.len() > 20 {
        items.truncate(20);
        items.last().map(|n| n.id.clone())
    } else {
        None
    };
    Ok(no_store(json!({"items":items,"unread":unread,"next":next})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, tag = "scope", rename_all = "snake_case")]
enum Selection {
    All,
    One { id: Uuid },
}
async fn mark(
    State(state): State<Arc<BrowserState>>,
    mut request: Request,
) -> Result<Response, ApiError> {
    let token = credentials(&state, &mut request).await?;
    let selection: Selection = input(request).await?;
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| storage_unavailable())?;
    let user = recipient(&state, &mut tx, &token).await?;
    let time = crate::auth::time::format_timestamp(Utc::now());
    match selection {
        Selection::One { id } => {
            let result=sqlx::query("UPDATE activity_notifications SET read_at=COALESCE(read_at,?) WHERE recipient_id=? AND event_id=? AND EXISTS(SELECT 1 FROM visible_activity_notifications v WHERE v.event_id=activity_notifications.event_id AND v.recipient_id=activity_notifications.recipient_id)").bind(&time).bind(user).bind(id.to_string()).execute(&mut **tx).await.map_err(|_|storage_unavailable())?;
            if result.rows_affected() == 0 {
                return Err(missing());
            }
        }
        Selection::All => {
            sqlx::query("UPDATE activity_notifications SET read_at=? WHERE recipient_id=? AND read_at IS NULL AND EXISTS(SELECT 1 FROM visible_activity_notifications v WHERE v.event_id=activity_notifications.event_id AND v.recipient_id=activity_notifications.recipient_id)").bind(&time).bind(user).execute(&mut **tx).await.map_err(|_|storage_unavailable())?;
        }
    }
    tx.commit().await.map_err(|_| storage_unavailable())?;
    Ok(no_store(json!({"read":true})))
}
