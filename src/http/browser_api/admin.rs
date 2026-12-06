use std::sync::Arc;

use axum::{
    Router,
    extract::{Path, Request, State},
    http::StatusCode,
    response::Response,
    routing::{get, post},
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::{
    access::{AccessCapability, AccessStore, authorize},
    accounts::{AccountAdministrationError, AccountAdministrationStore, AccountStatusChange},
    replication::ReplicationError,
};

use super::{
    BrowserState, authenticated_token, malformed_query, no_store, storage_unavailable,
    unauthenticated,
};

pub(super) fn routes() -> Router<Arc<BrowserState>> {
    Router::new()
        .route("/api/v1/admin/overview", get(overview))
        .route("/api/v1/admin/registration/domain", post(domain_policy))
        .route("/api/v1/admin/registration/mode", post(registration_mode))
        .route("/api/v1/admin/captcha/draft", post(save_captcha_draft))
        .route("/api/v1/admin/captcha/test", post(test_captcha))
        .route("/api/v1/admin/captcha/rollback", post(rollback_captcha))
        .route(
            "/api/v1/admin/captcha/disable",
            post(configure_captcha::<false>),
        )
        .route(
            "/api/v1/admin/captcha/activate",
            post(configure_captcha::<true>),
        )
        .route("/api/v1/admin/people", get(people))
        .route("/api/v1/admin/people/{person_id}/ban", post(ban_person))
        .route("/api/v1/admin/people/{person_id}/unban", post(unban_person))
        .route("/api/v1/admin/catalog", get(catalog))
        .route("/api/v1/admin/audit", get(audit))
        .route("/api/v1/admin/replication/capture", post(capture))
        .route("/api/v1/admin/replication/remote/check", post(check_remote))
        .route(
            "/api/v1/admin/replication/remote/generations",
            get(remote_generations),
        )
        .route("/api/v1/admin/replication/restore", post(restore))
        .route(
            "/api/v1/admin/replication/remote/restore",
            post(restore_remote),
        )
}

#[derive(Serialize)]
struct OverviewBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    database_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    database_available_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wal_bytes: Option<u64>,
    version: &'static str,
    uptime_seconds: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    process_rss_bytes: Option<u64>,
    sqlite_busy_write_starts: u64,
    api_concurrency_rejections: u64,
    api_concurrency_limit: u16,
    api_route_counts: std::collections::BTreeMap<String, crate::http::browser_budget::RouteCounts>,
    #[cfg(target_os = "linux")]
    process_cpu_milliseconds: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_captcha_change: Option<CaptchaChangeSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    captcha_draft: Option<CaptchaDraftSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    active_captcha: Option<ActiveCaptchaSummary>,
    registration_mode: String,
    disposable_domain_count: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    disposable_list_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    login_source: Option<&'static str>,
    mail_configured: bool,
    previous_sender_retries: i64,
    invitation_delivery: std::collections::BTreeMap<String, i64>,
    overdue_jobs: i64,
    ready_jobs: i64,
    scheduled_jobs: i64,
    organization_timezone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_job_available_at: Option<String>,
    running_jobs: i64,
    expired_job_leases: i64,
    failed_jobs_last_24h: i64,
    replication: ReplicationBody,
}

#[derive(Serialize, sqlx::FromRow)]
struct CaptchaDraftSummary {
    revision: String,
    provider: String,
    hostname: String,
    tested: bool,
}

#[derive(Serialize, sqlx::FromRow)]
struct ActiveCaptchaSummary {
    protect_signup: bool,
    revision: String,
    provider: String,
    hostname: String,
    protect_recovery: bool,
    protect_login: bool,
}

#[derive(Serialize, sqlx::FromRow)]
struct CaptchaChangeSummary {
    change_origin: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    actor_user_id: Option<String>,
    rollback_available: bool,
    change_number: i64,
    revision: String,
    action: String,
    changed_at: String,
}

#[derive(Serialize)]
struct ReplicationBody {
    generation_unavailable: bool,
    local_capture_failed: bool,
    snapshot: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    txid: Option<String>,
    same_filesystem: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    available_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    generation_started_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    generation_id: Option<uuid::Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    capture_interval_seconds: Option<u64>,
    generation_hours: u64,
    retained_generations: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote: Option<RemoteStatusBody>,
}

#[derive(Serialize)]
struct RemoteStatusBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    endpoint: Option<String>,
    region: String,
    path_style: bool,
    timeout_seconds: u64,
    location: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    acknowledged_txid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    acknowledged_age_seconds: Option<u64>,
    upload_failed: bool,
    retention_failed: bool,
}

#[derive(Serialize)]
struct PersonBody {
    user_id: String,
    display_name: String,
    organization_role: String,
    state: String,
    installation_admin: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    primary_email: Option<String>,
}

#[derive(Serialize)]
struct PeopleBody {
    data: Vec<PersonBody>,
    has_more: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_cursor: Option<String>,
}

#[derive(Serialize)]
struct ProjectBody {
    id: String,
    project_key: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    archived_at: Option<String>,
    membership_count: i64,
    issue_count: i64,
}

#[derive(Serialize)]
struct ProjectPageBody {
    data: Vec<ProjectBody>,
    has_more: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_cursor: Option<String>,
}

#[derive(Serialize)]
struct AuditBody {
    id: String,
    event_kind: String,
    result: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    actor_user_id: Option<String>,
    target_kind: String,
    target_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    occurred_at: String,
}

#[derive(Serialize)]
struct AuditPageBody {
    data: Vec<AuditBody>,
    has_more: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BanInput {
    reason: String,
}

#[derive(Serialize)]
struct ChangeBody {
    changed: bool,
}

#[derive(Serialize)]
struct CaptureBody {
    txid: String,
    transactions: u64,
    wal_frames: u64,
    snapshot_created: bool,
    generation_started: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote: Option<RemoteSyncBody>,
}

#[derive(Serialize)]
struct RemoteSyncBody {
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    txid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    objects_confirmed: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bytes_confirmed: Option<u64>,
}

#[derive(Serialize)]
struct RestoreBody {
    file_name: String,
}

async fn overview(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    let (parts, _) = request.into_parts();
    let _actor = installation_admin(&state, &parts).await?;
    let login_source = login_source(&state).await?;
    let mail_configured = state
        .mail
        .status()
        .await
        .map_err(|error| {
            tracing::warn!(%error, "mail status failed");
            storage_unavailable()
        })?
        .is_some();
    let replication = crate::replication::status(&state.database).await;
    let now = Utc::now();
    let (
        ready_jobs,
        overdue_jobs,
        running_jobs,
        expired_job_leases,
        failed_jobs_last_24h,
        scheduled_jobs,
        next_job_available_at,
        organization_timezone,
    ) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM jobs WHERE state='pending' AND available_at<=?1),
                (SELECT count(*) FROM jobs WHERE state='pending' AND available_at<?2),
                (SELECT count(*) FROM jobs WHERE state='running' AND lease_expires_at>?1),
                (SELECT count(*) FROM jobs WHERE state='running' AND lease_expires_at<=?1),
                (SELECT count(*) FROM jobs WHERE state='failed' AND finished_at>?3 AND finished_at<=?1),
                (SELECT count(*) FROM jobs WHERE state='pending' AND available_at>?1),
                (SELECT min(available_at) FROM jobs WHERE state='pending' AND available_at>?1),
                (SELECT timezone FROM organizations WHERE id=1)",
    )
    .bind(crate::auth::time::format_timestamp(now))
    .bind(crate::auth::time::format_timestamp(
        now - chrono::TimeDelta::minutes(5),
    ))
    .bind(crate::auth::time::format_timestamp(
        now - chrono::TimeDelta::hours(24),
    ))
    .fetch_one(state.database.pool())
    .await
    .map_err(|_| storage_unavailable())?;
    let deliveries: Vec<(String, i64)> =
        sqlx::query_as("SELECT state, count(*) FROM invitation_delivery GROUP BY state")
            .fetch_all(state.database.pool())
            .await
            .map_err(|_| storage_unavailable())?;
    let (registration_mode,disposable_domain_count,disposable_list_version)=sqlx::query_as("SELECT mode,(SELECT count(*) FROM disposable_domains),(SELECT version FROM disposable_list_state WHERE id=1) FROM registration_policy WHERE id=1")
        .fetch_one(state.database.pool()).await.map_err(|_|storage_unavailable())?;
    Ok(no_store(OverviewBody {
        database_bytes: replication.database_bytes,
        database_available_bytes: replication.database_available_bytes,
        wal_bytes: replication.wal_bytes,
        version: env!("CARGO_PKG_VERSION"),
        uptime_seconds: state.started.elapsed().as_secs(),
        process_rss_bytes: process_rss_bytes().await,
        sqlite_busy_write_starts: state.database.admission().busy_write_starts(),
        api_concurrency_rejections: state.budget.concurrency_rejections(),
        api_concurrency_limit: state.budget.limit(),
        api_route_counts: state.budget.route_counts(),
        #[cfg(target_os = "linux")]
        process_cpu_milliseconds: {
            let cpu = rustix::time::clock_gettime(rustix::time::ClockId::ProcessCPUTime);
            cpu.tv_sec as u64 * 1000 + cpu.tv_nsec as u64 / 1_000_000
        },
        last_captcha_change:sqlx::query_as("SELECT id AS change_number,change_origin,actor_user_id,revision, CASE WHEN is_rollback THEN 'rollback' ELSE action END AS action,changed_at, EXISTS(SELECT 1 FROM previous_captcha) AND NOT is_rollback AS rollback_available FROM signup_captcha_changes ORDER BY id DESC LIMIT 1").fetch_optional(state.database.pool()).await.map_err(|_|storage_unavailable())?,
        active_captcha:sqlx::query_as("SELECT revision,provider,hostname,protect_recovery,protect_login,protect_signup FROM signup_captcha WHERE singleton=1").fetch_optional(state.database.pool()).await.map_err(|_|storage_unavailable())?,
        captcha_draft:sqlx::query_as("SELECT revision,provider,hostname,tested_at IS NOT NULL AS tested FROM captcha_draft WHERE singleton=1").fetch_optional(state.database.pool()).await.map_err(|_|storage_unavailable())?,
        registration_mode,
        disposable_domain_count,
        disposable_list_version,
        ready_jobs, overdue_jobs, running_jobs, expired_job_leases,
        failed_jobs_last_24h,
        scheduled_jobs, next_job_available_at,
        organization_timezone,
        login_source,
        mail_configured,
        previous_sender_retries: state.mail.pending_retries_on_previous_senders().await.map_err(|_|storage_unavailable())?,
        invitation_delivery: deliveries.into_iter().collect(),
        replication: ReplicationBody {
            snapshot: replication.snapshot,
            txid: replication.txid,
            same_filesystem: replication.same_filesystem,
            available_bytes: replication.replica_available_bytes,
            generation_id: replication.generation_id,
            generation_unavailable: replication.generation_unavailable,
            local_capture_failed: replication.local_capture_failed,
            generation_started_at: replication
                .generation_started_at_millis
                .and_then(chrono::DateTime::from_timestamp_millis)
                .map(|at| at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
            capture_interval_seconds: replication
                .policy
                .capture_interval
                .map(|interval| interval.as_secs()),
            generation_hours: replication.policy.generation_age.as_secs() / 3600,
            retained_generations: u64::try_from(replication.policy.retained_generations.get())
                .unwrap_or(u64::MAX),
            remote: replication.remote.map(|remote| RemoteStatusBody {
                location: remote.location,
                endpoint:remote.endpoint,region:remote.region,path_style:remote.path_style,timeout_seconds:remote.timeout_seconds,
                acknowledged_txid: remote.acknowledged_txid,
                acknowledged_age_seconds: remote.acknowledged_age_seconds,
                upload_failed: remote.upload_failed,
                retention_failed: remote.retention_failed,
            }),
        },
    }))
}

async fn process_rss_bytes() -> Option<u64> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let status = tokio::fs::read_to_string("/proc/self/status").await.ok()?;
    let rss = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?;
    rss.trim()
        .strip_suffix(" kB")?
        .trim()
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}

async fn people(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    let (parts, _) = request.into_parts();
    authorize_installation_admin(&state, &parts).await?;
    let cursor = match parts.uri.query() {
        None => None,
        Some(query) => Some(
            query
                .strip_prefix("cursor=")
                .filter(|value| canonical_user_id(value))
                .ok_or_else(malformed_query)?,
        ),
    };
    let mut transaction = state
        .database
        .pool()
        .begin()
        .await
        .map_err(|_| storage_unavailable())?;
    let rows = sqlx::query(
        "SELECT users.id, users.display_name, users.state, organization_members.role, \
                EXISTS(SELECT 1 FROM installation_admins \
                       WHERE installation_admins.user_id = users.id) AS installation_admin, \
                (SELECT user_emails.address FROM user_emails \
                  WHERE user_emails.user_id = users.id AND user_emails.is_primary = 1 \
                  LIMIT 1) AS primary_email \
         FROM users \
          JOIN organization_members ON organization_members.user_id = users.id \
          WHERE ?1 IS NULL OR (users.display_name,users.id) > (SELECT display_name,id FROM users WHERE id=?1) \
         ORDER BY users.display_name ASC, users.id ASC \
          LIMIT 201",
    )
    .bind(cursor)
    .fetch_all(&mut *transaction)
    .await
    .map_err(|error| {
        tracing::warn!(%error, "people query failed");
        storage_unavailable()
    })?;
    transaction
        .commit()
        .await
        .map_err(|_| storage_unavailable())?;
    let has_more = rows.len() > 200;
    let mut data = Vec::new();
    for row in rows.into_iter().take(200) {
        let organization_role: String = row.try_get("role").map_err(|_| storage_unavailable())?;
        let state_name: String = row.try_get("state").map_err(|_| storage_unavailable())?;
        if !matches!(
            organization_role.as_str(),
            "owner" | "admin" | "member" | "guest"
        ) || !matches!(state_name.as_str(), "active" | "banned" | "disabled")
        {
            return Err(storage_unavailable());
        }
        let flag: i64 = row
            .try_get("installation_admin")
            .map_err(|_| storage_unavailable())?;
        let installation_admin = match flag {
            0 => false,
            1 => true,
            _ => return Err(storage_unavailable()),
        };
        let primary_email: Option<String> = row
            .try_get("primary_email")
            .map_err(|_| storage_unavailable())?;
        data.push(PersonBody {
            user_id: row.try_get("id").map_err(|_| storage_unavailable())?,
            display_name: row
                .try_get("display_name")
                .map_err(|_| storage_unavailable())?,
            organization_role,
            state: state_name,
            installation_admin,
            primary_email: primary_email.filter(|email| !email.is_empty()),
        });
    }
    let next_cursor = if has_more {
        data.last().map(|person| person.user_id.clone())
    } else {
        None
    };
    Ok(no_store(PeopleBody {
        data,
        has_more,
        next_cursor,
    }))
}

async fn catalog(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    let (parts, _) = request.into_parts();
    authorize_installation_admin(&state, &parts).await?;
    let cursor = match parts.uri.query() {
        None => "",
        Some(query) => query
            .strip_prefix("cursor=")
            .filter(|key| {
                (2..=6).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_uppercase())
            })
            .ok_or_else(malformed_query)?,
    };
    let mut transaction = state
        .database
        .pool()
        .begin()
        .await
        .map_err(|_| storage_unavailable())?;
    let rows = sqlx::query(
        "SELECT projects.id, projects.project_key, projects.name, projects.archived_at, \
                (SELECT COUNT(*) FROM project_members \
                  WHERE project_members.project_id = projects.id) AS membership_count, \
                (SELECT COUNT(*) FROM issues \
                  WHERE issues.project_id = projects.id) AS issue_count \
         FROM projects \
         WHERE projects.organization_id = 1 AND projects.project_key > ? \
         ORDER BY projects.project_key ASC \
          LIMIT 101",
    )
    .bind(cursor)
    .fetch_all(&mut *transaction)
    .await
    .map_err(|error| {
        tracing::warn!(%error, "catalog query failed");
        storage_unavailable()
    })?;
    transaction
        .commit()
        .await
        .map_err(|_| storage_unavailable())?;
    let has_more = rows.len() > 100;
    let mut data = Vec::new();
    for row in rows.into_iter().take(100) {
        let archived_at: Option<String> = row
            .try_get("archived_at")
            .map_err(|_| storage_unavailable())?;
        data.push(ProjectBody {
            id: row.try_get("id").map_err(|_| storage_unavailable())?,
            project_key: row
                .try_get("project_key")
                .map_err(|_| storage_unavailable())?,
            name: row.try_get("name").map_err(|_| storage_unavailable())?,
            archived_at: archived_at.filter(|value| !value.is_empty()),
            membership_count: row
                .try_get("membership_count")
                .map_err(|_| storage_unavailable())?,
            issue_count: row
                .try_get("issue_count")
                .map_err(|_| storage_unavailable())?,
        });
    }
    let next_cursor = if has_more {
        data.last().map(|project| project.project_key.clone())
    } else {
        None
    };
    Ok(no_store(ProjectPageBody {
        data,
        has_more,
        next_cursor,
    }))
}

async fn audit(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    let (parts, _) = request.into_parts();
    let _actor = authorize_installation_admin(&state, &parts).await?;
    let cursor = match parts.uri.query() {
        None => None,
        Some(query) => Some(
            query
                .strip_prefix("cursor=")
                .filter(|value| canonical_user_id(value))
                .ok_or_else(malformed_query)?,
        ),
    };
    let mut transaction = state
        .database
        .pool()
        .begin()
        .await
        .map_err(|_| storage_unavailable())?;
    let mut query = sqlx::QueryBuilder::new(
        "SELECT id, event_kind, result, actor_user_id, target_kind, target_id, reason, occurred_at FROM audit_events",
    );
    if let Some(cursor) = cursor {
        query
            .push(" WHERE (occurred_at,id) < (SELECT occurred_at,id FROM audit_events WHERE id=")
            .push_bind(cursor)
            .push(")");
    }
    query.push(" ORDER BY occurred_at DESC,id DESC LIMIT 51");
    let rows = query
        .build()
        .fetch_all(&mut *transaction)
        .await
        .map_err(|error| {
            tracing::warn!(%error, "audit query failed");
            storage_unavailable()
        })?;
    transaction
        .commit()
        .await
        .map_err(|_| storage_unavailable())?;
    let has_more = rows.len() > 50;
    let mut data = Vec::new();
    for row in rows.into_iter().take(50) {
        let result: String = row.try_get("result").map_err(|_| storage_unavailable())?;
        if !matches!(result.as_str(), "success" | "failure") {
            return Err(storage_unavailable());
        }
        let event_kind: String = row
            .try_get("event_kind")
            .map_err(|_| storage_unavailable())?;
        let occurred_at: String = row
            .try_get("occurred_at")
            .map_err(|_| storage_unavailable())?;
        let target_id: String = row
            .try_get("target_id")
            .map_err(|_| storage_unavailable())?;
        if event_kind.is_empty() || occurred_at.is_empty() || !canonical_user_id(&target_id) {
            return Err(storage_unavailable());
        }
        let actor_user_id: Option<String> = row
            .try_get("actor_user_id")
            .map_err(|_| storage_unavailable())?;
        let reason: Option<String> = row.try_get("reason").map_err(|_| storage_unavailable())?;
        data.push(AuditBody {
            id: row.try_get("id").map_err(|_| storage_unavailable())?,
            event_kind,
            result,
            actor_user_id: actor_user_id.filter(|value| canonical_user_id(value)),
            target_kind: row
                .try_get("target_kind")
                .map_err(|_| storage_unavailable())?,
            target_id,
            reason: reason.filter(|value| !value.is_empty()),
            occurred_at,
        });
    }
    let next_cursor = if has_more {
        data.last().map(|event| event.id.clone())
    } else {
        None
    };
    Ok(no_store(AuditPageBody {
        data,
        has_more,
        next_cursor,
    }))
}

async fn ban_person(
    State(state): State<Arc<BrowserState>>,
    path: Result<Path<String>, axum::extract::rejection::PathRejection>,
    request: Request,
) -> Result<Response, ApiError> {
    let (parts, body) = request.into_parts();
    let actor = installation_admin(&state, &parts).await?;
    let Path(person_id) = path.map_err(|_| {
        crate::http::error::ApiError::invalid_field("person_id", "Use a canonical UUID")
    })?;
    if !canonical_user_id(&person_id) {
        return Err(crate::http::error::ApiError::invalid_field(
            "person_id",
            "Use a canonical UUID",
        ));
    }
    let input: BanInput = read_json(body).await?;
    let changed = AccountAdministrationStore::new(state.database.pool().clone())
        .ban(&actor, &person_id, &input.reason, Utc::now())
        .await
        .map_err(account_error)?;
    Ok(no_store(ChangeBody {
        changed: changed == AccountStatusChange::Changed,
    }))
}

async fn unban_person(
    State(state): State<Arc<BrowserState>>,
    path: Result<Path<String>, axum::extract::rejection::PathRejection>,
    request: Request,
) -> Result<Response, ApiError> {
    let (parts, _) = request.into_parts();
    let actor = installation_admin(&state, &parts).await?;
    let Path(person_id) = path.map_err(|_| {
        crate::http::error::ApiError::invalid_field("person_id", "Use a canonical UUID")
    })?;
    if !canonical_user_id(&person_id) {
        return Err(crate::http::error::ApiError::invalid_field(
            "person_id",
            "Use a canonical UUID",
        ));
    }
    let changed = AccountAdministrationStore::new(state.database.pool().clone())
        .unban(&actor, &person_id, Utc::now())
        .await
        .map_err(account_error)?;
    Ok(no_store(ChangeBody {
        changed: changed == AccountStatusChange::Changed,
    }))
}

async fn capture(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    let (parts, _) = request.into_parts();
    let _actor = installation_admin(&state, &parts).await?;
    let report = crate::replication::capture(&state.database)
        .await
        .map_err(replication_error)?;
    Ok(no_store(CaptureBody {
        txid: report.txid,
        transactions: report.transactions,
        wal_frames: report.wal_frames,
        snapshot_created: report.snapshot_created,
        generation_started: report.generation_started,
        remote: report.remote.map(|remote| match remote {
            crate::replication::RemoteSync::Synced {
                txid,
                objects_confirmed,
                bytes_confirmed,
            } => RemoteSyncBody {
                status: "synced",
                txid: Some(txid),
                objects_confirmed: Some(objects_confirmed),
                bytes_confirmed: Some(bytes_confirmed),
            },
            crate::replication::RemoteSync::Failed => RemoteSyncBody {
                status: "failed",
                txid: None,
                objects_confirmed: None,
                bytes_confirmed: None,
            },
        }),
    }))
}

async fn remote_generations(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    const PAGE_SIZE: usize = 50;
    #[derive(Serialize)]
    struct GenerationPage {
        data: Vec<uuid::Uuid>,
        has_more: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        next_cursor: Option<uuid::Uuid>,
    }
    let (parts, _) = request.into_parts();
    authorize_installation_admin(&state, &parts).await?;
    let before = match parts.uri.query() {
        None => None,
        Some(query) => Some(
            query
                .strip_prefix("cursor=")
                .filter(|value| canonical_user_id(value))
                .and_then(|value| uuid::Uuid::parse_str(value).ok())
                .filter(|id| {
                    id.get_version_num() == 7 && id.get_variant() == uuid::Variant::RFC4122
                })
                .ok_or_else(malformed_query)?,
        ),
    };
    let mut data =
        crate::replication::published_generation_page(&state.database, before, PAGE_SIZE + 1)
            .await
            .map_err(replication_error)?;
    let has_more = data.len() > PAGE_SIZE;
    data.truncate(PAGE_SIZE);
    let next_cursor = if has_more { data.last().copied() } else { None };
    Ok(no_store(GenerationPage {
        data,
        has_more,
        next_cursor,
    }))
}

async fn restore_remote(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct RestorePoint {
        generation: uuid::Uuid,
        txid: String,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    #[serde(untagged)]
    enum Selection {
        Exact(RestorePoint),
        Generation { generation: uuid::Uuid },
        Latest {},
    }
    let (parts, body) = request.into_parts();
    installation_admin(&state, &parts).await?;
    let bytes = axum::body::to_bytes(body, 512 * 1024)
        .await
        .map_err(|_| malformed_query())?;
    let selection = if bytes.is_empty() {
        Selection::Latest {}
    } else {
        serde_json::from_slice(&bytes).map_err(|_| {
            ApiError::invalid_field(
                "body",
                "Expected a generation with an optional txid, or an empty object",
            )
        })?
    };
    let (generation, txid) = match selection {
        Selection::Latest {} => (None, None),
        Selection::Generation { generation } => (Some(generation), None),
        Selection::Exact(point) => {
            let txid = point
                .txid
                .parse::<u64>()
                .ok()
                .filter(|value| *value > 0 && value.to_string() == point.txid)
                .ok_or_else(|| {
                    ApiError::invalid_field("txid", "Use a positive decimal transaction ID")
                })?;
            (Some(point.generation), Some(txid))
        }
    };
    if generation
        .is_some_and(|id| id.get_version_num() != 7 || id.get_variant() != uuid::Variant::RFC4122)
    {
        return Err(ApiError::invalid_field(
            "generation",
            "Use a UUIDv7 generation",
        ));
    }
    let report = crate::replication::restore_remote_generation(&state.database, generation, txid)
        .await
        .map_err(replication_error)?;
    Ok(no_store(RestoreBody {
        file_name: report.file_name,
    }))
}

async fn check_remote(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    let (parts, _) = request.into_parts();
    installation_admin(&state, &parts).await?;
    let report = crate::replication::check_remote_access(state.database.clone())
        .await
        .map_err(replication_error)?;
    Ok(no_store(report))
}

async fn restore(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    let (parts, _) = request.into_parts();
    let _actor = installation_admin(&state, &parts).await?;
    let report = crate::replication::restore_latest(&state.database)
        .await
        .map_err(replication_error)?;
    Ok(no_store(RestoreBody {
        file_name: report.file_name,
    }))
}

type ApiError = crate::http::error::ApiError;

async fn installation_admin(
    state: &BrowserState,
    request: &axum::http::request::Parts,
) -> Result<String, ApiError> {
    if request.uri.query().is_some() {
        authenticated_token(state, request).await?;
        return Err(malformed_query());
    }
    authorize_installation_admin(state, request).await
}

async fn authorize_installation_admin(
    state: &BrowserState,
    request: &axum::http::request::Parts,
) -> Result<String, ApiError> {
    let token = authenticated_token(state, request).await?;
    let mut transaction = state
        .database
        .pool()
        .begin()
        .await
        .map_err(|_| storage_unavailable())?;
    let actor = state
        .sessions
        .authenticate_in_transaction(&mut transaction, &token, Utc::now())
        .await
        .map_err(|_| storage_unavailable())?
        .ok_or_else(unauthenticated)?;
    let context = AccessStore::load_organization_context_in_transaction(
        &mut transaction,
        actor.user_id(),
        false,
    )
    .await
    .map_err(|_| storage_unavailable())?
    .ok_or_else(forbidden)?;
    transaction
        .commit()
        .await
        .map_err(|_| storage_unavailable())?;
    authorize(&context, AccessCapability::ConfigureInstallationSettings)
        .map_err(|_| forbidden())?;
    Ok(actor.user_id().to_owned())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DomainPolicyInput {
    domain: String,
    action: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModeInput {
    mode: String,
    expected_mode: Option<String>,
}

async fn registration_mode(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    let (parts, body) = request.into_parts();
    let token = authenticated_token(&state, &parts).await?;
    if parts.uri.query().is_some() {
        return Err(malformed_query());
    }
    let input: ModeInput = read_json(body).await?;
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| storage_unavailable())?;
    authorize_settings(&state, &mut tx, &token).await?;
    if let Some(expected) = input.expected_mode {
        let current: String = sqlx::query_scalar("SELECT mode FROM registration_policy WHERE id=1")
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| storage_unavailable())?;
        if current != expected {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "registration_mode_changed",
                "Registration mode changed; review the current setting",
                false,
            ));
        }
    }
    if !crate::auth::registration_policy::set_mode(&mut tx, &input.mode)
        .await
        .map_err(|_| storage_unavailable())?
    {
        return Err(ApiError::invalid_field(
            "mode",
            "Select a supported mode; open registration requires a configured login and email verification",
        ));
    }
    tx.commit().await.map_err(|_| storage_unavailable())?;
    Ok(no_store(serde_json::json!({"mode":input.mode})))
}

async fn configure_captcha<const ENABLE: bool>(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        revision: uuid::Uuid,
        expected_change: i64,
        flows: Option<crate::auth::captcha_draft::CaptchaFlows>,
    }
    let (parts, body) = request.into_parts();
    let token = authenticated_token(&state, &parts).await?;
    if parts.uri.query().is_some() {
        return Err(malformed_query());
    }
    let input: Input = read_json(body).await?;
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| storage_unavailable())?;
    let actor = authorize_settings(&state, &mut tx, &token).await?;
    let flows = match (ENABLE, input.flows) {
        (true, Some(flows)) if flows.signup || flows.recovery || flows.login => flows,
        (false, None) => crate::auth::captcha_draft::CaptchaFlows {
            signup: false,
            recovery: false,
            login: false,
        },
        _ => {
            return Err(ApiError::invalid_field(
                "flows",
                "Select at least one flow when activating; omit flows when disabling",
            ));
        }
    };
    crate::auth::captcha_draft::configure_in_transaction(
        &mut tx,
        input.revision,
        ENABLE,
        flows,
        Some(input.expected_change),
        Some(&actor),
    )
    .await
    .map_err(captcha_change_error)?;
    tx.commit().await.map_err(|_| storage_unavailable())?;
    Ok(no_store(ChangeBody { changed: true }))
}
fn captcha_change_error(err: Box<dyn std::error::Error>) -> ApiError {
    if err.is::<sqlx::Error>() {
        storage_unavailable()
    } else {
        ApiError::new(
            StatusCode::CONFLICT,
            "captcha_changed",
            "Review the current CAPTCHA configuration",
            false,
        )
    }
}
async fn rollback_captcha(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        revision: uuid::Uuid,
        expected_change: i64,
    }
    let (parts, body) = request.into_parts();
    let token = authenticated_token(&state, &parts).await?;
    if parts.uri.query().is_some() {
        return Err(malformed_query());
    }
    let input: Input = read_json(body).await?;
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| storage_unavailable())?;
    let actor = authorize_settings(&state, &mut tx, &token).await?;
    crate::auth::captcha_draft::rollback_in_transaction(
        &mut tx,
        input.revision,
        Some(input.expected_change),
        Some(&actor),
    )
    .await
    .map_err(captcha_change_error)?;
    tx.commit().await.map_err(|_| storage_unavailable())?;
    Ok(no_store(ChangeBody { changed: true }))
}

async fn save_captcha_draft(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        provider: String,
        hostname: String,
        sitekey: String,
        secret: String,
        expected_revision: Option<uuid::Uuid>,
    }
    let (parts, body) = request.into_parts();
    let token = authenticated_token(&state, &parts).await?;
    if parts.uri.query().is_some() {
        return Err(malformed_query());
    }
    let input: Input = read_json(body).await?;
    let secret = zeroize::Zeroizing::new(input.secret);
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| storage_unavailable())?;
    authorize_settings(&state, &mut tx, &token).await?;
    let revision: Option<String> =
        sqlx::query_scalar("SELECT revision FROM captcha_draft WHERE singleton=1")
            .fetch_optional(&mut **tx)
            .await
            .map_err(|_| storage_unavailable())?;
    if revision != input.expected_revision.map(|v| v.to_string()) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "captcha_changed",
            "Review the current CAPTCHA draft",
            false,
        ));
    }
    crate::auth::captcha_draft::save_in_transaction(
        &mut tx,
        &state.security.master_key(),
        &input.provider,
        &input.hostname,
        &input.sitekey,
        &secret,
    )
    .await
    .map_err(|e| {
        if e.is::<sqlx::Error>() {
            storage_unavailable()
        } else {
            ApiError::invalid_field("captcha", "Check the hostname, provider and keys")
        }
    })?;
    tx.commit().await.map_err(|_| storage_unavailable())?;
    Ok(no_store(ChangeBody { changed: true }))
}

async fn test_captcha(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        revision: uuid::Uuid,
        response: String,
    }
    let (parts, body) = request.into_parts();
    installation_admin(&state, &parts).await?;
    let token = authenticated_token(&state, &parts).await?;
    let input: Input = read_json(body).await?;
    let stale = || {
        ApiError::new(
            StatusCode::CONFLICT,
            "captcha_changed",
            "Review the current CAPTCHA draft",
            false,
        )
    };
    let verified = crate::auth::captcha_draft::verify_draft(
        state.database.pool(),
        &state.security.master_key(),
        input.revision,
        &input.response,
        #[cfg(test)]
        None,
    )
    .await
    .map_err(|err| {
        if matches!(
            err.downcast_ref::<sqlx::Error>(),
            Some(sqlx::Error::RowNotFound)
        ) {
            return stale();
        }
        use crate::auth::recaptcha::VerificationError;
        match err.downcast_ref::<VerificationError>() {
            Some(VerificationError::Rejected) => {
                return ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "captcha_test_rejected",
                    "Use a fresh widget response from the configured hostname",
                    false,
                );
            }
            Some(VerificationError::Configuration) => {
                return ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "captcha_configuration_rejected",
                    "The provider rejected the configured credential or site key",
                    false,
                );
            }
            _ => {}
        }
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "captcha_test_unavailable",
            "Could not verify the CAPTCHA configuration",
            false,
        )
    })?;
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| storage_unavailable())?;
    authorize_settings(&state, &mut tx, &token).await?;
    if !verified
        .mark(&mut tx)
        .await
        .map_err(|_| storage_unavailable())?
    {
        return Err(stale());
    }
    tx.commit().await.map_err(|_| storage_unavailable())?;
    Ok(no_store(ChangeBody { changed: true }))
}

async fn authorize_settings(
    state: &BrowserState,
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    token: &crate::auth::SessionToken,
) -> Result<String, ApiError> {
    let actor = super::inbox::recipient(state, tx, token).await?;
    let context = AccessStore::load_organization_context_in_transaction(tx, &actor, false)
        .await
        .map_err(|_| storage_unavailable())?
        .ok_or_else(forbidden)?;
    authorize(&context, AccessCapability::ConfigureInstallationSettings)
        .map_err(|_| forbidden())?;
    Ok(actor)
}

async fn domain_policy(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    let (parts, body) = request.into_parts();
    let token = authenticated_token(&state, &parts).await?;
    if parts.uri.query().is_some() {
        return Err(malformed_query());
    }
    let input: DomainPolicyInput = read_json(body).await?;
    let domain = crate::auth::registration_domains::normalize_domain(&input.domain)
        .ok_or_else(|| ApiError::invalid_field("domain", "Use a DNS domain"))?;
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| storage_unavailable())?;
    authorize_settings(&state, &mut tx, &token).await?;
    match input.action.as_str() {
        "check" => {}
        "allow" | "deny" => {
            sqlx::query("INSERT INTO registration_domain_rules(domain,action) VALUES(?,?) ON CONFLICT(domain) DO UPDATE SET action=excluded.action").bind(&domain).bind(&input.action).execute(&mut **tx).await.map_err(|_|storage_unavailable())?;
        }
        "remove" => {
            sqlx::query("DELETE FROM registration_domain_rules WHERE domain=?")
                .bind(&domain)
                .execute(&mut **tx)
                .await
                .map_err(|_| storage_unavailable())?;
        }
        _ => {
            return Err(ApiError::invalid_field(
                "action",
                "Use check, allow, deny or remove",
            ));
        }
    }
    let rule = crate::auth::registration_domains::matching_rule(&mut tx, &domain)
        .await
        .map_err(|_| storage_unavailable())?;
    tx.commit().await.map_err(|_| storage_unavailable())?;
    let (matched, decision, source) = match rule {
        Some(rule) => (
            Some(rule.domain),
            rule.action,
            if rule.imported {
                "imported"
            } else {
                "explicit"
            },
        ),
        None => (None, "allow".into(), "default"),
    };
    Ok(no_store(
        serde_json::json!({"domain":domain,"decision":decision,"matched":matched,"source":source}),
    ))
}
async fn login_source(state: &BrowserState) -> Result<Option<&'static str>, ApiError> {
    let source: Option<String> =
        sqlx::query_scalar("SELECT source FROM installation_login WHERE singleton = 1")
            .fetch_optional(state.database.pool())
            .await
            .map_err(|_| storage_unavailable())?;
    match source.as_deref() {
        None => Ok(None),
        Some("puxiri") => Ok(Some("puxiri")),
        Some("muira") => Ok(Some("muira")),
        Some(_) => Err(storage_unavailable()),
    }
}

async fn read_json<T: for<'de> Deserialize<'de>>(body: axum::body::Body) -> Result<T, ApiError> {
    let bytes = axum::body::to_bytes(body, 512 * 1024).await.map_err(|_| {
        crate::http::error::ApiError::new(
            StatusCode::BAD_REQUEST,
            "malformed_request",
            "Request body could not be read",
            false,
        )
    })?;
    serde_json::from_slice(&bytes).map_err(|_| {
        crate::http::error::ApiError::new(
            StatusCode::BAD_REQUEST,
            "malformed_request",
            "Request JSON is malformed or unsupported",
            false,
        )
    })
}

fn account_error(error: AccountAdministrationError) -> ApiError {
    match error {
        AccountAdministrationError::Forbidden => forbidden(),
        AccountAdministrationError::TargetNotFound => crate::http::error::ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            "That account was not found",
            false,
        ),
        AccountAdministrationError::InvalidReason => crate::http::error::ApiError::invalid_field(
            "reason",
            "Use one single line, at most 500 characters",
        ),
        AccountAdministrationError::LastInstallationAdmin
        | AccountAdministrationError::LastOrganizationOwner
        | AccountAdministrationError::LastProjectManager => crate::http::error::ApiError::new(
            StatusCode::CONFLICT,
            "last_administrator",
            "Keep another active administrator before this change",
            false,
        ),
        AccountAdministrationError::TargetNotActive
        | AccountAdministrationError::TargetNotBanned
        | AccountAdministrationError::TargetNotDisabled
        | AccountAdministrationError::AnonymizedAccount => crate::http::error::ApiError::new(
            StatusCode::CONFLICT,
            "account_state",
            "That account cannot change in this way",
            false,
        ),
        AccountAdministrationError::CorruptState
        | AccountAdministrationError::Access(_)
        | AccountAdministrationError::Database(_)
        | AccountAdministrationError::Audit(_) => storage_unavailable(),
    }
}

fn replication_error(error: ReplicationError) -> ApiError {
    match error {
        ReplicationError::Busy => crate::http::error::ApiError::new(
            StatusCode::CONFLICT,
            "replication_busy",
            "Another capture already holds the database",
            false,
        ),
        ReplicationError::RemoteNotConfigured => crate::http::error::ApiError::new(
            StatusCode::CONFLICT,
            "replication_remote_not_configured",
            "No S3-compatible replication destination is configured",
            false,
        ),
        ReplicationError::Remote(error) => {
            tracing::warn!(%error, "remote replication request failed");
            crate::http::error::ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "replication_remote_unavailable",
                "The S3-compatible replication destination could not be read",
                true,
            )
        }
        ReplicationError::Unavailable(error) => {
            tracing::warn!(%error, "replication request failed");
            storage_unavailable()
        }
    }
}

fn forbidden() -> ApiError {
    crate::http::error::ApiError::new(
        StatusCode::FORBIDDEN,
        "permission_denied",
        "Installation administration is required",
        false,
    )
}

fn canonical_user_id(value: &str) -> bool {
    uuid::Uuid::parse_str(value).is_ok_and(|id| id.to_string() == value)
}
