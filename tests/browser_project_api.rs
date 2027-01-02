use std::sync::Arc;

use axum::{
    Router,
    body::Body,
    http::{HeaderValue, Method, Request, StatusCode, header},
    response::Response,
};
use chrono::{TimeDelta, Utc};
use http_body_util::BodyExt;
use puxiri::{
    auth::{
        SessionToken,
        master_key::MasterKeyStore,
        session::{SessionPolicy, SessionStore},
    },
    db::Database,
    http::{self, browser_session::BrowserSessionSecurity},
    projects::ProjectStore,
};
use serde_json::Value;
use tempfile::TempDir;
use tower::ServiceExt;
use uuid::Uuid;
#[path = "support/totp.rs"]
mod totp;

fn policy() -> SessionPolicy {
    SessionPolicy::initial(TimeDelta::minutes(5)).unwrap()
}

async fn user(database: &Database, role: &str) -> String {
    let id = Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO users (id, display_name, state, created_at, updated_at) VALUES (?, 'Browser user', 'active', 'now', 'now')")
        .bind(&id).execute(database.pool()).await.unwrap();
    sqlx::query("INSERT INTO organization_members (organization_id, user_id, role, created_at) VALUES (1, ?, ?, 'now')")
        .bind(&id).bind(role).execute(database.pool()).await.unwrap();
    id
}

async fn database(directory: &TempDir) -> Arc<Database> {
    let database = Arc::new(Database::open(directory.path()).await.unwrap());
    sqlx::query("INSERT INTO organizations (id, name, locale, timezone, created_at, updated_at) VALUES (1, 'Browser API tests', 'en', 'UTC', 'now', 'now')")
        .execute(database.pool()).await.unwrap();
    database
}

fn app(directory: &TempDir, database: Arc<Database>) -> Router {
    let security = BrowserSessionSecurity::new(
        "https://tracker.example.test",
        MasterKeyStore::load_or_create(&directory.path().join("master.key")).unwrap(),
    )
    .unwrap();
    http::router_with_browser_sessions(database, security, policy())
}

fn request(uri: &str, token: Option<&SessionToken>) -> Request<Body> {
    let mut request = Request::builder()
        .uri(uri)
        .header(header::HOST, "tracker.example.test");
    if let Some(token) = token {
        request = request.header(
            header::COOKIE,
            format!("__Host-puxiri_session={}", token.expose()),
        );
    }
    request.body(Body::empty()).unwrap()
}

async fn json(response: Response, status: StatusCode) -> Value {
    assert_eq!(response.status(), status);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert!(
        response
            .headers()
            .contains_key(header::CONTENT_SECURITY_POLICY)
    );
    assert!(
        !response
            .headers()
            .contains_key("access-control-allow-origin")
    );
    serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

// Checks the subset of JSON Schema emitted by our metadata, not a general
// OpenAPI/JSON Schema validator. Route behavior remains real Axum + SQLite.
fn schema_accepts(document: &Value, schema: &Value, value: &Value) -> bool {
    if let Some(reference) = schema.get("$ref") {
        let Some(schema) = document.pointer(&reference.as_str().unwrap()[1..]) else {
            return false;
        };
        return schema_accepts(document, schema, value);
    }
    if let Some(constant) = schema.get("const")
        && constant != value
    {
        return false;
    }
    if let Some(values) = schema["enum"].as_array()
        && !values.contains(value)
    {
        return false;
    }
    if let Some(variants) = schema["anyOf"].as_array() {
        return variants
            .iter()
            .any(|variant| schema_accepts(document, variant, value));
    }
    if let Some(variants) = schema["oneOf"].as_array() {
        return variants
            .iter()
            .filter(|variant| schema_accepts(document, variant, value))
            .count()
            == 1;
    }
    match schema["type"].as_str() {
        Some("object") => {
            let Some(fields) = value.as_object() else {
                return false;
            };
            if schema.get("required").is_some_and(|required| {
                required
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|field| !fields.contains_key(field.as_str().unwrap()))
            }) {
                return false;
            }
            for (name, property_value) in fields {
                if let Some(property) = schema["properties"].get(name) {
                    if !schema_accepts(document, property, property_value) {
                        return false;
                    }
                } else if schema["additionalProperties"] == false
                    || (schema["additionalProperties"].is_object()
                        && !schema_accepts(
                            document,
                            &schema["additionalProperties"],
                            property_value,
                        ))
                {
                    return false;
                }
            }
            true
        }
        Some("array") => value.as_array().is_some_and(|items| {
            items
                .iter()
                .all(|item| schema_accepts(document, &schema["items"], item))
        }),
        Some("string") => value
            .as_str()
            .is_some_and(|text| match schema["format"].as_str() {
                Some("date") => chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d")
                    .is_ok_and(|date| date.format("%Y-%m-%d").to_string() == text),
                Some("uuid") => Uuid::parse_str(text).is_ok(),
                Some("date-time") => chrono::DateTime::parse_from_rfc3339(text).is_ok(),
                _ => true,
            }),
        Some("boolean") => value.is_boolean(),
        Some("integer") => value.as_i64().is_some(),
        Some("null") => value.is_null(),
        _ => true,
    }
}

fn assert_contract_shape(document: &Value, schema: &Value, value: &Value) {
    if let Some(reference) = schema.get("$ref") {
        let schema = document.pointer(&reference.as_str().unwrap()[1..]).unwrap();
        assert_contract_shape(document, schema, value);
        return;
    }
    if let Some(variants) = schema["anyOf"].as_array() {
        let matching: Vec<_> = variants
            .iter()
            .filter(|variant| schema_accepts(document, variant, value))
            .collect();
        assert!(!matching.is_empty(), "value does not match anyOf: {value}");
        assert_contract_shape(document, matching[0], value);
        return;
    }
    if let Some(variants) = schema["oneOf"].as_array() {
        let matching: Vec<_> = variants
            .iter()
            .filter(|variant| schema_accepts(document, variant, value))
            .collect();
        assert_eq!(matching.len(), 1, "value does not match oneOf: {value}");
        assert_contract_shape(document, matching[0], value);
        return;
    }
    if schema["type"] == "null" {
        assert!(value.is_null());
        return;
    }
    assert!(
        schema_accepts(document, schema, value),
        "schema mismatch: {value}"
    );
    match schema["type"].as_str().unwrap() {
        "object" => {
            let fields = value.as_object().unwrap();
            if let Some(required) = schema.get("required") {
                for field in required.as_array().unwrap() {
                    assert!(fields.contains_key(field.as_str().unwrap()));
                }
            }
            for (name, value) in fields {
                if let Some(property) = schema["properties"].get(name) {
                    assert_contract_shape(document, property, value);
                } else if schema["additionalProperties"] == false {
                    panic!("undocumented response field: {name}");
                } else if schema["additionalProperties"].is_object() {
                    assert_contract_shape(document, &schema["additionalProperties"], value);
                }
            }
        }
        "array" => {
            let items = value.as_array().unwrap();
            if let Some(maximum) = schema["maxItems"].as_u64() {
                assert!(items.len() as u64 <= maximum);
            }
            for item in items {
                assert_contract_shape(document, &schema["items"], item);
            }
        }
        "string" => {
            let text = value.as_str().unwrap();
            match schema["format"].as_str() {
                Some("uuid") => {
                    Uuid::parse_str(text).unwrap();
                }
                Some("date-time") => {
                    chrono::DateTime::parse_from_rfc3339(text).unwrap();
                }
                Some("date") => {
                    assert!(
                        chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d")
                            .is_ok_and(|date| date.format("%Y-%m-%d").to_string() == text)
                    );
                }
                _ => {}
            }
            if let Some(minimum) = schema["minLength"].as_u64() {
                assert!(text.chars().count() as u64 >= minimum);
            }
            if let Some(maximum) = schema["maxLength"].as_u64() {
                assert!(text.chars().count() as u64 <= maximum);
            }
        }
        "boolean" => {
            assert!(value.is_boolean());
        }
        "integer" => {
            let number = value.as_i64().unwrap();
            if let Some(minimum) = schema["minimum"].as_i64() {
                assert!(number >= minimum);
            }
        }
        kind => {
            panic!("unchecked schema type: {kind}");
        }
    }
    if let Some(values) = schema["enum"].as_array() {
        assert!(values.contains(value));
    }
}

#[tokio::test]
async fn every_documented_browser_operation_matches_real_success_and_auth_error_shapes() {
    let document = http::openapi::browser_document();
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "owner").await;
    let project = ProjectStore::new(database.pool().clone())
        .create(&actor, "API", "Contract fixture", None, Utc::now())
        .await
        .unwrap();
    let contract_issue = puxiri::issues::IssueStore::new(database.pool().clone())
        .create(
            &actor,
            &project.id,
            puxiri::issues::NewIssue {
                title: "Contract issue",
                description: Some("Do not expose in list"),
                assignee_user_id: None,
            },
            Utc::now(),
        )
        .await
        .unwrap();
    let move_status_id: String = sqlx::query_scalar(
        "SELECT id FROM statuses WHERE project_id = ? AND system_key = 'in_progress'",
    )
    .bind(&project.id)
    .fetch_one(database.pool())
    .await
    .unwrap();
    let label_id = Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO labels (id,project_id,name,color) VALUES (?,?,'Review','blue')")
        .bind(&label_id)
        .bind(&project.id)
        .execute(database.pool())
        .await
        .unwrap();
    let sessions = SessionStore::new(database.pool().clone(), policy());
    let app = app(&directory, database.clone());
    sqlx::query("INSERT INTO installation_admins (user_id, created_at) VALUES (?, ?)")
        .bind(&actor)
        .bind("2026-11-08T00:00:00.000000000Z")
        .execute(database.pool())
        .await
        .unwrap();
    let member = user(&database, "member").await;
    let comment = puxiri::issues::comments::CommentStore::new(database.pool().clone())
        .create(
            &actor,
            &project.id,
            contract_issue.issue_number,
            &Uuid::now_v7().to_string(),
            "Contrato",
            Utc::now(),
        )
        .await
        .unwrap();
    let comment_version: i64 =
        sqlx::query_scalar("SELECT version FROM issue_comments WHERE id = ?")
            .bind(&comment.comment_id)
            .fetch_one(database.pool())
            .await
            .unwrap();
    for (path, operations) in document["paths"].as_object().unwrap() {
        for (method, operation) in operations.as_object().unwrap() {
            let operation_id = operation["operationId"].as_str().unwrap();
            if matches!(
                operation_id,
                "completePuxiriSetup"
                    | "beginSetupAuthenticator"
                    | "beginMuiraSetup"
                    | "beginMuiraLogin"
                    | "loginPuxiri"
                    | "registerPuxiri"
                    | "resetPuxiriPassword"
                    | "confirmEmailAddress"
                    | "requestPasswordReset"
                    | "requestLocalSignup"
                    | "completeLocalSignup"
            ) {
                continue;
            }
            let issued = sessions.issue(&actor, Utc::now()).await.unwrap();
            let view_id = Uuid::now_v7().to_string();
            if matches!(operation_id, "selectView" | "removeView") {
                sqlx::query("INSERT INTO saved_views (id,project_id,owner_user_id,name,filters) VALUES (?,?,?,?, '{}')").bind(&view_id).bind(&project.id).bind(&actor).bind(&view_id).execute(database.pool()).await.unwrap();
            }
            let uri = path
                .replace("{field_id}", &Uuid::now_v7().to_string())
                .replace("{view_id}", &view_id)
                .replace("{label_id}", &label_id)
                .replace("{session_id}", &issued.id)
                .replace("{project_id}", &project.id)
                .replace("{user_id}", &actor)
                .replace("{person_id}", &member);
            let uri = uri.replace("{issue_number}", &contract_issue.issue_number.to_string());
            let mut uri = uri.replace("{status_id}", &contract_issue.status_id);
            uri = uri.replace(
                "{record_id}",
                if matches!(operation_id, "saveIssueType" | "saveProjectStatus") {
                    &label_id
                } else if path.contains("/statuses/") {
                    &contract_issue.status_id
                } else {
                    &contract_issue.issue_type_id
                },
            );
            uri = uri.replace("{comment_id}", &comment.comment_id);
            if path.ends_with("/issues/search") {
                uri.push_str("?q=Contract");
            }
            if operation_id == "completeMuiraLogin" {
                let state = SessionToken::generate().unwrap();
                uri = format!(
                    "/api/v1/auth/muira/callback?code=contract&state={}",
                    state.expose()
                );
            }
            if operation_id == "editIssueComment" {
                let edited = puxiri::issues::comments::CommentStore::new(database.pool().clone())
                    .create(
                        &actor,
                        &project.id,
                        contract_issue.issue_number,
                        &Uuid::now_v7().to_string(),
                        "Revisão",
                        Utc::now(),
                    )
                    .await
                    .unwrap();
                uri = uri.replace(&comment.comment_id, &edited.comment_id);
            }
            let token = csrf(&app, &issued.token).await;
            let mut req = if method == "delete" || method == "post" || method == "put" {
                revoke_request(&uri, &issued.token, &token)
            } else {
                request(&uri, Some(&issued.token))
            };
            *req.method_mut() = Method::from_bytes(method.to_ascii_uppercase().as_bytes()).unwrap();
            if method == "post" || method == "put" {
                req.headers_mut().insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/json"),
                );
                req.headers_mut().insert(
                    "idempotency-key",
                    HeaderValue::from_str(&Uuid::now_v7().to_string()).unwrap(),
                );
                *req.body_mut() = Body::from(if operation_id == "replaceIssueText" {
                    let expected_version: i64 = sqlx::query_scalar(
                        "SELECT version FROM issues WHERE project_id = ? AND issue_number = 1",
                    )
                    .bind(&project.id)
                    .fetch_one(database.pool())
                    .await
                    .unwrap();
                    serde_json::json!({
                        "title": "Contract replacement",
                        "expected_version": expected_version.to_string(),
                    })
                    .to_string()
                } else if operation_id == "setProjectIssuePriority" {
                    let expected_version: i64 = sqlx::query_scalar(
                        "SELECT version FROM issues WHERE project_id = ? AND issue_number = 1",
                    )
                    .bind(&project.id)
                    .fetch_one(database.pool())
                    .await
                    .unwrap();
                    serde_json::json!({
                        "expected_version": expected_version.to_string(),
                        "priority": "high",
                    })
                    .to_string()
                } else if operation_id == "setProjectIssueDueDate" {
                    let expected_version: i64 = sqlx::query_scalar(
                        "SELECT version FROM issues WHERE project_id = ? AND issue_number = 1",
                    )
                    .bind(&project.id)
                    .fetch_one(database.pool())
                    .await
                    .unwrap();
                    serde_json::json!({
                        "expected_version": expected_version.to_string(),
                        "due_date": "2028-02-29",
                    })
                    .to_string()
                } else if operation_id == "setProjectIssueAssignee" {
                    let expected_version: i64 = sqlx::query_scalar(
                        "SELECT version FROM issues WHERE project_id = ? AND issue_number = 1",
                    )
                    .bind(&project.id)
                    .fetch_one(database.pool())
                    .await
                    .unwrap();
                    serde_json::json!({
                        "expected_version": expected_version.to_string(),
                        "assignee_user_id": actor.clone(),
                    })
                    .to_string()
                } else if operation_id == "moveProjectIssue" {
                    let expected_version: i64 = sqlx::query_scalar(
                        "SELECT version FROM issues WHERE project_id = ? AND issue_number = 1",
                    )
                    .bind(&project.id)
                    .fetch_one(database.pool())
                    .await
                    .unwrap();
                    serde_json::json!({
                        "expected_version": expected_version.to_string(),
                        "target_status_id": move_status_id,
                    })
                    .to_string()
                } else if operation_id == "saveLabel" {
                    r#"{"name":"Review","color":"green","archived":false}"#.to_owned()
                } else if operation_id == "saveCustomField" {
                    r#"{"name":"Cost","kind":"integer","required":false,"visible_on_card":true,"archived":false,"expected_version":"0","options":[]}"#.to_owned()
                } else if operation_id == "editCustomValues" {
                    let version: i64 = sqlx::query_scalar("SELECT version FROM issues WHERE id=?")
                        .bind(&contract_issue.id)
                        .fetch_one(database.pool())
                        .await
                        .unwrap();
                    serde_json::json!({"values":{},"expected_version":version.to_string()})
                        .to_string()
                } else if operation_id == "changeTrash" {
                    let version: i64 = sqlx::query_scalar("SELECT version FROM issues WHERE id=?")
                        .bind(&contract_issue.id)
                        .fetch_one(database.pool())
                        .await
                        .unwrap();
                    serde_json::json!({"action":"trash","expected_version":version.to_string()})
                        .to_string()
                } else if operation_id == "saveProjectStatus" {
                    r#"{"name":"Review","category":"active","archived":false,"position":80,"board_visible":true}"#.to_owned()
                } else if matches!(
                    operation_id,
                    "updateActivityEmailPolicy" | "updateActivityEmailPreferences"
                ) {
                    r#"{"category":"comment","enabled":false}"#.to_owned()
                } else if operation_id == "markActivityRead" {
                    r#"{"scope":"all"}"#.to_owned()
                } else if operation_id == "saveIssueType" {
                    r#"{"name":"Incident","archived":false}"#.to_owned()
                } else if operation_id == "saveView" {
                    r#"{"personal":true,"is_default":false,"filters":{"priority":"low"},"name":"Triage","expected_version":"0"}"#.to_owned()
                } else if matches!(operation_id, "selectView" | "removeView") {
                    r#"{"expected_version":"1"}"#.to_owned()
                } else if operation_id == "assignLabel" {
                    r#"{"applied":true}"#.to_owned()
                } else if operation_id == "createProject" {
                    r#"{"project_key":"ZXCV","name":"Contract project"}"#.to_owned()
                } else if operation_id == "cancelInvitation" {
                    use puxiri::invitations::{
                        InvitationPolicy, OrganizationInvitationStore, OrganizationInviteRole,
                    };
                    let invite = OrganizationInvitationStore::new(
                        database.pool().clone(),
                        InvitationPolicy::initial(),
                    )
                    .issue(
                        &actor,
                        "cancel@example.test",
                        OrganizationInviteRole::Member,
                        &[],
                        Utc::now(),
                    )
                    .await
                    .unwrap();
                    serde_json::json!({"id":invite.id}).to_string()
                } else if operation_id == "createInvitation" {
                    r#"{"email":"invitee@example.test","role":"member","projects":[]}"#.to_owned()
                } else if operation_id == "registrationDomainPolicy" {
                    r#"{"action":"deny","domain":"example.invalid"}"#.to_owned()
                } else if operation_id == "testCaptchaDraft" {
                    serde_json::json!({"revision":Uuid::now_v7(),"response":"unused"}).to_string()
                } else if operation_id == "saveCaptchaDraft" {
                    serde_json::json!({"provider":"turnstile","hostname":"captcha.example.test","sitekey":"fixture-site","secret":"fixture-secret"}).to_string()
                } else if operation_id == "activateTestedCaptcha" {
                    serde_json::json!({"revision":Uuid::now_v7(),"expected_change":0,"flows":{"signup":true,"login":false,"recovery":false}}).to_string()
                } else if matches!(operation_id, "disableActiveCaptcha" | "rollbackCaptcha") {
                    serde_json::json!({"revision":Uuid::now_v7(),"expected_change":0}).to_string()
                } else if operation_id == "setRegistrationMode" {
                    r#"{"mode":"invite_only"}"#.to_owned()
                } else if operation_id == "replaceMailSender" {
                    r#"{"provider":"sabia","api_key":"contract-mail-key","template":"organization-invite","origin":"https://sabia.example.test"}"#.to_owned()
                } else if operation_id == "replaceMcpGrant" {
                    r#"{"scope":"read","all_projects":true}"#.to_owned()
                } else if operation_id == "banInstallationPerson" {
                    r#"{"reason":"Contract review"}"#.to_owned()
                } else if operation_id == "unbanInstallationPerson"
                    || operation_id == "captureReplication"
                    || operation_id == "restoreReplication"
                    || operation_id == "restoreRemoteReplication"
                    || operation_id == "checkRemoteReplication"
                {
                    "{}".to_owned()
                } else if operation_id == "createIssueComment" {
                    r#"{"body":"Contract comment"}"#.to_owned()
                } else if operation_id == "editIssueComment" {
                    format!(
                        r#"{{"body":"Contract revision","expected_version":"{comment_version}"}}"#
                    )
                } else {
                    r#"{"title":"Contract creation"}"#.to_owned()
                });
            }
            if method == "delete" && uri.contains("/comments/") {
                req.headers_mut().insert(
                    "idempotency-key",
                    HeaderValue::from_str(&Uuid::now_v7().to_string()).unwrap(),
                );
            }
            let response = app.clone().oneshot(req).await.unwrap();
            let status = documented_success(operation);
            if matches!(
                operation_id,
                "disableActiveCaptcha"
                    | "activateTestedCaptcha"
                    | "rollbackCaptcha"
                    | "testCaptchaDraft"
            ) {
                assert_eq!(
                    json(response, StatusCode::CONFLICT).await["code"],
                    "captcha_changed"
                );
            } else if operation_id == "listRemoteReplicationGenerationsHead" {
                assert_eq!(response.status(), StatusCode::CONFLICT);
                assert!(
                    response
                        .into_body()
                        .collect()
                        .await
                        .unwrap()
                        .to_bytes()
                        .is_empty()
                );
            } else if matches!(
                operation_id,
                "restoreRemoteReplication"
                    | "checkRemoteReplication"
                    | "listRemoteReplicationGenerations"
            ) {
                // This installation has no S3 destination; the documented conflict is the answer.
                let error = json(response, StatusCode::CONFLICT).await;
                assert_eq!(error["code"], "replication_remote_not_configured");
                assert_contract_shape(
                    &document,
                    &operation["responses"]["409"]["content"]["application/json"]["schema"],
                    &error,
                );
            } else {
                assert_operation_success(&document, operation, response, status, method).await;
            }
            let anonymous = operation
                .get("security")
                .is_some_and(|value| value.as_array().is_some_and(|items| items.is_empty()));
            let mut req = request(&uri, None);
            *req.method_mut() = Method::from_bytes(method.to_ascii_uppercase().as_bytes()).unwrap();
            if method == "delete" || method == "post" || method == "put" {
                req.headers_mut().insert(
                    header::ORIGIN,
                    HeaderValue::from_static("https://tracker.example.test"),
                );
            }
            let response = app.clone().oneshot(req).await.unwrap();
            if anonymous {
                assert_operation_success(&document, operation, response, status, method).await;
            } else {
                assert_eq!(
                    response.status(),
                    StatusCode::UNAUTHORIZED,
                    "{method} {path}"
                );
                if method == "head" {
                    assert!(
                        response
                            .into_body()
                            .collect()
                            .await
                            .unwrap()
                            .to_bytes()
                            .is_empty()
                    );
                } else {
                    let error = json(response, StatusCode::UNAUTHORIZED).await;
                    assert_contract_shape(
                        &document,
                        &operation["responses"]["401"]["content"]["application/json"]["schema"],
                        &error,
                    );
                }
            }
        }
    }
    assert_anonymous_entry(&document).await;
}

fn documented_success(operation: &Value) -> StatusCode {
    let responses = operation["responses"].as_object().unwrap();
    if responses.contains_key("303") {
        return StatusCode::SEE_OTHER;
    }
    if responses.contains_key("204") && !responses.contains_key("200") {
        return StatusCode::NO_CONTENT;
    }
    if responses.contains_key("201") && !responses.contains_key("200") {
        return StatusCode::CREATED;
    }
    StatusCode::OK
}

async fn assert_operation_success(
    document: &Value,
    operation: &Value,
    response: Response,
    status: StatusCode,
    method: &str,
) {
    assert_eq!(response.status(), status, "{}", operation["operationId"]);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    if method == "head" || method == "delete" || status == StatusCode::SEE_OTHER {
        if status == StatusCode::SEE_OTHER {
            let location = response.headers()[header::LOCATION].to_str().unwrap();
            assert!(location.starts_with("https://tracker.example.test/"));
        }
        assert!(
            response
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .is_empty()
        );
        return;
    }
    if operation["operationId"] == "boardChanges" {
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/event-stream"
        );
        let frame = response
            .into_body()
            .frame()
            .await
            .unwrap()
            .unwrap()
            .into_data()
            .unwrap();
        let event = std::str::from_utf8(&frame).unwrap();
        let payload: Value = serde_json::from_str(
            event
                .lines()
                .find_map(|s| s.strip_prefix("data:"))
                .unwrap()
                .trim(),
        )
        .unwrap();
        assert_eq!(payload.as_object().unwrap().len(), 3);
        assert_eq!(payload["kind"], "board.changed");
        for field in ["id", "version"] {
            Uuid::parse_str(payload[field].as_str().unwrap()).unwrap();
        }
        return;
    }
    let body = json(response, status).await;
    assert_contract_shape(
        document,
        &operation["responses"][status.as_str()]["content"]["application/json"]["schema"],
        &body,
    );
}

fn anonymous_json(uri: &str, body: String) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::HOST, "tracker.example.test")
        .header(header::ORIGIN, "https://tracker.example.test")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap()
}

async fn assert_anonymous_entry(document: &Value) {
    let directory = TempDir::new().unwrap();
    let database = Arc::new(Database::open(directory.path()).await.unwrap());
    let router = app(&directory, database.clone());
    let token = puxiri::auth::setup::SetupTokenStore::new(database.pool().clone())
        .issue(Utc::now())
        .await
        .unwrap();
    let start_operation = &document["paths"]["/api/v1/setup/puxiri/authenticator"]["post"];
    let started = router
        .clone()
        .oneshot(anonymous_json(
            "/api/v1/setup/puxiri/authenticator",
            serde_json::json!({"setup_token": token.expose(), "email": "ada@example.test"})
                .to_string(),
        ))
        .await
        .unwrap();
    assert!(!started.headers().contains_key(header::SET_COOKIE));
    let authenticator = json(started, StatusCode::OK).await;
    assert_contract_shape(
        document,
        &start_operation["responses"]["200"]["content"]["application/json"]["schema"],
        &authenticator,
    );
    let setup = serde_json::json!({
        "setup_token": token.expose(),
        "organization_name": "Puxiri",
        "locale": "pt-BR",
        "timezone": "America/Sao_Paulo",
        "display_name": "Ada",
        "email": "ada@example.test",
        "password": "puxiri-entry-passphrase",
        "enrollment": authenticator["enrollment"],
        "totp": totp::code_for_secret(authenticator["secret"].as_str().unwrap(), Utc::now()),
    });
    let setup_operation = &document["paths"]["/api/v1/setup/puxiri"]["post"];
    let response = router
        .clone()
        .oneshot(anonymous_json("/api/v1/setup/puxiri", setup.to_string()))
        .await
        .unwrap();
    assert_operation_success(document, setup_operation, response, StatusCode::OK, "post").await;
    let repeated = router
        .clone()
        .oneshot(anonymous_json("/api/v1/setup/puxiri", setup.to_string()))
        .await
        .unwrap();
    let error = json(repeated, StatusCode::CONFLICT).await;
    assert_eq!(error["code"], "setup_unavailable");
    assert_contract_shape(
        document,
        &setup_operation["responses"]["409"]["content"]["application/json"]["schema"],
        &error,
    );
    let muira_on_puxiri = router
        .clone()
        .oneshot(anonymous_json("/api/v1/auth/muira/login", "{}".to_owned()))
        .await
        .unwrap();
    let muira_login = &document["paths"]["/api/v1/auth/muira/login"]["post"];
    let error = json(muira_on_puxiri, StatusCode::UNAUTHORIZED).await;
    assert_contract_shape(
        document,
        &muira_login["responses"]["401"]["content"]["application/json"]["schema"],
        &error,
    );
    let puxiri_login = &document["paths"]["/api/v1/auth/puxiri/login"]["post"];
    let owner: String =
        sqlx::query_scalar("SELECT user_id FROM organization_members WHERE role='owner'")
            .fetch_one(database.pool())
            .await
            .unwrap();
    use puxiri::invitations::{
        InvitationPolicy, OrganizationInvitationStore, OrganizationInviteRole,
    };
    let invite =
        OrganizationInvitationStore::new(database.pool().clone(), InvitationPolicy::initial())
            .issue(
                &owner,
                "new@example.test",
                OrganizationInviteRole::Member,
                &[],
                Utc::now(),
            )
            .await
            .unwrap();
    let path = "/api/v1/auth/puxiri/register";
    let payload=serde_json::json!({"token":invite.token.expose(),"display_name":"New member","password":"new-member-passphrase"}).to_string();
    sqlx::query("UPDATE registration_policy SET mode='disabled' WHERE id=1")
        .execute(database.pool())
        .await
        .unwrap();
    let status = router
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
    assert_eq!(
        json(status, StatusCode::OK).await["invitations_enabled"],
        false
    );
    // A suspended installation still serves recovery. Mark a synthetic
    // revision tested here; the HTTP-provider test covers that transition.
    let key = MasterKeyStore::load_or_create(&directory.path().join("master.key")).unwrap();
    let revision = puxiri::auth::captcha_draft::save(
        database.pool(),
        &key,
        "turnstile",
        "tracker.example.test",
        "public-test-site",
        "private-fixture-value",
    )
    .await
    .unwrap();
    sqlx::query("UPDATE captcha_draft SET tested_at=? WHERE revision=?")
        .bind(Utc::now().to_rfc3339())
        .bind(revision.to_string())
        .execute(database.pool())
        .await
        .unwrap();
    puxiri::auth::captcha_draft::configure_flows(
        database.pool(),
        revision,
        true,
        puxiri::auth::captcha_draft::CaptchaFlows {
            signup: true,
            recovery: true,
            login: true,
        },
    )
    .await
    .unwrap();
    let public = json(
        router
            .clone()
            .oneshot(request("/api/v1/setup/status", None))
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        public["recovery_captcha"],
        serde_json::json!({"provider":"turnstile","sitekey":"public-test-site","language":"pt-BR"})
    );
    assert!(public.get("signup_captcha").is_none());
    assert_eq!(public["login_captcha"], public["recovery_captcha"]);
    // Use actual socket peers as the HTTP server does. A fresh identity or a
    // different forwarded header must not reset a suspicious peer's window.
    for (peer, email, expected) in [
        (
            "192.0.2.10:1001",
            "one@example.test",
            StatusCode::UNAUTHORIZED,
        ),
        (
            "192.0.2.10:1002",
            "two@example.test",
            StatusCode::UNAUTHORIZED,
        ),
        (
            "192.0.2.10:1003",
            "three@example.test",
            StatusCode::UNAUTHORIZED,
        ),
        (
            "192.0.2.10:1004",
            "four@example.test",
            StatusCode::FORBIDDEN,
        ),
        (
            "192.0.2.11:1001",
            "five@example.test",
            StatusCode::UNAUTHORIZED,
        ),
    ] {
        let mut attempt = anonymous_json(
            "/api/v1/auth/puxiri/login",
            serde_json::json!({"email":email,"password":"invalid fixture password"}).to_string(),
        );
        attempt.extensions_mut().insert(axum::extract::ConnectInfo(
            peer.parse::<std::net::SocketAddr>().unwrap(),
        ));
        attempt
            .headers_mut()
            .insert("x-forwarded-for", "198.51.100.15".parse().unwrap());
        let response = router.clone().oneshot(attempt).await.unwrap();
        assert_eq!(response.status(), expected);
        assert!(!response.headers().contains_key(header::SET_COOKIE));
    }
    let page = router.clone().oneshot(request("/", None)).await.unwrap();
    let csp = page.headers()[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap();
    assert!(csp.contains("https://challenges.cloudflare.com"));
    assert!(!csp.contains("google.com") && !csp.contains("hcaptcha.com"));
    for email in ["ada@example.test", "unknown@example.test"] {
        let response = router
            .clone()
            .oneshot(anonymous_json(
                "/api/v1/auth/puxiri/reset/request",
                serde_json::json!({"email":email}).to_string(),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    let pending: i64 = sqlx::query_scalar("SELECT count(*) FROM password_reset_requests")
        .fetch_one(database.pool())
        .await
        .unwrap();
    assert_eq!(pending, 0);
    puxiri::auth::captcha_draft::set_signup(database.pool(), revision, false)
        .await
        .unwrap();
    let page = router.clone().oneshot(request("/", None)).await.unwrap();
    assert!(
        !page.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("cloudflare.com")
    );
    let denied = router
        .clone()
        .oneshot(anonymous_json(path, payload.clone()))
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
    assert!(!denied.headers().contains_key(header::SET_COOKIE));
    assert!(matches!(
        OrganizationInvitationStore::new(database.pool().clone(), InvitationPolicy::initial())
            .issue(
                &owner,
                "other@example.test",
                OrganizationInviteRole::Member,
                &[],
                Utc::now()
            )
            .await,
        Err(puxiri::invitations::OrganizationInvitationError::Disabled)
    ));
    sqlx::query("UPDATE registration_policy SET mode='invite_only' WHERE id=1")
        .execute(database.pool())
        .await
        .unwrap();
    let registered = router
        .clone()
        .oneshot(anonymous_json(path, payload.clone()))
        .await
        .unwrap();
    assert!(registered.headers().contains_key(header::SET_COOKIE));
    assert_operation_success(
        document,
        &document["paths"][path]["post"],
        registered,
        StatusCode::OK,
        "post",
    )
    .await;
    let replay = router
        .clone()
        .oneshot(anonymous_json(path, payload))
        .await
        .unwrap();
    assert_eq!(replay.status(), StatusCode::UNAUTHORIZED);
    let owner_login = router
        .clone()
        .oneshot(anonymous_json(
            "/api/v1/auth/puxiri/login",
            r#"{"email":"ada@example.test","password":"puxiri-entry-passphrase"}"#.to_owned(),
        ))
        .await
        .unwrap();
    // Browser setup enrolled the owner's authenticator, so a password
    // without a code is simply not accepted.
    assert!(!owner_login.headers().contains_key(header::SET_COOKIE));
    assert_eq!(
        json(owner_login, StatusCode::UNAUTHORIZED).await["code"],
        "unauthenticated"
    );
    let session = router
        .clone()
        .oneshot(anonymous_json(
            "/api/v1/auth/puxiri/login",
            r#"{"email":"new@example.test","password":"new-member-passphrase"}"#.to_owned(),
        ))
        .await
        .unwrap();
    assert_operation_success(document, puxiri_login, session, StatusCode::OK, "post").await;
    let wrong = router
        .clone()
        .oneshot(anonymous_json(
            "/api/v1/auth/puxiri/login",
            r#"{"email":"ada@example.test","password":"wrong-passphrase"}"#.to_owned(),
        ))
        .await
        .unwrap();
    let error = json(wrong, StatusCode::UNAUTHORIZED).await;
    assert_contract_shape(
        document,
        &puxiri_login["responses"]["401"]["content"]["application/json"]["schema"],
        &error,
    );

    // With the earlier code-less owner login, these make five failures.
    for _ in 0..3 {
        let failed = router
            .clone()
            .oneshot(anonymous_json(
                "/api/v1/auth/puxiri/login",
                r#"{"email":"ada@example.test","password":"wrong-passphrase"}"#.to_owned(),
            ))
            .await
            .unwrap();
        assert_eq!(failed.status(), StatusCode::UNAUTHORIZED);
    }
    let blocked = router
        .clone()
        .oneshot(anonymous_json(
            "/api/v1/auth/puxiri/login",
            r#"{"email":"ada@example.test","password":"puxiri-entry-passphrase"}"#.to_owned(),
        ))
        .await
        .unwrap();
    assert!(!blocked.headers().contains_key(header::SET_COOKIE));
    let error = json(blocked, StatusCode::TOO_MANY_REQUESTS).await;
    assert_contract_shape(
        document,
        &puxiri_login["responses"]["429"]["content"]["application/json"]["schema"],
        &error,
    );

    use puxiri::auth::password_reset::{PasswordResetPolicy, PasswordResetStore};
    let reset = PasswordResetStore::new(
        database.pool().clone(),
        puxiri::auth::PasswordService::default(),
        PasswordResetPolicy::new(chrono::TimeDelta::minutes(30)).unwrap(),
    )
    .issue_for_email("new@example.test", Utc::now())
    .await
    .unwrap()
    .unwrap();
    let reset_path = "/api/v1/auth/puxiri/reset";
    let request_path = "/api/v1/auth/puxiri/reset/request";
    for email in ["new@example.test", "unknown@example.test"] {
        let response = router
            .clone()
            .oneshot(anonymous_json(
                request_path,
                serde_json::json!({"email":email}).to_string(),
            ))
            .await
            .unwrap();
        assert_eq!(
            json(response, StatusCode::OK).await,
            serde_json::json!({"accepted":true})
        );
    }
    let payload =
        serde_json::json!({"token":reset.token.expose(),"password":"a new long passphrase"})
            .to_string();
    for expected in [StatusCode::OK, StatusCode::UNAUTHORIZED] {
        let response = router
            .clone()
            .oneshot(anonymous_json(reset_path, payload.clone()))
            .await
            .unwrap();
        assert!(!response.headers().contains_key(header::SET_COOKIE));
        let body = json(response, expected).await;
        assert_contract_shape(
            document,
            &document["paths"][reset_path]["post"]["responses"][expected.as_str()]["content"]["application/json"]
                ["schema"],
            &body,
        );
    }
    let existing: String =
        sqlx::query_scalar("SELECT user_id FROM user_emails WHERE address_key='new@example.test'")
            .fetch_one(database.pool())
            .await
            .unwrap();
    sqlx::query("DELETE FROM organization_members WHERE user_id=?")
        .bind(&existing)
        .execute(database.pool())
        .await
        .unwrap();
    let invite =
        OrganizationInvitationStore::new(database.pool().clone(), InvitationPolicy::initial())
            .issue(
                &owner,
                "new@example.test",
                OrganizationInviteRole::Member,
                &[],
                Utc::now(),
            )
            .await
            .unwrap();
    for (password, expected) in [
        ("invalid", StatusCode::UNAUTHORIZED),
        ("a new long passphrase", StatusCode::OK),
        ("a new long passphrase", StatusCode::UNAUTHORIZED),
    ] {
        let body = serde_json::json!({"email":"new@example.test","password":password,"invitation_token":invite.token.expose()});
        let response = router
            .clone()
            .oneshot(anonymous_json(
                "/api/v1/auth/puxiri/login",
                body.to_string(),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), expected);
        assert_eq!(
            response.headers().contains_key(header::SET_COOKIE),
            expected == StatusCode::OK
        );
    }
    let role: String = sqlx::query_scalar("SELECT role FROM organization_members WHERE user_id=?")
        .bind(existing)
        .fetch_one(database.pool())
        .await
        .unwrap();
    assert_eq!(role, "member");
    let muira_directory = TempDir::new().unwrap();
    sqlx::query("UPDATE registration_policy SET mode='open'")
        .execute(database.pool())
        .await
        .unwrap();
    let signup_email = "signup@example.test";
    // With registration open, a recovery-only activation must not challenge
    // signup in either the public status or the mail admission transaction.
    puxiri::auth::captcha_draft::configure_flows(
        database.pool(),
        revision,
        true,
        puxiri::auth::captcha_draft::CaptchaFlows {
            signup: false,
            recovery: true,
            login: false,
        },
    )
    .await
    .unwrap();
    let public = json(
        router
            .clone()
            .oneshot(request("/api/v1/setup/status", None))
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(public["open_registration"], true);
    assert!(public.get("signup_captcha").is_none());
    assert!(public.get("login_captcha").is_none());
    assert_eq!(public["recovery_captcha"]["provider"], "turnstile");
    let reset = router
        .clone()
        .oneshot(anonymous_json(
            "/api/v1/auth/puxiri/reset/request",
            serde_json::json!({"email":signup_email}).to_string(),
        ))
        .await
        .unwrap();
    assert_eq!(
        json(reset, StatusCode::FORBIDDEN).await["code"],
        "captcha_rejected"
    );
    let request = router
        .clone()
        .oneshot(anonymous_json(
            "/api/v1/auth/puxiri/signup/request",
            serde_json::json!({"email":signup_email}).to_string(),
        ))
        .await
        .unwrap();
    assert_eq!(json(request, StatusCode::OK).await["accepted"], true);
    puxiri::auth::captcha_draft::set_signup(database.pool(), revision, false)
        .await
        .unwrap();
    let proof = puxiri::auth::signup::issue(database.pool(), signup_email, Utc::now())
        .await
        .unwrap()
        .unwrap();
    let body = serde_json::json!({"display_name":"Applicant","password":"signup-fixture-passphrase","token":proof.expose()});
    for status in [StatusCode::OK, StatusCode::UNAUTHORIZED] {
        let path = "/api/v1/auth/puxiri/signup";
        let response = router
            .clone()
            .oneshot(anonymous_json(path, body.to_string()))
            .await
            .unwrap();
        assert!(!response.headers().contains_key(header::SET_COOKIE));
        assert_contract_shape(
            document,
            &document["paths"][path]["post"]["responses"][status.as_str()]["content"]["application/json"]
                ["schema"],
            &json(response, status).await,
        );
    }
    let email_id = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO user_emails(id,user_id,address,address_key,is_primary,created_at) VALUES(?,?,'secondary@example.test','secondary@example.test',0,'now')").bind(&email_id).bind(&owner).execute(database.pool()).await.unwrap();
    use puxiri::auth::email_verification::{EmailVerificationPolicy, EmailVerificationStore};
    let verification = EmailVerificationStore::new(
        database.pool().clone(),
        EmailVerificationPolicy::new(chrono::TimeDelta::hours(1)).unwrap(),
    )
    .issue(&owner, &email_id, Utc::now())
    .await
    .unwrap();
    let path = "/api/v1/auth/email/confirm";
    for status in [StatusCode::OK, StatusCode::UNAUTHORIZED] {
        let response = router
            .clone()
            .oneshot(anonymous_json(
                path,
                serde_json::json!({"token":verification.token.expose()}).to_string(),
            ))
            .await
            .unwrap();
        assert!(!response.headers().contains_key(header::SET_COOKIE));
        let value = json(response, status).await;
        assert_contract_shape(
            document,
            &document["paths"][path]["post"]["responses"][status.as_str()]["content"]["application/json"]
                ["schema"],
            &value,
        );
    }
    let muira_database = Arc::new(Database::open(muira_directory.path()).await.unwrap());
    let muira = app(&muira_directory, muira_database.clone());
    let muira_token = puxiri::auth::setup::SetupTokenStore::new(muira_database.pool().clone())
        .issue(Utc::now())
        .await
        .unwrap();
    let muira_setup = &document["paths"]["/api/v1/setup/muira"]["post"];
    let started = muira
        .clone()
        .oneshot(anonymous_json(
            "/api/v1/setup/muira",
            serde_json::json!({
                "setup_token": muira_token.expose(),
                "organization_name": "Puxiri",
                "locale": "pt-BR",
                "timezone": "America/Sao_Paulo",
                "display_name": "Ada",
                "email": "ada@example.test",
                "issuer": "https://muira.example.test",
                "client_id": "puxiri",
                "client_secret": "muira-test-secret",
            })
            .to_string(),
        ))
        .await
        .unwrap();
    let body = json(started, StatusCode::OK).await;
    assert_contract_shape(
        document,
        &muira_setup["responses"]["200"]["content"]["application/json"]["schema"],
        &body,
    );
    assert!(
        body["authorization_url"]
            .as_str()
            .unwrap()
            .starts_with("https://muira.example.test/")
    );
    let unknown = SessionToken::generate().unwrap();
    let conflict = muira
        .clone()
        .oneshot(anonymous_json(
            "/api/v1/setup/muira",
            serde_json::json!({
                "setup_token": unknown.expose(),
                "organization_name": "Puxiri",
                "locale": "en",
                "timezone": "UTC",
                "display_name": "Ada",
                "email": "ada@example.test",
                "issuer": "https://muira.example.test",
                "client_id": "puxiri",
                "client_secret": "muira-test-secret",
            })
            .to_string(),
        ))
        .await
        .unwrap();
    let error = json(conflict, StatusCode::CONFLICT).await;
    assert_eq!(error["code"], "setup_unavailable");

    let login_directory = TempDir::new().unwrap();
    let login_database = Arc::new(Database::open(login_directory.path()).await.unwrap());
    sqlx::query(
        "INSERT INTO installation_login \
         (singleton, source, muira_issuer, muira_client_id, muira_client_secret_envelope) \
         VALUES (1, 'muira', 'https://muira.example.test', 'puxiri', ?)",
    )
    .bind(vec![7_u8])
    .execute(login_database.pool())
    .await
    .unwrap();
    let login = app(&login_directory, login_database);
    let started = login
        .oneshot(anonymous_json("/api/v1/auth/muira/login", "{}".to_owned()))
        .await
        .unwrap();
    let body = json(started, StatusCode::OK).await;
    assert_contract_shape(
        document,
        &muira_login["responses"]["200"]["content"]["application/json"]["schema"],
        &body,
    );
    assert!(
        body["authorization_url"]
            .as_str()
            .unwrap()
            .starts_with("https://muira.example.test/")
    );
}

#[tokio::test]
async fn routes_are_opt_in_and_invalid_origin_cli_fails_before_creating_data() {
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let response = http::router(database)
        .oneshot(request("/api/v1/projects", None))
        .await
        .unwrap();
    assert_eq!(
        json(response, StatusCode::NOT_FOUND).await["code"],
        "not_found"
    );
    let data = directory.path().join("invalid-origin-must-not-exist");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_puxiri"))
        .args(["serve", "--data-dir"])
        .arg(&data)
        .args(["--browser-origin", "http://tracker.example.test"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!data.exists());
}

#[tokio::test]
async fn current_session_is_cookie_derived_no_store_and_returns_csrf_not_the_bearer() {
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "member").await;
    let sessions = SessionStore::new(database.pool().clone(), policy());
    let issued = sessions
        .issue(&actor, Utc::now() - TimeDelta::minutes(10))
        .await
        .unwrap();
    let app = app(&directory, database.clone());
    let result = json(
        app.clone()
            .oneshot(request("/api/v1/auth/session", Some(&issued.token)))
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(result["user_id"], actor);
    assert_eq!(result["session_id"], issued.id);
    assert_eq!(result.as_object().unwrap().len(), 3);
    assert_ne!(
        result["csrf_token"].as_str().unwrap(),
        issued.token.expose()
    );
    SessionToken::parse(result["csrf_token"].as_str().unwrap()).unwrap();
    let last_activity: String =
        sqlx::query_scalar("SELECT last_activity_at FROM sessions WHERE id = ?")
            .bind(&issued.id)
            .fetch_one(database.pool())
            .await
            .unwrap();
    assert!(
        chrono::DateTime::parse_from_rfc3339(&last_activity).unwrap()
            > Utc::now() - TimeDelta::minutes(1)
    );
    sessions
        .revoke(&actor, &issued.id, Utc::now())
        .await
        .unwrap();
    let error = json(
        app.oneshot(request("/api/v1/auth/session", Some(&issued.token)))
            .await
            .unwrap(),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    assert_eq!(error["code"], "unauthenticated");
    assert!(error.get("csrf_token").is_none());
    assert!(error["request_id"].as_str().unwrap().len() == 36);
}

#[tokio::test]
async fn project_api_applies_current_access_pagination_archives_and_operational_separation() {
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let owner = user(&database, "owner").await;
    let admin = user(&database, "admin").await;
    let member = user(&database, "guest").await;
    let projects = ProjectStore::new(database.pool().clone());
    let aa = projects
        .create(
            &owner,
            "AA",
            "First",
            Some("Private description"),
            Utc::now(),
        )
        .await
        .unwrap();
    let bb = projects
        .create(&owner, "BB", "Second", None, Utc::now())
        .await
        .unwrap();
    sqlx::query("INSERT INTO project_members (project_id, organization_id, user_id, role, created_at) VALUES (?, 1, ?, 'viewer', 'now')")
        .bind(&aa.id).bind(&member).execute(database.pool()).await.unwrap();
    let sessions = SessionStore::new(database.pool().clone(), policy());
    let owner_session = sessions.issue(&owner, Utc::now()).await.unwrap();
    let admin_session = sessions.issue(&admin, Utc::now()).await.unwrap();
    let member_session = sessions.issue(&member, Utc::now()).await.unwrap();
    let app = app(&directory, database.clone());
    let first = json(
        app.clone()
            .oneshot(request(
                "/api/v1/projects?page_size=1",
                Some(&owner_session.token),
            ))
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(first["data"][0]["id"], aa.id);
    assert_eq!(first["next_cursor"], "AA");
    assert_eq!(first["has_more"], true);
    assert!(first["data"][0].get("description").is_none());
    assert!(first["data"][0].get("archived_at").is_none());
    let last = json(
        app.clone()
            .oneshot(request(
                "/api/v1/projects?cursor=AA&page_size=1",
                Some(&owner_session.token),
            ))
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(last["data"][0]["id"], bb.id);
    assert_eq!(last["has_more"], false);
    assert!(last.get("next_cursor").is_none());
    projects
        .set_archived(&owner, &aa.id, true, Utc::now())
        .await
        .unwrap();
    let hidden = json(
        app.clone()
            .oneshot(request("/api/v1/projects", Some(&member_session.token)))
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    assert!(hidden["data"].as_array().unwrap().is_empty());
    let archived = json(
        app.clone()
            .oneshot(request(
                "/api/v1/projects?include_archived=true",
                Some(&member_session.token),
            ))
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(archived["data"].as_array().unwrap().len(), 1);
    assert_eq!(archived["data"][0]["role"], "viewer");
    assert!(archived["data"][0]["archived_at"].is_string());
    let admin_navigation = json(
        app.clone()
            .oneshot(request("/api/v1/projects", Some(&admin_session.token)))
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    assert!(admin_navigation["data"].as_array().unwrap().is_empty());
    let operational = json(
        app.clone()
            .oneshot(request(
                "/api/v1/admin/projects?include_archived=true",
                Some(&admin_session.token),
            ))
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(operational["data"].as_array().unwrap().len(), 2);
    assert_eq!(operational["data"][0]["membership_count"], 2);
    assert_eq!(operational["data"][0]["issue_count"], 0);
    assert!(operational["data"][0].get("role").is_none());
    json(
        app.clone()
            .oneshot(request(
                "/api/v1/admin/projects",
                Some(&member_session.token),
            ))
            .await
            .unwrap(),
        StatusCode::FORBIDDEN,
    )
    .await;
    sqlx::query("UPDATE organization_members SET role = 'member' WHERE user_id = ?")
        .bind(&admin)
        .execute(database.pool())
        .await
        .unwrap();
    json(
        app.clone()
            .oneshot(request(
                "/api/v1/admin/projects",
                Some(&admin_session.token),
            ))
            .await
            .unwrap(),
        StatusCode::FORBIDDEN,
    )
    .await;
    sqlx::query("DELETE FROM project_members WHERE project_id = ? AND user_id = ?")
        .bind(&aa.id)
        .bind(&member)
        .execute(database.pool())
        .await
        .unwrap();
    let removed = json(
        app.oneshot(request(
            "/api/v1/projects?include_archived=true",
            Some(&member_session.token),
        ))
        .await
        .unwrap(),
        StatusCode::OK,
    )
    .await;
    assert!(removed["data"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn hostile_transport_and_unknown_or_duplicate_query_fields_are_rejected_without_reflection() {
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "member").await;
    let issued = SessionStore::new(database.pool().clone(), policy())
        .issue(&actor, Utc::now())
        .await
        .unwrap();
    let app = app(&directory, database);
    json(
        app.clone()
            .oneshot(request("/api/v1/projects", None))
            .await
            .unwrap(),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    for (name, value, status) in [
        ("host", "attacker.example.test", StatusCode::FORBIDDEN),
        (
            "origin",
            "https://attacker.example.test",
            StatusCode::FORBIDDEN,
        ),
        (
            "authorization",
            "Bearer test-only-not-accepted",
            StatusCode::UNAUTHORIZED,
        ),
        ("sec-fetch-site", "same-site", StatusCode::FORBIDDEN),
    ] {
        let mut req = request("/api/v1/projects", Some(&issued.token));
        req.headers_mut().insert(
            axum::http::HeaderName::from_bytes(name.as_bytes()).unwrap(),
            HeaderValue::from_str(value).unwrap(),
        );
        let error = json(app.clone().oneshot(req).await.unwrap(), status).await;
        assert!(!error.to_string().contains(value));
    }
    let mut duplicate = request("/api/v1/projects", Some(&issued.token));
    duplicate.headers_mut().append(
        header::COOKIE,
        HeaderValue::from_str(&format!("__Host-puxiri_session={}", issued.token.expose())).unwrap(),
    );
    json(
        app.clone().oneshot(duplicate).await.unwrap(),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    for uri in [
        "/api/v1/projects?actor_user_id=somebody",
        "/api/v1/projects?page_size=1&page_size=2",
        "/api/v1/projects?include_archived=invalid",
        "/api/v1/projects?session_token=not-accepted",
        "/api/v1/auth/session?user_id=somebody",
    ] {
        let error = json(
            app.clone()
                .oneshot(request(uri, Some(&issued.token)))
                .await
                .unwrap(),
            StatusCode::BAD_REQUEST,
        )
        .await;
        assert_eq!(error["code"], "malformed_request");
    }
    for (uri, field) in [
        ("/api/v1/projects?page_size=0", "page_size"),
        ("/api/v1/projects?page_size=101", "page_size"),
        ("/api/v1/projects?cursor=bad", "cursor"),
    ] {
        let error = json(
            app.clone()
                .oneshot(request(uri, Some(&issued.token)))
                .await
                .unwrap(),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
        assert!(error["field_errors"][field].is_string());
    }
}

#[tokio::test]
async fn routes_are_read_only_head_is_empty_and_login_or_signup_stay_closed() {
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "member").await;
    let issued = SessionStore::new(database.pool().clone(), policy())
        .issue(&actor, Utc::now())
        .await
        .unwrap();
    let app = app(&directory, database);
    for method in [Method::PATCH, Method::DELETE, Method::OPTIONS] {
        let mut req = request("/api/v1/projects", Some(&issued.token));
        *req.method_mut() = method;
        let response = app.clone().oneshot(req).await.unwrap();
        assert_eq!(response.headers()[header::ALLOW], "GET, HEAD, POST");
        json(response, StatusCode::METHOD_NOT_ALLOWED).await;
    }
    for path in [
        "/auth/login",
        "/api/v1/auth/login",
        "/api/v1/auth/signup",
        "/setup",
    ] {
        json(
            app.clone()
                .oneshot(request(path, Some(&issued.token)))
                .await
                .unwrap(),
            StatusCode::NOT_FOUND,
        )
        .await;
    }
    let mcp = app
        .clone()
        .oneshot(request("/mcp", Some(&issued.token)))
        .await
        .unwrap();
    assert_eq!(mcp.status(), StatusCode::UNAUTHORIZED);
    let challenge = mcp.headers()[header::WWW_AUTHENTICATE].to_str().unwrap();
    assert!(challenge.contains("resource_metadata="));
    assert!(challenge.contains("scope=\"mcp:read mcp:write\""));
    assert!(!challenge.contains(issued.token.expose()));
    let mut head = request("/api/v1/projects", Some(&issued.token));
    *head.method_mut() = Method::HEAD;
    let head = app.oneshot(head).await.unwrap();
    assert_eq!(head.status(), StatusCode::OK);
    assert_eq!(head.headers()[header::CACHE_CONTROL], "no-store");
    assert!(
        head.into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .is_empty()
    );
}

#[tokio::test]
async fn ban_expiry_storage_failure_and_corrupt_rows_do_not_become_successful_or_anonymous_responses()
 {
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "owner").await;
    let sessions = SessionStore::new(database.pool().clone(), policy());
    let issued = sessions.issue(&actor, Utc::now()).await.unwrap();
    let expired = sessions
        .issue(&actor, Utc::now() - TimeDelta::days(8))
        .await
        .unwrap();
    ProjectStore::new(database.pool().clone())
        .create(&actor, "BAD", "Bad archive", None, Utc::now())
        .await
        .unwrap();
    let app = app(&directory, database.clone());
    json(
        app.clone()
            .oneshot(request("/api/v1/projects", Some(&expired.token)))
            .await
            .unwrap(),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    sqlx::query("UPDATE projects SET archived_at = 'malformed'")
        .execute(database.pool())
        .await
        .unwrap();
    let corrupted = json(
        app.clone()
            .oneshot(request(
                "/api/v1/projects?include_archived=true",
                Some(&issued.token),
            ))
            .await
            .unwrap(),
        StatusCode::INTERNAL_SERVER_ERROR,
    )
    .await;
    assert_eq!(corrupted["code"], "unexpected_error");
    sqlx::query("UPDATE users SET state = 'banned' WHERE id = ?")
        .bind(&actor)
        .execute(database.pool())
        .await
        .unwrap();
    json(
        app.clone()
            .oneshot(request("/api/v1/projects", Some(&issued.token)))
            .await
            .unwrap(),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    database.pool().close().await;
    let error = json(
        app.oneshot(request("/api/v1/projects", Some(&issued.token)))
            .await
            .unwrap(),
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    assert_eq!(error["retryable"], true);
    assert_eq!(error["code"], "storage_unavailable");
    assert!(!error.to_string().contains("SELECT"));
}

fn logout_request(token: &SessionToken, csrf: &str) -> Request<Body> {
    let mut request = request("/api/v1/auth/session", Some(token));
    *request.method_mut() = Method::DELETE;
    request.headers_mut().insert(
        header::ORIGIN,
        HeaderValue::from_static("https://tracker.example.test"),
    );
    request
        .headers_mut()
        .insert("x-csrf-token", HeaderValue::from_str(csrf).unwrap());
    request
}

async fn csrf(app: &Router, token: &SessionToken) -> String {
    json(
        app.clone()
            .oneshot(request("/api/v1/auth/session", Some(token)))
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await["csrf_token"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn revoke_request(uri: &str, token: &SessionToken, csrf: &str) -> Request<Body> {
    let mut request = logout_request(token, csrf);
    *request.uri_mut() = uri.parse().unwrap();
    request
}

#[tokio::test]
async fn browser_envelope_rejections_precede_activity_touch_revocation_and_audit() {
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "member").await;
    let sessions = SessionStore::new(database.pool().clone(), policy());
    let issued = sessions
        .issue(&actor, Utc::now() - TimeDelta::minutes(10))
        .await
        .unwrap();
    let app = app(&directory, database.clone());
    let csrf = csrf(&app, &issued.token).await;
    let before =
        (Utc::now() - TimeDelta::minutes(10)).to_rfc3339_opts(chrono::SecondsFormat::Nanos, true);
    sqlx::query("UPDATE sessions SET last_activity_at = ? WHERE id = ?")
        .bind(&before)
        .bind(&issued.id)
        .execute(database.pool())
        .await
        .unwrap();
    for (scenario, status, code) in [
        ("body", StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large"),
        ("length", StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large"),
        (
            "invalid_length",
            StatusCode::BAD_REQUEST,
            "malformed_request",
        ),
        (
            "duplicate_length",
            StatusCode::BAD_REQUEST,
            "malformed_request",
        ),
        (
            "length_and_transfer",
            StatusCode::BAD_REQUEST,
            "malformed_request",
        ),
        (
            "headers",
            StatusCode::REQUEST_HEADER_FIELDS_TOO_LARGE,
            "headers_too_large",
        ),
        ("uri", StatusCode::URI_TOO_LONG, "uri_too_long"),
    ] {
        let mut req = logout_request(&issued.token, &csrf);
        match scenario {
            "body" => {
                *req.body_mut() = Body::from("test-only payload must not be reflected");
            }
            "length" => {
                req.headers_mut()
                    .insert(header::CONTENT_LENGTH, HeaderValue::from_static("1"));
            }
            "invalid_length" => {
                req.headers_mut()
                    .insert(header::CONTENT_LENGTH, HeaderValue::from_static("bad"));
            }
            "duplicate_length" => {
                req.headers_mut()
                    .append(header::CONTENT_LENGTH, HeaderValue::from_static("0"));
                req.headers_mut()
                    .append(header::CONTENT_LENGTH, HeaderValue::from_static("0"));
            }
            "length_and_transfer" => {
                req.headers_mut()
                    .insert(header::CONTENT_LENGTH, HeaderValue::from_static("0"));
                req.headers_mut().insert(
                    header::TRANSFER_ENCODING,
                    HeaderValue::from_static("chunked"),
                );
            }
            "headers" => {
                req.headers_mut().insert(
                    "x-probe",
                    HeaderValue::from_str(&"h".repeat(16 * 1024)).unwrap(),
                );
            }
            _ => {
                *req.uri_mut() = format!("/api/v1/auth/session?x={}", "q".repeat(2048))
                    .parse()
                    .unwrap();
            }
        }
        let response = app.clone().oneshot(req).await.unwrap();
        assert!(!response.headers().contains_key(header::SET_COOKIE));
        let body = json(response, status).await;
        assert_eq!(body["code"], code);
        let document = http::openapi::browser_document();
        assert_contract_shape(
            &document,
            &document["paths"]["/api/v1/auth/session"]["delete"]["responses"][status.as_str()]["content"]
                ["application/json"]["schema"],
            &body,
        );
        assert!(!body.to_string().contains(issued.token.expose()));
        assert!(!body.to_string().contains("test-only payload"));
    }
    let after: (String, Option<String>) =
        sqlx::query_as("SELECT last_activity_at, revoked_at FROM sessions WHERE id = ?")
            .bind(&issued.id)
            .fetch_one(database.pool())
            .await
            .unwrap();
    assert_eq!(after, (before, None));
    let audits: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_events")
        .fetch_one(database.pool())
        .await
        .unwrap();
    assert_eq!(audits, 0);
    let mut head = request("/api/v1/auth/session", Some(&issued.token));
    *head.method_mut() = Method::HEAD;
    *head.body_mut() = Body::from("x");
    let response = app.clone().oneshot(head).await.unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert!(
        response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .is_empty()
    );
    let mut empty = request("/api/v1/auth/session", Some(&issued.token));
    empty
        .headers_mut()
        .insert(header::CONTENT_LENGTH, HeaderValue::from_static("0"));
    json(app.oneshot(empty).await.unwrap(), StatusCode::OK).await;
}

#[tokio::test]
async fn incomplete_chunked_body_times_out_over_real_http_without_starting_mutation() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "member").await;
    let sessions = SessionStore::new(database.pool().clone(), policy());
    let issued = sessions
        .issue(&actor, Utc::now() - TimeDelta::minutes(10))
        .await
        .unwrap();
    let app = app(&directory, database.clone());
    let csrf = csrf(&app, &issued.token).await;
    let before =
        (Utc::now() - TimeDelta::minutes(10)).to_rfc3339_opts(chrono::SecondsFormat::Nanos, true);
    sqlx::query("UPDATE sessions SET last_activity_at = ? WHERE id = ?")
        .bind(&before)
        .bind(&issued.id)
        .execute(database.pool())
        .await
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    for (suffix, status, code, retryable) in [
        ("", "408", "request_timeout", true),
        ("invalid-chunk\r\n", "400", "malformed_request", false),
    ] {
        let mut connection = tokio::net::TcpStream::connect(address).await.unwrap();
        connection.write_all(format!("DELETE /api/v1/auth/session HTTP/1.1\r\nHost: tracker.example.test\r\nCookie: __Host-puxiri_session={}\r\nOrigin: https://tracker.example.test\r\nx-csrf-token: {csrf}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{suffix}", issued.token.expose()).as_bytes()).await.unwrap();
        let mut response = String::new();
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            connection.read_to_string(&mut response),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(response.starts_with(&format!("HTTP/1.1 {status}")));
        let (_, body) = response.split_once("\r\n\r\n").unwrap();
        let error: Value = serde_json::from_str(body).unwrap();
        assert_eq!(error["code"], code);
        assert_eq!(error["retryable"], retryable);
        assert!(!response.to_ascii_lowercase().contains("set-cookie"));
        let document = http::openapi::browser_document();
        assert_contract_shape(
            &document,
            &document["paths"]["/api/v1/auth/session"]["delete"]["responses"][status]["content"]["application/json"]
                ["schema"],
            &error,
        );
    }
    let after: (String, Option<String>) =
        sqlx::query_as("SELECT last_activity_at, revoked_at FROM sessions WHERE id = ?")
            .bind(&issued.id)
            .fetch_one(database.pool())
            .await
            .unwrap();
    assert_eq!(after, (before, None));
    let audits: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_events")
        .fetch_one(database.pool())
        .await
        .unwrap();
    assert_eq!(audits, 0);
    let health = reqwest::get(format!("http://{address}/health/ready"))
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::OK);
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn browser_session_listing_is_bounded_private_no_store_and_marks_the_current_session() {
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "member").await;
    let stranger = user(&database, "owner").await;
    let store = SessionStore::new(database.pool().clone(), policy());
    let own = store.issue(&actor, Utc::now()).await.unwrap();
    let other = store.issue(&actor, Utc::now()).await.unwrap();
    let foreign = store.issue(&stranger, Utc::now()).await.unwrap();
    let app = app(&directory, database.clone());
    let mut cursor = None;
    let mut ids = Vec::new();
    for _ in 0..2 {
        let uri = match &cursor {
            Some(cursor) => format!("/api/v1/auth/sessions?page_size=1&cursor={cursor}"),
            None => String::from("/api/v1/auth/sessions?page_size=1"),
        };
        let response = app
            .clone()
            .oneshot(request(&uri, Some(&own.token)))
            .await
            .unwrap();
        assert!(!response.headers().contains_key(header::SET_COOKIE));
        let page = json(response, StatusCode::OK).await;
        assert_eq!(page["data"].as_array().unwrap().len(), 1);
        let item = &page["data"][0];
        assert_eq!(item.as_object().unwrap().len(), 5);
        let id = item["id"].as_str().unwrap().to_owned();
        assert_eq!(item["is_current"], id == own.id);
        for field in ["created_at", "last_activity_at", "expires_at"] {
            chrono::DateTime::parse_from_rfc3339(item[field].as_str().unwrap()).unwrap();
        }
        assert!(!page.to_string().contains(own.token.expose()));
        assert!(!page.to_string().contains(&foreign.id));
        ids.push(id);
        cursor = page
            .get("next_cursor")
            .map(|value| value.as_str().unwrap().to_owned());
        assert_eq!(page["has_more"], cursor.is_some());
    }
    assert!(cursor.is_none());
    let mut expected = vec![own.id.clone(), other.id.clone()];
    expected.sort_by(|a, b| b.cmp(a));
    assert_eq!(ids, expected);
    let mut head = request("/api/v1/auth/sessions", Some(&own.token));
    *head.method_mut() = Method::HEAD;
    let head = app.clone().oneshot(head).await.unwrap();
    assert_eq!(head.status(), StatusCode::OK);
    assert_eq!(head.headers()[header::CACHE_CONTROL], "no-store");
    assert!(
        head.into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .is_empty()
    );
    store.revoke(&actor, &other.id, Utc::now()).await.unwrap();
    let page = json(
        app.clone()
            .oneshot(request("/api/v1/auth/sessions", Some(&own.token)))
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(page["data"].as_array().unwrap().len(), 1);
    store.revoke(&actor, &own.id, Utc::now()).await.unwrap();
    json(
        app.oneshot(request("/api/v1/auth/sessions", Some(&own.token)))
            .await
            .unwrap(),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    json(
        http::router(database)
            .oneshot(request("/api/v1/auth/sessions", None))
            .await
            .unwrap(),
        StatusCode::NOT_FOUND,
    )
    .await;
}

#[tokio::test]
async fn session_list_rejects_identity_overrides_invalid_pages_and_hostile_transport() {
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "member").await;
    let store = SessionStore::new(database.pool().clone(), policy());
    let own = store.issue(&actor, Utc::now()).await.unwrap();
    let app = app(&directory, database.clone());
    json(
        app.clone()
            .oneshot(request("/api/v1/auth/sessions", None))
            .await
            .unwrap(),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    for suffix in [
        "user_id=other",
        "include_archived=true",
        "page_size=1&page_size=2",
        "page_size=bad",
        "cursor=a&cursor=b",
    ] {
        json(
            app.clone()
                .oneshot(request(
                    &format!("/api/v1/auth/sessions?{suffix}"),
                    Some(&own.token),
                ))
                .await
                .unwrap(),
            StatusCode::BAD_REQUEST,
        )
        .await;
    }
    for (suffix, field) in [
        ("page_size=0", "page_size"),
        ("page_size=101", "page_size"),
        ("cursor=bad", "cursor"),
        ("cursor=", "cursor"),
    ] {
        let error = json(
            app.clone()
                .oneshot(request(
                    &format!("/api/v1/auth/sessions?{suffix}"),
                    Some(&own.token),
                ))
                .await
                .unwrap(),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
        assert!(error["field_errors"][field].is_string());
    }
    let mut req = request("/api/v1/auth/sessions", Some(&own.token));
    req.headers_mut().insert(
        header::ORIGIN,
        HeaderValue::from_static("https://attacker.example.test"),
    );
    json(
        app.clone().oneshot(req).await.unwrap(),
        StatusCode::FORBIDDEN,
    )
    .await;
    let corrupt = store.issue(&actor, Utc::now()).await.unwrap();
    sqlx::query("UPDATE sessions SET id = 'gggggggg-gggg-gggg-gggg-gggggggggggg' WHERE id = ?")
        .bind(&corrupt.id)
        .execute(database.pool())
        .await
        .unwrap();
    let error = json(
        app.clone()
            .oneshot(request("/api/v1/auth/sessions", Some(&own.token)))
            .await
            .unwrap(),
        StatusCode::INTERNAL_SERVER_ERROR,
    )
    .await;
    assert_eq!(error["code"], "unexpected_error");
    assert!(!error.to_string().contains("gggggggg"));
    database.pool().close().await;
    let error = json(
        app.oneshot(request("/api/v1/auth/sessions", Some(&own.token)))
            .await
            .unwrap(),
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    assert_eq!(error["code"], "storage_unavailable");
}

#[tokio::test]
async fn selected_session_revocation_scopes_ownership_and_clears_only_the_current_cookie() {
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "member").await;
    let stranger = user(&database, "owner").await;
    let sessions = SessionStore::new(database.pool().clone(), policy());
    let own = sessions.issue(&actor, Utc::now()).await.unwrap();
    let other = sessions.issue(&actor, Utc::now()).await.unwrap();
    let foreign = sessions.issue(&stranger, Utc::now()).await.unwrap();
    let app = app(&directory, database.clone());
    let csrf = csrf(&app, &own.token).await;
    for id in [&foreign.id, &Uuid::now_v7().to_string()] {
        let response = app
            .clone()
            .oneshot(revoke_request(
                &format!("/api/v1/auth/sessions/{id}"),
                &own.token,
                &csrf,
            ))
            .await
            .unwrap();
        assert!(!response.headers().contains_key(header::SET_COOKIE));
        assert_eq!(
            json(response, StatusCode::NOT_FOUND).await["code"],
            "not_found"
        );
    }
    let uri = format!("/api/v1/auth/sessions/{}", other.id);
    let response = app
        .clone()
        .oneshot(revoke_request(&uri, &own.token, &csrf))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert!(!response.headers().contains_key(header::SET_COOKIE));
    assert!(
        sessions
            .validate(&other.token, Utc::now())
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        sessions
            .validate(&own.token, Utc::now())
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        sessions
            .validate(&foreign.token, Utc::now())
            .await
            .unwrap()
            .is_some()
    );
    json(
        app.clone()
            .oneshot(revoke_request(&uri, &own.token, &csrf))
            .await
            .unwrap(),
        StatusCode::NOT_FOUND,
    )
    .await;
    let response = app
        .oneshot(revoke_request(
            &format!("/api/v1/auth/sessions/{}", own.id),
            &own.token,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(
        response.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Max-Age=0")
    );
    let audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_events WHERE event_kind = 'auth.session.revoked'",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(audits, 2);
}

#[tokio::test]
async fn session_revocation_routes_reject_hostile_queries_csrf_ids_and_methods() {
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "member").await;
    let sessions = SessionStore::new(database.pool().clone(), policy());
    let own = sessions.issue(&actor, Utc::now()).await.unwrap();
    let other = sessions.issue(&actor, Utc::now()).await.unwrap();
    let app = app(&directory, database.clone());
    let csrf = csrf(&app, &own.token).await;
    let uri = format!("/api/v1/auth/sessions/{}", other.id);
    for path in ["/api/v1/auth/sessions", uri.as_str()] {
        let mut req = revoke_request(path, &own.token, &csrf);
        req.headers_mut().remove("x-csrf-token");
        json(
            app.clone().oneshot(req).await.unwrap(),
            StatusCode::FORBIDDEN,
        )
        .await;
        let mut req = revoke_request(path, &own.token, &csrf);
        req.headers_mut().remove(header::ORIGIN);
        json(
            app.clone().oneshot(req).await.unwrap(),
            StatusCode::FORBIDDEN,
        )
        .await;
        json(
            app.clone()
                .oneshot(revoke_request(
                    &format!("{path}?user_id={actor}"),
                    &own.token,
                    &csrf,
                ))
                .await
                .unwrap(),
            StatusCode::BAD_REQUEST,
        )
        .await;
        let methods = if path == "/api/v1/auth/sessions" {
            vec![Method::POST, Method::PATCH, Method::OPTIONS]
        } else {
            vec![Method::GET, Method::HEAD, Method::POST]
        };
        for method in methods {
            let mut req = request(path, Some(&own.token));
            *req.method_mut() = method.clone();
            let response = app.clone().oneshot(req).await.unwrap();
            assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
            assert_eq!(
                response.headers()[header::ALLOW],
                if path == "/api/v1/auth/sessions" {
                    "GET, HEAD, DELETE"
                } else {
                    "DELETE"
                }
            );
        }
    }
    for id in ["bad", "%FF", "00000000000000000000000000000000"] {
        let error = json(
            app.clone()
                .oneshot(revoke_request(
                    &format!("/api/v1/auth/sessions/{id}"),
                    &own.token,
                    &csrf,
                ))
                .await
                .unwrap(),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
        assert!(error["field_errors"]["session_id"].is_string());
    }
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE revoked_at IS NOT NULL")
            .fetch_one(database.pool())
            .await
            .unwrap();
    assert_eq!(count, 0);
    let audits: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_events")
        .fetch_one(database.pool())
        .await
        .unwrap();
    assert_eq!(audits, 0);
}

#[tokio::test]
async fn individual_and_global_session_revocation_roll_back_with_their_audits() {
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "member").await;
    let sessions = SessionStore::new(database.pool().clone(), policy());
    let own = sessions.issue(&actor, Utc::now()).await.unwrap();
    let other = sessions.issue(&actor, Utc::now()).await.unwrap();
    let app = app(&directory, database.clone());
    let csrf = csrf(&app, &own.token).await;
    sqlx::query("CREATE TRIGGER reject_session_audit BEFORE INSERT ON audit_events BEGIN SELECT RAISE(ABORT, 'test audit unavailable'); END")
        .execute(database.pool()).await.unwrap();
    for uri in [
        format!("/api/v1/auth/sessions/{}", other.id),
        String::from("/api/v1/auth/sessions"),
    ] {
        let response = app
            .clone()
            .oneshot(revoke_request(&uri, &own.token, &csrf))
            .await
            .unwrap();
        assert!(!response.headers().contains_key(header::SET_COOKIE));
        assert_eq!(
            json(response, StatusCode::SERVICE_UNAVAILABLE).await["code"],
            "storage_unavailable"
        );
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE revoked_at IS NOT NULL")
                .fetch_one(database.pool())
                .await
                .unwrap();
        assert_eq!(count, 0);
    }
    sqlx::query("DROP TRIGGER reject_session_audit")
        .execute(database.pool())
        .await
        .unwrap();
    let response = app
        .oneshot(revoke_request("/api/v1/auth/sessions", &own.token, &csrf))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(response.headers().contains_key(header::SET_COOKIE));
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE revoked_at IS NOT NULL")
            .fetch_one(database.pool())
            .await
            .unwrap();
    assert_eq!(count, 2);
}

#[tokio::test]
async fn concurrent_global_logout_has_one_winner_and_preserves_other_users() {
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "member").await;
    let stranger = user(&database, "member").await;
    let sessions = SessionStore::new(database.pool().clone(), policy());
    let own = sessions.issue(&actor, Utc::now()).await.unwrap();
    let other = sessions.issue(&actor, Utc::now()).await.unwrap();
    let foreign = sessions.issue(&stranger, Utc::now()).await.unwrap();
    let app = app(&directory, database.clone());
    let csrf = csrf(&app, &own.token).await;
    let (a, b) = tokio::join!(
        app.clone()
            .oneshot(revoke_request("/api/v1/auth/sessions", &own.token, &csrf)),
        app.clone()
            .oneshot(revoke_request("/api/v1/auth/sessions", &own.token, &csrf)),
    );
    let mut statuses = vec![a.unwrap().status(), b.unwrap().status()];
    statuses.sort();
    assert_eq!(
        statuses,
        vec![StatusCode::NO_CONTENT, StatusCode::UNAUTHORIZED]
    );
    assert!(
        sessions
            .validate(&own.token, Utc::now())
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        sessions
            .validate(&other.token, Utc::now())
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        sessions
            .validate(&foreign.token, Utc::now())
            .await
            .unwrap()
            .is_some()
    );
    let audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_events WHERE event_kind = 'auth.sessions.revoked'",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(audits, 1);
}

#[tokio::test]
async fn concurrent_selected_revocation_audits_once_and_default_router_keeps_routes_closed() {
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "member").await;
    let sessions = SessionStore::new(database.pool().clone(), policy());
    let own = sessions.issue(&actor, Utc::now()).await.unwrap();
    let target = sessions.issue(&actor, Utc::now()).await.unwrap();
    let app = app(&directory, database.clone());
    let csrf = csrf(&app, &own.token).await;
    let uri = format!("/api/v1/auth/sessions/{}", target.id);
    for path in [uri.as_str(), "/api/v1/auth/sessions"] {
        json(
            http::router(database.clone())
                .oneshot(revoke_request(path, &own.token, &csrf))
                .await
                .unwrap(),
            StatusCode::NOT_FOUND,
        )
        .await;
    }
    let (a, b) = tokio::join!(
        app.clone().oneshot(revoke_request(&uri, &own.token, &csrf)),
        app.clone().oneshot(revoke_request(&uri, &own.token, &csrf)),
    );
    let a = a.unwrap();
    let b = b.unwrap();
    assert!(!a.headers().contains_key(header::SET_COOKIE));
    assert!(!b.headers().contains_key(header::SET_COOKIE));
    let mut statuses = vec![a.status(), b.status()];
    statuses.sort();
    assert_eq!(
        statuses,
        vec![StatusCode::NO_CONTENT, StatusCode::NOT_FOUND]
    );
    let audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_events WHERE event_kind = 'auth.session.revoked'",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(audits, 1);
    assert!(
        sessions
            .validate(&own.token, Utc::now())
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn session_bound_revocation_revalidates_accounts_and_deadlines_without_http_precheck() {
    use puxiri::auth::session::SessionRevocationOutcome;
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "member").await;
    let sessions = SessionStore::new(database.pool().clone(), policy());
    let now = Utc::now();
    let own = sessions.issue(&actor, now).await.unwrap();
    let target = sessions.issue(&actor, now).await.unwrap();
    for instant in [
        now - TimeDelta::seconds(1),
        now + TimeDelta::hours(24),
        now + TimeDelta::days(7),
    ] {
        assert!(matches!(
            sessions
                .revoke_owned(&own.token, &target.id, instant)
                .await
                .unwrap(),
            SessionRevocationOutcome::Unauthenticated
        ));
        assert!(
            !sessions
                .revoke_all_owned(&own.token, instant)
                .await
                .unwrap()
        );
    }
    sqlx::query("UPDATE users SET state = 'banned' WHERE id = ?")
        .bind(&actor)
        .execute(database.pool())
        .await
        .unwrap();
    assert!(matches!(
        sessions
            .revoke_owned(&own.token, &target.id, now)
            .await
            .unwrap(),
        SessionRevocationOutcome::Unauthenticated
    ));
    assert!(!sessions.revoke_all_owned(&own.token, now).await.unwrap());
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE revoked_at IS NOT NULL")
            .fetch_one(database.pool())
            .await
            .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn logout_requires_same_origin_and_the_exact_bearers_csrf_without_side_effects() {
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "member").await;
    let sessions = SessionStore::new(database.pool().clone(), policy());
    let issued = sessions.issue(&actor, Utc::now()).await.unwrap();
    let other = sessions.issue(&actor, Utc::now()).await.unwrap();
    let app = app(&directory, database.clone());
    let own_csrf = csrf(&app, &issued.token).await;
    let other_csrf = csrf(&app, &other.token).await;
    let before: String = sqlx::query_scalar("SELECT last_activity_at FROM sessions WHERE id = ?")
        .bind(&issued.id)
        .fetch_one(database.pool())
        .await
        .unwrap();
    for scenario in [
        "missing_origin",
        "foreign_origin",
        "missing_csrf",
        "other_session_csrf",
        "duplicate_csrf",
    ] {
        let mut req = logout_request(&issued.token, &own_csrf);
        match scenario {
            "missing_origin" => {
                req.headers_mut().remove(header::ORIGIN);
            }
            "foreign_origin" => {
                req.headers_mut().insert(
                    header::ORIGIN,
                    HeaderValue::from_static("https://attacker.example.test"),
                );
            }
            "missing_csrf" => {
                req.headers_mut().remove("x-csrf-token");
            }
            "other_session_csrf" => {
                req.headers_mut()
                    .insert("x-csrf-token", HeaderValue::from_str(&other_csrf).unwrap());
            }
            _ => {
                req.headers_mut()
                    .append("x-csrf-token", HeaderValue::from_str(&own_csrf).unwrap());
            }
        }
        let response = app.clone().oneshot(req).await.unwrap();
        assert!(!response.headers().contains_key(header::SET_COOKIE));
        json(response, StatusCode::FORBIDDEN).await;
    }
    let after: (String, Option<String>) =
        sqlx::query_as("SELECT last_activity_at, revoked_at FROM sessions WHERE id = ?")
            .bind(&issued.id)
            .fetch_one(database.pool())
            .await
            .unwrap();
    assert_eq!(after, (before, None));
    let audits: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_events")
        .fetch_one(database.pool())
        .await
        .unwrap();
    assert_eq!(audits, 0);
}

#[tokio::test]
async fn logout_clears_cookie_after_commit_and_revokes_only_its_own_exact_session() {
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "member").await;
    let stranger = user(&database, "member").await;
    let sessions = SessionStore::new(database.pool().clone(), policy());
    let issued = sessions.issue(&actor, Utc::now()).await.unwrap();
    let same_user_other_session = sessions.issue(&actor, Utc::now()).await.unwrap();
    let stranger_session = sessions.issue(&stranger, Utc::now()).await.unwrap();
    let app = app(&directory, database.clone());
    let csrf = csrf(&app, &issued.token).await;
    let mut overridden = logout_request(&issued.token, &csrf);
    *overridden.uri_mut() = format!("/api/v1/auth/session?session_id={}", stranger_session.id)
        .parse()
        .unwrap();
    json(
        app.clone().oneshot(overridden).await.unwrap(),
        StatusCode::BAD_REQUEST,
    )
    .await;
    let response = app
        .clone()
        .oneshot(logout_request(&issued.token, &csrf))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        response.headers()[header::SET_COOKIE],
        "__Host-puxiri_session=; Path=/; Max-Age=0; Secure; HttpOnly; SameSite=Lax"
    );
    assert!(
        response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .is_empty()
    );
    assert!(
        sessions
            .validate(&issued.token, Utc::now())
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        sessions
            .validate(&same_user_other_session.token, Utc::now())
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        sessions
            .validate(&stranger_session.token, Utc::now())
            .await
            .unwrap()
            .is_some()
    );
    let audit: (String, String) = sqlx::query_as("SELECT actor_user_id, target_id FROM audit_events WHERE event_kind = 'auth.session.revoked'")
        .fetch_one(database.pool()).await.unwrap();
    assert_eq!(audit, (actor, issued.id));
    json(
        app.oneshot(logout_request(&issued.token, &csrf))
            .await
            .unwrap(),
        StatusCode::UNAUTHORIZED,
    )
    .await;
}

#[tokio::test]
async fn logout_audit_failure_preserves_session_and_cookie_then_concurrent_retry_revokes_once() {
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "member").await;
    let sessions = SessionStore::new(database.pool().clone(), policy());
    let issued = sessions.issue(&actor, Utc::now()).await.unwrap();
    let app = app(&directory, database.clone());
    let csrf = csrf(&app, &issued.token).await;
    sqlx::query("CREATE TRIGGER reject_logout_audit BEFORE INSERT ON audit_events WHEN NEW.event_kind = 'auth.session.revoked' BEGIN SELECT RAISE(ABORT, 'forced audit failure'); END")
        .execute(database.pool()).await.unwrap();
    let response = app
        .clone()
        .oneshot(logout_request(&issued.token, &csrf))
        .await
        .unwrap();
    assert!(!response.headers().contains_key(header::SET_COOKIE));
    let error = json(response, StatusCode::SERVICE_UNAVAILABLE).await;
    assert_eq!(error["retryable"], true);
    assert!(
        sessions
            .validate(&issued.token, Utc::now())
            .await
            .unwrap()
            .is_some()
    );
    let audits: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_events")
        .fetch_one(database.pool())
        .await
        .unwrap();
    assert_eq!(audits, 0);
    sqlx::query("DROP TRIGGER reject_logout_audit")
        .execute(database.pool())
        .await
        .unwrap();
    let (first, second) = tokio::join!(
        app.clone().oneshot(logout_request(&issued.token, &csrf)),
        app.clone().oneshot(logout_request(&issued.token, &csrf)),
    );
    let statuses = [first.unwrap().status(), second.unwrap().status()];
    assert!(statuses.contains(&StatusCode::NO_CONTENT));
    assert!(statuses.contains(&StatusCode::UNAUTHORIZED));
    let audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_events WHERE event_kind = 'auth.session.revoked'",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(audits, 1);
}

#[tokio::test]
async fn token_based_revocation_revalidates_account_and_deadline_before_writing() {
    let directory = TempDir::new().unwrap();
    let database = database(&directory).await;
    let actor = user(&database, "member").await;
    let sessions = SessionStore::new(database.pool().clone(), policy());
    let now = Utc::now();
    let issued = sessions.issue(&actor, now).await.unwrap();
    assert!(
        !sessions
            .revoke_current(&issued.token, now - TimeDelta::nanoseconds(1))
            .await
            .unwrap()
    );
    assert!(
        !sessions
            .revoke_current(&issued.token, now + TimeDelta::hours(24))
            .await
            .unwrap()
    );
    sqlx::query("UPDATE users SET state = 'banned' WHERE id = ?")
        .bind(&actor)
        .execute(database.pool())
        .await
        .unwrap();
    assert!(!sessions.revoke_current(&issued.token, now).await.unwrap());
    let revoked: Option<String> =
        sqlx::query_scalar("SELECT revoked_at FROM sessions WHERE id = ?")
            .bind(&issued.id)
            .fetch_one(database.pool())
            .await
            .unwrap();
    assert!(revoked.is_none());
    let audits: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_events")
        .fetch_one(database.pool())
        .await
        .unwrap();
    assert_eq!(audits, 0);
}
