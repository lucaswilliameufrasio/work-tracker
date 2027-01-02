use std::collections::BTreeSet;

use puxiri::http::openapi::browser_document;
use serde_json::Value;

fn check_references(root: &Value, value: &Value) {
    match value {
        Value::Object(fields) => {
            if let Some(reference) = fields.get("$ref") {
                let reference = reference.as_str().unwrap();
                assert!(reference.starts_with("#/components/"));
                assert!(
                    root.pointer(&reference[1..]).is_some(),
                    "unresolved: {reference}"
                );
            }
            for child in fields.values() {
                check_references(root, child);
            }
        }
        Value::Array(items) => {
            for child in items {
                check_references(root, child);
            }
        }
        _ => {}
    }
}

#[test]
fn generated_contract_has_unique_operations_resolved_refs_and_only_implemented_routes() {
    let document = browser_document();
    assert_eq!(document["openapi"], "3.1.0");
    let description = document["info"]["description"].as_str().unwrap();
    assert!(
        description.contains(
            "at most the configured number of in-flight requests per router instance (default eight, configurable from 1 to 64)"
        ),
        "the admission limit in the contract must describe the configuration, not a fixed eight"
    );
    assert_eq!(
        document["components"]["securitySchemes"]["browserSession"]["in"],
        "cookie"
    );
    assert_eq!(
        document["components"]["securitySchemes"]["browserSession"]["name"],
        "__Host-puxiri_session"
    );
    check_references(&document, &document);
    let expected = BTreeSet::from([
        ("/api/v1/invitations/cancel", "post"),
        ("/api/v1/invitations", "head"),
        ("/api/v1/invitations", "get"),
        ("/api/v1/invitations/waiting", "get"),
        ("/api/v1/invitations/waiting", "head"),
        ("/api/v1/me/activity-email", "get"),
        ("/api/v1/me/activity-email", "head"),
        ("/api/v1/me/activity-email", "put"),
        ("/api/v1/admin/activity-email", "get"),
        ("/api/v1/admin/activity-email", "head"),
        ("/api/v1/admin/activity-email", "put"),
        ("/api/v1/me/notifications", "head"),
        ("/api/v1/me/notifications", "get"),
        ("/api/v1/me/notifications/read", "put"),
        ("/api/v1/projects/{project_id}/board/events", "get"),
        ("/api/v1/projects/{project_id}/board/events", "head"),
        ("/api/v1/issues/search", "get"),
        ("/api/v1/issues/search", "head"),
        ("/api/v1/projects/{project_id}/statuses/{record_id}", "put"),
        (
            "/api/v1/projects/{project_id}/statuses/{record_id}/impact",
            "get",
        ),
        (
            "/api/v1/projects/{project_id}/statuses/{record_id}/impact",
            "head",
        ),
        (
            "/api/v1/projects/{project_id}/issue-types/{record_id}",
            "put",
        ),
        ("/api/v1/projects/{project_id}/trash", "get"),
        ("/api/v1/projects/{project_id}/trash", "head"),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/trash",
            "put",
        ),
        ("/api/v1/projects/{project_id}/fields", "get"),
        ("/api/v1/projects/{project_id}/fields", "head"),
        ("/api/v1/projects/{project_id}/fields/{field_id}", "put"),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/fields",
            "get",
        ),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/fields",
            "head",
        ),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/fields",
            "put",
        ),
        ("/api/v1/projects/{project_id}/views", "get"),
        ("/api/v1/projects/{project_id}/views", "head"),
        ("/api/v1/projects/{project_id}/views/{view_id}", "put"),
        (
            "/api/v1/projects/{project_id}/views/{view_id}/selection",
            "put",
        ),
        (
            "/api/v1/projects/{project_id}/views/{view_id}/removal",
            "put",
        ),
        ("/api/v1/projects/{project_id}/labels", "get"),
        ("/api/v1/projects/{project_id}/labels", "head"),
        ("/api/v1/projects/{project_id}/labels/{label_id}", "put"),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/labels",
            "get",
        ),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/labels",
            "head",
        ),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/labels/{label_id}",
            "put",
        ),
        ("/api/v1/auth/session", "get"),
        ("/api/v1/auth/session", "head"),
        ("/api/v1/auth/session", "delete"),
        ("/api/v1/auth/sessions", "get"),
        ("/api/v1/auth/sessions", "head"),
        ("/api/v1/auth/sessions", "delete"),
        ("/api/v1/auth/sessions/{session_id}", "delete"),
        ("/api/v1/setup/status", "get"),
        ("/api/v1/setup/status", "head"),
        ("/api/v1/setup/puxiri", "post"),
        ("/api/v1/setup/puxiri/authenticator", "post"),
        ("/api/v1/setup/muira", "post"),
        ("/api/v1/auth/muira/login", "post"),
        ("/api/v1/auth/muira/callback", "get"),
        ("/api/v1/auth/puxiri/login", "post"),
        ("/api/v1/auth/puxiri/register", "post"),
        ("/api/v1/auth/puxiri/signup", "post"),
        ("/api/v1/auth/puxiri/signup/request", "post"),
        ("/api/v1/auth/puxiri/reset", "post"),
        ("/api/v1/auth/email/confirm", "post"),
        ("/api/v1/auth/puxiri/reset/request", "post"),
        ("/api/v1/invitations", "post"),
        ("/api/v1/mail/sender", "get"),
        ("/api/v1/mail/sender", "head"),
        ("/api/v1/mail/sender", "put"),
        ("/api/v1/mcp/grant", "get"),
        ("/api/v1/mcp/grant", "head"),
        ("/api/v1/mcp/grant", "put"),
        ("/api/v1/mcp/grant", "delete"),
        ("/api/v1/me/issues", "get"),
        ("/api/v1/me/issues", "head"),
        ("/api/v1/projects", "get"),
        ("/api/v1/projects", "head"),
        ("/api/v1/projects", "post"),
        ("/api/v1/projects/{project_id}/members", "get"),
        ("/api/v1/projects/{project_id}/members", "head"),
        ("/api/v1/projects/{project_id}/members/{user_id}", "get"),
        ("/api/v1/projects/{project_id}/members/{user_id}", "head"),
        ("/api/v1/projects/{project_id}/capabilities", "get"),
        ("/api/v1/projects/{project_id}/capabilities", "head"),
        ("/api/v1/projects/{project_id}/board", "get"),
        ("/api/v1/projects/{project_id}/board", "head"),
        ("/api/v1/projects/{project_id}/board/{status_id}", "get"),
        ("/api/v1/projects/{project_id}/board/{status_id}", "head"),
        ("/api/v1/projects/{project_id}/issues", "get"),
        ("/api/v1/projects/{project_id}/issues", "head"),
        ("/api/v1/projects/{project_id}/issues", "post"),
        ("/api/v1/projects/{project_id}/issues/search", "get"),
        ("/api/v1/projects/{project_id}/issues/search", "head"),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/text",
            "put",
        ),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/priority",
            "put",
        ),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/due-date",
            "put",
        ),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/assignee",
            "put",
        ),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/move",
            "post",
        ),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/comments",
            "get",
        ),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/comments",
            "head",
        ),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/comments",
            "post",
        ),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/comments/{comment_id}",
            "put",
        ),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/comments/{comment_id}",
            "delete",
        ),
        ("/api/v1/projects/{project_id}/statuses", "get"),
        ("/api/v1/projects/{project_id}/statuses", "head"),
        ("/api/v1/projects/{project_id}/issue-types", "get"),
        ("/api/v1/projects/{project_id}/issue-types", "head"),
        ("/api/v1/projects/{project_id}/statuses/{record_id}", "get"),
        ("/api/v1/projects/{project_id}/statuses/{record_id}", "head"),
        (
            "/api/v1/projects/{project_id}/issue-types/{record_id}",
            "get",
        ),
        (
            "/api/v1/projects/{project_id}/issue-types/{record_id}",
            "head",
        ),
        ("/api/v1/projects/{project_id}/issues/{issue_number}", "get"),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}",
            "head",
        ),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/history",
            "get",
        ),
        (
            "/api/v1/projects/{project_id}/issues/{issue_number}/history",
            "head",
        ),
        ("/api/v1/admin/projects", "get"),
        ("/api/v1/admin/projects", "head"),
        ("/api/v1/admin/overview", "get"),
        ("/api/v1/admin/registration/domain", "post"),
        ("/api/v1/admin/registration/mode", "post"),
        ("/api/v1/admin/captcha/disable", "post"),
        ("/api/v1/admin/captcha/activate", "post"),
        ("/api/v1/admin/captcha/draft", "post"),
        ("/api/v1/admin/captcha/test", "post"),
        ("/api/v1/admin/captcha/rollback", "post"),
        ("/api/v1/admin/overview", "head"),
        ("/api/v1/admin/people", "get"),
        ("/api/v1/admin/people", "head"),
        ("/api/v1/admin/people/{person_id}/ban", "post"),
        ("/api/v1/admin/people/{person_id}/unban", "post"),
        ("/api/v1/admin/catalog", "get"),
        ("/api/v1/admin/catalog", "head"),
        ("/api/v1/admin/audit", "get"),
        ("/api/v1/admin/audit", "head"),
        ("/api/v1/admin/replication/capture", "post"),
        ("/api/v1/admin/replication/restore", "post"),
        ("/api/v1/admin/replication/remote/restore", "post"),
        ("/api/v1/admin/replication/remote/check", "post"),
        ("/api/v1/admin/replication/remote/generations", "get"),
        ("/api/v1/admin/replication/remote/generations", "head"),
    ]);
    let mut actual = BTreeSet::new();
    let mut operation_ids = BTreeSet::new();
    for (path, operations) in document["paths"].as_object().unwrap() {
        for (method, operation) in operations.as_object().unwrap() {
            actual.insert((path.as_str(), method.as_str()));
            assert!(operation_ids.insert(operation["operationId"].as_str().unwrap()));
            assert_eq!(
                operation.get("requestBody").is_some(),
                method == "post" || method == "put"
            );
            if method == "post" {
                let is_create = operation["operationId"] == "createProjectIssue"
                    || operation["operationId"] == "createProject"
                    || operation["operationId"] == "createIssueComment"
                    || operation["operationId"] == "createInvitation";
                assert_eq!(operation["responses"].get("201").is_some(), is_create);
                assert_eq!(operation["responses"].get("200").is_some(), !is_create);
                for status in ["409", "415", "422", "503"] {
                    assert!(operation["responses"].get(status).is_some());
                }
            }
            assert_eq!(
                operation["responses"].get("429").is_some(),
                matches!(
                    path.as_str(),
                    "/api/v1/auth/puxiri/login" | "/api/v1/setup/puxiri"
                ) && method == "post",
                "unexpected login rate-limit contract for {method} {path}"
            );
            if method == "delete" {
                assert!(operation["responses"].get("200").is_none());
                assert!(operation["responses"]["204"].get("content").is_none());
                let parameters = operation["parameters"].as_array().unwrap();
                for name in ["Origin", "x-csrf-token"] {
                    assert!(parameters.iter().any(
                        |parameter| parameter["name"] == name && parameter["required"] == true
                    ));
                }
            }
            if method == "head" {
                for response in operation["responses"].as_object().unwrap().values() {
                    assert!(response.get("content").is_none());
                }
            }
        }
    }
    assert_eq!(actual, expected);
    let setup = &document["paths"]["/api/v1/setup/puxiri"]["post"];
    let setup_body = &setup["requestBody"]["content"]["application/json"]["schema"];
    for field in ["enrollment", "totp"] {
        assert!(
            setup_body["required"]
                .as_array()
                .unwrap()
                .contains(&serde_json::json!(field))
        );
    }
    assert_eq!(
        setup["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/SetupSession"
    );
    let start = &document["paths"]["/api/v1/setup/puxiri/authenticator"]["post"];
    assert_eq!(start["security"], serde_json::json!([]));
    assert_eq!(
        start["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/SetupAuthenticator"
    );
    let search = &document["paths"]["/api/v1/projects/{project_id}/issues/search"]["get"];
    let search_parameters = search["parameters"].as_array().unwrap();
    let query_parameter = search_parameters
        .iter()
        .find(|parameter| parameter["name"] == "q")
        .unwrap();
    assert_eq!(query_parameter["required"], false);
    let priority_parameter = search_parameters
        .iter()
        .find(|parameter| parameter["name"] == "priority")
        .unwrap();
    assert_eq!(priority_parameter["required"], false);
    assert_eq!(
        priority_parameter["schema"]["enum"],
        serde_json::json!(["none", "low", "medium", "high", "urgent"])
    );
    let due_date_parameter = search_parameters
        .iter()
        .find(|parameter| parameter["name"] == "due_date")
        .unwrap();
    assert_eq!(due_date_parameter["required"], false);
    assert_eq!(due_date_parameter["schema"]["oneOf"][0]["format"], "date");
    let issue_type_parameter = search_parameters
        .iter()
        .find(|parameter| parameter["name"] == "issue_type_id")
        .unwrap();
    assert_eq!(issue_type_parameter["required"], false);
    assert_eq!(issue_type_parameter["schema"]["format"], "uuid");
    let status_parameter = search_parameters
        .iter()
        .find(|parameter| parameter["name"] == "status_id")
        .unwrap();
    assert_eq!(status_parameter["required"], false);
    assert_eq!(status_parameter["schema"]["format"], "uuid");
    let assignee_parameter = search_parameters
        .iter()
        .find(|parameter| parameter["name"] == "assignee_user_id")
        .unwrap();
    assert_eq!(assignee_parameter["required"], false);
    assert_eq!(assignee_parameter["schema"]["oneOf"][0]["format"], "uuid");
    assert_eq!(
        assignee_parameter["schema"]["oneOf"][1]["enum"][0],
        "unassigned"
    );
    assert!(
        search["description"]
            .as_str()
            .unwrap()
            .contains("at least one is required")
    );
    let due_date =
        &document["paths"]["/api/v1/projects/{project_id}/issues/{issue_number}/due-date"]["put"];
    assert_eq!(due_date["operationId"], "setProjectIssueDueDate");
    assert_eq!(
        due_date["requestBody"]["content"]["application/json"]["schema"]["required"],
        serde_json::json!(["expected_version", "due_date"])
    );
    assert_eq!(
        document["components"]["schemas"]["IssueDueDateReceipt"]["required"],
        serde_json::json!([
            "id",
            "project_id",
            "issue_number",
            "issue_key",
            "due_date",
            "result_version",
            "changed"
        ])
    );
    assert_eq!(
        document["paths"]["/api/v1/projects/{project_id}/members"]["get"]["operationId"],
        "listProjectMembers"
    );
    assert_eq!(
        document["components"]["schemas"]["ProjectMember"]["required"],
        serde_json::json!(["user_id", "display_name", "role", "can_be_assigned"])
    );
    let assignee =
        &document["paths"]["/api/v1/projects/{project_id}/issues/{issue_number}/assignee"]["put"];
    assert_eq!(assignee["operationId"], "setProjectIssueAssignee");
    assert_eq!(
        assignee["requestBody"]["content"]["application/json"]["schema"]["required"],
        serde_json::json!(["expected_version", "assignee_user_id"])
    );
    assert_eq!(
        document["components"]["schemas"]["IssueAssigneeReceipt"]["required"],
        serde_json::json!([
            "id",
            "project_id",
            "issue_number",
            "issue_key",
            "assignee_user_id",
            "result_version",
            "changed"
        ])
    );
    assert!(
        document["components"]["schemas"]["Issue"]["required"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("is_overdue"))
    );
    let assigned = &document["paths"]["/api/v1/me/issues"]["get"]["responses"]["200"]["content"]["application/json"]
        ["schema"]["$ref"];
    assert_eq!(assigned, "#/components/schemas/AssignedIssuePage");
    let assigned_page = &document["components"]["schemas"]["AssignedIssuePage"];
    assert_eq!(
        assigned_page["required"],
        serde_json::json!(["data", "has_more", "today"])
    );
    assert_eq!(assigned_page["properties"]["today"]["format"], "date");
    assert_eq!(
        assigned_page["properties"]["data"]["items"]["$ref"],
        "#/components/schemas/Issue"
    );
    // Shared list routes keep the generic page without the extra field.
    assert!(
        document["components"]["schemas"]["IssuePage"]["properties"]
            .get("today")
            .is_none()
    );
    let round_trip: Value =
        serde_json::from_str(&serde_json::to_string_pretty(&document).unwrap()).unwrap();
    assert_eq!(round_trip, document);
}
