use std::sync::Arc;

use axum::{
    Json, Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use rust_embed::RustEmbed;
use serde::Serialize;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::db::Database;

mod browser_api;
mod browser_budget;
pub mod browser_session;
mod error;
mod mcp;
pub mod openapi;
pub mod resend_feedback;

#[derive(RustEmbed)]
#[folder = "web/dist/"]
struct Assets;

pub fn router(database: Arc<Database>) -> Router {
    security_headers(base_router(database))
}

pub fn router_with_browser_sessions(
    database: Arc<Database>,
    security: browser_session::BrowserSessionSecurity,
    policy: crate::auth::session::SessionPolicy,
) -> Router {
    router_with_entry(
        database,
        security,
        policy,
        Arc::new(crate::auth::entry::DisabledMuiraExchange),
    )
}

pub fn router_with_entry(
    database: Arc<Database>,
    security: browser_session::BrowserSessionSecurity,
    policy: crate::auth::session::SessionPolicy,
    exchange: Arc<dyn crate::auth::entry::MuiraCodeExchange>,
) -> Router {
    router_with_entry_and_concurrency(
        database,
        security,
        policy,
        exchange,
        DEFAULT_BROWSER_API_CONCURRENCY,
    )
}

pub const DEFAULT_BROWSER_API_CONCURRENCY: u16 = 8;

pub fn router_with_entry_and_concurrency(
    database: Arc<Database>,
    security: browser_session::BrowserSessionSecurity,
    policy: crate::auth::session::SessionPolicy,
    exchange: Arc<dyn crate::auth::entry::MuiraCodeExchange>,
    concurrency: u16,
) -> Router {
    assert!((1..=64).contains(&concurrency));
    let runtime = crate::mcp::McpRuntime {
        pool: database.pool().clone(),
        policy,
        master_key: security.master_key(),
        origin: security.canonical_origin().to_owned(),
    };
    security_headers(
        base_router(database.clone())
            .merge(mcp::routes(runtime))
            .merge(browser_api::routes(
                database,
                security,
                policy,
                exchange,
                concurrency,
            )),
    )
}

fn base_router(database: Arc<Database>) -> Router {
    Router::new()
        .route("/health/live", get(live))
        .route("/health/ready", get(ready))
        .fallback(frontend)
        .with_state(database)
}

fn security_headers(router: Router) -> Router {
    router.layer(SetResponseHeaderLayer::if_not_present(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(
                "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'",
            ),
        ))
}

#[derive(Serialize)]
struct Health {
    status: &'static str,
}

async fn live() -> Json<Health> {
    Json(Health { status: "live" })
}

async fn ready(State(database): State<Arc<Database>>) -> Response {
    let (code, status) = if database.is_ready().await {
        (StatusCode::OK, "ready")
    } else {
        tracing::warn!("database readiness probe failed");
        (StatusCode::SERVICE_UNAVAILABLE, "not_ready")
    };
    (
        code,
        [(header::CACHE_CONTROL, "no-store")],
        Json(Health { status }),
    )
        .into_response()
}

async fn frontend(State(database): State<Arc<Database>>, request: Request) -> Response {
    let path = request.uri().path().trim_start_matches('/');
    if path.split('/').next().is_some_and(|prefix| {
        matches!(
            prefix,
            "api" | "auth" | "admin" | "setup" | "mcp" | "health"
        )
    }) {
        return error::ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            "Resource not found",
            false,
        )
        .into_response();
    }
    if request.method() != Method::GET && request.method() != Method::HEAD {
        return (
            StatusCode::METHOD_NOT_ALLOWED,
            [(header::ALLOW, "GET, HEAD")],
        )
            .into_response();
    }
    if path.contains("..") || path.contains('%') {
        return StatusCode::NOT_FOUND.into_response();
    }
    let (name, cache) = if path.is_empty()
        || path == "index.html"
        || !path.contains('.') && !path.starts_with("assets/")
    {
        (
            "index.html",
            if path.is_empty()
                || path == "index.html"
                || path == "convite"
                || path == "convites"
                || path == "gestao"
                || path == "itens"
                || path == "settings/sessions"
                || path == "projects"
                || path.starts_with("projects/")
            {
                "no-store"
            } else {
                "no-cache"
            },
        )
    } else {
        (path, "public, max-age=31536000, immutable")
    };
    let Some(asset) = Assets::get(name) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mime = mime_guess::from_path(name).first_or_octet_stream();
    let body = if request.method() == Method::HEAD {
        Body::empty()
    } else {
        Body::from(asset.data.into_owned())
    };
    let mut response = (
        [
            (header::CONTENT_TYPE, mime.as_ref()),
            (header::CACHE_CONTROL, cache),
        ],
        body,
    )
        .into_response();
    if path.is_empty() || path == "index.html" {
        let provider:Option<String>=match sqlx::query_scalar("SELECT provider FROM signup_captcha WHERE singleton=1 AND (protect_login=1 OR protect_recovery=1 OR EXISTS(SELECT 1 FROM registration_policy WHERE mode='open')) AND EXISTS(SELECT 1 FROM installation_login WHERE source='puxiri')").fetch_optional(database.pool()).await {
            Ok(provider)=>provider, Err(_)=>return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        };
        let sources = match provider.as_deref() {
            Some("turnstile") => Some((
                "https://challenges.cloudflare.com",
                "https://challenges.cloudflare.com",
            )),
            Some("hcaptcha") => Some((
                "https://hcaptcha.com https://*.hcaptcha.com",
                "https://hcaptcha.com https://*.hcaptcha.com",
            )),
            Some("recaptcha_v2") => Some((
                "https://www.google.com/recaptcha/ https://www.gstatic.com/recaptcha/",
                "https://www.google.com/recaptcha/ https://recaptcha.google.com/recaptcha/",
            )),
            _ => None,
        };
        if let Some((scripts, frames)) = sources {
            let csp = format!(
                "default-src 'self'; script-src 'self' {scripts}; frame-src {frames}; style-src 'self'; img-src 'self'; font-src 'self'; connect-src 'self' {frames}; object-src 'none'; base-uri 'none'; frame-ancestors 'none'"
            );
            response.headers_mut().insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_str(&csp).expect("static provider policy"),
            );
        }
    }
    response
}
