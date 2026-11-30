use super::{views::write, *};
#[tokio::test]
async fn trashed_issues_remain_readable_until_manager_or_retention_purges() {
    let f = Fixture::new().await;
    let id = f.create("Discarded draft").await;
    let user_id = user(&f.db, "member").await;
    member(&f.db, &f.project, &user_id, "member").await;
    let session = SessionStore::new(f.db.pool().clone(), policy())
        .issue(&user_id, Utc::now())
        .await
        .unwrap();
    let base = format!("/api/v1/projects/{}", f.project);
    let endpoint = format!("{base}/issues/1/trash");
    let cmd = |action: &str, version: &str| serde_json::json!({"action":action,"expected_version":version});
    assert_eq!(
        write(&f, &session.token, &endpoint, cmd("trash", "1"))
            .await
            .0,
        StatusCode::OK
    );
    let trash = json(
        f.get(&format!("{base}/trash"), Some(&session.token)).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(trash["issues"][0]["title"], "Discarded draft");
    assert_eq!(
        f.get(&format!("{base}/issues/1"), Some(&session.token))
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        write(&f, &session.token, &endpoint, cmd("purge", "2"))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        write(&f, &session.token, &endpoint, cmd("restore", "2"))
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        write(&f, &session.token, &endpoint, cmd("trash", "3"))
            .await
            .0,
        StatusCode::OK
    );
    let now = Utc::now();
    assert_eq!(
        puxiri::issues::trash::purge_expired(f.db.pool(), now + TimeDelta::days(29))
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        puxiri::issues::trash::purge_expired(f.db.pool(), now + TimeDelta::days(31))
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        f.get(&format!("{base}/issues/1"), Some(&session.token))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    let audit: Vec<String> = sqlx::query_scalar(
        "SELECT operation FROM issue_trash_audit WHERE project_id=? ORDER BY id",
    )
    .bind(&f.project)
    .fetch_all(f.db.pool())
    .await
    .unwrap();
    assert_eq!(audit, ["trash", "restore", "trash", "purge"]);
    assert_ne!(f.create("Next issue").await, id);
    assert_eq!(
        f.get(&format!("{base}/issues/2"), Some(&session.token))
            .await
            .status(),
        StatusCode::OK
    );
}
