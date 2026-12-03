use std::{num::NonZeroUsize, path::Path, sync::Arc, time::Duration};

use puxiri::{db::Database, replication};
use rusqlite::OpenFlags;
use tempfile::TempDir;

#[path = "support/recovery_drill.rs"]
mod recovery_drill;

#[tokio::test]
async fn missing_generation_does_not_restore_an_older_legacy_snapshot() {
    let directory = TempDir::new().unwrap();
    let database = Database::open(directory.path()).await.unwrap();
    insert_probe(&database, 1, "legacy").await;
    replication::capture(&database).await.unwrap();
    let root = database.replication_dir();
    let pointer = root.join("current-generation");
    let generation = root
        .join("generations")
        .join(std::fs::read_to_string(&pointer).unwrap());
    for entry in std::fs::read_dir(&generation).unwrap() {
        let entry = entry.unwrap();
        std::fs::rename(entry.path(), root.join(entry.file_name())).unwrap();
    }
    std::fs::remove_dir(&generation).unwrap();
    assert!(replication::restore_latest(&database).await.is_err());
    assert!(replication::status(&database).await.generation_unavailable);
    std::fs::write(&pointer, "invalid").unwrap();
    let status = replication::status(&database).await;
    assert!(!status.snapshot);
    assert!(status.generation_unavailable);
    assert!(status.txid.is_none());
    std::fs::remove_file(&pointer).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("missing-pointer-target"), &pointer).unwrap();
        assert!(replication::status(&database).await.generation_unavailable);
        assert!(replication::restore_latest(&database).await.is_err());
        assert!(replication::capture(&database).await.is_err());
        std::fs::remove_file(&pointer).unwrap();
    }
    assert!(replication::status(&database).await.snapshot);
    assert!(!replication::status(&database).await.generation_unavailable);
    let legacy = replication::restore_latest(&database).await.unwrap();
    assert_eq!(
        labels(&directory.path().join("restores").join(legacy.file_name)),
        ["legacy"]
    );
}

#[tokio::test]
#[cfg(unix)]
async fn local_replication_refuses_a_generation_redirected_to_another_directory() {
    let directory = TempDir::new().unwrap();
    let database = Database::open(directory.path()).await.unwrap();
    insert_probe(&database, 1, "stored").await;
    replication::capture(&database).await.unwrap();
    let root = database.replication_dir();
    let generations = root.join("generations");
    let saved = root.join("saved-generations");
    std::fs::rename(&generations, &saved).unwrap();
    std::os::unix::fs::symlink(&saved, &generations).unwrap();

    let status = replication::status(&database).await;
    assert!(status.generation_unavailable);
    assert!(!status.snapshot);
    assert!(replication::restore_latest(&database).await.is_err());
    assert!(replication::capture(&database).await.is_err());
    assert!(replication::status(&database).await.local_capture_failed);
    std::fs::remove_file(&generations).unwrap();
    std::fs::rename(&saved, &generations).unwrap();
    replication::capture(&database).await.unwrap();
    assert!(!replication::status(&database).await.local_capture_failed);
    let report = replication::restore_latest(&database).await.unwrap();
    assert_eq!(
        labels(&directory.path().join("restores").join(report.file_name)),
        ["stored"]
    );
}

#[tokio::test]
async fn rotation_rejects_a_pointer_to_an_unrelated_local_directory() {
    let directory = TempDir::new().unwrap();
    let database = Database::open(directory.path())
        .await
        .unwrap()
        .with_replication_policy(rotating_policy(2));
    replication::capture(&database).await.unwrap();
    let root = database.replication_dir();
    let unrelated = "00000000-0000-4000-8000-000000000001";
    let foreign_dir = root.join("generations").join(unrelated);
    std::fs::create_dir(&foreign_dir).unwrap();
    std::fs::write(foreign_dir.join("notes"), "keep").unwrap();
    std::fs::write(root.join("current-generation"), unrelated).unwrap();
    assert!(
        matches!(replication::capture(&database).await,Err(replication::ReplicationError::Unavailable(e)) if e.kind()==std::io::ErrorKind::InvalidData)
    );
    assert_eq!(
        std::fs::read_to_string(foreign_dir.join("notes")).unwrap(),
        "keep"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("current-generation")).unwrap(),
        unrelated
    );
}

#[tokio::test]
async fn capture_waits_for_an_open_write_and_restore_leaves_the_live_database() {
    let directory = TempDir::new().unwrap();
    let database = Arc::new(Database::open(directory.path()).await.unwrap());
    let mut setup = puxiri::db::admitted_write(database.pool()).await.unwrap();
    sqlx::query("CREATE TABLE replication_probe (id INTEGER PRIMARY KEY, label TEXT NOT NULL)")
        .execute(&mut **setup)
        .await
        .unwrap();
    sqlx::query("INSERT INTO replication_probe (id, label) VALUES (1, 'before')")
        .execute(&mut **setup)
        .await
        .unwrap();
    setup.commit().await.unwrap();

    let first = replication::capture(&database).await.unwrap();
    assert!(first.snapshot_created);
    assert!(!first.txid.is_empty());

    let mut held = puxiri::db::admitted_write(database.pool()).await.unwrap();
    sqlx::query("INSERT INTO replication_probe (id, label) VALUES (2, 'during')")
        .execute(&mut **held)
        .await
        .unwrap();
    let pending = {
        let database = Arc::clone(&database);
        tokio::spawn(async move { replication::capture(&database).await })
    };
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert!(
        !pending.is_finished(),
        "capture resumed while a write was still open"
    );
    held.commit().await.unwrap();
    let second = tokio::time::timeout(Duration::from_secs(30), pending)
        .await
        .expect("capture timed out after the write committed")
        .unwrap()
        .unwrap();
    assert!(!second.snapshot_created);

    let restored = replication::restore_latest(&database).await.unwrap();
    assert!(restored.file_name.starts_with("restore-"));
    assert!(restored.file_name.ends_with(".sqlite3"));
    assert!(!restored.file_name.contains('/'));
    assert!(!restored.file_name.contains(".."));
    let restored_path = directory.path().join("restores").join(&restored.file_name);
    assert_ne!(restored_path, database.database_path());

    let mut after = puxiri::db::admitted_write(database.pool()).await.unwrap();
    sqlx::query("INSERT INTO replication_probe (id, label) VALUES (3, 'after')")
        .execute(&mut **after)
        .await
        .unwrap();
    after.commit().await.unwrap();

    let live = labels(database.database_path());
    let recovered = labels(&restored_path);
    assert_eq!(
        live,
        vec!["before".to_owned(), "during".to_owned(), "after".to_owned()]
    );
    assert_eq!(recovered, vec!["before".to_owned(), "during".to_owned()]);
}

#[tokio::test]
async fn a_large_checkpoint_followed_by_a_small_write_remains_restorable() {
    let directory = TempDir::new().unwrap();
    let database = Database::open(directory.path()).await.unwrap();
    let mut conn = database.pool().acquire().await.unwrap();
    sqlx::query("CREATE TABLE bulk (payload BLOB)")
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::query("INSERT INTO bulk VALUES (zeroblob(8388608))")
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::query("PRAGMA wal_checkpoint(FULL)")
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::query("INSERT INTO bulk VALUES (x'42')")
        .execute(&mut *conn)
        .await
        .unwrap();
    drop(conn);
    replication::capture(&database).await.unwrap();
    let restored = replication::restore_latest(&database).await.unwrap();
    let conn = rusqlite::Connection::open_with_flags(
        directory.path().join("restores").join(restored.file_name),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let bytes: i64 = conn
        .query_row("SELECT sum(length(payload)) FROM bulk", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(bytes, 8388609);
}

#[tokio::test]
async fn a_second_capture_is_busy_until_the_first_gate_is_released() {
    let directory = TempDir::new().unwrap();
    let database = Database::open(directory.path()).await.unwrap();
    let permit = database.admission().acquire_exclusive().unwrap();
    let error = replication::capture(&database).await.unwrap_err();
    assert!(matches!(error, replication::ReplicationError::Busy));
    drop(permit);
    let report = replication::capture(&database).await.unwrap();
    // The busy attempt removed its unfinished generation, so the retry starts one.
    assert!(report.snapshot_created);
    assert!(report.generation_started);
    assert!(!report.txid.is_empty());
}

#[tokio::test]
async fn dropping_an_uncommitted_write_lets_the_next_capture_run() {
    let directory = TempDir::new().unwrap();
    let database = Database::open(directory.path()).await.unwrap();
    let abandoned = puxiri::db::admitted_write(database.pool()).await.unwrap();
    drop(abandoned);
    let report = replication::capture(&database).await.unwrap();
    assert!(report.snapshot_created);
}

#[tokio::test]
async fn status_reports_whether_the_replica_shares_the_database_device() {
    let directory = TempDir::new().unwrap();
    let database = Database::open(directory.path()).await.unwrap();
    let status = replication::status(&database).await;
    assert!(!status.snapshot);
    assert!(status.txid.is_none());
    assert!(status.same_filesystem);

    let shm = Path::new("/dev/shm");
    if !shm.is_dir() {
        return;
    }
    let Ok(replica) = TempDir::new_in(shm) else {
        return;
    };
    let fresh = TempDir::new().unwrap();
    let separated = Database::open_with_replication(fresh.path(), replica.path())
        .await
        .unwrap();
    let status = replication::status(&separated).await;
    let replica_fs = rustix::fs::statvfs(replica.path()).unwrap();
    assert!(status.replica_available_bytes.unwrap() <= replica_fs.f_blocks * replica_fs.f_frsize);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let database_device = std::fs::metadata(separated.database_path()).unwrap();
        let replica_device = std::fs::metadata(replica.path()).unwrap();
        assert_eq!(
            status.same_filesystem,
            database_device.dev() == replica_device.dev()
        );
    }
}

fn labels(path: &Path) -> Vec<String> {
    let connection =
        rusqlite::Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut statement = connection
        .prepare("SELECT label FROM replication_probe ORDER BY id")
        .unwrap();
    let rows = statement.query_map([], |row| row.get(0)).unwrap();
    let mut labels = Vec::new();
    for row in rows {
        labels.push(row.unwrap());
    }
    labels
}

fn remote_settings(endpoint: &str, bucket: &str) -> replication::RemoteSettings {
    replication::RemoteSettings {
        operation_timeout: Duration::from_secs(30),
        bucket: bucket.to_owned(),
        prefix: "installations/test".to_owned(),
        region: "us-east-1".to_owned(),
        endpoint: Some(endpoint.to_owned()),
        path_style: true,
        access_key_id: std::env::var("PUXIRI_TEST_REPLICATION_S3_ACCESS_KEY_ID")
            .unwrap_or_else(|_| "test".to_owned()),
        secret_access_key: std::env::var("PUXIRI_TEST_REPLICATION_S3_SECRET_ACCESS_KEY")
            .unwrap_or_else(|_| "test".to_owned()),
    }
}

#[tokio::test]
async fn incomplete_generation_listings_cannot_select_a_restore_point() {
    for token in ["", "<NextContinuationToken>A</NextContinuationToken>"] {
        let app = axum::Router::new().route(
            "/replica/",
            axum::routing::get(move || async move {
                format!(
                    "<ListBucketResult><IsTruncated>true</IsTruncated>{token}</ListBucketResult>"
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let directory = TempDir::new().unwrap();
        let database = Database::open(directory.path())
            .await
            .unwrap()
            .with_remote_replica(
                replication::RemoteReplica::new(remote_settings(&endpoint, "replica")).unwrap(),
            );
        let result = tokio::time::timeout(
            Duration::from_secs(10),
            replication::restore_latest_from_remote(&database),
        )
        .await
        .unwrap();
        assert!(
            matches!(result,Err(replication::ReplicationError::Remote(e)) if e.kind()==std::io::ErrorKind::InvalidData)
        );
        server.abort();
    }
}

#[tokio::test]
async fn an_unreadable_legacy_manifest_is_not_reported_as_missing() {
    use axum::{
        Router,
        http::StatusCode,
        routing::{get, head},
    };
    for status in [StatusCode::FORBIDDEN, StatusCode::NOT_FOUND] {
        let app = Router::new()
            .route(
                "/replica/",
                get(|| async {
                    "<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>"
                }),
            )
            .route(
                "/replica/installations/test/_meta/repository.json",
                head(move || async move { status }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let directory = TempDir::new().unwrap();
        let database = Database::open(directory.path())
            .await
            .unwrap()
            .with_remote_replica(
                replication::RemoteReplica::new(remote_settings(&endpoint, "replica")).unwrap(),
            );
        let Err(replication::ReplicationError::Remote(error)) =
            replication::restore_latest_from_remote(&database).await
        else {
            panic!("expected remote read failure")
        };
        if status == StatusCode::NOT_FOUND {
            assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
        } else {
            assert!(error.to_string().contains("head"), "{error}");
            assert_ne!(error.kind(), std::io::ErrorKind::NotFound);
        }
        server.abort();
    }
}

#[tokio::test]
async fn access_check_reports_a_public_object_after_cleaning_it_up() {
    use axum::{Router, body::Bytes, http::StatusCode, routing::put};

    let probe = Arc::new(std::sync::Mutex::new(None::<Bytes>));
    let app = Router::new().route(
        "/probe-test/installations/test/checks/{id}",
        put({
            let probe = probe.clone();
            move |body: Bytes| async move {
                *probe.lock().unwrap() = Some(body);
                StatusCode::OK
            }
        })
        .head(|| async { [("content-length", "36")] })
        .get({
            let probe = probe.clone();
            move || async move { probe.lock().unwrap().clone().unwrap() }
        })
        .delete({
            let probe = probe.clone();
            move || async move {
                probe.lock().unwrap().take().unwrap();
                StatusCode::NO_CONTENT
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let remote = replication::RemoteReplica::new(remote_settings(&endpoint, "probe-test")).unwrap();
    let error = remote.check_access().await.unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
    assert!(error.to_string().contains("Anonymous GET=readable"));
    assert!(error.to_string().contains("DELETE=ok"));
    assert!(probe.lock().unwrap().is_none());
    server.abort();
}

#[tokio::test]
async fn access_check_does_not_confirm_deletion_of_a_missing_probe() {
    use axum::{Router, http::StatusCode, routing::get};
    let (deleted, mut deletes) = tokio::sync::mpsc::unbounded_channel();
    let methods = get(|| async { StatusCode::NOT_FOUND })
        .put(|| async { StatusCode::FORBIDDEN })
        .delete(move || async move {
            deleted.send(()).unwrap();
            StatusCode::NO_CONTENT
        });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, Router::new().fallback_service(methods))
            .await
            .unwrap();
    });
    let remote = replication::RemoteReplica::new(remote_settings(&endpoint, "probe-test")).unwrap();
    let error = remote.check_access().await.unwrap_err().to_string();
    assert!(
        error.contains("PUT=unconfirmed HEAD=unconfirmed GET=unconfirmed DELETE=unconfirmed"),
        "{error}"
    );
    deletes.try_recv().expect("cleanup must still be attempted");
    server.abort();
}

#[tokio::test]
async fn access_check_attempts_cleanup_when_the_get_body_stalls() {
    use axum::{
        Router,
        body::{Body, Bytes},
        http::StatusCode,
        response::IntoResponse,
        routing::get,
    };
    let (deleted, mut deletes) = tokio::sync::mpsc::unbounded_channel();
    let methods = get(|| async {
        let stalled = futures_util::stream::pending::<Result<Bytes, std::io::Error>>();
        Body::from_stream(stalled).into_response()
    })
    .put(|| async { StatusCode::OK })
    .head(|| async { [("content-length", "36")] })
    .delete(move |uri: axum::http::Uri| async move {
        deleted.send(uri.path().to_owned()).unwrap();
        StatusCode::NO_CONTENT
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, Router::new().fallback_service(methods))
            .await
            .unwrap();
    });
    let mut settings = remote_settings(&endpoint, "probe-test");
    settings.operation_timeout = Duration::from_secs(1);
    let remote = replication::RemoteReplica::new(settings).unwrap();
    let error = tokio::time::timeout(Duration::from_secs(10), remote.check_access())
        .await
        .expect("stalled response must not prevent cleanup")
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("PUT=ok HEAD=ok GET=unconfirmed DELETE=ok"),
        "{error}"
    );
    let path = deletes.try_recv().unwrap();
    assert_eq!(
        path,
        format!("/probe-test/{}", error.split_once("probe key: ").unwrap().1)
    );
    server.abort();
}

async fn insert_probe(database: &Database, id: i64, label: &str) {
    let mut write = puxiri::db::admitted_write(database.pool()).await.unwrap();
    if id == 1 {
        sqlx::query("CREATE TABLE replication_probe (id INTEGER PRIMARY KEY, label TEXT NOT NULL)")
            .execute(&mut **write)
            .await
            .unwrap();
    }
    sqlx::query("INSERT INTO replication_probe (id, label) VALUES (?, ?)")
        .bind(id)
        .bind(label)
        .execute(&mut **write)
        .await
        .unwrap();
    write.commit().await.unwrap();
}

fn replication_cli(settings: &replication::RemoteSettings) -> std::process::Command {
    let mut cli = std::process::Command::new(env!("CARGO_BIN_EXE_puxiri"));
    cli.env("PUXIRI_REPLICATION_S3_BUCKET", &settings.bucket)
        .env(
            "PUXIRI_REPLICATION_S3_TIMEOUT_SECONDS",
            settings.operation_timeout.as_secs().to_string(),
        )
        .env("PUXIRI_REPLICATION_S3_PREFIX", &settings.prefix)
        .env("PUXIRI_REPLICATION_S3_REGION", &settings.region)
        .env(
            "PUXIRI_REPLICATION_S3_ENDPOINT",
            settings.endpoint.as_ref().unwrap(),
        )
        .env(
            "PUXIRI_REPLICATION_S3_PATH_STYLE",
            settings.path_style.to_string(),
        )
        .env(
            "PUXIRI_REPLICATION_S3_ACCESS_KEY_ID",
            &settings.access_key_id,
        )
        .env(
            "PUXIRI_REPLICATION_S3_SECRET_ACCESS_KEY",
            &settings.secret_access_key,
        );
    cli
}

#[tokio::test]
async fn remote_restore_requires_a_configured_destination() {
    let directory = TempDir::new().unwrap();
    let database = Database::open(directory.path()).await.unwrap();
    assert!(replication::status(&database).await.remote.is_none());
    let error = replication::restore_latest_from_remote(&database)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        replication::ReplicationError::RemoteNotConfigured
    ));
}

#[tokio::test]
async fn an_unreachable_destination_keeps_the_local_capture() {
    // Port 1 on loopback refuses the connection without leaving the machine.
    let remote =
        replication::RemoteReplica::new(remote_settings("http://127.0.0.1:1", "unreachable"))
            .unwrap();
    let directory = TempDir::new().unwrap();
    let database = Database::open(directory.path())
        .await
        .unwrap()
        .with_remote_replica(remote);
    insert_probe(&database, 1, "local").await;

    let report = replication::capture(&database).await.unwrap();
    assert!(report.snapshot_created);
    assert!(matches!(
        report.remote,
        Some(replication::RemoteSync::Failed)
    ));
    let status = replication::status(&database).await;
    assert!(status.snapshot);
    let remote = status.remote.unwrap();
    assert_eq!(remote.location, "s3://unreachable/installations/test");
    assert!(remote.acknowledged_txid.is_none());

    let restored = replication::restore_latest(&database).await.unwrap();
    let path = directory.path().join("restores").join(restored.file_name);
    assert_eq!(labels(&path), vec!["local".to_owned()]);
    assert!(matches!(
        replication::restore_latest_from_remote(&database)
            .await
            .unwrap_err(),
        replication::ReplicationError::Remote(_)
    ));
}

/// Runs only against a disposable S3-compatible server, for example
/// `make test-replication-s3`, which starts a pinned local RustFS.
#[tokio::test]
async fn capture_uploads_to_s3_and_a_new_installation_restores_from_it() {
    let Ok(endpoint) = std::env::var("PUXIRI_TEST_REPLICATION_S3_ENDPOINT") else {
        eprintln!("skipped: PUXIRI_TEST_REPLICATION_S3_ENDPOINT is not set");
        return;
    };
    let bucket = format!("puxiri-replication-{}", uuid::Uuid::now_v7());
    let settings = remote_settings(&endpoint, &bucket);
    let client = aws_sdk_s3::Client::from_conf(
        aws_sdk_s3::Config::builder()
            .behavior_version_latest()
            .region(aws_sdk_s3::config::Region::new("us-east-1"))
            .endpoint_url(&endpoint)
            .force_path_style(true)
            .credentials_provider(aws_credential_types::Credentials::new(
                settings.access_key_id.clone(),
                settings.secret_access_key.clone(),
                None,
                None,
                "puxiri-test",
            ))
            .build(),
    );
    let mut check = replication_cli(&settings);
    check.arg("check-replication-s3");
    let missing = check.output().unwrap();
    assert!(!missing.status.success());
    let diagnostic = String::from_utf8(missing.stderr).unwrap();
    assert!(diagnostic.contains("PUT=unconfirmed"));
    assert!(diagnostic.contains("probe key: installations/test/checks/"));

    client.create_bucket().bucket(&bucket).send().await.unwrap();
    enable_versioning(&client, &bucket).await;
    let ready = check.output().unwrap();
    assert!(ready.status.success());
    let report = String::from_utf8(ready.stdout).unwrap();
    assert!(
        report
            .lines()
            .any(|line| line == "PUT=ok HEAD=ok GET=ok DELETE=ok")
    );
    assert!(
        report.lines().any(|line| line == "Anonymous GET=denied"),
        "{report}"
    );
    assert!(
        report.lines().any(|line| line == "LIST generations=ok"),
        "{report}"
    );
    let remote = replication::RemoteReplica::new(settings).unwrap();
    let history = client
        .list_object_versions()
        .bucket(&bucket)
        .prefix("installations/test/checks/")
        .send()
        .await
        .unwrap();
    assert!(
        history.versions().is_empty(),
        "probe left an object version"
    );
    assert!(
        history.delete_markers().is_empty(),
        "probe left a delete marker"
    );

    let directory = TempDir::new().unwrap();
    let database = Database::open(directory.path())
        .await
        .unwrap()
        .with_remote_replica(remote);
    insert_probe(&database, 1, "first").await;
    let first = replication::capture(&database).await.unwrap();
    let Some(replication::RemoteSync::Synced { txid, .. }) = first.remote else {
        panic!("first upload was not confirmed: {:?}", first.remote);
    };
    assert_eq!(txid, first.txid);

    let generation =
        std::fs::read_to_string(database.replication_dir().join("current-generation")).unwrap();

    let custody = TempDir::new().unwrap();
    let key_path = custody.path().join("master.key");
    let item = recovery_drill::seed(&database, &key_path).await;
    insert_probe(&database, 2, "second").await;
    let second = replication::capture(&database).await.unwrap();
    let Some(replication::RemoteSync::Synced { txid, .. }) = second.remote else {
        panic!("second upload was not confirmed: {:?}", second.remote);
    };
    assert_eq!(txid, second.txid);
    let settings = remote_settings(&endpoint, &bucket);
    let exact = directory.path().join("first.sqlite3");
    let restore = |txid: &str| {
        replication_cli(&settings)
            .args([
                "restore-remote",
                "--generation",
                &generation,
                "--txid",
                txid,
                "--output",
            ])
            .arg(&exact)
            .output()
            .unwrap()
    };
    assert!(!restore("18446744073709551615").status.success());
    assert!(!exact.exists());
    assert!(restore(&first.txid).status.success());
    assert_eq!(labels(&exact), ["first"]);
    let diagnostic = std::process::Command::new(env!("CARGO_BIN_EXE_puxiri"))
        .args(["doctor", "--database"])
        .arg(&exact)
        .env("PUXIRI_DATA_DIR", directory.path().join("unused"))
        .output()
        .unwrap();
    assert!(diagnostic.status.success(), "{:?}", diagnostic.stderr);
    assert!(!directory.path().join("unused").exists());
    let status = replication::status(&database).await;
    assert_eq!(status.generation_id.unwrap().to_string(), generation);
    assert_eq!(
        status.remote.unwrap().acknowledged_txid.as_deref(),
        Some(second.txid.as_str())
    );
    insert_probe(&database, 3, "not captured").await;
    let database = Arc::new(database);
    let generations_path = "/api/v1/admin/replication/remote/generations";
    let list =
        recovery_drill::admin_request(database.clone(), &key_path, &item, generations_path, None)
            .await;
    assert_eq!(
        list,
        serde_json::json!({"data":[generation],"has_more":false})
    );
    let older = recovery_drill::admin_request(
        database.clone(),
        &key_path,
        &item,
        &format!("{generations_path}?cursor={generation}"),
        None,
    )
    .await;
    assert_eq!(older, serde_json::json!({"data":[],"has_more":false}));
    let file_name = recovery_drill::restore_via_admin(
        database.clone(),
        &key_path,
        &item,
        serde_json::json!({"generation": generation, "txid": first.txid}),
    )
    .await;
    let generation_latest = recovery_drill::restore_via_admin(
        database.clone(),
        &key_path,
        &item,
        serde_json::json!({"generation": generation}),
    )
    .await;
    assert_eq!(
        labels(&directory.path().join("restores").join(generation_latest)),
        ["first", "second"]
    );
    assert_eq!(
        labels(&directory.path().join("restores").join(file_name)),
        ["first"]
    );
    assert_eq!(
        labels(database.database_path()),
        ["first", "second", "not captured"]
    );
    database.close().await;
    drop(database);
    directory.close().unwrap();
    let recovery_started = std::time::Instant::now();

    // A different data directory stands in for a replacement server.
    let replacement = TempDir::new().unwrap();
    let fresh = Database::open(replacement.path())
        .await
        .unwrap()
        .with_remote_replica(
            replication::RemoteReplica::new(remote_settings(&endpoint, &bucket)).unwrap(),
        );
    let restored = replication::restore_latest_from_remote(&fresh)
        .await
        .unwrap();
    let path = replacement
        .path()
        .join("restores")
        .join(&restored.file_name);
    assert_ne!(path, fresh.database_path());
    assert_eq!(labels(&path), vec!["first".to_owned(), "second".to_owned()]);
    let install = TempDir::new().unwrap();
    let output = install.path().join("puxiri.sqlite3");
    let settings = remote_settings(&endpoint, &bucket);
    let mut cli = replication_cli(&settings);
    cli.args(["restore-remote", "--output"]).arg(&output);
    assert!(cli.status().unwrap().success());
    assert!(
        !cli.status().unwrap().success(),
        "must not overwrite an existing file"
    );
    assert_eq!(labels(&output), labels(&path));
    let diagnostic = std::process::Command::new(env!("CARGO_BIN_EXE_puxiri"))
        .args(["doctor", "--data-dir"])
        .arg(install.path())
        .output()
        .unwrap();
    assert!(diagnostic.status.success(), "{:?}", diagnostic.stderr);
    let report: serde_json::Value = serde_json::from_slice(&diagnostic.stdout).unwrap();
    assert_eq!(report["ok"], true);
    let recovered = Arc::new(Database::open(install.path()).await.unwrap());
    recovery_drill::verify(recovered, &key_path, item).await;
    eprintln!(
        "Recovered through txid {} in {:?}",
        second.txid,
        recovery_started.elapsed()
    );
}

fn rotating_policy(retained: usize) -> replication::ReplicationPolicy {
    replication::ReplicationPolicy {
        capture_interval: None,
        generation_age: Duration::ZERO,
        retained_generations: NonZeroUsize::new(retained).unwrap(),
    }
}

fn local_generations(root: &Path) -> usize {
    std::fs::read_dir(root.join("replication").join("generations"))
        .unwrap()
        .filter(|entry| entry.as_ref().unwrap().file_type().unwrap().is_dir())
        .count()
}

#[tokio::test]
async fn a_due_generation_starts_from_a_fresh_snapshot_and_drops_the_previous_one() {
    let directory = TempDir::new().unwrap();
    let database = Database::open(directory.path())
        .await
        .unwrap()
        .with_replication_policy(rotating_policy(1));
    for (id, label) in [(1, "first"), (2, "second"), (3, "third")] {
        insert_probe(&database, id, label).await;
        let report = replication::capture(&database).await.unwrap();
        assert!(report.generation_started);
        assert!(report.snapshot_created);
        assert_eq!(local_generations(directory.path()), 1);
    }
    let status = replication::status(&database).await;
    assert!(status.snapshot);
    assert!(status.generation_started_at_millis.is_some());
    let restored = replication::restore_latest(&database).await.unwrap();
    let path = directory.path().join("restores").join(restored.file_name);
    assert_eq!(
        labels(&path),
        vec!["first".to_owned(), "second".to_owned(), "third".to_owned()]
    );
}

#[tokio::test]
async fn a_generation_that_is_not_due_keeps_capturing_incrementally() {
    let directory = TempDir::new().unwrap();
    let database = Database::open(directory.path()).await.unwrap();
    insert_probe(&database, 1, "first").await;
    assert!(
        replication::capture(&database)
            .await
            .unwrap()
            .generation_started
    );
    insert_probe(&database, 2, "second").await;
    let second = replication::capture(&database).await.unwrap();
    assert!(!second.generation_started);
    assert!(!second.snapshot_created);
    assert_eq!(local_generations(directory.path()), 1);
}

#[tokio::test]
async fn the_scheduler_captures_on_its_interval_and_stops_on_shutdown() {
    let directory = TempDir::new().unwrap();
    let database = Arc::new(
        Database::open(directory.path())
            .await
            .unwrap()
            .with_replication_policy(replication::ReplicationPolicy {
                capture_interval: Some(Duration::from_millis(100)),
                ..replication::ReplicationPolicy::default()
            }),
    );
    insert_probe(&database, 1, "scheduled").await;
    let (stop, shutdown) = tokio::sync::watch::channel(false);
    let scheduler = replication::spawn_scheduler(Arc::clone(&database), shutdown).unwrap();
    tokio::time::timeout(Duration::from_secs(30), async {
        while replication::status(&database).await.txid.is_none() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the scheduler did not capture");
    stop.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(30), scheduler)
        .await
        .expect("the scheduler did not stop")
        .unwrap();
}

#[tokio::test]
async fn without_an_interval_no_scheduler_runs() {
    let directory = TempDir::new().unwrap();
    let database = Arc::new(
        Database::open(directory.path())
            .await
            .unwrap()
            .with_replication_policy(rotating_policy(1)),
    );
    let (_stop, shutdown) = tokio::sync::watch::channel(false);
    assert!(replication::spawn_scheduler(database, shutdown).is_none());
}

/// Runs only against a disposable S3-compatible server; see `make test-replication-s3`.
#[tokio::test]
async fn remote_retention_keeps_the_newest_generations_and_only_deletes_its_own() {
    let Ok(endpoint) = std::env::var("PUXIRI_TEST_REPLICATION_S3_ENDPOINT") else {
        eprintln!("skipped: PUXIRI_TEST_REPLICATION_S3_ENDPOINT is not set");
        return;
    };
    let bucket = format!("puxiri-retention-{}", uuid::Uuid::now_v7());
    let settings = remote_settings(&endpoint, &bucket);
    let client = test_client(&endpoint, &settings);
    client.create_bucket().bucket(&bucket).send().await.unwrap();
    enable_versioning(&client, &bucket).await;
    // Objects Puxiri did not write must survive retention.
    let foreign = [
        "installations/test/generations/not-a-generation/keep.txt",
        "installations/test/generations/00000000-0000-0000-0000-000000000001/0000/notes.ltx",
        "installations/test/generations/ffffffff-ffff-ffff-ffff-ffffffffffff/_meta/notes.json",
        // Even repository-shaped objects outside the UUIDv7 namespace are not Puxiri generations.
        "installations/test/generations/00000000-0000-4000-8000-000000000001/_meta/repository.json",
        "installations/test/generations/ffffffff-ffff-4000-8000-ffffffffffff/_meta/repository.json",
        // A newer upload which never published its manifest is not a restore point.
        "installations/test/generations/ffffffff-ffff-7fff-bfff-fffffffffffe/0000/0000000000000001-0000000000000001.ltx",
        "installations/test/notes.txt",
    ];
    for key in foreign {
        client
            .put_object()
            .bucket(&bucket)
            .key(key)
            .body(aws_sdk_s3::primitives::ByteStream::from_static(b"keep"))
            .send()
            .await
            .unwrap();
    }

    let directory = TempDir::new().unwrap();
    let database = Database::open(directory.path())
        .await
        .unwrap()
        .with_replication_policy(rotating_policy(2))
        .with_remote_replica(replication::RemoteReplica::new(settings).unwrap());
    for (id, label) in [(1, "first"), (2, "second")] {
        insert_probe(&database, id, label).await;
        let report = replication::capture(&database).await.unwrap();
        assert!(report.generation_started);
        assert!(matches!(
            report.remote,
            Some(replication::RemoteSync::Synced { .. })
        ));
    }
    let retired = replication::published_generations(&database.remote_replica().unwrap())
        .await
        .unwrap()[1];
    let retired_note = format!("installations/test/generations/{retired}/0000/notes.ltx");
    client
        .put_object()
        .bucket(&bucket)
        .key(&retired_note)
        .body(aws_sdk_s3::primitives::ByteStream::from_static(b"keep"))
        .send()
        .await
        .unwrap();
    insert_probe(&database, 3, "third").await;
    let writer = puxiri::db::admitted_write(database.pool()).await.unwrap();
    {
        let capture = replication::capture(&database);
        tokio::pin!(capture);
        assert!(futures_util::poll!(capture.as_mut()).is_pending());
    }
    writer.commit().await.unwrap();
    // Finish the pending rotation without starting yet another generation.
    let database = database.with_replication_policy(replication::ReplicationPolicy {
        retained_generations: NonZeroUsize::new(2).unwrap(),
        ..replication::ReplicationPolicy::default()
    });
    let report = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            match replication::capture(&database).await {
                Err(replication::ReplicationError::Busy) => {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                result => return result.unwrap(),
            }
        }
    })
    .await
    .unwrap();
    assert!(!report.generation_started);
    assert!(matches!(
        report.remote,
        Some(replication::RemoteSync::Synced { .. })
    ));
    let mut generations = std::collections::BTreeSet::new();
    let listed = client
        .list_objects_v2()
        .bucket(&bucket)
        .prefix("installations/test/")
        .send()
        .await
        .unwrap();
    let keys: Vec<String> = listed
        .contents()
        .iter()
        .filter_map(|object| object.key().map(ToOwned::to_owned))
        .collect();
    for key in &keys {
        if let Some(rest) = key.strip_prefix("installations/test/generations/")
            && let Some((generation, "_meta/repository.json")) = rest.split_once('/')
            && uuid::Uuid::parse_str(generation).is_ok_and(|id| id.get_version_num() == 7)
        {
            generations.insert(generation.to_owned());
        }
    }
    assert_eq!(generations.len(), 2, "{keys:?}");
    assert!(keys.contains(&retired_note));
    let settings = remote_settings(&endpoint, &bucket);
    let listing = replication_cli(&settings)
        .arg("list-replication-generations")
        .output()
        .unwrap();
    assert!(listing.status.success());
    assert_eq!(
        String::from_utf8(listing.stdout)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        generations.iter().rev().collect::<Vec<_>>()
    );
    let output = directory.path().join("older.sqlite3");
    assert!(
        replication_cli(&settings)
            .args([
                "restore-remote",
                "--generation",
                generations.first().unwrap(),
                "--output"
            ])
            .arg(&output)
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(labels(&output), ["first", "second"]);
    let history = client
        .list_object_versions()
        .bucket(&bucket)
        .prefix("installations/test/generations/")
        .send()
        .await
        .unwrap();
    let retired = history
        .delete_markers()
        .iter()
        .filter_map(|marker| marker.key())
        .find(|key| key.ends_with("/_meta/repository.json"))
        .expect("retention must hide the retired manifest");
    assert!(
        history
            .versions()
            .iter()
            .any(|version| version.key() == Some(retired)),
        "the bucket retains noncurrent versions after ordinary deletion"
    );
    for key in foreign {
        assert!(keys.iter().any(|listed| listed == key), "{key} was deleted");
    }

    let replacement = TempDir::new().unwrap();
    let fresh = Database::open(replacement.path())
        .await
        .unwrap()
        .with_remote_replica(
            replication::RemoteReplica::new(remote_settings(&endpoint, &bucket)).unwrap(),
        );
    let restored = replication::restore_latest_from_remote(&fresh)
        .await
        .unwrap();
    let path = replacement.path().join("restores").join(restored.file_name);
    assert_eq!(
        labels(&path),
        vec!["first".to_owned(), "second".to_owned(), "third".to_owned()]
    );
}

async fn enable_versioning(client: &aws_sdk_s3::Client, bucket: &str) {
    client
        .put_bucket_versioning()
        .bucket(bucket)
        .versioning_configuration(
            aws_sdk_s3::types::VersioningConfiguration::builder()
                .status(aws_sdk_s3::types::BucketVersioningStatus::Enabled)
                .build(),
        )
        .send()
        .await
        .unwrap();
}

fn test_client(endpoint: &str, settings: &replication::RemoteSettings) -> aws_sdk_s3::Client {
    aws_sdk_s3::Client::from_conf(
        aws_sdk_s3::Config::builder()
            .behavior_version_latest()
            .region(aws_sdk_s3::config::Region::new("us-east-1"))
            .endpoint_url(endpoint)
            .force_path_style(true)
            .credentials_provider(aws_credential_types::Credentials::new(
                settings.access_key_id.clone(),
                settings.secret_access_key.clone(),
                None,
                None,
                "puxiri-test",
            ))
            .build(),
    )
}
