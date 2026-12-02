use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
    routing::post,
};
use chrono::Utc;
use http_body_util::BodyExt;
use puxiri::{
    auth::{
        master_key::MasterKeyStore,
        session::{SessionPolicy, SessionStore},
    },
    db::Database,
    http::{self, browser_session::BrowserSessionSecurity},
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tower::ServiceExt;
use uuid::Uuid;

fn policy() -> SessionPolicy {
    SessionPolicy::initial(chrono::TimeDelta::minutes(5)).unwrap()
}

async fn owner(database: &Database) -> String {
    let id = Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO users (id, display_name, state, created_at, updated_at) \
         VALUES (?, 'Owner', 'active', 'now', 'now')",
    )
    .bind(&id)
    .execute(database.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO organization_members (organization_id, user_id, role, created_at) \
         VALUES (1, ?, 'owner', 'now')",
    )
    .bind(&id)
    .execute(database.pool())
    .await
    .unwrap();
    id
}

struct Capture {
    path: String,
    authorization: String,
    idempotency_key: String,
    body: String,
}

fn mutation(
    security: &BrowserSessionSecurity,
    token: &puxiri::auth::SessionToken,
    method: &str,
    path: &str,
    body: &str,
) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "tracker.example.test")
        .header(header::ORIGIN, "https://tracker.example.test")
        .header(header::CONTENT_TYPE, "application/json")
        .header(
            header::COOKIE,
            format!("__Host-puxiri_session={}", token.expose()),
        )
        .header("x-csrf-token", security.csrf_token(token).expose())
        .body(Body::from(body.to_owned()))
        .unwrap()
}

async fn json_of(response: axum::response::Response) -> (StatusCode, Value) {
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let payload = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, payload)
}

#[tokio::test]
async fn invitation_issues_before_delivery_and_sabia_never_receives_the_token() {
    let directory = TempDir::new().unwrap();
    assert!(
        std::process::Command::new(env!("CARGO_BIN_EXE_puxiri"))
            .arg("invitation-lifetime")
            .arg("--data-dir")
            .arg(directory.path())
            .args(["--days", "3"])
            .status()
            .unwrap()
            .success()
    );
    let database = Arc::new(Database::open(directory.path()).await.unwrap());
    sqlx::query(
        "INSERT INTO organizations (id, name, locale, timezone, created_at, updated_at) \
         VALUES (1, 'Invites', 'en', 'America/Sao_Paulo', 'now', 'now')",
    )
    .execute(database.pool())
    .await
    .unwrap();
    let owner = owner(&database).await;
    let security = BrowserSessionSecurity::new(
        "https://tracker.example.test",
        MasterKeyStore::load_or_create(&directory.path().join("master.key")).unwrap(),
    )
    .unwrap();
    let sessions = SessionStore::new(database.pool().clone(), policy());
    let session = sessions.issue(&owner, Utc::now()).await.unwrap();
    let app = http::router_with_browser_sessions(database.clone(), security.clone(), policy());
    let applicant = Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO users(id,display_name,state,created_at,updated_at) VALUES(?,'Waiting','active','now','now')").bind(&applicant).execute(database.pool()).await.unwrap();
    sqlx::query("INSERT INTO user_emails(id,user_id,address,address_key,is_primary,confirmed_at,created_at) VALUES(?,?,'waiting@example.test','waiting@example.test',1,'now','now')").bind(Uuid::now_v7().to_string()).bind(&applicant).execute(database.pool()).await.unwrap();
    sqlx::query("INSERT INTO pending_registrations(user_id,requested_at) VALUES(?,?)")
        .bind(&applicant)
        .bind(Utc::now().to_rfc3339())
        .execute(database.pool())
        .await
        .unwrap();
    let waiting = || {
        mutation(
            &security,
            &session.token,
            "GET",
            "/api/v1/invitations/waiting",
            "",
        )
    };
    let (status, page) = json_of(app.clone().oneshot(waiting()).await.unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["items"][0]["email"], "waiting@example.test");
    sqlx::query("UPDATE organization_members SET role='member' WHERE user_id=?")
        .bind(&owner)
        .execute(database.pool())
        .await
        .unwrap();
    assert_eq!(
        app.clone().oneshot(waiting()).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    sqlx::query("UPDATE organization_members SET role='owner' WHERE user_id=?")
        .bind(&owner)
        .execute(database.pool())
        .await
        .unwrap();

    let (guest_status, _) = json_of(
        app.clone()
            .oneshot(mutation(
                &security,
                &session.token,
                "POST",
                "/api/v1/invitations",
                r#"{"email":"guest@example.test","role":"guest","projects":[]}"#,
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(guest_status, StatusCode::UNPROCESSABLE_ENTITY);

    let (plain_status, plain) = json_of(
        app.clone()
            .oneshot(mutation(
                &security,
                &session.token,
                "POST",
                "/api/v1/invitations",
                r#"{"email":"member@example.test","role":"member","projects":[]}"#,
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(plain_status, StatusCode::CREATED);
    let days: i64 = sqlx::query_scalar(
        "SELECT unixepoch(expires_at)-unixepoch(created_at) FROM organization_invites WHERE id=?",
    )
    .bind(plain["id"].as_str().unwrap())
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(days, 3 * 86400);
    assert_eq!(plain["delivery"], "unconfigured");
    assert!(plain.get("provider_message_id").is_none());
    let plain_token = plain["token"].as_str().unwrap();
    assert_eq!(plain_token.len(), 43);
    let (listed, history) = json_of(
        app.clone()
            .oneshot(mutation(
                &security,
                &session.token,
                "GET",
                "/api/v1/invitations",
                "",
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(listed, StatusCode::OK);
    assert_eq!(history["items"][0]["status"], "pending");
    assert_eq!(history["items"][0]["id"], plain["id"]);
    assert!(!history.to_string().contains(plain_token));
    assert_eq!(plain["invite_url"], "https://tracker.example.test/");
    assert!(!plain["invite_url"].as_str().unwrap().contains(plain_token));

    let (denied_status, _) = json_of(
        app.clone()
            .oneshot(mutation(
                &security,
                &session.token,
                "PUT",
                "/api/v1/mail/sender",
                r#"{"provider":"sabia","api_key":"sabia-test-key","template":"organization-invite","origin":"http://127.0.0.1:9"}"#,
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(denied_status, StatusCode::FORBIDDEN);

    sqlx::query("INSERT INTO installation_admins (user_id, created_at) VALUES (?, 'now')")
        .bind(&owner)
        .execute(database.pool())
        .await
        .unwrap();

    let captured = Arc::new(Mutex::new(Vec::<Capture>::new()));
    let captured_state = captured.clone();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let router = Router::new()
            .route(
                "/v1/messages",
                post(
                    |State(captured): State<Arc<Mutex<Vec<Capture>>>>,
                     headers: HeaderMap,
                     body: axum::body::Bytes| async move {
                        let text = String::from_utf8(body.to_vec()).unwrap_or_default();
                        let mut captures = captured.lock().unwrap();
                        let throttle = text.contains("Retry once")
                            && !captures
                                .iter()
                                .any(|capture| capture.body.contains("Retry once"));
                        captures.push(Capture {
                            path: "/v1/messages".to_owned(),
                            authorization: headers
                                .get(header::AUTHORIZATION)
                                .and_then(|value| value.to_str().ok())
                                .unwrap_or("")
                                .to_owned(),
                            idempotency_key: headers
                                .get("idempotency-key")
                                .and_then(|value| value.to_str().ok())
                                .unwrap_or("")
                                .to_owned(),
                            body: text.clone(),
                        });
                        if text.contains("reject@example.test") {
                            return (StatusCode::BAD_REQUEST, Json(json!({"error": "rejected"})))
                                .into_response();
                        }
                        if throttle {
                            return (
                                StatusCode::TOO_MANY_REQUESTS,
                                [(header::RETRY_AFTER, "120")],
                                "busy",
                            )
                                .into_response();
                        }
                        (
                            StatusCode::ACCEPTED,
                            Json(json!({"delivery_id": format!("delivery-{}",captures.len()), "status": "queued"})),
                        )
                            .into_response()
                    },
                ),
            )
            .with_state(captured_state);
        axum::serve(listener, router).await.unwrap();
    });
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        if tokio::net::TcpStream::connect(address).await.is_ok() {
            break;
        }
        if tokio::time::Instant::now() > deadline {
            panic!("sabia listener did not accept");
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }

    let origin = format!("http://{address}");
    let configure = format!(
        r#"{{"provider":"sabia","api_key":"sabia-test-key","template":"organization-invite","origin":"{origin}"}}"#
    );
    let (configured_status, configured) = json_of(
        app.clone()
            .oneshot(mutation(
                &security,
                &session.token,
                "PUT",
                "/api/v1/mail/sender",
                &configure,
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(configured_status, StatusCode::OK);
    assert_eq!(configured["configured"], true);
    assert_eq!(configured["provider"], "sabia");
    assert!(configured.get("api_key").is_none());
    assert!(!configured.to_string().contains("sabia-test-key"));

    let (queued_status, queued) = json_of(
        app.clone()
            .oneshot(mutation(
                &security,
                &session.token,
                "POST",
                "/api/v1/invitations",
                r#"{"email":"queued@example.test","role":"member","projects":[]}"#,
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(queued_status, StatusCode::CREATED);
    assert_eq!(queued["delivery"], "queued");
    assert_eq!(queued["provider_message_id"], "delivery-1");
    let token = queued["token"].as_str().unwrap();
    assert_eq!(queued["invite_url"], "https://tracker.example.test/");
    assert!(!queued["invite_url"].as_str().unwrap().contains(token));
    {
        let calls = captured.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].path, "/v1/messages");
        let sent: Value = serde_json::from_str(&calls[0].body).unwrap();
        assert_eq!(sent["locale"], "en");
        let manifest: Value =
            serde_json::from_str(include_str!("../sabia/templates.json")).unwrap();
        for locale in ["en", "pt-BR"] {
            assert!(
                manifest["templates"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t["template_key"] == sent["template"]
                        && t["locale"] == locale
                        && t["variables"][0]["key"] == "invite_url")
            );
        }
        assert_eq!(calls[0].authorization, "Bearer sabia-test-key");
        assert_eq!(calls[0].idempotency_key, queued["id"].as_str().unwrap());
        assert!(!calls[0].body.contains(token));
        assert!(!calls[0].body.contains("\"html\""));
        assert!(calls[0].body.contains("https://tracker.example.test/"));
        assert!(
            calls[0]
                .body
                .contains("\"template\":\"organization-invite\"")
        );
    }

    let (rejected_status, rejected) = json_of(
        app.oneshot(mutation(
            &security,
            &session.token,
            "POST",
            "/api/v1/invitations",
            r#"{"email":"reject@example.test","role":"member","projects":[]}"#,
        ))
        .await
        .unwrap(),
    )
    .await;
    assert_eq!(rejected_status, StatusCode::CREATED);
    assert_eq!(rejected["delivery"], "rejected");
    assert_eq!(rejected["token"].as_str().unwrap().len(), 43);
    assert!(rejected.get("provider_message_id").is_none());

    // Simulate the persisted boundary immediately after issue/commit, before
    // dispatch. Keep an ambiguous attempt beside it: only pending may resume.
    sqlx::query("UPDATE invitation_delivery SET state = 'pending' WHERE invite_id = ?")
        .bind(plain["id"].as_str().unwrap())
        .execute(database.pool())
        .await
        .unwrap();
    sqlx::query("UPDATE invitation_delivery SET state = 'unknown' WHERE invite_id = ?")
        .bind(rejected["id"].as_str().unwrap())
        .execute(database.pool())
        .await
        .unwrap();
    let before = captured.lock().unwrap().len();
    sqlx::query("INSERT INTO installation_login(singleton,source) VALUES(1,'puxiri')")
        .execute(database.pool())
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_emails(id,user_id,address,address_key,is_primary,confirmed_at,created_at) VALUES(?,?,'reset@example.test','reset@example.test',1,'now','now')").bind(Uuid::now_v7().to_string()).bind(&owner).execute(database.pool()).await.unwrap();
    let passwords = puxiri::auth::PasswordService::default();
    puxiri::auth::credentials::CredentialStore::new(database.pool().clone(), passwords.clone())
        .set_password(
            None,
            &owner,
            "old reset passphrase".into(),
            Utc::now(),
            None,
        )
        .await
        .unwrap();
    let reset_mail = puxiri::mail::MailSenderStore::new(
        database.pool().clone(),
        MasterKeyStore::load_or_create(&directory.path().join("master.key")).unwrap(),
    );
    for address in [
        "unknown@example.test",
        "reset@example.test",
        "RESET@example.test",
    ] {
        reset_mail.request_password_reset(address).await.unwrap();
    }
    sqlx::query("CREATE TABLE fixture_sender AS SELECT * FROM mail_sender")
        .execute(database.pool())
        .await
        .unwrap();
    sqlx::query("DELETE FROM mail_sender")
        .execute(database.pool())
        .await
        .unwrap();
    reset_mail
        .resume_password_resets("https://tracker.example.test")
        .await
        .unwrap();
    let pending: bool = sqlx::query_scalar("SELECT pending FROM password_reset_requests")
        .fetch_one(database.pool())
        .await
        .unwrap();
    assert!(pending);
    assert_eq!(captured.lock().unwrap().len(), before);
    sqlx::query("INSERT INTO mail_sender SELECT * FROM fixture_sender")
        .execute(database.pool())
        .await
        .unwrap();
    sqlx::query("DROP TABLE fixture_sender")
        .execute(database.pool())
        .await
        .unwrap();
    let (a, b) = tokio::join!(
        reset_mail.resume_password_resets("https://tracker.example.test"),
        reset_mail.resume_password_resets("https://tracker.example.test")
    );
    a.unwrap();
    b.unwrap();
    let body: Value = {
        let calls = captured.lock().unwrap();
        assert_eq!(calls.len(), before + 1);
        serde_json::from_str(&calls.last().unwrap().body).unwrap()
    };
    assert_eq!(body["template"], "puxiri-password-reset");
    assert_eq!(body["locale"], "en");
    assert_eq!(body["to"], "reset@example.test");
    use puxiri::auth::password_reset::{
        PasswordResetPolicy, PasswordResetStore, PasswordResetToken,
    };
    let token = PasswordResetToken::parse(body["data"]["token"].as_str().unwrap()).unwrap();
    let resets = PasswordResetStore::new(
        database.pool().clone(),
        passwords,
        PasswordResetPolicy::new(chrono::TimeDelta::minutes(30)).unwrap(),
    );
    assert!(
        resets
            .reset_password(&token, "new reset passphrase".into(), Utc::now())
            .await
            .unwrap()
            .is_some()
    );
    sqlx::query("UPDATE registration_policy SET mode='open'")
        .execute(database.pool())
        .await
        .unwrap();
    for email in [
        "signup@example.test",
        "SIGNUP@example.test",
        "reset@example.test",
    ] {
        reset_mail.request_signup(email).await.unwrap();
    }
    sqlx::query("CREATE TRIGGER unavailable_token_store BEFORE INSERT ON local_signup_tokens BEGIN SELECT RAISE(ABORT,'fixture failure'); END")
        .execute(database.pool()).await.unwrap();
    assert!(
        reset_mail
            .resume_signups("https://tracker.example.test")
            .await
            .is_err()
    );
    let pending: bool = sqlx::query_scalar(
        "SELECT pending FROM signup_mail_requests WHERE address_key='signup@example.test'",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert!(pending);
    sqlx::query("DROP TRIGGER unavailable_token_store")
        .execute(database.pool())
        .await
        .unwrap();
    let (first, second) = tokio::join!(
        reset_mail.resume_signups("https://tracker.example.test"),
        reset_mail.resume_signups("https://tracker.example.test")
    );
    first.unwrap();
    second.unwrap();
    let signup: Value = {
        let calls = captured.lock().unwrap();
        assert_eq!(calls.len(), before + 2);
        serde_json::from_str(&calls.last().unwrap().body).unwrap()
    };
    assert_eq!(signup["template"], "puxiri-signup");
    assert_eq!(signup["locale"], "en");
    assert_eq!(signup["to"], "signup@example.test");
    let proof =
        puxiri::auth::SessionToken::parse(signup["data"]["token"].as_str().unwrap()).unwrap();
    assert!(
        puxiri::auth::signup::register(
            database.pool(),
            &proof,
            "Signup",
            "fixture-signup-passphrase".into(),
            Utc::now()
        )
        .await
        .unwrap()
    );
    drop(reset_mail);
    drop(resets);
    let before = before + 2;
    database.close().await;
    drop(database);
    let reopened = Database::open(directory.path()).await.unwrap();
    let mail = puxiri::mail::MailSenderStore::new(
        reopened.pool().clone(),
        MasterKeyStore::load_or_create(&directory.path().join("master.key")).unwrap(),
    );
    let (first, second) = tokio::join!(mail.resume_invitations(), mail.resume_invitations());
    first.unwrap();
    second.unwrap();
    {
        let calls = captured.lock().unwrap();
        assert_eq!(calls.len(), before + 1);
        assert_eq!(
            calls.last().unwrap().idempotency_key,
            plain["id"].as_str().unwrap()
        );
    }
    let project = puxiri::projects::ProjectStore::new(reopened.pool().clone())
        .create(&owner, "MAIL", "Project mail", None, Utc::now())
        .await
        .unwrap();
    let member = Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO users(id,display_name,state,created_at,updated_at) VALUES(?,'Member','active','now','now')").bind(&member).execute(reopened.pool()).await.unwrap();
    sqlx::query("INSERT INTO organization_members(organization_id,user_id,role,created_at) VALUES(1,?,'member','now')").bind(&member).execute(reopened.pool()).await.unwrap();
    sqlx::query("INSERT INTO project_members(project_id,organization_id,user_id,role,created_at) VALUES(?,1,?,'member','now')").bind(&project.id).bind(&member).execute(reopened.pool()).await.unwrap();
    sqlx::query("INSERT INTO user_emails(id,user_id,address,address_key,is_primary,confirmed_at,created_at) VALUES(?,?,'member@example.test','member@example.test',1,'now','now')").bind(Uuid::now_v7().to_string()).bind(&member).execute(reopened.pool()).await.unwrap();
    let store = puxiri::issues::IssueStore::new(reopened.pool().clone());
    for title in ["Default off", "Relevant notice", "Budget exhausted"] {
        store
            .create(
                &owner,
                &project.id,
                puxiri::issues::NewIssue {
                    title,
                    description: Some("Private description must not be sent"),
                    assignee_user_id: Some(&member),
                },
                Utc::now(),
            )
            .await
            .unwrap();
        if title == "Default off" {
            sqlx::query("UPDATE activity_email_policy SET enabled=1 WHERE category='assignment'")
                .execute(reopened.pool())
                .await
                .unwrap();
        }
    }
    sqlx::query("UPDATE activity_email_budget SET daily_limit=1")
        .execute(reopened.pool())
        .await
        .unwrap();
    let origin = "https://tracker.example.test".parse().unwrap();
    let (first, second) =
        tokio::join!(mail.resume_activity(&origin), mail.resume_activity(&origin));
    first.unwrap();
    second.unwrap();
    let states: Vec<String> =
        sqlx::query_scalar("SELECT state FROM activity_email_delivery ORDER BY event_id")
            .fetch_all(reopened.pool())
            .await
            .unwrap();
    assert_eq!(states, ["accepted", "over_budget"]);
    let body: Value = {
        let captures = captured.lock().unwrap();
        assert_eq!(captures.len(), before + 2);
        serde_json::from_str(&captures.last().unwrap().body).unwrap()
    };
    assert_eq!(body["template"], "puxiri.activity");
    assert_eq!(body["locale"], "en");
    assert_eq!(body["data"]["kind"], "Assignment");
    let manifest: Value = serde_json::from_str(include_str!("../sabia/templates.json")).unwrap();
    let template = manifest["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["template_key"] == body["template"] && t["locale"] == body["locale"])
        .unwrap();
    assert_eq!(template["template_key"], body["template"]);
    let declared: std::collections::BTreeSet<_> = template["variables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["key"].as_str().unwrap())
        .collect();
    assert_eq!(
        declared,
        body["data"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect()
    );
    assert_eq!(body["data"]["issue_key"], "MAIL-2");
    assert_eq!(body["data"]["title"], "Relevant notice");
    assert!(!body.to_string().contains("Private description"));
    sqlx::query("UPDATE activity_email_budget SET daily_limit=3")
        .execute(reopened.pool())
        .await
        .unwrap();
    store
        .create(
            &owner,
            &project.id,
            puxiri::issues::NewIssue {
                title: "Retry once",
                description: None,
                assignee_user_id: Some(&member),
            },
            Utc::now(),
        )
        .await
        .unwrap();
    mail.resume_activity(&origin).await.unwrap();
    mail.resume_activity(&origin).await.unwrap();
    assert_eq!(captured.lock().unwrap().len(), before + 3);
    let (next, attempts): (String, i64) = sqlx::query_as(
        "SELECT next_attempt_at,attempts FROM activity_email_delivery WHERE state='pending'",
    )
    .fetch_one(reopened.pool())
    .await
    .unwrap();
    assert!(
        chrono::DateTime::parse_from_rfc3339(&next)
            .unwrap()
            .to_utc()
            > Utc::now() + chrono::TimeDelta::seconds(115)
    );
    assert_eq!(attempts, 1);
    sqlx::query("UPDATE activity_email_budget SET daily_limit=0")
        .execute(reopened.pool())
        .await
        .unwrap();
    sqlx::query("UPDATE activity_email_delivery SET next_attempt_at='' WHERE state='pending'")
        .execute(reopened.pool())
        .await
        .unwrap();
    let before_budget_check = Utc::now();
    mail.resume_activity(&origin).await.unwrap();
    let after_budget_check = Utc::now();
    let (next, attempts, created): (String, i64, String) = sqlx::query_as(
        "SELECT d.next_attempt_at,d.attempts,n.created_at FROM activity_email_delivery d
         JOIN activity_notifications n USING (recipient_id,event_id) WHERE d.state='pending'",
    )
    .fetch_one(reopened.pool())
    .await
    .unwrap();
    let next = chrono::DateTime::parse_from_rfc3339(&next)
        .unwrap()
        .to_utc();
    let zone = chrono_tz::America::Sao_Paulo;
    let expires = chrono::DateTime::parse_from_rfc3339(&created)
        .unwrap()
        .to_utc()
        + chrono::TimeDelta::hours(24);
    let expected = |now: chrono::DateTime<Utc>| {
        now.with_timezone(&zone)
            .date_naive()
            .succ_opt()
            .unwrap()
            .and_time(chrono::NaiveTime::MIN)
            .and_local_timezone(zone)
            .earliest()
            .unwrap()
            .to_utc()
            .min(expires)
    };
    assert!([expected(before_budget_check), expected(after_budget_check)].contains(&next));
    assert_eq!(attempts, 1);
    assert_eq!(captured.lock().unwrap().len(), before + 3);
    sqlx::query("UPDATE activity_email_budget SET daily_limit=3")
        .execute(reopened.pool())
        .await
        .unwrap();
    sqlx::query("UPDATE activity_email_delivery SET next_attempt_at='' WHERE state='pending'")
        .execute(reopened.pool())
        .await
        .unwrap();
    // Switching the active sender must not reroute a retry.
    assert_eq!(mail.pending_retries_on_previous_senders().await.unwrap(), 0);
    mail.replace(
        puxiri::mail::MailSenderConfiguration {
            provider: puxiri::mail::MailProvider::Sabia,
            api_key: zeroize::Zeroizing::new("replacement-test-key".to_string()),
            from_address: None,
            from_name: None,
            template_key: Some("organization-invite".into()),
            sabia_origin: Some("http://127.0.0.1:9".into()),
            cloudflare_account_id: None,
        },
        Utc::now(),
    )
    .await
    .unwrap();
    assert_eq!(mail.pending_retries_on_previous_senders().await.unwrap(), 1);
    mail.resume_activity(&origin).await.unwrap();
    assert_eq!(mail.pending_retries_on_previous_senders().await.unwrap(), 0);
    let attempts: i64 = sqlx::query_scalar(
        "SELECT attempts FROM activity_email_delivery WHERE state='accepted' AND attempts=2",
    )
    .fetch_one(reopened.pool())
    .await
    .unwrap();
    assert_eq!(attempts, 2);
    let receipts: Vec<(i64, String)> = sqlx::query_as(
        "SELECT sender_revision,address_key FROM mail_dispatch_receipts ORDER BY accepted_at DESC LIMIT 2",
    )
    .fetch_all(reopened.pool())
    .await
    .unwrap();
    assert_eq!(receipts.len(), 2);
    assert_eq!(receipts[0], receipts[1]);
    assert_eq!(receipts[0].1, "member@example.test");
    let captures = captured.lock().unwrap();
    assert_eq!(captures.len(), before + 4);
    assert_eq!(
        captures[before + 2].idempotency_key,
        captures[before + 3].idempotency_key
    );
}
