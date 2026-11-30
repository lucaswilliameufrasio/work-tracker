use super::{
    ApiError, BrowserState, SessionToken, authenticated_token, malformed_query, no_store,
    session_error, storage_unavailable, unauthenticated,
};
use crate::access::{AccessCapability, AccessContext, AccessStore, authorize};
use axum::{
    Router,
    body::to_bytes,
    extract::{Path, Request, State},
    http::StatusCode,
    response::Response,
    routing::{get, put},
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use sqlx::{Sqlite, Transaction};
use std::sync::Arc;
use uuid::Uuid;

pub(super) fn routes() -> Router<Arc<BrowserState>> {
    Router::new()
        .route("/api/v1/projects/{project_id}/labels", get(catalog))
        .route("/api/v1/projects/{project_id}/labels/{label_id}", put(save))
        .route(
            "/api/v1/projects/{project_id}/issues/{issue_number}/labels",
            get(applied),
        )
        .route(
            "/api/v1/projects/{project_id}/issues/{issue_number}/labels/{label_id}",
            put(assign),
        )
}

pub(super) fn missing() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "not_found",
        "Resource not found",
        false,
    )
}

async fn principal(
    state: &BrowserState,
    transaction: &mut Transaction<'_, Sqlite>,
    token: &SessionToken,
    project: &str,
    capability: AccessCapability,
) -> Result<AccessContext, ApiError> {
    Ok(
        project_principal(state, transaction, token, project, capability)
            .await?
            .1,
    )
}

pub(super) async fn project_principal(
    state: &BrowserState,
    transaction: &mut Transaction<'_, Sqlite>,
    token: &SessionToken,
    project: &str,
    capability: AccessCapability,
) -> Result<(String, AccessContext), ApiError> {
    let actor = state
        .sessions
        .authenticate_in_transaction(transaction, token, Utc::now())
        .await
        .map_err(session_error)?
        .ok_or_else(unauthenticated)?;
    let context = AccessStore::load_project_context_in_transaction(
        transaction,
        actor.user_id(),
        project,
        false,
    )
    .await
    .map_err(|_| storage_unavailable())?
    .ok_or_else(missing)?;
    authorize(&context, AccessCapability::ReadProjectContent).map_err(|_| missing())?;
    authorize(&context, capability).map_err(|_| {
        ApiError::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Action not permitted",
            false,
        )
    })?;
    Ok((actor.user_id().to_owned(), context))
}

pub(super) async fn credentials(
    state: &BrowserState,
    request: &mut Request,
) -> Result<SessionToken, ApiError> {
    if request.uri().query().is_some() {
        return Err(malformed_query());
    }
    let (parts, body) = std::mem::take(request).into_parts();
    let token = authenticated_token(state, &parts).await?;
    *request = Request::from_parts(parts, body);
    Ok(token)
}

async fn catalog(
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
    let context = principal(
        &state,
        &mut tx,
        &token,
        &project,
        AccessCapability::ReadProjectContent,
    )
    .await?;
    let rows:Vec<(String,String,String,bool)>=sqlx::query_as("SELECT id,name,color,archived_at IS NOT NULL FROM labels WHERE project_id=? ORDER BY name COLLATE NOCASE,id").bind(project).fetch_all(&mut *tx).await.map_err(|_|storage_unavailable())?;
    let labels:Vec<_>=rows.into_iter().map(|(id,name,color,archived)|json!({ "id":id,"name":name,"color":color,"archived":archived })).collect();
    Ok(no_store(
        json!({"labels":labels,"manage":authorize(&context,AccessCapability::ManageProjectSchema).is_ok(),"assign":authorize(&context,AccessCapability::MutateIssues).is_ok()}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Label {
    name: String,
    color: String,
    archived: bool,
}

pub(super) async fn input<T: serde::de::DeserializeOwned>(request: Request) -> Result<T, ApiError> {
    let bytes = to_bytes(request.into_body(), 512 * 1024)
        .await
        .map_err(|_| malformed_query())?;
    serde_json::from_slice(&bytes)
        .map_err(|_| ApiError::invalid_field("body", "Invalid request body"))
}

async fn save(
    State(state): State<Arc<BrowserState>>,
    Path((project, id)): Path<(Uuid, Uuid)>,
    mut request: Request,
) -> Result<Response, ApiError> {
    let token = credentials(&state, &mut request).await?;
    let label: Label = input(request).await?;
    let name = label.name.trim();
    if name.is_empty()
        || name.chars().count() > 64
        || name.chars().any(char::is_control)
        || !matches!(
            label.color.as_str(),
            "gray" | "blue" | "green" | "yellow" | "orange" | "red" | "purple" | "pink"
        )
    {
        return Err(ApiError::invalid_field(
            "label",
            "Invalid label name or color",
        ));
    }
    let project = project.to_string();
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| storage_unavailable())?;
    principal(
        &state,
        &mut tx,
        &token,
        &project,
        AccessCapability::ManageProjectSchema,
    )
    .await?;
    let result=sqlx::query("INSERT INTO labels (project_id,id,name,color,archived_at) VALUES (?,?,?,?,CASE WHEN ? THEN CURRENT_TIMESTAMP END)
        ON CONFLICT(project_id,id) DO UPDATE SET name=excluded.name,color=excluded.color,archived_at=excluded.archived_at")
        .bind(project).bind(id.to_string()).bind(name).bind(label.color).bind(label.archived).execute(&mut **tx).await;
    result.map_err(|e| {
        if e.as_database_error()
            .is_some_and(|e| e.is_unique_violation())
        {
            ApiError::new(
                StatusCode::CONFLICT,
                "label_conflict",
                "Label already exists",
                false,
            )
        } else {
            storage_unavailable()
        }
    })?;
    tx.commit().await.map_err(|_| storage_unavailable())?;
    Ok(no_store(json!({"id":id.to_string()})))
}

async fn applied(
    State(state): State<Arc<BrowserState>>,
    Path((project, number)): Path<(Uuid, i64)>,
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
    principal(
        &state,
        &mut tx,
        &token,
        &project,
        AccessCapability::ReadProjectContent,
    )
    .await?;
    let issue: String =
        sqlx::query_scalar("SELECT id FROM issues WHERE project_id=? AND issue_number=?")
            .bind(&project)
            .bind(number)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| storage_unavailable())?
            .ok_or_else(missing)?;
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT label_id FROM issue_labels WHERE project_id=? AND issue_id=? ORDER BY label_id",
    )
    .bind(project)
    .bind(issue)
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| storage_unavailable())?;
    Ok(no_store(json!({"labels":ids})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Assignment {
    applied: bool,
}

async fn assign(
    State(state): State<Arc<BrowserState>>,
    Path((project, number, label)): Path<(Uuid, i64, Uuid)>,
    mut request: Request,
) -> Result<Response, ApiError> {
    let token = credentials(&state, &mut request).await?;
    let change: Assignment = input(request).await?;
    let project = project.to_string();
    let label = label.to_string();
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| storage_unavailable())?;
    principal(
        &state,
        &mut tx,
        &token,
        &project,
        AccessCapability::MutateIssues,
    )
    .await?;
    let issue:String=sqlx::query_scalar("SELECT issues.id FROM issues JOIN labels ON labels.project_id=issues.project_id WHERE issues.project_id=? AND issue_number=? AND trashed_at IS NULL AND labels.id=? AND (NOT ? OR archived_at IS NULL)")
        .bind(&project).bind(number).bind(&label).bind(change.applied).fetch_optional(&mut **tx).await.map_err(|_|storage_unavailable())?.ok_or_else(missing)?;
    let statement = if change.applied {
        "INSERT INTO issue_labels (project_id,issue_id,label_id) VALUES (?,?,?) ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM issue_labels WHERE project_id=? AND issue_id=? AND label_id=?"
    };
    sqlx::query(sqlx::AssertSqlSafe(statement))
        .bind(project)
        .bind(issue)
        .bind(label)
        .execute(&mut **tx)
        .await
        .map_err(|_| storage_unavailable())?;
    tx.commit().await.map_err(|_| storage_unavailable())?;
    Ok(no_store(json!({"applied":change.applied})))
}
