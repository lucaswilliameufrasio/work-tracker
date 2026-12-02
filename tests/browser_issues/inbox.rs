use super::{views::write, *};

#[tokio::test]
async fn installation_policy_bounds_user_choices_and_preserves_opt_out() {
    let f = Fixture::new().await;
    let token = &f.token.token;
    let admin = "/api/v1/admin/activity-email";
    let me = "/api/v1/me/activity-email";
    let edit = |enabled| serde_json::json!({"category":"comment","enabled":enabled});
    let list = json(f.get(me, Some(token)).await, StatusCode::OK).await;
    assert!(list.get("delivery").is_none());
    assert_eq!(
        f.get(admin, Some(token)).await.status(),
        StatusCode::FORBIDDEN
    );
    assert!(
        list["categories"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["allowed"] == false && c["subscribed"] == false)
    );
    assert_eq!(
        write(&f, token, me, edit(true)).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        write(&f, token, admin, edit(true)).await.0,
        StatusCode::FORBIDDEN
    );
    sqlx::query("INSERT INTO installation_admins(user_id,created_at) VALUES(?,'now')")
        .bind(&f.owner)
        .execute(f.db.pool())
        .await
        .unwrap();
    assert_eq!(write(&f, token, admin, edit(true)).await.0, StatusCode::OK);
    sqlx::query(
        "INSERT INTO mail_sender_revisions(provider,api_key_envelope) VALUES('resend',X'01')",
    )
    .execute(f.db.pool())
    .await
    .unwrap();
    sqlx::query("INSERT INTO mail_dispatch_receipts VALUES(1,'sent','private@example.test','now')")
        .execute(f.db.pool())
        .await
        .unwrap();
    sqlx::query("INSERT INTO resend_feedback VALUES(1,'first','sent','private@example.test','complaint'),(1,'second','sent','private@example.test','permanent_bounce'),(1,'third','other','unknown@example.test','complaint')").execute(f.db.pool()).await.unwrap();
    let policy = json(f.get(admin, Some(token)).await, StatusCode::OK).await;
    assert_eq!(policy["budget"]["daily_limit"], 100);
    assert_eq!(policy["budget"]["attempts"], 0);
    let day = policy["budget"]["local_day"].as_str().unwrap();
    sqlx::query("INSERT INTO activity_email_usage(local_day,attempts) VALUES(?,3)")
        .bind(day)
        .execute(f.db.pool())
        .await
        .unwrap();
    let refreshed = json(f.get(admin, Some(token)).await, StatusCode::OK).await;
    assert_eq!(refreshed["budget"]["attempts"], 3);
    let change = serde_json::json!({"daily_limit":0,"expected_daily_limit":100});
    let (status, updated) = write(&f, token, admin, change.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["budget"]["daily_limit"], 0);
    assert_eq!(updated["budget"]["attempts"], 3);
    assert_eq!(
        write(&f, token, admin, change).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        policy["delivery"],
        serde_json::json!({"unattempted":0,"retries":0,"unknown":0,"blocked_addresses":1})
    );
    assert_eq!(write(&f, token, me, edit(false)).await.0, StatusCode::OK);
    assert_eq!(write(&f, token, admin, edit(false)).await.0, StatusCode::OK);
    assert_eq!(write(&f, token, admin, edit(true)).await.0, StatusCode::OK);
    let list = json(f.get(me, Some(token)).await, StatusCode::OK).await;
    assert!(list.get("budget").is_none());
    let comment = list["categories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["category"] == "comment")
        .unwrap();
    assert_eq!(comment["allowed"], true);
    assert_eq!(comment["subscribed"], false);
}

#[tokio::test]
async fn assignments_and_comments_have_private_deduplicated_read_state_and_retention() {
    let f = Fixture::new().await;
    let other = user(&f.db, "member").await;
    member(&f.db, &f.project, &other, "member").await;
    let now = Utc::now();
    let token = SessionStore::new(f.db.pool().clone(), policy())
        .issue(&other, now)
        .await
        .unwrap()
        .token;
    let issue = IssueStore::new(f.db.pool().clone())
        .create(
            &f.owner,
            &f.project,
            NewIssue {
                title: "Inbox example",
                description: None,
                assignee_user_id: Some(&other),
            },
            now,
        )
        .await
        .unwrap();
    let comments = puxiri::issues::comments::CommentStore::new(f.db.pool().clone());
    let key = Uuid::now_v7().to_string();
    for _ in 0..2 {
        comments
            .create(
                &f.owner,
                &f.project,
                issue.issue_number,
                &key,
                "Private content",
                now,
            )
            .await
            .unwrap();
    }
    let path = "/api/v1/me/notifications";
    let list = json(f.get(path, Some(&token)).await, StatusCode::OK).await;
    assert_eq!(list["unread"], 2);
    assert_eq!(list["items"][0]["kind"], "comment");
    assert_eq!(list["items"][1]["kind"], "assignment");
    assert!(!list.to_string().contains("Private content"));
    let cmd = serde_json::json!({"scope":"one","id":list["items"][0]["id"]});
    let read = "/api/v1/me/notifications/read";
    let expired = Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO activity_notifications(event_id,recipient_id,project_id,issue_id,kind,created_at) VALUES(?,?,?,?,'assignment','2000-01-01T00:00:00.000000000Z')").bind(&expired).bind(&other).bind(&f.project).bind(&issue.id).execute(f.db.pool()).await.unwrap();
    let visible = json(f.get(path, Some(&token)).await, StatusCode::OK).await;
    assert_eq!(visible, list);
    assert_eq!(
        write(
            &f,
            &token,
            read,
            serde_json::json!({"scope":"one","id":expired})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        write(&f, &f.token.token, read, cmd.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(write(&f, &token, read, cmd).await.0, StatusCode::OK);
    let later = now + TimeDelta::days(31);
    puxiri::issues::notifications::expire(f.db.pool(), later)
        .await
        .unwrap();
    let list = json(f.get(path, Some(&token)).await, StatusCode::OK).await;
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(list["unread"], 1);
    assert_eq!(
        json(f.get(path, Some(&f.token.token)).await, StatusCode::OK).await["unread"],
        0
    );
    sqlx::query("UPDATE issues SET assignee_user_id=NULL WHERE id=?")
        .bind(&issue.id)
        .execute(f.db.pool())
        .await
        .unwrap();
    sqlx::query("DELETE FROM project_members WHERE project_id=? AND user_id=?")
        .bind(&f.project)
        .bind(&other)
        .execute(f.db.pool())
        .await
        .unwrap();
    member(&f.db, &f.project, &other, "member").await;
    assert_eq!(
        json(f.get(path, Some(&token)).await, StatusCode::OK).await["items"],
        serde_json::json!([])
    );
}
