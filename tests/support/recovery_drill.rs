use std::{path::Path, sync::Arc};

use axum::{body::Body, http::Request};
use chrono::Utc;
use puxiri::{
    auth::{
        PasswordService,
        entry::{
            InstallationEntry, MuiraCodeExchange, MuiraExchangeFuture, MuiraExchangeRequest,
            MuiraInstallation, MuiraLoginOutcome, VerifiedMuiraIdentity,
        },
        master_key::MasterKeyStore,
        session::{SessionPolicy, SessionStore},
        setup::SetupTokenStore,
    },
    db::Database,
    http::{
        browser_session::BrowserSessionSecurity, router_with_browser_sessions, router_with_entry,
    },
    issues::{IssueStore, NewIssue, comments::CommentStore},
    projects::ProjectStore,
};
use tower::ServiceExt;

const ORIGIN: &str = "https://tracker.example.test";
const CALLBACK: &str = "https://tracker.example.test/api/v1/auth/muira/callback";
const SECRET: &str = "synthetic-drill-client-secret";

fn identity() -> VerifiedMuiraIdentity {
    VerifiedMuiraIdentity {
        issuer: "https://muira.example.test".into(),
        subject: "drill-owner".into(),
        email: Some("owner@example.test".into()),
        email_verified: true,
    }
}

fn entry(db: &Database, key_path: &Path) -> InstallationEntry {
    InstallationEntry::new(
        db.pool().clone(),
        MasterKeyStore::load_or_create(key_path).unwrap(),
        PasswordService::default(),
        SessionStore::new(db.pool().clone(), policy()),
    )
}

fn policy() -> SessionPolicy {
    SessionPolicy::initial(chrono::TimeDelta::minutes(5)).unwrap()
}

fn state(url: &str) -> String {
    reqwest::Url::parse(url)
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == "state")
        .unwrap()
        .1
        .into_owned()
}

struct OfflineExchange;

impl MuiraCodeExchange for OfflineExchange {
    fn exchange(&self, request: MuiraExchangeRequest) -> MuiraExchangeFuture {
        assert_eq!(request.client_secret.as_str(), SECRET);
        Box::pin(async { Ok(identity()) })
    }
}

pub struct WorkItem {
    project: String,
    issue: i64,
    owner: String,
}

pub async fn seed(db: &Database, key_path: &Path) -> WorkItem {
    let entry = entry(db, key_path);
    let now = Utc::now();
    let token = SetupTokenStore::new(db.pool().clone())
        .issue(now)
        .await
        .unwrap();
    let setup = entry
        .begin_muira_setup(
            &token,
            MuiraInstallation {
                organization_name: "Recovery",
                locale: "en",
                timezone: "UTC",
                display_name: "Owner",
                email: "owner@example.test",
                issuer: "https://muira.example.test",
                client_id: "tracker",
                client_secret: SECRET,
                redirect_uri: CALLBACK,
            },
            now,
        )
        .await
        .unwrap();
    assert!(matches!(
        entry
            .finish_muira_callback(&state(&setup.url), &identity(), now)
            .await
            .unwrap(),
        MuiraLoginOutcome::SetupSession(_)
    ));
    let owner: String = sqlx::query_scalar("SELECT user_id FROM installation_admins")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let project = ProjectStore::new(db.pool().clone())
        .create(&owner, "DR", "Recovery", None, now)
        .await
        .unwrap();
    let issue = IssueStore::new(db.pool().clone())
        .create(
            &owner,
            &project.id,
            NewIssue {
                title: "Restore me",
                description: None,
                assignee_user_id: None,
            },
            now,
        )
        .await
        .unwrap();
    CommentStore::new(db.pool().clone())
        .create(
            &owner,
            &project.id,
            issue.issue_number,
            &uuid::Uuid::now_v7().to_string(),
            "Captured comment",
            now,
        )
        .await
        .unwrap();
    WorkItem {
        project: project.id,
        issue: issue.issue_number,
        owner,
    }
}

pub async fn restore_via_admin(
    db: Arc<Database>,
    key_path: &Path,
    item: &WorkItem,
    selection: serde_json::Value,
) -> String {
    let result = admin_request(
        db,
        key_path,
        item,
        "/api/v1/admin/replication/remote/restore",
        Some(selection),
    )
    .await;
    result["file_name"].as_str().unwrap().to_owned()
}

pub async fn admin_request(
    db: Arc<Database>,
    key_path: &Path,
    item: &WorkItem,
    path: &str,
    payload: Option<serde_json::Value>,
) -> serde_json::Value {
    let session = SessionStore::new(db.pool().clone(), policy())
        .issue(&item.owner, Utc::now())
        .await
        .unwrap();
    let security =
        BrowserSessionSecurity::new(ORIGIN, MasterKeyStore::load_or_create(key_path).unwrap())
            .unwrap();
    let csrf = security.csrf_token(&session.token);
    let mut request = Request::get(path)
        .header("host", "tracker.example.test")
        .header("sec-fetch-site", "same-origin")
        .header(
            "cookie",
            format!("__Host-puxiri_session={}", session.token.expose()),
        );
    let body = if let Some(payload) = payload {
        request = request
            .method("POST")
            .header("origin", ORIGIN)
            .header("x-csrf-token", csrf.expose())
            .header("content-type", "application/json");
        Body::from(payload.to_string())
    } else {
        Body::empty()
    };
    let response = router_with_browser_sessions(db, security, policy())
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    serde_json::from_slice(&bytes).unwrap()
}

pub async fn verify(db: Arc<Database>, key_path: &Path, item: WorkItem) {
    let start = entry(&db, key_path)
        .begin_muira_login(CALLBACK, Utc::now())
        .await
        .unwrap();
    let state = state(&start.url);
    let router = router_with_entry(
        db.clone(),
        BrowserSessionSecurity::new(ORIGIN, MasterKeyStore::load_or_create(key_path).unwrap())
            .unwrap(),
        policy(),
        Arc::new(OfflineExchange),
    );
    let response = router
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/v1/auth/muira/callback?code=offline&state={state}"
                ))
                .header("host", "tracker.example.test")
                .header("sec-fetch-site", "cross-site")
                .header("cookie", format!("__Host-puxiri_muira={state}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::SEE_OTHER);
    assert_eq!(response.headers()["location"], format!("{ORIGIN}/projects"));
    assert!(
        response
            .headers()
            .get_all("set-cookie")
            .iter()
            .any(|cookie| cookie
                .to_str()
                .unwrap()
                .starts_with("__Host-puxiri_session="))
    );
    let page = CommentStore::new(db.pool().clone())
        .list(&item.owner, &item.project, item.issue, None)
        .await
        .unwrap();
    assert_eq!(page.comments.len(), 1);
    assert_eq!(page.comments[0].body, "Captured comment");
}
