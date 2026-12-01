use chrono::{DateTime, TimeDelta, Utc};
use serde::Deserialize;
use std::time::Duration;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum VerificationError {
    #[error("challenge rejected")]
    Rejected,
    #[error("verification service unavailable")]
    Unavailable,
    #[error("verification provider rejected the configured credential or site key")]
    Configuration,
}

#[derive(Deserialize)]
struct Verification {
    success: bool,
    hostname: Option<String>,
    challenge_ts: Option<String>,
    score: Option<f64>,
    action: Option<String>,
    #[serde(default, rename = "error-codes")]
    errors: Vec<String>,
}

impl Verification {
    fn check(
        &self,
        hostname: &str,
        now: DateTime<Utc>,
        provider: CheckboxProvider<'_>,
    ) -> Result<(), VerificationError> {
        if !self.success {
            if self.errors.iter().any(|code| {
                matches!(
                    code.as_str(),
                    "missing-input-secret" | "invalid-input-secret" | "sitekey-secret-mismatch"
                )
            }) {
                return Err(VerificationError::Configuration);
            }
            if self.errors.iter().any(|code| code == "internal-error") {
                return Err(VerificationError::Unavailable);
            }
            return Err(VerificationError::Rejected);
        }
        let timestamp = self
            .challenge_ts
            .as_deref()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok());
        let (lifetime, variant_matches) = match provider {
            CheckboxProvider::Turnstile(expected) => (
                TimeDelta::minutes(5),
                self.action.as_deref() == Some(expected),
            ),
            CheckboxProvider::RecaptchaV2 => (TimeDelta::minutes(2), self.score.is_none()),
            CheckboxProvider::Hcaptcha(_) => (TimeDelta::minutes(2), true),
        };
        let recent = timestamp.is_some_and(|ts| {
            let age = now.signed_duration_since(ts);
            (TimeDelta::zero()..lifetime).contains(&age)
        });
        if self.errors.is_empty()
            && variant_matches
            && recent
            && self
                .hostname
                .as_deref()
                .is_some_and(|name| name.eq_ignore_ascii_case(hostname))
        {
            Ok(())
        } else {
            Err(VerificationError::Rejected)
        }
    }
}

#[derive(Clone, Copy)]
pub enum CheckboxProvider<'a> {
    RecaptchaV2,
    Hcaptcha(uuid::Uuid),
    Turnstile(&'a str),
}

impl CheckboxProvider<'_> {
    pub async fn redeem(
        self,
        secret: &str,
        response: &str,
        hostname: &str,
    ) -> Result<(), VerificationError> {
        let endpoint = match self {
            Self::RecaptchaV2 => "https://www.google.com/recaptcha/api/siteverify",
            Self::Hcaptcha(_) => "https://api.hcaptcha.com/siteverify",
            Self::Turnstile(_) => "https://challenges.cloudflare.com/turnstile/v0/siteverify",
        };
        verify_at(endpoint, secret, response, hostname, self).await
    }
}

/// Redeem a checkbox response once, without forwarding an address or retrying
/// an ambiguous request. A successful diagnostic consumes the response.
pub async fn verify(secret: &str, response: &str, hostname: &str) -> Result<(), VerificationError> {
    CheckboxProvider::RecaptchaV2
        .redeem(secret, response, hostname)
        .await
}

pub async fn verify_hcaptcha(
    secret: &str,
    response: &str,
    hostname: &str,
    sitekey: uuid::Uuid,
) -> Result<(), VerificationError> {
    CheckboxProvider::Hcaptcha(sitekey)
        .redeem(secret, response, hostname)
        .await
}

pub(super) async fn verify_at(
    endpoint: &str,
    secret: &str,
    response: &str,
    hostname: &str,
    provider: CheckboxProvider<'_>,
) -> Result<(), VerificationError> {
    let hostname = super::registration_domains::normalize_domain(hostname)
        .ok_or(VerificationError::Rejected)?;
    if secret.is_empty() || response.is_empty() || response.len() > 8192 {
        return Err(VerificationError::Rejected);
    }
    if let CheckboxProvider::Turnstile(action) = provider
        && (response.len() > 2048
            || action.is_empty()
            || action.len() > 32
            || !action
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')))
    {
        return Err(VerificationError::Rejected);
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .map_err(|_| VerificationError::Unavailable)?;
    let sitekey = match provider {
        CheckboxProvider::RecaptchaV2 | CheckboxProvider::Turnstile(_) => None,
        CheckboxProvider::Hcaptcha(id) => Some(id.to_string()),
    };
    let mut form = vec![("secret", secret), ("response", response)];
    if let Some(key) = sitekey.as_deref() {
        form.push(("sitekey", key));
    }
    let mut reply = client
        .post(endpoint)
        .form(&form)
        .send()
        .await
        .map_err(|_| VerificationError::Unavailable)?;
    let status = reply.status();
    // Some providers use HTTP 400 as well as a JSON error code for invalid
    // credentials or responses. Never accept a challenge on a failed request.
    if !status.is_success() && status != reqwest::StatusCode::BAD_REQUEST {
        return Err(VerificationError::Unavailable);
    }
    let mut body = Vec::new();
    while let Some(chunk) = reply
        .chunk()
        .await
        .map_err(|_| VerificationError::Unavailable)?
    {
        if chunk.len() > 16384 - body.len() {
            return Err(VerificationError::Unavailable);
        }
        body.extend_from_slice(&chunk);
    }
    let verification: Verification =
        serde_json::from_slice(&body).map_err(|_| VerificationError::Unavailable)?;
    if !status.is_success() && (verification.success || verification.errors.is_empty()) {
        return Err(VerificationError::Unavailable);
    }
    verification.check(&hostname, Utc::now(), provider)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn bad_request_can_explain_rejection_but_never_confirm_a_response() {
        use axum::{Json, Router, http::StatusCode, routing::post};
        let app=Router::new()
            .route("/credential",post(||async{(StatusCode::BAD_REQUEST,Json(serde_json::json!({"success":false,"error-codes":["invalid-input-secret"]})))}))
            .route("/response",post(||async{(StatusCode::BAD_REQUEST,Json(serde_json::json!({"success":false,"error-codes":["invalid-input-response"]})))}))
            .route("/contradiction",post(||async{(StatusCode::BAD_REQUEST,Json(serde_json::json!({"success":true,"hostname":"tracker.example.test","challenge_ts":Utc::now().to_rfc3339()})))}));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let check = |path: &'static str| async move {
            verify_at(
                &format!("http://{addr}/{path}"),
                "fixture",
                "response",
                "tracker.example.test",
                CheckboxProvider::RecaptchaV2,
            )
            .await
        };
        assert!(matches!(
            check("credential").await,
            Err(VerificationError::Configuration)
        ));
        assert!(matches!(
            check("response").await,
            Err(VerificationError::Rejected)
        ));
        assert!(matches!(
            check("contradiction").await,
            Err(VerificationError::Unavailable)
        ));
        server.abort();
    }
    #[tokio::test]
    async fn posts_once_per_check_and_respects_provider_rejection() {
        use axum::{Form, Json, Router, routing::post};
        use std::{
            collections::HashMap,
            sync::{
                Arc,
                atomic::{AtomicUsize, Ordering},
            },
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let app=Router::new().route("/siteverify",post(move |Form(fields): Form<HashMap<String,String>>|{
            let counter=counter.clone();
            async move {
                if fields["response"]=="h-test" {
                    assert_eq!(fields.len(),3);
                    assert_eq!(fields["sitekey"],uuid::Uuid::nil().to_string());
                    return Json(serde_json::json!({"success":true,"score":0.9,"hostname":"tracker.example.test","challenge_ts":Utc::now().to_rfc3339()}));
                }
                assert_eq!(fields.len(),2);
                assert_eq!(fields["secret"],"fixture +&");
                assert_eq!(fields["response"],"test=token");
                let first=counter.fetch_add(1,Ordering::SeqCst)==0;
                Json(serde_json::json!({"success":first,"hostname":"tracker.example.test","challenge_ts":Utc::now().to_rfc3339()}))
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/siteverify", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        verify_at(
            &url,
            "fixture +&",
            "h-test",
            "tracker.example.test",
            CheckboxProvider::Hcaptcha(uuid::Uuid::nil()),
        )
        .await
        .unwrap();
        verify_at(
            &url,
            "fixture +&",
            "test=token",
            "TRACKER.example.test.",
            CheckboxProvider::RecaptchaV2,
        )
        .await
        .unwrap();
        assert!(matches!(
            verify_at(
                &url,
                "fixture +&",
                "test=token",
                "tracker.example.test",
                CheckboxProvider::RecaptchaV2
            )
            .await,
            Err(VerificationError::Rejected)
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        server.abort();
    }
    #[test]
    fn requires_current_checkbox_success_on_the_configured_host() {
        let now = Utc::now();
        let mut reply = Verification {
            success: true,
            hostname: Some("Example.test".into()),
            challenge_ts: Some(now.to_rfc3339()),
            score: None,
            action: None,
            errors: Vec::new(),
        };
        let provider = CheckboxProvider::RecaptchaV2;
        assert!(reply.check("example.test", now, provider).is_ok());
        assert!(reply.check("other.example.test", now, provider).is_err());
        assert!(
            reply
                .check("example.test", now + TimeDelta::minutes(2), provider)
                .is_err()
        );
        reply.score = Some(1.0);
        assert!(reply.check("example.test", now, provider).is_err());
        reply.score = None;
        let turnstile = CheckboxProvider::Turnstile("signup");
        assert!(reply.check("example.test", now, turnstile).is_err());
        reply.action = Some("reset".into());
        assert!(reply.check("example.test", now, turnstile).is_err());
        reply.action = Some("signup".into());
        assert!(
            reply
                .check("example.test", now + TimeDelta::seconds(299), turnstile)
                .is_ok()
        );
        assert!(
            reply
                .check("example.test", now + TimeDelta::minutes(5), turnstile)
                .is_err()
        );
        reply.success = false;
        assert!(reply.check("example.test", now, provider).is_err());
        reply.errors.push("timeout-or-duplicate".into());
        assert!(matches!(
            reply.check("example.test", now, provider),
            Err(VerificationError::Rejected)
        ));
        reply.errors = vec!["invalid-input-secret".into()];
        assert!(matches!(
            reply.check("example.test", now, provider),
            Err(VerificationError::Configuration)
        ));
        reply.errors = vec!["internal-error".into()];
        assert!(matches!(
            reply.check("example.test", now, provider),
            Err(VerificationError::Unavailable)
        ));
    }
}
