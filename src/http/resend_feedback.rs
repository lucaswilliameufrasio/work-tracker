use crate::db::Database;
use axum::{
    Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode},
    routing::post,
};
use serde_json::Value;
use standardwebhooks::Webhook;
use std::{collections::HashMap, sync::Arc};

#[derive(Clone)]
struct Endpoint {
    database: Arc<Database>,
    keys: Arc<HashMap<i64, Webhook>>,
}

pub async fn routes(database: Arc<Database>, secrets: &str) -> Result<Router, &'static str> {
    let raw: HashMap<i64, String> =
        serde_json::from_str(secrets).map_err(|_| "invalid Resend webhook configuration")?;
    let mut keys = HashMap::new();
    let mut seen = std::collections::HashSet::new();
    for (revision, key) in &raw {
        if *revision < 1 || !key.starts_with("whsec_") || key.len() < 28 || !seen.insert(key) {
            return Err("invalid or reused Resend webhook key");
        }
        let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM mail_sender_revisions WHERE revision=? AND provider='resend')")
            .bind(revision).fetch_one(database.pool()).await.map_err(|_|"could not read Resend sender revisions")?;
        if !valid {
            return Err("webhook key does not reference an existing Resend sender revision");
        }
        keys.insert(
            *revision,
            Webhook::new(key).map_err(|_| "invalid Resend webhook key")?,
        );
    }
    Ok(Router::new()
        .route("/callbacks/resend/{revision}", post(receive))
        .layer(DefaultBodyLimit::max(65536))
        .with_state(Endpoint {
            database,
            keys: Arc::new(keys),
        }))
}
async fn receive(
    State(state): State<Endpoint>,
    Path(revision): Path<i64>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, StatusCode> {
    let verifier = state.keys.get(&revision).ok_or(StatusCode::NOT_FOUND)?;
    let mut canonical = HeaderMap::new();
    for (alias, name) in [
        ("svix-id", "webhook-id"),
        ("svix-timestamp", "webhook-timestamp"),
        ("svix-signature", "webhook-signature"),
    ] {
        if headers.get_all(alias).iter().count() != 1 || headers.contains_key(name) {
            return Err(StatusCode::UNAUTHORIZED);
        }
        canonical.insert(name, headers[alias].clone());
    }
    let timestamp = canonical["webhook-timestamp"]
        .to_str()
        .ok()
        .and_then(|v| v.parse::<i64>().ok());
    if !timestamp.is_some_and(|t| t.abs_diff(chrono::Utc::now().timestamp()) <= 300)
        || verifier.verify(&body, &canonical).is_err()
    {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let id = canonical["webhook-id"]
        .to_str()
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    let event: Value = serde_json::from_slice(&body).map_err(|_| StatusCode::BAD_REQUEST)?;
    let reason = match event["type"].as_str() {
        Some("email.complained") => "complaint",
        Some("email.bounced")
            if event.pointer("/data/bounce/type") == Some(&Value::from("Permanent"))
                && event.pointer("/data/bounce/subType") == Some(&Value::from("General")) =>
        {
            "permanent_bounce"
        }
        Some(_) => return Ok(StatusCode::NO_CONTENT),
        None => return Err(StatusCode::BAD_REQUEST),
    };
    let message = event
        .pointer("/data/email_id")
        .and_then(Value::as_str)
        .ok_or(StatusCode::BAD_REQUEST)?;
    let recipients = event
        .pointer("/data/to")
        .and_then(Value::as_array)
        .ok_or(StatusCode::BAD_REQUEST)?;
    if recipients.len() != 1
        || id.is_empty()
        || id.len() > 256
        || message.is_empty()
        || message.len() > 256
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let recipient = recipients[0]
        .as_str()
        .filter(|v| !v.is_empty() && v.len() <= 320)
        .ok_or(StatusCode::BAD_REQUEST)?;
    let mut tx = crate::db::admitted_write(state.database.pool())
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    sqlx::query("INSERT INTO resend_feedback(sender_revision,event_id,message_id,address_key,reason) SELECT revision,?,?,?,? FROM mail_sender_revisions WHERE revision=? AND provider='resend' ON CONFLICT DO NOTHING")
        .bind(id).bind(message).bind(recipient.to_ascii_lowercase()).bind(reason).bind(revision).execute(&mut **tx).await.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    tx.commit()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(StatusCode::NO_CONTENT)
}
