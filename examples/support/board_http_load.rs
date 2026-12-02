use chrono::Utc;
use puxiri::{
    auth::{
        entry::DisabledMuiraExchange,
        master_key::MasterKeyStore,
        session::{SessionPolicy, SessionStore},
    },
    db::Database,
    http::{
        DEFAULT_BROWSER_API_CONCURRENCY, browser_session::BrowserSessionSecurity,
        router_with_entry_and_concurrency,
    },
    replication,
};
use reqwest::{Client, Method, header};
use serde_json::{Value, json};
use std::{path::Path, sync::Arc, time::Instant};
use tokio::{net::TcpListener, sync::Barrier, task::JoinSet};
use uuid::Uuid;

const ORIGIN: &str = "https://tracker.example.test";
struct Samples {
    latency: [Vec<u128>; 3],
    errors: [std::collections::BTreeMap<(u16, &'static str), usize>; 3],
}

impl Samples {
    fn record_error(&mut self, operation: usize, status: u16, body: &Value) {
        let cause = match body["code"].as_str() {
            Some("service_busy") => "service_busy",
            Some("storage_unavailable") => "storage_unavailable",
            _ => "other",
        };
        *self.errors[operation].entry((status, cause)).or_default() += 1;
    }
}

async fn worker(
    client: Client,
    csrf: String,
    base: String,
    issue: usize,
    targets: Vec<String>,
    barrier: Arc<Barrier>,
) -> Samples {
    let mut samples = Samples {
        latency: Default::default(),
        errors: Default::default(),
    };
    let mut version = 1;
    let paced = std::env::var_os("PUXIRI_BENCH_PACED").is_some();
    barrier.wait().await;
    if paced {
        tokio::time::sleep(std::time::Duration::from_millis(issue as u64 * 97)).await;
    }
    for round in 0..10 {
        for operation in 0..3 {
            if paced {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
            let started = Instant::now();
            let request = match operation {
                0 => client.get(format!("{base}/search?q=group7&page_size=20")),
                _ => {
                    let (method, suffix, payload) = if operation == 1 {
                        (
                            Method::PUT,
                            "text",
                            json!({"expected_version":version.to_string(),"title":format!("Worker {issue} round {round}")}),
                        )
                    } else {
                        let target = &targets[round % 2];
                        let board = base.trim_end_matches("/issues");
                        let board_response = client
                            .get(format!("{board}/board/{target}?page_size=2"))
                            .send()
                            .await
                            .unwrap();
                        if !board_response.status().is_success() {
                            let status = board_response.status().as_u16();
                            let error: Value = board_response.json().await.unwrap();
                            samples.record_error(operation, status, &error);
                            continue;
                        }
                        let page: Value = board_response.json().await.unwrap();
                        let number = issue.to_string();
                        let mut movement = json!({"expected_version":version.to_string(),"target_status_id":target});
                        if let Some(neighbor) = page["data"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .find(|card| card["issue_number"].as_str() != Some(number.as_str()))
                        {
                            movement["next_issue_id"] = neighbor["id"].clone();
                        }
                        (Method::POST, "move", movement)
                    };
                    client
                        .request(method, format!("{base}/{issue}/{suffix}"))
                        .header("origin", ORIGIN)
                        .header("x-csrf-token", &csrf)
                        .header("idempotency-key", Uuid::now_v7().to_string())
                        .json(&payload)
                }
            };
            let response = request.send().await.expect("HTTP transport failed");
            let status = response.status();
            let payload: Value = response.json().await.expect("invalid API response");
            if !status.is_success() {
                samples.record_error(operation, status.as_u16(), &payload);
                continue;
            }
            if operation == 0 {
                assert_eq!(payload["data"].as_array().unwrap().len(), 20);
            } else {
                version = payload["result_version"]
                    .as_str()
                    .unwrap()
                    .parse::<u64>()
                    .unwrap();
            }
            samples.latency[operation].push(started.elapsed().as_micros());
        }
    }
    samples
}

pub async fn run(
    db: Arc<Database>,
    directory: &Path,
    project: String,
    targets: Vec<String>,
    users: usize,
) {
    let key = MasterKeyStore::load_or_create(&directory.join("master.key")).unwrap();
    let security = BrowserSessionSecurity::new(ORIGIN, key).unwrap();
    let policy = SessionPolicy::initial(chrono::TimeDelta::minutes(5)).unwrap();
    let sessions = SessionStore::new(db.pool().clone(), policy);
    let concurrency = std::env::var("PUXIRI_BROWSER_API_CONCURRENCY")
        .map(|value| {
            value
                .parse::<u16>()
                .expect("expected a concurrency limit from 1 to 64")
        })
        .unwrap_or(DEFAULT_BROWSER_API_CONCURRENCY);
    let app = router_with_entry_and_concurrency(
        db.clone(),
        security.clone(),
        policy,
        Arc::new(DisabledMuiraExchange),
        concurrency,
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!(
        "http://{}/api/v1/projects/{project}/issues",
        listener.local_addr().unwrap()
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let barrier = Arc::new(Barrier::new(users + 1));
    let mut workers = JoinSet::new();
    for index in 0..users {
        let id = Uuid::now_v7().to_string();
        sqlx::query("INSERT INTO users (id,display_name,state,created_at,updated_at) VALUES (?,'Benchmark','active','now','now')").bind(&id).execute(db.pool()).await.unwrap();
        sqlx::query("INSERT INTO organization_members (organization_id,user_id,role,created_at) VALUES (1,?,'member','now')").bind(&id).execute(db.pool()).await.unwrap();
        sqlx::query("INSERT INTO project_members (organization_id,project_id,user_id,role,created_at) VALUES (1,?,?,'member','now')").bind(&project).bind(&id).execute(db.pool()).await.unwrap();
        let session = sessions.issue(&id, Utc::now()).await.unwrap();
        let csrf = security.csrf_token(&session.token).expose().to_owned();
        let mut headers = header::HeaderMap::new();
        headers.insert(header::HOST, "tracker.example.test".parse().unwrap());
        headers.insert(
            header::COOKIE,
            format!("__Host-puxiri_session={}", session.token.expose())
                .parse()
                .unwrap(),
        );
        let client = Client::builder()
            .no_proxy()
            .default_headers(headers)
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .unwrap();
        workers.spawn(worker(
            client,
            csrf,
            base.clone(),
            index + 1,
            targets.clone(),
            barrier.clone(),
        ));
    }
    barrier.wait().await;
    let start = Instant::now();
    let capture = tokio::spawn(async move {
        replication::capture(&db).await.unwrap();
        start.elapsed()
    });
    let mut combined = Samples {
        latency: Default::default(),
        errors: Default::default(),
    };
    while let Some(result) = workers.join_next().await {
        let sample = result.unwrap();
        for (op, times) in sample.latency.into_iter().enumerate() {
            combined.latency[op].extend(times);
            for (status, count) in &sample.errors[op] {
                *combined.errors[op].entry(*status).or_default() += count;
            }
        }
    }
    let elapsed = start.elapsed();
    println!(
        "{users} clients; concurrency={concurrency} workload_ms={} capture_ms={}",
        elapsed.as_millis(),
        capture.await.unwrap().as_millis()
    );
    for (op, name) in ["search", "edit", "move"].into_iter().enumerate() {
        let values = &mut combined.latency[op];
        values.sort_unstable();
        println!(
            "{name}: successes={} errors={:?} p95_us={:?}",
            values.len(),
            combined.errors[op],
            values
                .len()
                .checked_sub(1)
                .map(|_| values[(values.len() * 95).div_ceil(100) - 1])
        );
    }
    server.abort();
}
