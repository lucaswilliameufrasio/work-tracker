use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use puxiri::{db::Database, http::resend_feedback};
use serde_json::json;
use standardwebhooks::Webhook;
use std::sync::Arc;
use tower::ServiceExt;

#[tokio::test]
async fn complaint_only_blocks_the_correlated_address_even_when_receipt_arrives_later() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(dir.path()).await.unwrap());
    sqlx::query("INSERT INTO mail_sender_revisions(provider,api_key_envelope) VALUES('resend',X'01'),('resend',X'02')").execute(db.pool()).await.unwrap();
    let secret = format!("whsec_{}", STANDARD.encode([42; 32]));
    assert!(
        resend_feedback::routes(db.clone(), &json!({"99":secret}).to_string())
            .await
            .is_err()
    );
    let router = resend_feedback::routes(db.clone(), &json!({"1":secret}).to_string())
        .await
        .unwrap();
    let body=json!({"type":"email.complained","data":{"email_id":"message-1","to":["Recipient@Example.Test"]}}).to_string();
    let timestamp = chrono::Utc::now().timestamp();
    let signature = Webhook::new(&secret)
        .unwrap()
        .sign("feedback-id", timestamp, body.as_bytes())
        .unwrap();
    for (sig, expected) in [
        ("invalid", StatusCode::UNAUTHORIZED),
        (signature.as_str(), StatusCode::NO_CONTENT),
        (signature.as_str(), StatusCode::NO_CONTENT),
    ] {
        let request = Request::post("/callbacks/resend/1")
            .header("svix-id", "feedback-id")
            .header("svix-timestamp", timestamp)
            .header("svix-signature", sig)
            .body(Body::from(body.clone()))
            .unwrap();
        assert_eq!(
            router.clone().oneshot(request).await.unwrap().status(),
            expected
        );
    }
    let count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM resend_feedback")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(count, 1);
    sqlx::query("INSERT INTO mail_dispatch_receipts VALUES(2,'message-1','recipient@example.test','now'),(1,'message-2','recipient@example.test','now')").execute(db.pool()).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM blocked_mail_addresses")
            .fetch_one(db.pool())
            .await
            .unwrap(),
        0
    );
    sqlx::query(
        "INSERT INTO mail_dispatch_receipts VALUES(1,'message-1','recipient@example.test','now')",
    )
    .execute(db.pool())
    .await
    .unwrap();
    let blocked: Vec<String> = sqlx::query_scalar("SELECT address_key FROM blocked_mail_addresses")
        .fetch_all(db.pool())
        .await
        .unwrap();
    assert_eq!(blocked, ["recipient@example.test"]);
    let mail = puxiri::mail::MailSenderStore::new(
        db.pool().clone(),
        puxiri::auth::master_key::MasterKeyStore::load_or_create(&dir.path().join("master.key"))
            .unwrap(),
    );
    let mut invitation = puxiri::mail::InvitationMail {
        to: "Recipient@example.test".into(),
        invite_url: "https://example.test/".into(),
        idempotency_key: "fixture".into(),
    };
    assert!(matches!(
        mail.send_invitation(&invitation).await,
        Err(puxiri::mail::MailError::Rejected)
    ));
    invitation.to = "another@example.test".into();
    assert!(matches!(
        mail.send_invitation(&invitation).await,
        Err(puxiri::mail::MailError::NotConfigured)
    ));
}
