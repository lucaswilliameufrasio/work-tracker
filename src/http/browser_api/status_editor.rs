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
    },
};
use axum::{
    extract::{Path, Request, State},
    http::StatusCode,
    response::Response,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::{Sqlite, Transaction};
use std::sync::Arc;
use uuid::Uuid;

async fn impact(
    tx: &mut Transaction<'_, Sqlite>,
    project: &str,
    id: &str,
) -> Result<(i64, i64), ApiError> {
    sqlx::query_as("SELECT COUNT(*) FILTER (WHERE trashed_at IS NULL),COUNT(*) FILTER (WHERE trashed_at IS NOT NULL) FROM issues WHERE project_id=? AND status_id=?")
        .bind(project).bind(id).fetch_one(&mut **tx).await.map_err(|_|storage_unavailable())
}

pub(super) async fn inspect(
    State(state): State<Arc<BrowserState>>,
    Path((project, id)): Path<(Uuid, Uuid)>,
    mut request: Request,
) -> Result<Response, ApiError> {
    let token = credentials(&state, &mut request).await?;
    let (project, id) = (project.to_string(), id.to_string());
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
        AccessCapability::ManageProjectSchema,
    )
    .await?;
    let (revision,name,category,position,visible,archived):(String,String,String,i64,bool,bool)=sqlx::query_as("SELECT updated_at,name,category,position,board_visible,archived_at IS NOT NULL FROM statuses WHERE project_id=? AND id=?").bind(&project).bind(&id).fetch_optional(&mut *tx).await.map_err(|_|storage_unavailable())?.ok_or_else(missing)?;
    let (active, trashed) = impact(&mut tx, &project, &id).await?;
    Ok(no_store(
        json!({"revision":revision,"active":active,"trashed":trashed,"name":name,"category":category,"position":position,"board_visible":visible,"archived":archived}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Migration {
    target: Uuid,
    active: i64,
    trashed: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    name: String,
    category: String,
    position: i64,
    board_visible: bool,
    archived: bool,
    revision: Option<String>,
    migration: Option<Migration>,
}
fn conflict() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "status_conflict",
        "Review current status and migration impact",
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
    if !matches!(
        edit.category.as_str(),
        "backlog" | "active" | "done" | "canceled"
    ) {
        return Err(ApiError::invalid_field("category", "Unknown category"));
    }
    if edit.position < 0 {
        return Err(ApiError::invalid_field(
            "position",
            "Use a nonnegative position",
        ));
    }
    let (project, id) = (project.to_string(), id.to_string());
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| storage_unavailable())?;
    let (actor, _) = project_principal(
        &state,
        &mut tx,
        &token,
        &project,
        AccessCapability::ManageProjectSchema,
    )
    .await?;
    let current:Option<(String,String,Option<String>,Option<String>)>=sqlx::query_as("SELECT updated_at,category,system_key,archived_at FROM statuses WHERE project_id=? AND id=?").bind(&project).bind(&id).fetch_optional(&mut **tx).await.map_err(|_|storage_unavailable())?;
    if current.as_ref().map(|r| &r.0) != edit.revision.as_ref() {
        return Err(conflict());
    }
    let (active, trashed) = impact(&mut tx, &project, &id).await?;
    if let Some((_, category, key, _)) = &current {
        if key.as_deref() == Some("todo") && (edit.archived || category != &edit.category) {
            return Err(ApiError::invalid_field(
                "category",
                "Keep the creation default active in its original category",
            ));
        }
        if active + trashed > 0 && category != &edit.category {
            return Err(ApiError::invalid_field(
                "category",
                "A status in use cannot change category",
            ));
        }
    }
    let time = crate::auth::time::format_timestamp(chrono::Utc::now());
    if let Some(m) = edit.migration {
        if !edit.archived
            || current.is_none()
            || m.target.to_string() == id
            || (active, trashed) != (m.active, m.trashed)
        {
            return Err(conflict());
        }
        migrate(&mut tx, &project, &id, &m.target.to_string(), &actor, &time).await?;
    } else if edit.archived && active + trashed > 0 {
        return Err(conflict());
    }
    let archived_at = edit
        .archived
        .then(|| current.and_then(|r| r.3).unwrap_or_else(|| time.clone()));
    sqlx::query("INSERT INTO statuses(id,project_id,name,category,position,board_visible,archived_at,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?) ON CONFLICT(project_id,id) DO UPDATE SET name=excluded.name,category=excluded.category,position=excluded.position,board_visible=excluded.board_visible,archived_at=excluded.archived_at,updated_at=excluded.updated_at")
        .bind(&id).bind(&project).bind(name).bind(edit.category).bind(edit.position).bind(edit.board_visible).bind(archived_at).bind(&time).bind(&time).execute(&mut **tx).await.map_err(|e|if e.as_database_error().is_some_and(|d|d.is_unique_violation()){conflict()}else{storage_unavailable()})?;
    tx.commit().await.map_err(|_| storage_unavailable())?;
    Ok(no_store(json!({"id":id})))
}

async fn migrate(
    tx: &mut Transaction<'_, Sqlite>,
    project: &str,
    source: &str,
    target: &str,
    actor: &str,
    time: &str,
) -> Result<(), ApiError> {
    let category: String = sqlx::query_scalar(
        "SELECT category FROM statuses WHERE project_id=? AND id=? AND archived_at IS NULL",
    )
    .bind(project)
    .bind(target)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| storage_unavailable())?
    .ok_or_else(|| ApiError::invalid_field("target", "Choose an active status in this project"))?;
    let open = matches!(category.as_str(), "backlog" | "active");
    let mut rank: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(rank),0) FROM issues WHERE project_id=? AND status_id=?",
    )
    .bind(project)
    .bind(target)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| storage_unavailable())?;
    loop {
        let batch:Vec<(String,bool)>=sqlx::query_as("SELECT id,trashed_at IS NOT NULL FROM issues WHERE project_id=? AND status_id=? ORDER BY rank,id LIMIT 128").bind(project).bind(source).fetch_all(&mut **tx).await.map_err(|_|storage_unavailable())?;
        if batch.is_empty() {
            return Ok(());
        }
        for (id, trashed) in batch {
            if open && !trashed {
                store_values(tx, project, &id, &FieldValues::new(), true, None)
                    .await
                    .map_err(|e| match e {
                        IssueCreationError::InvalidFieldValue => ApiError::invalid_field(
                            "custom_fields",
                            "Fill required values before migration",
                        ),
                        _ => storage_unavailable(),
                    })?;
            }
            rank = rank.checked_add(1).ok_or_else(conflict)?;
            sqlx::query("UPDATE issues SET status_id=?,rank=?,version=version+1,completed_at=CASE WHEN ?='done' THEN COALESCE(completed_at,?) ELSE NULL END,updated_at=? WHERE project_id=? AND id=?").bind(target).bind(rank).bind(&category).bind(time).bind(time).bind(project).bind(&id).execute(&mut **tx).await.map_err(|_|storage_unavailable())?;
            sqlx::query("INSERT INTO issue_events(id,project_id,issue_id,actor_user_id,event_kind,occurred_at) VALUES(?,?,?,?,'issue.moved',?)").bind(Uuid::now_v7().to_string()).bind(project).bind(id).bind(actor).bind(time).execute(&mut **tx).await.map_err(|_|storage_unavailable())?;
        }
    }
}
