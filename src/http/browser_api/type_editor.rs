use super::{
    ApiError, BrowserState,
    labels::{credentials, input, project_principal},
    no_store, storage_unavailable,
};
use crate::access::AccessCapability;
use axum::{
    extract::{Path, Request, State},
    http::StatusCode,
    response::Response,
};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Previous {
    name: String,
    archived_at: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    name: String,
    archived: bool,
    previous: Option<Previous>,
}
fn conflict() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "catalog_conflict",
        "Reload project types before saving",
        false,
    )
}
pub(super) async fn save(
    State(state): State<Arc<BrowserState>>,
    Path((project, id)): Path<(Uuid, Uuid)>,
    mut request: Request,
) -> Result<Response, ApiError> {
    let token = credentials(&state, &mut request).await?;
    let edit: Edit = input(request).await?;
    let name = edit.name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err(ApiError::invalid_field("name", "Use 1 to 80 characters"));
    }
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| storage_unavailable())?;
    let (project, id) = (project.to_string(), id.to_string());
    project_principal(
        &state,
        &mut tx,
        &token,
        &project,
        AccessCapability::ManageProjectSchema,
    )
    .await?;
    let existing: Option<(String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT name,archived_at,system_key FROM issue_types WHERE project_id=? AND id=?",
    )
    .bind(&project)
    .bind(&id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| storage_unavailable())?;
    if edit.archived
        && existing
            .as_ref()
            .is_some_and(|r| r.2.as_deref() == Some("task"))
    {
        return Err(ApiError::invalid_field(
            "archived",
            "The creation default must stay active",
        ));
    }
    let previous = existing.map(|(name, archived_at, _)| Previous { name, archived_at });
    if previous != edit.previous {
        return Err(conflict());
    }
    let time = crate::auth::time::format_timestamp(chrono::Utc::now());
    let archived_at = if edit.archived {
        Some(
            previous
                .and_then(|r| r.archived_at)
                .unwrap_or_else(|| time.clone()),
        )
    } else {
        None
    };
    sqlx::query("INSERT INTO issue_types(id,project_id,name,created_at,updated_at,archived_at) VALUES(?,?,?,?,?,?) ON CONFLICT(project_id,id) DO UPDATE SET name=excluded.name,archived_at=excluded.archived_at,updated_at=excluded.updated_at")
        .bind(&id).bind(&project).bind(name).bind(&time).bind(&time).bind(archived_at).execute(&mut **tx).await.map_err(|e|if e.as_database_error().is_some_and(|e|e.is_unique_violation()){conflict()}else{storage_unavailable()})?;
    tx.commit().await.map_err(|_| storage_unavailable())?;
    Ok(no_store(json!({"id":id})))
}
