//! Synthetic workload against the product schema, services, and local capture.
use chrono::Utc;
use puxiri::{
    auth::{master_key::MasterKeyStore, session::SessionPolicy},
    db::Database,
    issues::{
        IssueStore, NewIssue,
        movement::{MoveIssue, SessionIssueMover},
    },
    projects::ProjectStore,
    replication,
};
use std::{sync::Arc, time::Instant};
use uuid::Uuid;

#[path = "support/board_http_load.rs"]
mod board_http_load;

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() {
    let directory = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(directory.path()).await.unwrap());
    let owner = Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO organizations (id,name,locale,timezone,created_at,updated_at) VALUES (1,'Load','en','UTC','now','now')").execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO users (id,display_name,state,created_at,updated_at) VALUES (?,'Owner','active','now','now')").bind(&owner).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO organization_members (organization_id,user_id,role,created_at) VALUES (1,?,'owner','now')").bind(&owner).execute(db.pool()).await.unwrap();
    let project = ProjectStore::new(db.pool().clone())
        .create(&owner, "LOAD", "Load", None, Utc::now())
        .await
        .unwrap();
    let issues = IssueStore::new(db.pool().clone());
    issues
        .create(
            &owner,
            &project.id,
            NewIssue {
                title: "Sample",
                description: None,
                assignee_user_id: None,
            },
            Utc::now(),
        )
        .await
        .unwrap();
    sqlx::query("WITH RECURSIVE seq(n) AS (VALUES(2) UNION ALL SELECT n+1 FROM seq WHERE n<100000)
        INSERT INTO issues (id,project_id,issue_number,issue_type_id,status_id,title,creator_user_id,rank,created_at,updated_at)
        SELECT printf('00000000-0000-7000-8000-%012x',n), project_id,n,issue_type_id,status_id,
          printf('Task group%d', n%1000),creator_user_id,n*1024,created_at,updated_at FROM seq,issues WHERE issue_number=1")
        .execute(db.pool()).await.unwrap();
    sqlx::query("UPDATE projects SET next_issue_number=100001 WHERE id=?")
        .bind(&project.id)
        .execute(db.pool())
        .await
        .unwrap();
    let targets: Vec<String> = sqlx::query_scalar("SELECT id FROM statuses WHERE project_id=? AND id != (SELECT status_id FROM issues WHERE issue_number=1) AND board_visible=1 LIMIT 2")
        .bind(&project.id).fetch_all(db.pool()).await.unwrap();
    if let Some(count) = std::env::args().nth(1) {
        let users = count.parse::<usize>().expect("expected 10, 20 or 40 users");
        assert!(matches!(users, 10 | 20 | 40), "expected 10, 20 or 40 users");
        board_http_load::run(db, directory.path(), project.id, targets, users).await;
        return;
    }
    let mover = SessionIssueMover::new(
        db.pool().clone(),
        SessionPolicy::initial(chrono::TimeDelta::minutes(5)).unwrap(),
        MasterKeyStore::load_or_create(&directory.path().join("master.key")).unwrap(),
    );
    let capturing = db.clone();
    let capture = tokio::spawn(async move {
        let start = Instant::now();
        replication::capture(&capturing).await.unwrap();
        start.elapsed()
    });
    let mut reads = Vec::new();
    let mut writes = Vec::new();
    let mut version = 1;
    for i in 0..50 {
        let start = Instant::now();
        let page = issues
            .search_project_issues(&owner, &project.id, "group7", None, 20)
            .await
            .unwrap();
        assert_eq!(page.items.len(), 20);
        reads.push(start.elapsed().as_micros());
        let start = Instant::now();
        let outcome = mover
            .move_issue_for_user(
                &owner,
                &project.id,
                1,
                &Uuid::now_v7().to_string(),
                MoveIssue {
                    expected_version: version,
                    target_status_id: &targets[i % 2],
                    previous_issue_id: None,
                    next_issue_id: None,
                },
                Utc::now(),
            )
            .await
            .unwrap();
        version = outcome.receipt.result_version;
        writes.push(start.elapsed().as_micros());
    }
    reads.sort_unstable();
    writes.sort_unstable();
    println!(
        "100000 issues; 50 reads/moves; search_p95_us={} move_p95_us={} capture_ms={}",
        reads[47],
        writes[47],
        capture.await.unwrap().as_millis()
    );
}
