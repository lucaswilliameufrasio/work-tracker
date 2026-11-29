use super::*;

async fn put(f: &Fixture, token: &SessionToken, path: &str, body: Value) -> StatusCode {
    let session = json(
        f.get("/api/v1/auth/session", Some(token)).await,
        StatusCode::OK,
    )
    .await;
    let mut req = request(path, Some(token));
    *req.method_mut() = Method::PUT;
    req.headers_mut().insert(
        header::ORIGIN,
        "https://tracker.example.test".parse().unwrap(),
    );
    req.headers_mut()
        .insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
    req.headers_mut().insert(
        "x-csrf-token",
        session["csrf_token"].as_str().unwrap().parse().unwrap(),
    );
    *req.body_mut() = Body::from(body.to_string());
    f.app.clone().oneshot(req).await.unwrap().status()
}

#[tokio::test]
async fn manager_creates_member_applies_and_board_filters_before_pagination() {
    let f = Fixture::new().await;
    f.create("First").await;
    let issue = f.create("Second").await;
    let id = Uuid::now_v7();
    let project = format!("/api/v1/projects/{}", f.project);
    let label = format!("{project}/labels/{id}");
    let input = serde_json::json!({"name":"Review","color":"blue","archived":false});
    let participant = user(&f.db, "member").await;
    member(&f.db, &f.project, &participant, "member").await;
    let session = SessionStore::new(f.db.pool().clone(), policy())
        .issue(&participant, Utc::now())
        .await
        .unwrap();
    assert_eq!(
        put(&f, &session.token, &label, input.clone()).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(put(&f, &f.token.token, &label, input).await, StatusCode::OK);
    let assign = format!("{project}/issues/2/labels/{id}");
    assert_eq!(
        put(
            &f,
            &session.token,
            &assign,
            serde_json::json!({"applied":true})
        )
        .await,
        StatusCode::OK
    );
    let status: String = sqlx::query_scalar("SELECT status_id FROM issues WHERE id=?")
        .bind(issue)
        .fetch_one(f.db.pool())
        .await
        .unwrap();
    let page = json(
        f.get(
            &format!("{project}/board/{status}?label_id={id}&page_size=1"),
            Some(&session.token),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(page["total_count"], "1");
    assert_eq!(page["data"][0]["title"], "Second");
    assert_eq!(page["has_more"], false);
    assert_eq!(
        put(
            &f,
            &f.token.token,
            &label,
            serde_json::json!({"name":"Review","color":"blue","archived":true})
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(
        put(
            &f,
            &session.token,
            &format!("{project}/issues/1/labels/{id}"),
            serde_json::json!({"applied":true})
        )
        .await,
        StatusCode::NOT_FOUND
    );
    let applied = json(
        f.get(&format!("{project}/issues/2/labels"), Some(&session.token))
            .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(applied["labels"], serde_json::json!([id.to_string()]));
}
