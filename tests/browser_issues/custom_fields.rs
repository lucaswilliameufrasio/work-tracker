use super::views::write;
use super::*;
use serde_json::json;

#[tokio::test]
async fn required_activation_checks_open_issues_and_updates_keep_private_text_out_of_history() {
    let f = Fixture::new().await;
    let issue = f.create("Needs field").await;
    let project = format!("/api/v1/projects/{}", f.project);
    let id = Uuid::now_v7().to_string();
    let definition = format!("{project}/fields/{id}");
    let path = format!("{project}/issues/1/fields");
    let mut input = json!({"name":"Notes","kind":"text","required":true,"visible_on_card":true,"archived":false,"expected_version":"0","options":[]});
    assert_eq!(
        write(&f, &f.token.token, &definition, input.clone())
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    input["required"] = false.into();
    assert_eq!(
        write(&f, &f.token.token, &definition, input.clone())
            .await
            .0,
        StatusCode::OK
    );
    let edit = json!({"expected_version":"1","values":{&id:"private note"}});
    assert_eq!(
        write(&f, &f.token.token, &path, edit.clone()).await.0,
        StatusCode::OK
    );
    assert_eq!(
        write(&f, &f.token.token, &path, edit).await.0,
        StatusCode::CONFLICT
    );
    input["required"] = true.into();
    input["expected_version"] = "1".into();
    assert_eq!(
        write(&f, &f.token.token, &definition, input).await.0,
        StatusCode::OK
    );
    assert_eq!(
        write(
            &f,
            &f.token.token,
            &path,
            json!({"expected_version":"2","values":{&id:null}})
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let values = super::json(f.get(&path, Some(&f.token.token)).await, StatusCode::OK).await;
    assert_eq!(values["version"], "2");
    assert_eq!(values["values"][&id], "private note");
    let history: Vec<(Option<String>, Option<String>)> =
        sqlx::query_as("SELECT before_json,after_json FROM custom_field_history WHERE issue_id=?")
            .bind(&issue)
            .fetch_all(f.db.pool())
            .await
            .unwrap();
    assert_eq!(history, vec![(None, None)]);
    let status: String = sqlx::query_scalar("SELECT status_id FROM issues WHERE id=?")
        .bind(&issue)
        .fetch_one(f.db.pool())
        .await
        .unwrap();
    let board = super::json(
        f.get(&format!("{project}/board/{status}"), Some(&f.token.token))
            .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        board["data"][0]["custom_fields"],
        json!([["Notes", "private note"]])
    );
}

#[tokio::test]
async fn field_search_matches_archived_choices_and_rejects_unknown_filters() {
    let f = Fixture::new().await;
    f.create("Unmatched").await;
    let issue = f.create("Match").await;
    let base = format!("/api/v1/projects/{}", f.project);
    let field = Uuid::now_v7().to_string();
    let choice = Uuid::now_v7().to_string();
    let definition = format!("{base}/fields/{field}");
    let mut body = json!({"name":"Tags","kind":"multiple_choice","visible_on_card":false,"archived":false,"required":false,"expected_version":"0","options":[{"name":"Sales","id":choice,"archived":false}]});
    assert_eq!(
        write(&f, &f.token.token, &definition, body.clone()).await.0,
        StatusCode::OK
    );
    assert_eq!(
        write(
            &f,
            &f.token.token,
            &format!("{base}/issues/2/fields"),
            json!({"expected_version":"1","values":{&field:[choice]}})
        )
        .await
        .0,
        StatusCode::OK
    );
    body["options"][0]["archived"] = true.into();
    body["archived"] = true.into();
    body["expected_version"] = "1".into();
    assert_eq!(
        write(&f, &f.token.token, &definition, body).await.0,
        StatusCode::OK
    );
    let search = format!("{base}/issues/search?page_size=1&custom_field=");
    let page = super::json(
        f.get(&format!("{search}{field}:{choice}"), Some(&f.token.token))
            .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(page["data"][0]["id"], issue);
    assert_eq!(page["has_more"], false);
    for filter in [
        format!("{field}:{}", Uuid::now_v7()),
        format!("{}:{choice}", Uuid::now_v7()),
    ] {
        assert_eq!(
            f.get(&format!("{search}{filter}"), Some(&f.token.token))
                .await
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
}

#[test]
fn all_field_types_validate_with_archived_choice_retention() {
    use puxiri::issues::custom_fields::{FieldKind::*, normalize_value};
    let active = ["active".to_owned()].into_iter().collect();
    for (kind, value) in [
        (Integer, json!("9223372036854775807")),
        (Date, json!("2028-02-29")),
        (Boolean, json!(false)),
        (SingleChoice, json!("active")),
        (Text, json!("ok")),
        (MultipleChoice, json!(["active"])),
    ] {
        assert!(normalize_value(kind, &value, true, &active, None).is_ok());
    }
    for (kind, value) in [
        (Integer, json!("9223372036854775808")),
        (Date, json!("2027-02-29")),
        (Boolean, json!("false")),
        (SingleChoice, json!("old")),
        (Text, json!(" ".repeat(2001))),
        (MultipleChoice, json!(["active", "active"])),
    ] {
        assert!(normalize_value(kind, &value, true, &active, None).is_err());
    }
    assert!(
        normalize_value(
            MultipleChoice,
            &json!(["active", "old"]),
            true,
            &active,
            Some(&json!(["old"]))
        )
        .is_ok()
    );
}
