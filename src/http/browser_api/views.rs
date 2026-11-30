use super::{ApiError, BrowserState, SessionToken, no_store, storage_unavailable};
use crate::access::{AccessCapability, authorize};
use axum::{
    Router,
    extract::{Path, Request, State},
    http::StatusCode,
    response::Response,
    routing::{get, put},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{Row, Sqlite, Transaction};
use std::{collections::BTreeMap, sync::Arc};
use uuid::Uuid;

pub(super) fn routes() -> Router<Arc<BrowserState>> {
    Router::new()
        .route("/api/v1/projects/{project_id}/views", get(list))
        .route("/api/v1/projects/{project_id}/views/{view_id}", put(save))
        .route(
            "/api/v1/projects/{project_id}/views/{view_id}/selection",
            put(select),
        )
        .route(
            "/api/v1/projects/{project_id}/views/{view_id}/removal",
            put(remove),
        )
}

#[derive(Serialize)]
struct View {
    id: String,
    name: String,
    personal: bool,
    is_default: bool,
    version: String,
    filters: BTreeMap<String, String>,
}

fn conflict() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "view_conflict",
        "Reload saved views before retrying",
        false,
    )
}

async fn list(
    State(state): State<Arc<BrowserState>>,
    Path(project): Path<Uuid>,
    mut request: Request,
) -> Result<Response, ApiError> {
    let token = super::labels::credentials(&state, &mut request).await?;
    let mut tx = state
        .database
        .pool()
        .begin()
        .await
        .map_err(|_| storage_unavailable())?;
    let project = project.to_string();
    let (user, context) = super::labels::project_principal(
        &state,
        &mut tx,
        &token,
        &project,
        AccessCapability::ReadProjectContent,
    )
    .await?;
    let rows=sqlx::query("SELECT id,name,owner_user_id IS NOT NULL AS personal,is_default,version,filters FROM saved_views WHERE project_id=? AND (owner_user_id=? OR owner_user_id IS NULL) ORDER BY name COLLATE NOCASE,id")
        .bind(&project).bind(&user).fetch_all(&mut *tx).await.map_err(|_|storage_unavailable())?;
    let mut views = Vec::with_capacity(rows.len());
    let mut default = None;
    for row in rows {
        let view = View {
            id: row.get("id"),
            name: row.get("name"),
            personal: row.get("personal"),
            is_default: row.get("is_default"),
            version: row.get::<i64, _>("version").to_string(),
            filters: serde_json::from_str(row.get("filters")).map_err(|_| storage_unavailable())?,
        };
        if view.is_default {
            default = Some(view.id.clone());
        }
        views.push(view);
    }
    let last:Option<String>=sqlx::query_scalar("SELECT last_personal_view_id FROM user_project_preferences WHERE project_id=? AND user_id=?").bind(&project).bind(user).fetch_optional(&mut *tx).await.map_err(|_|storage_unavailable())?;
    Ok(no_store(
        json!({"views":views,"preferred":last.or(default),"manage":authorize(&context,AccessCapability::ManageProjectSchema).is_ok()}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    name: String,
    personal: bool,
    is_default: bool,
    expected_version: String,
    filters: BTreeMap<String, String>,
}

async fn save(
    State(state): State<Arc<BrowserState>>,
    Path((project, id)): Path<(Uuid, Uuid)>,
    mut request: Request,
) -> Result<Response, ApiError> {
    let token = super::labels::credentials(&state, &mut request).await?;
    let edit: Edit = super::labels::input(request).await?;
    let name = edit.name.trim();
    if name.is_empty()
        || name.chars().count() > 80
        || name.chars().any(char::is_control)
        || edit.personal && edit.is_default
    {
        return Err(ApiError::invalid_field("name", "Invalid saved view"));
    }
    let filters = serde_json::to_string(&edit.filters).map_err(|_| storage_unavailable())?;
    let project = project.to_string();
    let id = id.to_string();
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| storage_unavailable())?;
    let capability = if edit.personal {
        AccessCapability::ReadProjectContent
    } else {
        AccessCapability::ManageProjectSchema
    };
    let (user, _) =
        super::labels::project_principal(&state, &mut tx, &token, &project, capability).await?;
    super::issues::validate_view_filters(&mut tx, &user, &project, &edit.filters).await?;
    let owner = edit.personal.then_some(user.as_str());
    let existing: Option<i64> = sqlx::query_scalar(
        "SELECT version FROM saved_views WHERE project_id=? AND id=? AND owner_user_id IS ?",
    )
    .bind(&project)
    .bind(&id)
    .bind(owner)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| storage_unavailable())?;
    let version = existing.unwrap_or(0);
    if version.to_string() != edit.expected_version {
        return Err(conflict());
    }
    if edit.is_default {
        sqlx::query("UPDATE saved_views SET is_default=0,version=version+1 WHERE project_id=? AND id<>? AND is_default=1").bind(&project).bind(&id).execute(&mut **tx).await.map_err(|_|storage_unavailable())?;
    }
    let result = if existing.is_some() {
        sqlx::query(
            "UPDATE saved_views SET name=?,filters=?,is_default=?,version=version+1 WHERE id=?",
        )
        .bind(name)
        .bind(filters)
        .bind(edit.is_default)
        .bind(&id)
        .execute(&mut **tx)
        .await
    } else {
        sqlx::query("INSERT INTO saved_views (id,project_id,owner_user_id,name,filters,is_default) VALUES (?,?,?,?,?,?)").bind(&id).bind(&project).bind(owner).bind(name).bind(filters).bind(edit.is_default).execute(&mut **tx).await
    };
    result.map_err(|e| {
        if e.as_database_error()
            .is_some_and(|e| e.is_unique_violation())
        {
            conflict()
        } else {
            storage_unavailable()
        }
    })?;
    tx.commit().await.map_err(|_| storage_unavailable())?;
    Ok(no_store(json!({"version":(version+1).to_string()})))
}

async fn accessible_view(
    state: &BrowserState,
    tx: &mut Transaction<'_, Sqlite>,
    token: &SessionToken,
    project: &str,
    id: &str,
) -> Result<(String, bool, i64, bool), ApiError> {
    let (user, context) = super::labels::project_principal(
        state,
        tx,
        token,
        project,
        AccessCapability::ReadProjectContent,
    )
    .await?;
    let (personal,version):(bool,i64)=sqlx::query_as("SELECT owner_user_id IS NOT NULL,version FROM saved_views WHERE project_id=? AND id=? AND (owner_user_id IS NULL OR owner_user_id=?)").bind(project).bind(id).bind(&user).fetch_optional(&mut **tx).await.map_err(|_|storage_unavailable())?.ok_or_else(super::labels::missing)?;
    Ok((
        user,
        personal,
        version,
        authorize(&context, AccessCapability::ManageProjectSchema).is_ok(),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revision {
    expected_version: String,
}

async fn select(
    State(state): State<Arc<BrowserState>>,
    Path((project, id)): Path<(Uuid, Uuid)>,
    mut request: Request,
) -> Result<Response, ApiError> {
    let token = super::labels::credentials(&state, &mut request).await?;
    let rev: Revision = super::labels::input(request).await?;
    let (project, id) = (project.to_string(), id.to_string());
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| storage_unavailable())?;
    let (user, personal, version, _) =
        accessible_view(&state, &mut tx, &token, &project, &id).await?;
    if rev.expected_version != version.to_string() {
        return Err(conflict());
    }
    let filters: String =
        sqlx::query_scalar("SELECT filters FROM saved_views WHERE project_id=? AND id=?")
            .bind(&project)
            .bind(&id)
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| storage_unavailable())?;
    let filters = serde_json::from_str(&filters).map_err(|_| storage_unavailable())?;
    super::issues::validate_view_filters(&mut tx, &user, &project, &filters).await?;
    if personal {
        sqlx::query("INSERT INTO user_project_preferences (project_id,user_id,last_personal_view_id) VALUES (?,?,?) ON CONFLICT(project_id,user_id) DO UPDATE SET last_personal_view_id=excluded.last_personal_view_id").bind(project).bind(user).bind(&id).execute(&mut **tx).await.map_err(|_|storage_unavailable())?;
    }
    tx.commit().await.map_err(|_| storage_unavailable())?;
    Ok(no_store(json!({"id":id})))
}

async fn remove(
    State(state): State<Arc<BrowserState>>,
    Path((project, id)): Path<(Uuid, Uuid)>,
    mut request: Request,
) -> Result<Response, ApiError> {
    let token = super::labels::credentials(&state, &mut request).await?;
    let rev: Revision = super::labels::input(request).await?;
    let (project, id) = (project.to_string(), id.to_string());
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| storage_unavailable())?;
    let (_, personal, version, manage) =
        accessible_view(&state, &mut tx, &token, &project, &id).await?;
    if !personal && !manage {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Manager required",
            false,
        ));
    }
    if rev.expected_version != version.to_string() {
        return Err(conflict());
    }
    sqlx::query("DELETE FROM saved_views WHERE id=?")
        .bind(&id)
        .execute(&mut **tx)
        .await
        .map_err(|_| storage_unavailable())?;
    tx.commit().await.map_err(|_| storage_unavailable())?;
    Ok(no_store(json!({"id":id})))
}
