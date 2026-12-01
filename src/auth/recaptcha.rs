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
}

#[derive(Deserialize)]
struct Verification {
    success: bool,
    hostname: Option<String>,
    challenge_ts: Option<String>,
    score: Option<f64>,
}

impl Verification {
    fn check(&self, hostname: &str, now: DateTime<Utc>) -> Result<(), VerificationError> {
        let timestamp = self
            .challenge_ts
            .as_deref()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok());
        let recent = timestamp.is_some_and(|ts| {
            let age = now.signed_duration_since(ts);
            (TimeDelta::zero()..TimeDelta::minutes(2)).contains(&age)
        });
        if self.success
            && self.score.is_none()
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

/// Redeem a checkbox response once, without forwarding an address or retrying
/// an ambiguous request. A successful diagnostic consumes the response.
pub async fn verify(secret: &str, response: &str, hostname: &str) -> Result<(), VerificationError> {
    if secret.is_empty()
        || response.is_empty()
        || response.len() > 8192
        || super::registration_domains::normalize_domain(hostname).is_none()
    {
        return Err(VerificationError::Rejected);
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| VerificationError::Unavailable)?;
    let mut reply = client
        .post("https://www.google.com/recaptcha/api/siteverify")
        .form(&[("secret", secret), ("response", response)])
        .send()
        .await
        .map_err(|_| VerificationError::Unavailable)?;
    if !reply.status().is_success() {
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
    verification.check(hostname, Utc::now())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_current_checkbox_success_on_the_configured_host() {
        let now = Utc::now();
        let mut reply = Verification {
            success: true,
            hostname: Some("Example.test".into()),
            challenge_ts: Some(now.to_rfc3339()),
            score: None,
        };
        assert!(reply.check("example.test", now).is_ok());
        assert!(reply.check("other.example.test", now).is_err());
        assert!(
            reply
                .check("example.test", now + TimeDelta::minutes(2))
                .is_err()
        );
        reply.score = Some(1.0);
        assert!(reply.check("example.test", now).is_err());
        reply.score = None;
        reply.success = false;
        assert!(reply.check("example.test", now).is_err());
    }
}
