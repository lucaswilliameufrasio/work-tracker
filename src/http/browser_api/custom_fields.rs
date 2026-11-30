use super::{
    ApiError, BrowserState,
    labels::{credentials, input, missing, project_principal},
    no_store, storage_unavailable,
};
use crate::{
    access::{AccessCapability, authorize},
    issues::{
        IssueCreationError,
        custom_fields::{FieldKind, FieldValues, empty_value, store_values},
    },
};
use axum::{
    Router,
    extract::{Path, Request, State},
    http::StatusCode,
    response::Response,
    routing::{get, put},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Row, Sqlite, Transaction};
use std::{collections::BTreeSet, sync::Arc};
use uuid::Uuid;

pub(super) fn routes() -> Router<Arc<BrowserState>> {
    Router::new()
        .route("/api/v1/projects/{project_id}/fields", get(catalog))
        .route("/api/v1/projects/{project_id}/fields/{field_id}", put(save))
        .route(
            "/api/v1/projects/{project_id}/issues/{issue_number}/fields",
            get(values).put(edit_values),
        )
}
fn invalid() -> ApiError {
    ApiError::invalid_field("custom_fields", "Invalid field, option or required value")
}
fn conflict() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "field_conflict",
        "Reload current values before retrying",
        false,
    )
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    id: Uuid,
    name: String,
    archived: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FieldEdit {
    name: String,
    kind: FieldKind,
    required: bool,
    visible_on_card: bool,
    archived: bool,
    expected_version: String,
    options: Vec<Choice>,
}

fn valid_name(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 80 && !s.chars().any(char::is_control)
}
async fn catalog(
    State(state): State<Arc<BrowserState>>,
    Path(project): Path<Uuid>,
    mut request: Request,
) -> Result<Response, ApiError> {
    let project = project.to_string();
    let token = credentials(&state, &mut request).await?;
    let mut tx = state
        .database
        .pool()
        .begin()
        .await
        .map_err(|_| storage_unavailable())?;
    let (_, context) = project_principal(
        &state,
        &mut tx,
        &token,
        &project,
        AccessCapability::ReadProjectContent,
    )
    .await?;
    let rows=sqlx::query("SELECT f.id,f.name,f.kind,f.required,f.archived,f.visible_on_card,f.version,o.id AS oid,o.name AS oname,o.archived AS oarchived FROM custom_fields f LEFT JOIN custom_field_options o ON o.project_id=f.project_id AND o.field_id=f.id WHERE f.project_id=? ORDER BY f.name COLLATE NOCASE,f.id,o.position,o.id").bind(&project).fetch_all(&mut *tx).await.map_err(|_|storage_unavailable())?;
    let mut fields: Vec<Value> = vec![];
    for row in rows {
        let id: String = row.get("id");
        if fields.last().is_none_or(|f| f["id"] != id) {
            fields.push(json!({"id":id,"name":row.get::<String,_>("name"),"kind":row.get::<String,_>("kind"),"required":row.get::<bool,_>("required"),"archived":row.get::<bool,_>("archived"),"visible_on_card":row.get::<bool,_>("visible_on_card"),"version":row.get::<i64,_>("version").to_string(),"options":[]}));
        }
        if let Some(oid) = row.get::<Option<String>, _>("oid") {
            fields.last_mut().unwrap()["options"].as_array_mut().unwrap().push(json!({"id":oid,"name":row.get::<String,_>("oname"),"archived":row.get::<bool,_>("oarchived")}));
        }
    }
    Ok(no_store(
        json!({"fields":fields,"manage":authorize(&context,AccessCapability::ManageProjectSchema).is_ok(),"edit":authorize(&context,AccessCapability::MutateIssues).is_ok()}),
    ))
}

async fn save(
    State(state): State<Arc<BrowserState>>,
    Path((project, id)): Path<(Uuid, Uuid)>,
    mut request: Request,
) -> Result<Response, ApiError> {
    let (project, id) = (project.to_string(), id.to_string());
    let token = credentials(&state, &mut request).await?;
    let field: FieldEdit = input(request).await?;
    let choice = matches!(
        field.kind,
        FieldKind::SingleChoice | FieldKind::MultipleChoice
    );
    if !valid_name(&field.name)
        || choice != !field.options.is_empty()
        || field.options.iter().any(|o| !valid_name(&o.name))
    {
        return Err(invalid());
    }
    let options: BTreeSet<_> = field.options.iter().map(|o| o.id.to_string()).collect();
    if options.len() != field.options.len() {
        return Err(invalid());
    }
    let mut tx = crate::db::admitted_write(state.database.pool())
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
    let old: Option<(i64, String)> =
        sqlx::query_as("SELECT version,kind FROM custom_fields WHERE project_id=? AND id=?")
            .bind(&project)
            .bind(&id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|_| storage_unavailable())?;
    let version = old.as_ref().map_or(0, |r| r.0);
    if version.to_string() != field.expected_version {
        return Err(conflict());
    }
    let kind = serde_json::to_value(field.kind).map_err(|_| invalid())?;
    if old.is_some_and(|r| r.1 != kind.as_str().unwrap()) {
        return Err(invalid());
    }
    if field.visible_on_card && !field.archived {
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM custom_fields WHERE project_id=? AND id<>? AND visible_on_card=1 AND archived=0").bind(&project).bind(&id).fetch_one(&mut **tx).await.map_err(|_|storage_unavailable())?;
        if count >= 2 {
            return Err(ApiError::invalid_field(
                "visible_on_card",
                "Two fields already appear on cards",
            ));
        }
    }
    if field.required && !field.archived {
        let rows=sqlx::query("SELECT v.value_json FROM issues i JOIN statuses s ON s.project_id=i.project_id AND s.id=i.status_id LEFT JOIN custom_field_values v ON v.project_id=i.project_id AND v.issue_id=i.id AND v.field_id=? WHERE i.project_id=? AND i.trashed_at IS NULL AND s.category IN ('backlog','active')").bind(&id).bind(&project).fetch_all(&mut **tx).await.map_err(|_|storage_unavailable())?;
        for row in rows {
            if row
                .get::<Option<String>, _>("value_json")
                .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                .is_none_or(|v| empty_value(&v))
            {
                return Err(ApiError::invalid_field(
                    "required",
                    "Open issues still lack a value",
                ));
            }
        }
    }
    let old_options: Vec<String> =
        sqlx::query_scalar("SELECT id FROM custom_field_options WHERE project_id=? AND field_id=?")
            .bind(&project)
            .bind(&id)
            .fetch_all(&mut **tx)
            .await
            .map_err(|_| storage_unavailable())?;
    if old_options.iter().any(|oid| !options.contains(oid)) {
        return Err(ApiError::invalid_field(
            "options",
            "Archive existing options instead of deleting them",
        ));
    }
    sqlx::query("INSERT INTO custom_fields (project_id,id,name,kind,required,archived,visible_on_card) VALUES (?,?,?,?,?,?,?) ON CONFLICT(project_id,id) DO UPDATE SET name=excluded.name,required=excluded.required,archived=excluded.archived,visible_on_card=excluded.visible_on_card,version=version+1")
        .bind(&project).bind(&id).bind(field.name.trim()).bind(kind.as_str()).bind(field.required).bind(field.archived).bind(field.visible_on_card).execute(&mut **tx).await.map_err(|e|if e.as_database_error().is_some_and(|e|e.is_unique_violation()){conflict()}else{storage_unavailable()})?;
    for (pos, option) in field.options.into_iter().enumerate() {
        sqlx::query("INSERT INTO custom_field_options(project_id,field_id,id,name,archived,position) VALUES (?,?,?,?,?,?) ON CONFLICT(project_id,field_id,id) DO UPDATE SET name=excluded.name,archived=excluded.archived,position=excluded.position")
            .bind(&project).bind(&id).bind(option.id.to_string()).bind(option.name.trim()).bind(option.archived).bind(pos as i64).execute(&mut **tx).await.map_err(|_|storage_unavailable())?;
    }
    tx.commit().await.map_err(|_| storage_unavailable())?;
    Ok(no_store(json!({"version":(version+1).to_string()})))
}

async fn issue(
    tx: &mut Transaction<'_, Sqlite>,
    project: &str,
    number: i64,
) -> Result<(String, i64, bool, bool), ApiError> {
    sqlx::query_as("SELECT i.id,i.version,i.trashed_at IS NOT NULL,s.category IN ('active','backlog') FROM issues i JOIN statuses s ON s.id=i.status_id AND s.project_id=i.project_id WHERE i.project_id=? AND i.issue_number=?").bind(project).bind(number).fetch_optional(&mut **tx).await.map_err(|_|storage_unavailable())?.ok_or_else(missing)
}
async fn values(
    State(state): State<Arc<BrowserState>>,
    Path((project, number)): Path<(Uuid, i64)>,
    mut request: Request,
) -> Result<Response, ApiError> {
    let project = project.to_string();
    let token = credentials(&state, &mut request).await?;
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
    let (id, version, trashed, open) = issue(&mut tx, &project, number).await?;
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT field_id,value_json FROM custom_field_values WHERE project_id=? AND issue_id=?",
    )
    .bind(project)
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| storage_unavailable())?;
    let mut values = FieldValues::new();
    for (key, value) in rows {
        values.insert(
            key,
            serde_json::from_str(&value).map_err(|_| storage_unavailable())?,
        );
    }
    Ok(no_store(
        json!({"values":values,"version":version.to_string(),"trashed":trashed,"open":open}),
    ))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ValuesEdit {
    expected_version: String,
    values: FieldValues,
}
async fn edit_values(
    State(state): State<Arc<BrowserState>>,
    Path((project, number)): Path<(Uuid, i64)>,
    mut request: Request,
) -> Result<Response, ApiError> {
    let project = project.to_string();
    let token = credentials(&state, &mut request).await?;
    let edit: ValuesEdit = input(request).await?;
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| storage_unavailable())?;
    let (actor, _) = project_principal(
        &state,
        &mut tx,
        &token,
        &project,
        AccessCapability::MutateIssues,
    )
    .await?;
    let (id, mut version, trashed, open) = issue(&mut tx, &project, number).await?;
    if trashed {
        return Err(missing());
    }
    if edit.expected_version != version.to_string() {
        return Err(conflict());
    }
    let timestamp = crate::auth::time::format_timestamp(chrono::Utc::now());
    if store_values(
        &mut tx,
        &project,
        &id,
        &edit.values,
        open,
        Some((&actor, &timestamp)),
    )
    .await
    .map_err(|e| match e {
        IssueCreationError::InvalidFieldValue => invalid(),
        _ => storage_unavailable(),
    })? {
        version = version.checked_add(1).ok_or_else(conflict)?;
        sqlx::query("UPDATE issues SET version=?,updated_at=? WHERE id=?")
            .bind(version)
            .bind(&timestamp)
            .bind(&id)
            .execute(&mut **tx)
            .await
            .map_err(|_| storage_unavailable())?;
        sqlx::query("INSERT INTO outbox_events(id,event_kind,payload_version,project_id,issue_id,actor_user_id,issue_version,occurred_at) VALUES (?,'issue.field_updated',1,?,?,?,?,?)")
            .bind(Uuid::now_v7().to_string()).bind(project).bind(id).bind(actor).bind(version).bind(timestamp).execute(&mut **tx).await.map_err(|_|storage_unavailable())?;
    }
    tx.commit().await.map_err(|_| storage_unavailable())?;
    Ok(no_store(json!({"version":version.to_string()})))
}
