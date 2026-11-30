use super::*;

pub(super) async fn write(
    f: &Fixture,
    token: &SessionToken,
    path: &str,
    payload: Value,
) -> (StatusCode, Value) {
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
    *req.body_mut() = Body::from(payload.to_string());
    let response = f.app.clone().oneshot(req).await.unwrap();
    let status = response.status();
    (status, json(response, status).await)
}

#[tokio::test]
async fn viewer_preferences_are_private_and_override_the_project_default() {
    let f = Fixture::new().await;
    let viewer = user(&f.db, "member").await;
    member(&f.db, &f.project, &viewer, "viewer").await;
    let session = SessionStore::new(f.db.pool().clone(), policy())
        .issue(&viewer, Utc::now())
        .await
        .unwrap();
    let base = format!("/api/v1/projects/{}/views", f.project);
    let personal = Uuid::now_v7().to_string();
    let shared = Uuid::now_v7().to_string();
    let personal_path = format!("{base}/{personal}");
    let shared_path = format!("{base}/{shared}");
    let mut payload = serde_json::json!({"name":"Atrasadas","filters":{"due_date":"overdue"},"personal":false,"is_default":true,"expected_version":"0"});
    assert_eq!(
        write(&f, &session.token, &shared_path, payload.clone())
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        write(&f, &f.token.token, &shared_path, payload.clone())
            .await
            .0,
        StatusCode::OK
    );
    payload["personal"] = true.into();
    payload["is_default"] = false.into();
    assert_eq!(
        write(&f, &session.token, &personal_path, payload.clone())
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        write(&f, &session.token, &personal_path, payload.clone())
            .await
            .0,
        StatusCode::CONFLICT
    );
    let rev = serde_json::json!({"expected_version":"1"});
    let select = format!("{personal_path}/selection");
    assert_eq!(
        write(&f, &f.token.token, &select, rev.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        write(&f, &session.token, &select, rev.clone()).await.0,
        StatusCode::OK
    );
    let own = json(f.get(&base, Some(&session.token)).await, StatusCode::OK).await;
    assert_eq!(own["views"].as_array().unwrap().len(), 2);
    assert_eq!(own["preferred"], personal);
    let manager = json(f.get(&base, Some(&f.token.token)).await, StatusCode::OK).await;
    assert_eq!(manager["views"].as_array().unwrap().len(), 1);
    assert_eq!(manager["preferred"], shared);
    assert_eq!(
        write(&f, &session.token, &format!("{personal_path}/removal"), rev)
            .await
            .0,
        StatusCode::OK
    );
    let own = json(f.get(&base, Some(&session.token)).await, StatusCode::OK).await;
    assert_eq!(own["preferred"], shared);
    payload["filters"] = serde_json::json!({"cursor":"invalid"});
    assert_eq!(
        write(&f, &session.token, &personal_path, payload).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}
