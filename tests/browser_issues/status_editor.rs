use super::{views::write, *};

#[tokio::test]
async fn board_changes_recheck_membership_before_notifying_a_subscriber() {
    let f = Fixture::new().await;
    let viewer = user(&f.db, "guest").await;
    member(&f.db, &f.project, &viewer, "viewer").await;
    let session = SessionStore::new(f.db.pool().clone(), policy())
        .issue(&viewer, Utc::now())
        .await
        .unwrap();
    let base = format!("/api/v1/projects/{}", f.project);
    let mut body = f
        .get(&format!("{base}/board/events"), Some(&session.token))
        .await
        .into_body();
    assert!(body.frame().await.unwrap().unwrap().is_data());
    sqlx::query("DELETE FROM project_members WHERE project_id=? AND user_id=?")
        .bind(&f.project)
        .bind(viewer)
        .execute(f.db.pool())
        .await
        .unwrap();
    let edit = serde_json::json!({"name":"Private status","category":"active","position":5,"board_visible":true,"archived":false});
    let path = format!("{base}/statuses/{}", Uuid::now_v7());
    assert_eq!(
        write(&f, &f.token.token, &path, edit).await.0,
        StatusCode::OK
    );
    assert!(
        tokio::time::timeout(std::time::Duration::from_secs(2), body.frame())
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn archive_requires_reviewed_impact_and_migrates_trash_without_activity() {
    let f = Fixture::new().await;
    let first = f.create("Live").await;
    let second = f.create("Removed").await;
    let source = Uuid::now_v7().to_string();
    let endpoint = format!("/api/v1/projects/{}/statuses/{source}", f.project);
    let token = &f.token.token;
    let mut edit = serde_json::json!({"name":"Review","category":"active","position":4,"board_visible":true,"archived":false});
    assert_eq!(
        write(&f, token, &endpoint, edit.clone()).await.0,
        StatusCode::OK
    );
    sqlx::query("UPDATE issues SET status_id=?,trashed_at=CASE WHEN id=? THEN 'removed' END WHERE project_id=?").bind(&source).bind(&second).bind(&f.project).execute(f.db.pool()).await.unwrap();
    let report = json(
        f.get(&format!("{endpoint}/impact"), Some(token)).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(report["active"], 1);
    assert_eq!(report["trashed"], 1);
    edit["revision"] = report["revision"].clone();
    edit["category"] = "done".into();
    assert_eq!(
        write(&f, token, &endpoint, edit.clone()).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    edit["category"] = "active".into();
    edit["archived"] = true.into();
    assert_eq!(
        write(&f, token, &endpoint, edit.clone()).await.0,
        StatusCode::CONFLICT
    );
    let target: String =
        sqlx::query_scalar("SELECT id FROM statuses WHERE project_id=? AND category='done'")
            .bind(&f.project)
            .fetch_one(f.db.pool())
            .await
            .unwrap();
    edit["migration"] = serde_json::json!({"target":target,"active":1,"trashed":0});
    assert_eq!(
        write(&f, token, &endpoint, edit.clone()).await.0,
        StatusCode::CONFLICT
    );
    edit["migration"]["trashed"] = 1.into();
    assert_eq!(write(&f, token, &endpoint, edit).await.0, StatusCode::OK);
    for (id, trashed) in [(first, false), (second, true)] {
        let state:(String,bool,bool,i64)=sqlx::query_as("SELECT status_id,trashed_at IS NOT NULL,completed_at IS NOT NULL,version FROM issues WHERE id=?").bind(&id).fetch_one(f.db.pool()).await.unwrap();
        assert_eq!(state, (target.clone(), trashed, true, 2));
        let history: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM issue_events WHERE issue_id=? AND event_kind='issue.moved'",
        )
        .bind(&id)
        .fetch_one(f.db.pool())
        .await
        .unwrap();
        let activity: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM outbox_events WHERE issue_id=? AND event_kind='issue.moved'",
        )
        .bind(id)
        .fetch_one(f.db.pool())
        .await
        .unwrap();
        assert_eq!((history, activity), (1, 0));
    }
}
