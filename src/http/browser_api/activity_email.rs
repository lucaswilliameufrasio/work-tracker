use super::{
    ApiError, BrowserState,
    inbox::recipient,
    labels::{credentials, input},
    no_store, storage_unavailable,
};
use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::Response,
    routing::get,
};
use serde::{Deserialize, Serialize};
use sqlx::{Sqlite, Transaction};
use std::sync::Arc;

pub(super) fn routes() -> Router<Arc<BrowserState>> {
    Router::new()
        .route(
            "/api/v1/me/activity-email",
            get(preferences).put(edit_preferences),
        )
        .route("/api/v1/admin/activity-email", get(policy).put(edit_policy))
}
#[derive(Serialize, sqlx::FromRow)]
struct Category {
    category: String,
    allowed: bool,
    subscribed: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    category: String,
    enabled: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BudgetChange {
    daily_limit: i64,
    expected_daily_limit: i64,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum PolicyChange {
    Category(Change),
    Budget(BudgetChange),
}
async fn require_admin(tx: &mut Transaction<'_, Sqlite>, user: &str) -> Result<(), ApiError> {
    let admin: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation_admins WHERE user_id=?)")
            .bind(user)
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| storage_unavailable())?;
    if !admin {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Installation administrator required",
            false,
        ));
    }
    Ok(())
}
async fn categories(
    tx: &mut Transaction<'_, Sqlite>,
    user: &str,
    admin: bool,
) -> Result<Response, ApiError> {
    let values:Vec<Category>=sqlx::query_as("SELECT p.category,p.enabled AS allowed,p.enabled AND o.user_id IS NULL AS subscribed FROM activity_email_policy p LEFT JOIN activity_email_opt_out o ON o.category=p.category AND o.user_id=? ORDER BY p.category").bind(user).fetch_all(&mut **tx).await.map_err(|_|storage_unavailable())?;
    let mut result = serde_json::json!({"categories":values});
    if admin {
        let (unattempted, retries, unknown): (i64, i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER(WHERE state='pending' AND attempts=0),
                    count(*) FILTER(WHERE state='pending' AND attempts>0),
                    count(*) FILTER(WHERE state='unknown')
             FROM activity_email_delivery WHERE state IN ('pending','unknown')",
        )
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| storage_unavailable())?;
        let blocked_addresses: i64 =
            sqlx::query_scalar("SELECT count(DISTINCT address_key) FROM blocked_mail_addresses")
                .fetch_one(&mut **tx)
                .await
                .map_err(|_| storage_unavailable())?;
        result["delivery"] = serde_json::json!({"unattempted":unattempted,"retries":retries,"unknown":unknown,"blocked_addresses":blocked_addresses});
        let timezone: Option<String> =
            sqlx::query_scalar("SELECT timezone FROM organizations WHERE id=1")
                .fetch_optional(&mut **tx)
                .await
                .map_err(|_| storage_unavailable())?;
        if let Some(timezone) = timezone {
            let day = crate::organization_timezone::OrganizationTimezone::parse(&timezone)
                .map_err(|_| storage_unavailable())?
                .local_date(chrono::Utc::now())
                .to_string();
            let (limit, attempts): (i64,i64) = sqlx::query_as("SELECT daily_limit,COALESCE((SELECT attempts FROM activity_email_usage WHERE local_day=?),0) FROM activity_email_budget WHERE id=1")
                .bind(&day).fetch_one(&mut **tx).await.map_err(|_| storage_unavailable())?;
            result["budget"] = serde_json::json!({"local_day":day,"timezone":timezone,"daily_limit":limit,"attempts":attempts});
        }
    }
    Ok(no_store(result))
}
async fn read(
    state: Arc<BrowserState>,
    mut request: Request,
    admin: bool,
) -> Result<Response, ApiError> {
    let token = credentials(&state, &mut request).await?;
    let mut tx = state
        .database
        .pool()
        .begin()
        .await
        .map_err(|_| storage_unavailable())?;
    let user = recipient(&state, &mut tx, &token).await?;
    if admin {
        require_admin(&mut tx, &user).await?;
    }
    categories(&mut tx, &user, admin).await
}
async fn edit(
    state: Arc<BrowserState>,
    mut request: Request,
    admin: bool,
) -> Result<Response, ApiError> {
    let token = credentials(&state, &mut request).await?;
    let change = if admin {
        input::<PolicyChange>(request).await?
    } else {
        PolicyChange::Category(input(request).await?)
    };
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| storage_unavailable())?;
    let user = recipient(&state, &mut tx, &token).await?;
    if admin {
        require_admin(&mut tx, &user).await?;
    }
    let change = match change {
        PolicyChange::Budget(budget) => {
            if !(0..=1_000_000).contains(&budget.daily_limit) {
                return Err(ApiError::invalid_field(
                    "daily_limit",
                    "Expected a limit between 0 and 1000000",
                ));
            }
            let updated = sqlx::query(
                "UPDATE activity_email_budget SET daily_limit=? WHERE id=1 AND daily_limit=?",
            )
            .bind(budget.daily_limit)
            .bind(budget.expected_daily_limit)
            .execute(&mut **tx)
            .await
            .map_err(|_| storage_unavailable())?;
            if updated.rows_affected() != 1 {
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "budget_changed",
                    "Refresh the current budget before editing",
                    false,
                ));
            }
            let response = categories(&mut tx, &user, admin).await?;
            tx.commit().await.map_err(|_| storage_unavailable())?;
            return Ok(response);
        }
        PolicyChange::Category(change) => change,
    };
    let allowed: bool =
        sqlx::query_scalar("SELECT enabled FROM activity_email_policy WHERE category=?")
            .bind(&change.category)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|_| storage_unavailable())?
            .ok_or_else(|| ApiError::invalid_field("category", "Unknown category"))?;
    if admin {
        sqlx::query("UPDATE activity_email_policy SET enabled=? WHERE category=?")
            .bind(change.enabled)
            .bind(&change.category)
            .execute(&mut **tx)
            .await
            .map_err(|_| storage_unavailable())?;
    } else if change.enabled {
        if !allowed {
            return Err(ApiError::invalid_field(
                "enabled",
                "Category disabled by installation policy",
            ));
        }
        sqlx::query("DELETE FROM activity_email_opt_out WHERE user_id=? AND category=?")
            .bind(&user)
            .bind(&change.category)
            .execute(&mut **tx)
            .await
            .map_err(|_| storage_unavailable())?;
    } else {
        sqlx::query("INSERT INTO activity_email_opt_out(user_id,category) VALUES(?,?) ON CONFLICT DO NOTHING").bind(&user).bind(&change.category).execute(&mut **tx).await.map_err(|_|storage_unavailable())?;
    }
    let response = categories(&mut tx, &user, admin).await?;
    tx.commit().await.map_err(|_| storage_unavailable())?;
    Ok(response)
}
async fn preferences(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    read(state, request, false).await
}
async fn policy(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    read(state, request, true).await
}
async fn edit_preferences(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    edit(state, request, false).await
}
async fn edit_policy(
    State(state): State<Arc<BrowserState>>,
    request: Request,
) -> Result<Response, ApiError> {
    edit(state, request, true).await
}
