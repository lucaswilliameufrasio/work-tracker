use super::{
    ApiError, BrowserState,
    labels::{credentials, input, missing, project_principal},
    no_store, storage_unavailable,
};
use crate::{
    access::AccessCapability,
    issues::{
        IssueCreationError,
        custom_fields::{FieldValues, store_values},
        trash,
    },
};
use axum::{
    Router,
    extract::{Path, Request, State},
    http::StatusCode,
    response::Response,
    routing::{get, put},
};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
use uuid::Uuid;

pub(super) fn routes() -> Router<Arc<BrowserState>> {
    Router::new()
        .route("/api/v1/projects/{project_id}/trash", get(list))
        .route(
            "/api/v1/projects/{project_id}/issues/{issue_number}/trash",
            put(change),
        )
}
async fn list(
    State(state): State<Arc<BrowserState>>,
    Path(project): Path<Uuid>,
    mut request: Request,
) -> Result<Response, ApiError> {
    let token = credentials(&state, &mut request).await?;
    let project = project.to_string();
    let mut tx = state
        .database
        .pool()
        .begin()
        .await
        .map_err(|_| storage_unavailable())?;
    project_principal(
        &state,
        &mut tx,
        &token,
        &project,
        AccessCapability::ReadProjectContent,
    )
    .await?;
    let rows:Vec<(i64,String,String)>=sqlx::query_as("SELECT issue_number,title,trashed_at FROM issues WHERE project_id=? AND trashed_at IS NOT NULL ORDER BY trashed_at DESC,id DESC").bind(project).fetch_all(&mut *tx).await.map_err(|_|storage_unavailable())?;
    let items: Vec<_> = rows
        .into_iter()
        .map(|(n, title, at)| json!({"issue_number":n.to_string(),"title":title,"trashed_at":at}))
        .collect();
    Ok(no_store(json!({"issues":items})))
}
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Action {
    Trash,
    Restore,
    Purge,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    action: Action,
    expected_version: String,
    #[serde(default)]
    custom_fields: FieldValues,
}
fn conflict() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "trash_conflict",
        "Reload issue before changing its trash state",
        false,
    )
}
async fn change(
    State(state): State<Arc<BrowserState>>,
    Path((project, number)): Path<(Uuid, i64)>,
    mut request: Request,
) -> Result<Response, ApiError> {
    let token = credentials(&state, &mut request).await?;
    let edit: Edit = input(request).await?;
    let project = project.to_string();
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| storage_unavailable())?;
    let cap = if edit.action == Action::Purge {
        AccessCapability::ManageProjectSchema
    } else {
        AccessCapability::MutateIssues
    };
    let (actor, _) = project_principal(&state, &mut tx, &token, &project, cap).await?;
    let (id,version,trashed,open):(String,i64,bool,bool)=sqlx::query_as("SELECT i.id,i.version,i.trashed_at IS NOT NULL,s.category IN ('active','backlog') FROM issues i JOIN statuses s ON s.project_id=i.project_id AND s.id=i.status_id WHERE i.project_id=? AND i.issue_number=?")
        .bind(&project).bind(number).fetch_optional(&mut **tx).await.map_err(|_|storage_unavailable())?.ok_or_else(missing)?;
    if version.to_string() != edit.expected_version || trashed == (edit.action == Action::Trash) {
        return Err(conflict());
    }
    let timestamp = crate::auth::time::format_timestamp(chrono::Utc::now());
    if edit.action != Action::Restore && !edit.custom_fields.is_empty() {
        return Err(ApiError::invalid_field(
            "custom_fields",
            "Only accepted on restore",
        ));
    }
    if edit.action == Action::Purge {
        if !trash::purge(&mut tx, &project, &id, number, Some(&actor), &timestamp)
            .await
            .map_err(|_| storage_unavailable())?
        {
            return Err(conflict());
        }
    } else {
        let deleting = edit.action == Action::Trash;
        if !deleting {
            store_values(
                &mut tx,
                &project,
                &id,
                &edit.custom_fields,
                open,
                Some((&actor, &timestamp)),
            )
            .await
            .map_err(|e| match e {
                IssueCreationError::InvalidFieldValue => {
                    ApiError::invalid_field("custom_fields", "Required or invalid values")
                }
                _ => storage_unavailable(),
            })?;
        }
        let next = version.checked_add(1).ok_or_else(conflict)?;
        sqlx::query("UPDATE issues SET version=?,trashed_at=?,updated_at=? WHERE id=?")
            .bind(next)
            .bind(deleting.then_some(&timestamp))
            .bind(&timestamp)
            .bind(&id)
            .execute(&mut **tx)
            .await
            .map_err(|_| storage_unavailable())?;
        trash::audit(
            &mut tx,
            &project,
            number,
            if deleting { "trash" } else { "restore" },
            Some(&actor),
            &timestamp,
        )
        .await
        .map_err(|_| storage_unavailable())?;
    }
    tx.commit().await.map_err(|_| storage_unavailable())?;
    Ok(no_store(json!({"issue_number":number.to_string()})))
}
