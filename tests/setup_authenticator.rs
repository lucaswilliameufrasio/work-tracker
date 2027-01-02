//! The first administrator of a password installation enrolls an
//! authenticator as part of setup. These journeys drive the real browser
//! routes and SQLite, including the attacks the design must refuse.
use std::sync::Arc;

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode, header},
    response::Response,
};
use chrono::{TimeDelta, Utc};
use http_body_util::BodyExt;
use puxiri::{
    auth::{
        PasswordService,
        entry::{BuiltinSetup, EntryError, InstallationEntry, SetupAuthenticatorProof},
        master_key::MasterKeyStore,
        session::{SessionPolicy, SessionStore},
        setup::{SetupToken, SetupTokenStore},
    },
    db::Database,
    http::{self, browser_session::BrowserSessionSecurity},
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;
#[path = "support/totp.rs"]
mod totp;

// Journeys share the process-wide password hashing admission limit.
static PASSWORD_JOURNEY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const ORIGIN: &str = "https://tracker.example.test";
const EMAIL: &str = "ada@example.test";
const PASSWORD: &str = "setup-authenticator-passphrase";

fn policy() -> SessionPolicy {
    SessionPolicy::initial(TimeDelta::minutes(5)).unwrap()
}

struct Harness {
    directory: TempDir,
    database: Arc<Database>,
    router: Router,
    token: SetupToken,
}

async fn harness() -> Harness {
    let directory = TempDir::new().unwrap();
    let database = Arc::new(Database::open(directory.path()).await.unwrap());
    let security = BrowserSessionSecurity::new(
        ORIGIN,
        MasterKeyStore::load_or_create(&directory.path().join("master.key")).unwrap(),
    )
    .unwrap();
    let router = http::router_with_browser_sessions(database.clone(), security, policy());
    let token = SetupTokenStore::new(database.pool().clone())
        .issue(Utc::now())
        .await
        .unwrap();
    Harness {
        directory,
        database,
        router,
        token,
    }
}

impl Harness {
    fn entry(&self) -> InstallationEntry {
        InstallationEntry::new(
            self.database.pool().clone(),
            MasterKeyStore::load_or_create(&self.directory.path().join("master.key")).unwrap(),
            PasswordService::default(),
            SessionStore::new(self.database.pool().clone(), policy()),
        )
    }

    async fn post(&self, path: &str, body: Value) -> Response {
        self.router
            .clone()
            .oneshot(post(path, body, ORIGIN))
            .await
            .unwrap()
    }

    async fn start(&self, email: &str) -> Value {
        let response = self
            .post(
                "/api/v1/setup/puxiri/authenticator",
                json!({"setup_token": self.token.expose(), "email": email}),
            )
            .await;
        assert!(!response.headers().contains_key(header::SET_COOKIE));
        body(response, StatusCode::OK).await
    }

    fn setup(&self, authenticator: &Value, code: &str) -> Value {
        json!({
            "setup_token": self.token.expose(),
            "organization_name": "Puxiri",
            "locale": "pt-BR",
            "timezone": "America/Sao_Paulo",
            "display_name": "Ada",
            "email": EMAIL,
            "password": PASSWORD,
            "enrollment": authenticator["enrollment"],
            "totp": code,
        })
    }

    async fn count(&self, query: &'static str) -> i64 {
        sqlx::query_scalar(query)
            .fetch_one(self.database.pool())
            .await
            .unwrap()
    }

    async fn setup_required(&self) -> bool {
        let response = self
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/setup/status")
                    .header(header::HOST, "tracker.example.test")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        body(response, StatusCode::OK).await["setup_required"]
            .as_bool()
            .unwrap()
    }
}

fn post(path: &str, body: Value, origin: &str) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(path)
        .header(header::HOST, "tracker.example.test")
        .header(header::ORIGIN, origin)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn body(response: Response, status: StatusCode) -> Value {
    assert_eq!(response.status(), status);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

fn secret(authenticator: &Value) -> &str {
    authenticator["secret"].as_str().unwrap()
}

fn code_now(authenticator: &Value) -> String {
    totp::code_for_secret(secret(authenticator), Utc::now())
}

/// A code from the same key that is not valid now or one step around it.
fn wrong_code(authenticator: &Value) -> String {
    let now = Utc::now();
    let valid: Vec<String> = [-30, 0, 30]
        .into_iter()
        .map(|offset| {
            totp::code_for_secret(secret(authenticator), now + TimeDelta::seconds(offset))
        })
        .collect();
    (0..1_000_000)
        .map(|value| format!("{value:06}"))
        .find(|candidate| !valid.contains(candidate))
        .unwrap()
}

#[tokio::test]
async fn setup_enrolls_the_authenticator_and_signs_in_with_mfa_once() {
    let _guard = PASSWORD_JOURNEY.lock().await;
    let harness = harness().await;
    let authenticator = harness.start(EMAIL).await;
    assert_eq!(secret(&authenticator).len(), 32);
    assert!(authenticator["qr_code"]["size"].as_u64().unwrap() >= 29);
    assert!(
        authenticator["qr_code"]["path"]
            .as_str()
            .unwrap()
            .starts_with('M')
    );
    // Starting creates nothing: setup is still required and no one exists.
    assert!(harness.setup_required().await);
    assert_eq!(harness.count("SELECT count(*) FROM users").await, 0);

    let started = Utc::now();
    let code = totp::code_for_secret(secret(&authenticator), started);
    let response = harness
        .post("/api/v1/setup/puxiri", harness.setup(&authenticator, &code))
        .await;
    assert!(response.headers().contains_key(header::SET_COOKIE));
    let session = body(response, StatusCode::OK).await;
    let codes = session["recovery_codes"].as_array().unwrap();
    assert_eq!(codes.len(), 8);
    assert!(!harness.setup_required().await);
    assert_eq!(harness.count("SELECT count(*) FROM users").await, 1);
    assert_eq!(
        harness
            .count("SELECT count(*) FROM mfa_credentials WHERE activated_at IS NOT NULL")
            .await,
        1
    );
    assert_eq!(
        harness
            .count("SELECT count(*) FROM recovery_codes WHERE consumed_at IS NULL AND invalidated_at IS NULL")
            .await,
        8
    );
    assert_eq!(
        harness
            .count("SELECT count(*) FROM sessions WHERE mfa_authenticated_at IS NOT NULL")
            .await,
        1
    );
    assert_eq!(
        harness
            .count(
                "SELECT count(*) FROM audit_events WHERE event_kind IN \
                 ('auth.mfa.totp_enrollment_started', 'auth.mfa.totp_enrollment_confirmed')"
            )
            .await,
        2
    );
    assert_eq!(
        harness
            .count("SELECT count(*) FROM setup_totp_enrollments")
            .await,
        0
    );

    // The accepted code cannot sign in again; the next one can.
    let entry = harness.entry();
    let peer = "127.0.0.1".parse().unwrap();
    assert!(matches!(
        entry
            .login_puxiri_with_factor(EMAIL, PASSWORD.to_owned(), Some(&code), peer, started)
            .await,
        Err(EntryError::LoginUnavailable)
    ));
    let later = started + TimeDelta::seconds(60);
    let next = totp::code_for_secret(secret(&authenticator), later);
    entry
        .login_puxiri_with_factor(EMAIL, PASSWORD.to_owned(), Some(&next), peer, later)
        .await
        .unwrap();

    // Neither the token nor the handle works again, and the active
    // authenticator cannot be replaced through setup.
    let again = harness
        .post(
            "/api/v1/setup/puxiri/authenticator",
            json!({"setup_token": harness.token.expose(), "email": EMAIL}),
        )
        .await;
    assert_eq!(
        body(again, StatusCode::CONFLICT).await["code"],
        "setup_unavailable"
    );
    let reused = harness
        .post(
            "/api/v1/setup/puxiri",
            harness.setup(&authenticator, &code_now(&authenticator)),
        )
        .await;
    assert_eq!(
        body(reused, StatusCode::CONFLICT).await["code"],
        "setup_unavailable"
    );
    assert_eq!(
        harness.count("SELECT count(*) FROM mfa_credentials").await,
        1
    );
}

#[tokio::test]
async fn a_password_alone_or_an_unknown_token_cannot_start_or_finish_setup() {
    let _guard = PASSWORD_JOURNEY.lock().await;
    let harness = harness().await;
    let forged = "A".repeat(43);
    let start = harness
        .post(
            "/api/v1/setup/puxiri/authenticator",
            json!({"setup_token": forged, "email": EMAIL}),
        )
        .await;
    assert_eq!(
        body(start, StatusCode::CONFLICT).await["code"],
        "setup_unavailable"
    );
    let authenticator = harness.start(EMAIL).await;
    let mut setup = harness.setup(&authenticator, &code_now(&authenticator));
    setup["setup_token"] = json!(forged);
    let response = harness.post("/api/v1/setup/puxiri", setup).await;
    assert_eq!(
        body(response, StatusCode::CONFLICT).await["code"],
        "setup_unavailable"
    );
    // Without a key and code the request is not even accepted.
    let mut missing = harness.setup(&authenticator, "");
    missing.as_object_mut().unwrap().remove("enrollment");
    missing.as_object_mut().unwrap().remove("totp");
    let response = harness.post("/api/v1/setup/puxiri", missing).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(harness.setup_required().await);
}

#[tokio::test]
async fn another_origin_cannot_start_or_finish_setup() {
    let _guard = PASSWORD_JOURNEY.lock().await;
    let harness = harness().await;
    let start = harness
        .router
        .clone()
        .oneshot(post(
            "/api/v1/setup/puxiri/authenticator",
            json!({"setup_token": harness.token.expose(), "email": EMAIL}),
            "https://attacker.example.test",
        ))
        .await
        .unwrap();
    assert_eq!(start.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        harness
            .count("SELECT count(*) FROM setup_totp_enrollments")
            .await,
        0
    );
    let authenticator = harness.start(EMAIL).await;
    let finish = harness
        .router
        .clone()
        .oneshot(post(
            "/api/v1/setup/puxiri",
            harness.setup(&authenticator, &code_now(&authenticator)),
            "https://attacker.example.test",
        ))
        .await
        .unwrap();
    assert_eq!(finish.status(), StatusCode::FORBIDDEN);
    assert!(!finish.headers().contains_key(header::SET_COOKIE));
    assert!(harness.setup_required().await);
}

#[tokio::test]
async fn wrong_codes_can_be_retried_until_the_key_is_discarded_and_then_throttle() {
    let _guard = PASSWORD_JOURNEY.lock().await;
    let harness = harness().await;
    let authenticator = harness.start(EMAIL).await;
    let wrong = wrong_code(&authenticator);
    for _ in 0..4 {
        let response = harness
            .post(
                "/api/v1/setup/puxiri",
                harness.setup(&authenticator, &wrong),
            )
            .await;
        let error = body(response, StatusCode::UNPROCESSABLE_ENTITY).await;
        assert_eq!(error["code"], "authenticator_code_rejected");
        assert_eq!(error["retryable"], true);
    }
    // Nothing was created and the setup token is still current.
    assert!(harness.setup_required().await);
    assert_eq!(harness.count("SELECT count(*) FROM users").await, 0);
    let entry_store = SetupTokenStore::new(harness.database.pool().clone());
    assert!(entry_store.is_current(&harness.token).await.unwrap());

    let fifth = harness
        .post(
            "/api/v1/setup/puxiri",
            harness.setup(&authenticator, &wrong),
        )
        .await;
    assert_eq!(
        body(fifth, StatusCode::CONFLICT).await["code"],
        "authenticator_enrollment_expired"
    );
    assert_eq!(
        harness
            .count("SELECT count(*) FROM setup_totp_enrollments")
            .await,
        0
    );
    let throttled = harness
        .post(
            "/api/v1/setup/puxiri",
            harness.setup(&authenticator, &code_now(&authenticator)),
        )
        .await;
    assert_eq!(
        body(throttled, StatusCode::TOO_MANY_REQUESTS).await["code"],
        "login_throttled"
    );
    assert!(harness.setup_required().await);
    assert!(entry_store.is_current(&harness.token).await.unwrap());
}

#[tokio::test]
async fn a_new_start_replaces_the_key_and_the_old_handle_is_refused() {
    let _guard = PASSWORD_JOURNEY.lock().await;
    let harness = harness().await;
    let first = harness.start(EMAIL).await;
    let second = harness.start(EMAIL).await;
    assert_ne!(first["enrollment"], second["enrollment"]);
    assert_ne!(first["secret"], second["secret"]);
    assert_eq!(
        harness
            .count("SELECT count(*) FROM setup_totp_enrollments")
            .await,
        1
    );
    // The old handle with its own code, and the old handle with the new
    // key's code, are both refused.
    for code in [code_now(&first), code_now(&second)] {
        let response = harness
            .post("/api/v1/setup/puxiri", harness.setup(&first, &code))
            .await;
        assert_eq!(
            body(response, StatusCode::CONFLICT).await["code"],
            "authenticator_enrollment_expired"
        );
    }
    assert!(harness.setup_required().await);
    let response = harness
        .post(
            "/api/v1/setup/puxiri",
            harness.setup(&second, &code_now(&second)),
        )
        .await;
    body(response, StatusCode::OK).await;
}

#[tokio::test]
async fn the_account_cannot_change_between_start_and_confirmation() {
    let _guard = PASSWORD_JOURNEY.lock().await;
    let harness = harness().await;
    let authenticator = harness.start("someone-else@example.test").await;
    let response = harness
        .post(
            "/api/v1/setup/puxiri",
            harness.setup(&authenticator, &code_now(&authenticator)),
        )
        .await;
    assert_eq!(
        body(response, StatusCode::CONFLICT).await["code"],
        "authenticator_enrollment_expired"
    );
    assert_eq!(
        harness
            .count("SELECT count(*) FROM setup_totp_enrollments")
            .await,
        0
    );
    assert_eq!(harness.count("SELECT count(*) FROM users").await, 0);
    assert!(harness.setup_required().await);
}

#[tokio::test]
async fn two_simultaneous_confirmations_create_exactly_one_administrator() {
    let _guard = PASSWORD_JOURNEY.lock().await;
    let harness = harness().await;
    let authenticator = harness.start(EMAIL).await;
    let setup = harness.setup(&authenticator, &code_now(&authenticator));
    let (first, second) = tokio::join!(
        harness.post("/api/v1/setup/puxiri", setup.clone()),
        harness.post("/api/v1/setup/puxiri", setup.clone()),
    );
    let mut statuses = [first.status(), second.status()];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CONFLICT]);
    let loser = if first.status() == StatusCode::CONFLICT {
        first
    } else {
        second
    };
    assert!(!loser.headers().contains_key(header::SET_COOKIE));
    assert_eq!(
        body(loser, StatusCode::CONFLICT).await["code"],
        "setup_unavailable"
    );
    assert_eq!(harness.count("SELECT count(*) FROM users").await, 1);
    assert_eq!(
        harness.count("SELECT count(*) FROM mfa_credentials").await,
        1
    );
    assert_eq!(harness.count("SELECT count(*) FROM sessions").await, 1);
}

#[tokio::test]
async fn an_expired_key_is_refused_and_discarded() {
    let _guard = PASSWORD_JOURNEY.lock().await;
    let harness = harness().await;
    let entry = harness.entry();
    let now = Utc::now();
    let authenticator = entry
        .begin_setup_authenticator(&harness.token, EMAIL, now)
        .await
        .unwrap();
    let late = now + TimeDelta::minutes(10);
    let code = totp::code_for_secret(authenticator.secret_for_display(), late);
    let result = entry
        .complete_puxiri_setup_with_authenticator(
            &harness.token,
            BuiltinSetup {
                organization_name: "Puxiri",
                locale: "en",
                timezone: "UTC",
                display_name: "Ada",
                email: EMAIL,
                password: PASSWORD.to_owned(),
            },
            SetupAuthenticatorProof {
                handle: authenticator.handle(),
                code: &code,
            },
            "127.0.0.1".parse().unwrap(),
            late,
        )
        .await;
    assert!(matches!(
        result,
        Err(EntryError::AuthenticatorEnrollmentExpired)
    ));
    assert_eq!(
        harness
            .count("SELECT count(*) FROM setup_totp_enrollments")
            .await,
        0
    );
    assert!(harness.setup_required().await);
}

#[tokio::test]
async fn storage_keeps_only_the_envelope_and_digests() {
    let _guard = PASSWORD_JOURNEY.lock().await;
    let harness = harness().await;
    let authenticator = harness.start(EMAIL).await;
    let key = secret(&authenticator).to_owned();
    let handle = authenticator["enrollment"].as_str().unwrap().to_owned();
    let raw = base32::decode(base32::Alphabet::Rfc4648 { padding: false }, &key).unwrap();
    let (envelope, handle_hash): (Vec<u8>, Vec<u8>) =
        sqlx::query_as("SELECT secret_envelope, handle_hash FROM setup_totp_enrollments")
            .fetch_one(harness.database.pool())
            .await
            .unwrap();
    assert_eq!(envelope.len(), 65);
    assert_eq!(envelope[0], 1);
    assert_eq!(handle_hash.len(), 32);
    assert_ne!(handle_hash, handle.as_bytes());
    let response = harness
        .post(
            "/api/v1/setup/puxiri",
            harness.setup(&authenticator, &code_now(&authenticator)),
        )
        .await;
    let session = body(response, StatusCode::OK).await;
    let recovery: Vec<String> = session["recovery_codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|code| code.as_str().unwrap().to_owned())
        .collect();
    let stored: Vec<u8> = sqlx::query_scalar("SELECT secret_envelope FROM mfa_credentials")
        .fetch_one(harness.database.pool())
        .await
        .unwrap();
    assert_eq!(stored, envelope);
    // No database file, journal included, holds the key, the handle, or a
    // recovery code, in text or as raw key bytes.
    sqlx::query("PRAGMA wal_checkpoint(FULL)")
        .execute(harness.database.pool())
        .await
        .unwrap();
    let mut needles: Vec<Vec<u8>> = vec![key.into_bytes(), handle.into_bytes(), raw];
    needles.extend(recovery.into_iter().map(String::into_bytes));
    for entry in std::fs::read_dir(harness.directory.path()).unwrap() {
        let path = entry.unwrap().path();
        if !path.is_file() {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        for needle in &needles {
            assert!(
                !bytes
                    .windows(needle.len())
                    .any(|window| window == needle.as_slice()),
                "secret material found in {}",
                path.display()
            );
        }
    }
}
