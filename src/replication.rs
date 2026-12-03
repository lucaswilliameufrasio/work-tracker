//! Disaster recovery through the sibling `sqlite-replication` library.
//!
//! Capture publishes a snapshot and WAL pages into the local repository and,
//! when an S3-compatible destination is configured, uploads that chain with
//! immutable keys. Restore writes a new database file and never replaces the
//! live file.
//!
//! The library keeps every level-zero delta of a repository, so one repository
//! only grows. Puxiri bounds it with generations: after the configured age,
//! the next capture starts a new repository from a fresh snapshot under
//! `generations/{id}`. Locally only the current generation is kept. Remotely
//! the newest generations up to the retention count are kept, and older ones
//! are deleted only after the current generation is acknowledged.

use std::{
    collections::BTreeSet,
    fmt, io,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use aws_credential_types::Credentials;
use aws_sdk_s3::config::Region;
use sqlite_replication_core::{RestoreTarget, WriteGate, WritePermit};
use sqlite_replication_storage_s3::S3Store;
use uuid::Uuid;

use crate::db::{Database, ExclusivePermit, WriteAdmission};

#[derive(Debug, thiserror::Error)]
pub enum ReplicationError {
    #[error("another replication operation is in progress")]
    Busy,
    #[error("remote replication is not configured")]
    RemoteNotConfigured,
    #[error("remote replication failed: {0}")]
    Remote(io::Error),
    #[error("replication storage unavailable: {0}")]
    Unavailable(io::Error),
}

#[derive(Debug)]
pub struct CaptureReport {
    pub txid: String,
    pub transactions: u64,
    pub wal_frames: u64,
    pub snapshot_created: bool,
    /// The capture began a new generation from a fresh snapshot.
    pub generation_started: bool,
    /// Absent when no S3-compatible destination is configured.
    pub remote: Option<RemoteSync>,
}

/// The local capture is durable either way; a failed upload is retried by the next capture.
#[derive(Debug)]
pub enum RemoteSync {
    Synced {
        txid: String,
        objects_confirmed: u64,
        bytes_confirmed: u64,
    },
    Failed,
}

#[derive(Debug)]
pub struct RestoreReport {
    pub file_name: String,
}

#[derive(Debug)]
pub struct ReplicationStatus {
    pub database_bytes: Option<u64>,
    pub database_available_bytes: Option<u64>,
    pub replica_available_bytes: Option<u64>,
    pub wal_bytes: Option<u64>,
    pub snapshot: bool,
    pub generation_unavailable: bool,
    pub local_capture_failed: bool,
    pub txid: Option<String>,
    pub same_filesystem: bool,
    /// When the current generation began, in Unix milliseconds.
    pub generation_started_at_millis: Option<i64>,
    pub generation_id: Option<Uuid>,
    pub policy: ReplicationPolicy,
    /// Absent when no S3-compatible destination is configured.
    pub remote: Option<RemoteStatus>,
}

/// How often Puxiri captures by itself, and how much history it keeps.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReplicationPolicy {
    /// `None` leaves capture to an administrator.
    pub capture_interval: Option<Duration>,
    /// Age after which the next capture starts a new generation.
    pub generation_age: Duration,
    /// Remote generations kept, the current one included.
    pub retained_generations: NonZeroUsize,
}

impl Default for ReplicationPolicy {
    fn default() -> Self {
        Self {
            capture_interval: Some(Duration::from_secs(300)),
            generation_age: Duration::from_secs(24 * 60 * 60),
            retained_generations: NonZeroUsize::new(7).expect("non-zero"),
        }
    }
}

#[derive(Debug)]
pub struct RemoteStatus {
    pub location: String,
    pub endpoint: Option<String>,
    pub region: String,
    pub path_style: bool,
    pub timeout_seconds: u64,
    /// The newest point this destination acknowledged after confirmed uploads.
    pub acknowledged_txid: Option<String>,
    pub acknowledged_age_seconds: Option<u64>,
    pub upload_failed: bool,
    pub retention_failed: bool,
}

/// Operator-provided settings for an S3-compatible destination.
pub struct RemoteSettings {
    pub operation_timeout: Duration,
    pub bucket: String,
    pub prefix: String,
    pub region: String,
    pub endpoint: Option<String>,
    pub path_style: bool,
    pub access_key_id: String,
    pub secret_access_key: String,
}

impl fmt::Debug for RemoteSettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RemoteSettings")
            .field("bucket", &self.bucket)
            .field("prefix", &self.prefix)
            .field("region", &self.region)
            .field("custom_endpoint", &self.endpoint.is_some())
            .field("path_style", &self.path_style)
            .finish_non_exhaustive()
    }
}

/// An S3-compatible destination for the local repository.
pub struct RemoteReplica {
    endpoint: Option<String>,
    region: String,
    path_style: bool,
    operation_timeout: Duration,
    client: aws_sdk_s3::Client,
    store: S3Store,
    bucket: String,
    prefix: String,
    remote_id: String,
    /// Cleared when a generation starts or a prune fails, so the next acknowledged upload prunes.
    pruned_generation: Mutex<Option<Uuid>>,
    upload_failed: AtomicBool,
    retention_failed: AtomicBool,
}

impl fmt::Debug for RemoteReplica {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RemoteReplica")
            .field("location", &self.location())
            .field("remote_id", &self.remote_id)
            .finish_non_exhaustive()
    }
}

impl RemoteReplica {
    pub fn new(settings: RemoteSettings) -> io::Result<Self> {
        let RemoteSettings {
            operation_timeout,
            bucket,
            prefix,
            region,
            endpoint,
            path_style,
            access_key_id,
            secret_access_key,
        } = settings;
        if bucket.trim().is_empty() || bucket.chars().any(|c| c.is_control() || c == '/') {
            return Err(invalid_input("the S3 bucket name is invalid"));
        }
        validate_prefix(&prefix)?;
        if region.trim().is_empty() || region.chars().any(char::is_control) {
            return Err(invalid_input("the S3 region is invalid"));
        }
        if let Some(endpoint) = &endpoint {
            validate_endpoint(endpoint)?;
        }
        if access_key_id.is_empty() || secret_access_key.is_empty() {
            return Err(invalid_input("S3 credentials are required"));
        }
        // Stable and non-secret: identifies the endpoint and bucket, never the credentials.
        let remote_id = match &endpoint {
            Some(endpoint) => format!("s3:{}:{bucket}", endpoint.trim_end_matches('/')),
            None => format!("s3:aws:{region}:{bucket}"),
        };
        let mut config = aws_sdk_s3::Config::builder()
            .timeout_config(
                aws_sdk_s3::config::timeout::TimeoutConfig::builder()
                    .operation_timeout(operation_timeout)
                    .build(),
            )
            .behavior_version_latest()
            .region(Region::new(region.clone()))
            .force_path_style(path_style)
            .credentials_provider(Credentials::new(
                access_key_id,
                secret_access_key,
                None,
                None,
                "puxiri-replication",
            ));
        if let Some(endpoint) = &endpoint {
            config = config.endpoint_url(endpoint);
        }
        let client = aws_sdk_s3::Client::from_conf(config.build());
        let store = S3Store::new(client.clone(), &bucket)
            .map_err(|error| invalid_input(&error.to_string()))?;
        Ok(Self {
            endpoint,
            region,
            path_style,
            operation_timeout,
            client,
            store,
            bucket,
            prefix,
            remote_id,
            pruned_generation: Mutex::new(None),
            upload_failed: AtomicBool::new(false),
            retention_failed: AtomicBool::new(false),
        })
    }

    /// Exercise a unique disposable key, never a snapshot or generation.
    pub async fn check_access(&self) -> io::Result<String> {
        let report = self.check_capabilities().await;
        let results = [
            ("PUT", report.put),
            ("HEAD", report.head),
            ("GET", report.get),
            ("DELETE", report.delete),
        ];
        let summary = results
            .iter()
            .map(|(op, ok)| format!("{op}={}", if *ok { "ok" } else { "unconfirmed" }))
            .collect::<Vec<_>>()
            .join(" ");
        let list = if report.list_generations {
            "ok"
        } else {
            "unconfirmed"
        };
        let summary = format!(
            "{summary}\nLIST generations={list}\nAnonymous GET={}",
            report.anonymous_read.label()
        );
        match report.probe_key {
            Some(key) => Err(io::Error::other(format!("{summary}; probe key: {key}"))),
            None if matches!(report.anonymous_read, AnonymousRead::Readable) => {
                Err(io::Error::new(io::ErrorKind::PermissionDenied, summary))
            }
            None if !report.list_generations => Err(io::Error::other(summary)),
            None => Ok(summary),
        }
    }
    pub(crate) async fn check_capabilities(&self) -> AccessReport {
        let key = format!("{}/checks/{}", self.prefix, Uuid::now_v7());
        let payload = Uuid::now_v7().to_string();
        let put = self
            .client
            .put_object()
            .bucket(&self.bucket)
            .key(&key)
            .body(payload.as_bytes().to_vec().into())
            .send()
            .await;
        let version = put.as_ref().ok().and_then(|output| output.version_id());
        let head = self
            .client
            .head_object()
            .bucket(&self.bucket)
            .key(&key)
            .set_version_id(version.map(str::to_owned))
            .send()
            .await;
        let read = self
            .client
            .get_object()
            .bucket(&self.bucket)
            .key(&key)
            .set_version_id(version.map(str::to_owned))
            .range(format!("bytes=0-{}", payload.len()))
            .send()
            .await;
        let matches = match read {
            Ok(object) => tokio::time::timeout(
                self.operation_timeout,
                probe_body_matches(object.body, payload.as_bytes()),
            )
            .await
            .unwrap_or(false),
            Err(_) => false,
        };
        let anonymous_read = if put.is_ok() && matches {
            self.check_anonymous_read(&key, payload.as_bytes()).await
        } else {
            AnonymousRead::Inconclusive
        };
        let delete = self
            .client
            .delete_object()
            .bucket(&self.bucket)
            .key(&key)
            .set_version_id(version.map(str::to_owned))
            .send()
            .await;
        let put = put.is_ok();
        let head = head.is_ok_and(|h| h.content_length() == Some(payload.len() as i64));
        // S3 accepts DELETE for nonexistent keys. That response only confirms
        // removal capability when the probe object was created or observed.
        let delete = delete.is_ok() && (put || head || matches);
        // Listing policies can restrict the requested prefix. Use the same
        // prefix as restoration and retention, rather than the probe key.
        let list_generations = self
            .store
            .list_page(&self.generations_prefix(), None, 1)
            .await
            .is_ok();
        AccessReport {
            put,
            head,
            get: matches,
            delete,
            list_generations,
            anonymous_read,
            probe_key: (!(put && head && matches && delete)).then_some(key),
        }
    }

    async fn check_anonymous_read(&self, key: &str, expected: &[u8]) -> AnonymousRead {
        use aws_sdk_s3::presigning::PresigningConfig;
        let Ok(presigning) = PresigningConfig::expires_in(Duration::from_secs(60)) else {
            return AnonymousRead::Inconclusive;
        };
        // Let the SDK resolve path/virtual-hosted addressing. Never transmit
        // its signature, query parameters or headers on the anonymous request.
        let Ok(request) = self
            .client
            .get_object()
            .bucket(&self.bucket)
            .key(key)
            .presigned(presigning)
            .await
        else {
            return AnonymousRead::Inconclusive;
        };
        let Ok(mut url) = reqwest::Url::parse(request.uri()) else {
            return AnonymousRead::Inconclusive;
        };
        url.set_query(None);
        let Ok(client) = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(self.operation_timeout)
            .build()
        else {
            return AnonymousRead::Inconclusive;
        };
        let Ok(mut response) = client
            .get(url)
            .header(
                reqwest::header::RANGE,
                format!("bytes=0-{}", expected.len()),
            )
            .send()
            .await
        else {
            return AnonymousRead::Inconclusive;
        };
        if response.status() == reqwest::StatusCode::FORBIDDEN {
            return AnonymousRead::Denied;
        }
        if !response.status().is_success() {
            return AnonymousRead::Inconclusive;
        }
        let mut remaining = expected;
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) => match remaining.strip_prefix(chunk.as_ref()) {
                    Some(rest) => remaining = rest,
                    None => return AnonymousRead::Inconclusive,
                },
                Ok(None) if remaining.is_empty() => return AnonymousRead::Readable,
                Ok(None) | Err(_) => return AnonymousRead::Inconclusive,
            }
        }
    }

    fn generations_prefix(&self) -> String {
        format!("{}/{GENERATIONS}/", self.prefix)
    }

    fn generation_prefix(&self, generation: Uuid) -> String {
        format!("{}/{GENERATIONS}/{generation}", self.prefix)
    }

    pub fn location(&self) -> String {
        format!("s3://{}/{}", self.bucket, self.prefix)
    }
}

struct ProductGate {
    admission: Arc<WriteAdmission>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum AnonymousRead {
    Denied,
    Readable,
    Inconclusive,
}

impl AnonymousRead {
    fn label(&self) -> &'static str {
        match self {
            Self::Denied => "denied",
            Self::Readable => "readable",
            Self::Inconclusive => "inconclusive",
        }
    }
}

#[derive(serde::Serialize)]
pub(crate) struct AccessReport {
    put: bool,
    head: bool,
    get: bool,
    delete: bool,
    list_generations: bool,
    anonymous_read: AnonymousRead,
    #[serde(skip_serializing_if = "Option::is_none")]
    probe_key: Option<String>,
}

/// Once a probe starts writing, finish its cleanup even if the HTTP request is dropped.
pub(crate) async fn check_remote_access(
    database: Arc<Database>,
) -> Result<AccessReport, ReplicationError> {
    let remote = database
        .remote_replica()
        .ok_or(ReplicationError::RemoteNotConfigured)?;
    tokio::spawn(async move {
        let _operation = database
            .replication_lock()
            .try_lock()
            .map_err(|_| ReplicationError::Busy)?;
        Ok(remote.check_capabilities().await)
    })
    .await
    .map_err(|e| ReplicationError::Unavailable(io::Error::other(e)))?
}

async fn probe_body_matches(
    mut body: aws_sdk_s3::primitives::ByteStream,
    mut expected: &[u8],
) -> bool {
    while let Some(chunk) = body.next().await {
        let Ok(chunk) = chunk else {
            return false;
        };
        let Some(remaining) = expected.strip_prefix(chunk.as_ref()) else {
            return false;
        };
        expected = remaining;
    }
    expected.is_empty()
}

struct ProductPermit {
    _inner: ExclusivePermit,
}

impl WriteGate for ProductGate {
    type Permit = ProductPermit;

    fn acquire(&self) -> io::Result<Self::Permit> {
        Ok(ProductPermit {
            _inner: self.admission.acquire_exclusive()?,
        })
    }
}

impl WritePermit for ProductPermit {
    fn release(self) -> io::Result<()> {
        drop(self);
        Ok(())
    }
}

const GENERATIONS: &str = "generations";
const CURRENT_GENERATION: &str = "current-generation";

pub async fn status(database: &Database) -> ReplicationStatus {
    let source = database.database_path().to_path_buf();
    let root = database.replication_dir().to_path_buf();
    let policy = database.replication_policy();
    let remote = database.remote_replica();
    let fallback_policy = policy;
    let mut status =
        tokio::task::spawn_blocking(move || read_status(&source, &root, policy, remote.as_deref()))
            .await
            .unwrap_or(ReplicationStatus {
                database_bytes: None,
                database_available_bytes: None,
                replica_available_bytes: None,
                wal_bytes: None,
                generation_unavailable: true,
                local_capture_failed: false,
                snapshot: false,
                txid: None,
                same_filesystem: true,
                generation_started_at_millis: None,
                generation_id: None,
                policy: fallback_policy,
                remote: None,
            });
    status.local_capture_failed = database.local_capture_failed.load(Ordering::Relaxed);
    status
}

/// Captures into the current generation, starting a new one when it is due,
/// then uploads and prunes when an S3-compatible destination is configured.
pub async fn capture(database: &Database) -> Result<CaptureReport, ReplicationError> {
    let operation = Arc::clone(database.replication_lock())
        .try_lock_owned()
        .map_err(|_| ReplicationError::Busy)?;
    let source = database.database_path().to_path_buf();
    let root = database.replication_dir().to_path_buf();
    let admission = database.admission();
    let policy = database.replication_policy();
    let local_capture_failed = Arc::clone(&database.local_capture_failed);
    let ((mut report, generation), _operation) = {
        let root = root.clone();
        // Canceling the waiting request cannot stop a blocking capture.
        // Keep the guard in the worker until it returns, then through S3 sync.
        tokio::task::spawn_blocking(move || {
            let captured = capture_blocking(&source, &root, admission, policy);
            if !matches!(captured, Err(ReplicationError::Busy)) {
                local_capture_failed.store(captured.is_err(), Ordering::Relaxed);
            }
            captured.map(|captured| (captured, operation))
        })
        .await
        .map_err(|error| ReplicationError::Unavailable(io::Error::other(error)))??
    };
    if let Some(remote) = database.remote_replica() {
        let repository = generation_dir(&root, generation);
        report.remote = Some(sync_and_prune(&remote, &repository, generation, policy).await);
    }
    Ok(report)
}

async fn sync_and_prune(
    remote: &RemoteReplica,
    repository: &Path,
    generation: Uuid,
    policy: ReplicationPolicy,
) -> RemoteSync {
    let prefix = remote.generation_prefix(generation);
    let watermark = sqlite_replication_spool::read_watermark(repository)
        .ok()
        .map(|watermark| watermark.txid);
    let acknowledged = acknowledged_txid(repository, &remote.remote_id, &prefix);
    let synced = if watermark.is_some() && watermark == acknowledged {
        // Nothing new since the last confirmed upload; skip listing and re-checking every object.
        RemoteSync::Synced {
            txid: watermark.unwrap_or_default().to_string(),
            objects_confirmed: 0,
            bytes_confirmed: 0,
        }
    } else {
        match sqlite_replication_core::sync_to_s3(
            &remote.store,
            repository,
            &prefix,
            &remote.remote_id,
        )
        .await
        {
            Ok(synced) => RemoteSync::Synced {
                txid: synced.txid.to_string(),
                objects_confirmed: u64::try_from(synced.objects_confirmed).unwrap_or(u64::MAX),
                bytes_confirmed: synced.bytes_confirmed,
            },
            Err(error) => {
                tracing::warn!(%error, location = %remote.location(), "replication upload failed");
                remote.upload_failed.store(true, Ordering::Relaxed);
                return RemoteSync::Failed;
            }
        }
    };
    // A local rotation can finish after its caller was canceled, before S3
    // synchronization runs. Track the generation itself rather than the
    // capture report's indication that a rotation started in this call.
    if *remote.pruned_generation.lock().expect("retention state") != Some(generation) {
        // Retention is reported independently from confirmation of the upload.
        match prune_remote(remote, generation, policy.retained_generations).await {
            Ok(removed) => {
                remote.retention_failed.store(false, Ordering::Relaxed);
                *remote.pruned_generation.lock().expect("retention state") = Some(generation);
                if removed > 0 {
                    tracing::info!(removed, location = %remote.location(), "old replication generations removed");
                }
            }
            Err(error) => {
                remote.retention_failed.store(true, Ordering::Relaxed);
                tracing::warn!(%error, location = %remote.location(), "replication retention failed");
            }
        }
    }
    remote.upload_failed.store(false, Ordering::Relaxed);
    synced
}

/// Deletes remote generations older than the newest `retained`, never the current one.
/// Only called after the current generation's upload is acknowledged.
async fn prune_remote(
    remote: &RemoteReplica,
    current: Uuid,
    retained: NonZeroUsize,
) -> io::Result<usize> {
    // An interrupted upload can leave segments without its final manifest.
    // It cannot be restored and must not displace a published generation.
    let generations = published_generations(remote).await?;
    if !generations.contains(&current) {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "current generation manifest is missing from S3; retention was not applied",
        ));
    }
    let mut removed = 0;
    for generation in generations.into_iter().skip(retained.get()) {
        if generation == current {
            continue;
        }
        let prefix = format!("{}/", remote.generation_prefix(generation));
        let manifest = format!("{prefix}_meta/repository.json");
        let mut segments = Vec::new();
        let mut manifest_present = false;
        // Complete the listing before deleting any keys. Continuation tokens
        // from S3-compatible servers may not survive mutation during traversal.
        visit_remote_keys(remote, &prefix, |key| {
            if key == manifest {
                manifest_present = true;
            } else if key.strip_prefix(&prefix).is_some_and(is_replication_object) {
                segments.push(key.to_owned());
            }
        })
        .await?;
        if !manifest_present {
            continue;
        }
        // Leave the manifest discoverable if deleting any segment fails.
        for keys in segments
            .chunks(1000)
            .chain(std::iter::once(std::slice::from_ref(&manifest)))
        {
            remote
                .store
                .delete_batch(keys)
                .await
                .map_err(|error| io::Error::other(error.to_string()))?;
        }
        removed += 1;
    }
    Ok(removed)
}

fn is_replication_object(relative: &str) -> bool {
    if relative == "_meta/repository.json" {
        return true;
    }
    let Some((level, name)) = relative.split_once('/') else {
        return false;
    };
    let Some((first, last)) = name
        .strip_suffix(".ltx")
        .and_then(|stem| stem.split_once('-'))
    else {
        return false;
    };
    let hex = |value: &str, width: usize| {
        value.len() == width
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    hex(level, 4) && hex(first, 16) && hex(last, 16) && first != "0000000000000000" && first <= last
}

/// Ignore unrelated keys even when their parent is a canonical generation UUID.
async fn visit_generation_objects(
    remote: &RemoteReplica,
    mut visit: impl FnMut(Uuid, &str),
) -> io::Result<()> {
    let prefix = remote.generations_prefix();
    visit_remote_keys(remote, &prefix, |key| {
        if let Some((segment, rest)) = key
            .strip_prefix(&prefix)
            .and_then(|relative| relative.split_once('/'))
            && let Some(generation) = parse_generation_id(segment)
            && is_replication_object(rest)
        {
            visit(generation, key);
        }
    })
    .await
}

async fn visit_remote_keys(
    remote: &RemoteReplica,
    prefix: &str,
    mut visit: impl FnMut(&str),
) -> io::Result<()> {
    let mut cursor: Option<String> = None;
    let mut seen_tokens = std::collections::HashSet::new();
    loop {
        let page = remote
            .store
            .list_page(prefix, cursor.as_deref(), 1000)
            .await
            .map_err(|error| io::Error::other(error.to_string()))?;
        for object in page.contents() {
            if let Some(key) = object.key() {
                visit(key);
            }
        }
        if page.is_truncated() != Some(true) {
            break;
        }
        let next = page
            .next_continuation_token()
            .filter(|token| !token.is_empty())
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "truncated S3 listing omitted its continuation token",
                )
            })?;
        if !seen_tokens.insert(next.to_owned()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "S3 listing repeated a continuation token",
            ));
        }
        cursor = Some(next.to_owned());
    }
    Ok(())
}

pub async fn restore_latest(database: &Database) -> Result<RestoreReport, ReplicationError> {
    let operation = Arc::clone(database.replication_lock())
        .try_lock_owned()
        .map_err(|_| ReplicationError::Busy)?;
    let root = database.replication_dir().to_path_buf();
    let restores = database.data_dir().join("restores");
    let live = database.database_path().to_path_buf();
    tokio::task::spawn_blocking(move || {
        let _operation = operation;
        restore_blocking(&root, &restores, &live)
    })
    .await
    .map_err(|error| ReplicationError::Unavailable(io::Error::other(error)))?
}

/// Downloads the newest complete remote generation into temporary space,
/// verifies it, and restores its newest point into a new file. The live
/// database is not replaced.
pub async fn restore_latest_from_remote(
    database: &Database,
) -> Result<RestoreReport, ReplicationError> {
    restore_remote_generation(database, None, None).await
}

pub async fn published_generations(remote: &RemoteReplica) -> io::Result<Vec<Uuid>> {
    let mut generations = BTreeSet::new();
    visit_generation_objects(remote, |generation, key| {
        if key.ends_with("/_meta/repository.json") {
            generations.insert(generation);
        }
    })
    .await?;
    Ok(generations.into_iter().rev().collect())
}

pub(crate) async fn published_generation_page(
    database: &Database,
    before: Option<Uuid>,
    limit: usize,
) -> Result<Vec<Uuid>, ReplicationError> {
    let remote = database
        .remote_replica()
        .ok_or(ReplicationError::RemoteNotConfigured)?;
    let _operation = database
        .replication_lock()
        .try_lock()
        .map_err(|_| ReplicationError::Busy)?;
    let mut generations = BTreeSet::new();
    visit_generation_objects(&remote, |generation, key| {
        if key.ends_with("/_meta/repository.json")
            && before.is_none_or(|before| generation < before)
        {
            generations.insert(generation);
            if generations.len() > limit {
                generations.pop_first();
            }
        }
    })
    .await
    .map_err(ReplicationError::Remote)?;
    Ok(generations.into_iter().rev().collect())
}

pub async fn restore_remote_generation(
    database: &Database,
    generation: Option<Uuid>,
    txid: Option<u64>,
) -> Result<RestoreReport, ReplicationError> {
    if txid.is_some() && (generation.is_none() || txid == Some(0)) {
        return Err(ReplicationError::Remote(invalid_input(
            "an exact restore requires a generation and positive transaction ID",
        )));
    }
    let remote = database
        .remote_replica()
        .ok_or(ReplicationError::RemoteNotConfigured)?;
    let _operation = database
        .replication_lock()
        .try_lock()
        .map_err(|_| ReplicationError::Busy)?;
    let prefix = match generation {
        Some(id) if id.get_version_num() == 7 && id.get_variant() == uuid::Variant::RFC4122 => {
            remote.generation_prefix(id)
        }
        Some(_) => {
            return Err(ReplicationError::Remote(invalid_input(
                "expected a UUIDv7 generation",
            )));
        }
        None => newest_remote_repository(&remote)
            .await
            .map_err(ReplicationError::Remote)?,
    };
    let restores = database.data_dir().join("restores");
    let (file_name, destination) =
        new_restore_destination(&restores, database.database_path()).map_err(map_io)?;
    let target = txid.map_or_else(latest_target, RestoreTarget::Txid);
    sqlite_replication_core::restore_from_s3(&remote.store, &prefix, &destination, target)
        .await
        .map_err(|error| {
            if error.kind() == io::ErrorKind::WouldBlock {
                ReplicationError::Busy
            } else {
                ReplicationError::Remote(error)
            }
        })?;
    Ok(RestoreReport { file_name })
}

/// The newest generation whose manifest was published, which `sync_to_s3` does
/// last. Falls back to a repository written directly under the prefix before
/// generations existed.
async fn newest_remote_repository(remote: &RemoteReplica) -> io::Result<String> {
    let mut complete = None;
    visit_generation_objects(remote, |generation, key| {
        if key.ends_with("/_meta/repository.json") {
            complete = complete.max(Some(generation));
        }
    })
    .await?;
    if let Some(generation) = complete {
        return Ok(remote.generation_prefix(generation));
    }
    let legacy = format!("{}/_meta/repository.json", remote.prefix);
    match remote.store.head(&legacy).await {
        Ok(_) => Ok(remote.prefix.clone()),
        Err(error) if error.kind == sqlite_replication_storage_s3::ErrorKind::NotFound => {
            Err(io::Error::new(
                io::ErrorKind::NotFound,
                "no replicated generation was found at the S3 destination",
            ))
        }
        Err(error) => Err(io::Error::other(error)),
    }
}

fn read_status(
    source: &Path,
    root: &Path,
    policy: ReplicationPolicy,
    remote: Option<&RemoteReplica>,
) -> ReplicationStatus {
    let current = current_generation(root);
    let repository = match &current {
        Ok(Some(generation)) => checked_generation_dir(root, *generation).ok(),
        Ok(None) => Some(root.to_path_buf()),
        Err(_) => None,
    };
    let invalid_pointer = current.is_err();
    let generation = current.ok().flatten();
    let snapshot = repository
        .as_ref()
        .is_some_and(|path| sqlite_replication_core::initial_snapshot_path(path).is_file());
    let txid = repository
        .as_ref()
        .and_then(|path| sqlite_replication_spool::read_watermark(path).ok())
        .map(|watermark| watermark.txid.to_string());
    let remote = remote.map(|remote| {
        // An acknowledgement written for another destination or generation says nothing about this one.
        let acknowledged = generation
            .and_then(|generation| {
                acknowledged_txid(
                    repository.as_ref()?,
                    &remote.remote_id,
                    &remote.generation_prefix(generation),
                )
            })
            .map(|txid| txid.to_string());
        let acknowledged_age_seconds = acknowledged.as_ref().and_then(|_| {
            std::fs::metadata(repository.as_ref()?.join("_meta/remote-ack.json"))
                .ok()?
                .modified()
                .ok()?
                .elapsed()
                .ok()
                .map(|elapsed| elapsed.as_secs())
        });
        RemoteStatus {
            location: remote.location(),
            endpoint: remote.endpoint.clone(),
            region: remote.region.clone(),
            path_style: remote.path_style,
            timeout_seconds: remote.operation_timeout.as_secs(),
            acknowledged_txid: acknowledged,
            acknowledged_age_seconds,
            upload_failed: remote.upload_failed.load(Ordering::Relaxed),
            retention_failed: remote.retention_failed.load(Ordering::Relaxed),
        }
    });
    let mut wal = source.as_os_str().to_owned();
    wal.push("-wal");
    let wal_bytes = match std::fs::metadata(wal) {
        Ok(metadata) => Some(metadata.len()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Some(0),
        Err(_) => None,
    };
    ReplicationStatus {
        database_bytes: std::fs::metadata(source).ok().map(|meta| meta.len()),
        database_available_bytes: available_bytes(source),
        replica_available_bytes: available_bytes(root),
        wal_bytes,
        generation_unavailable: invalid_pointer || (generation.is_some() && !snapshot),
        local_capture_failed: false,
        snapshot,
        txid,
        same_filesystem: same_filesystem(source, root),
        generation_started_at_millis: generation.and_then(generation_started_millis),
        generation_id: generation,
        policy,
        remote,
    }
}

fn acknowledged_txid(repository: &Path, remote_id: &str, prefix: &str) -> Option<u64> {
    sqlite_replication_spool::read_remote_ack(repository)
        .ok()
        .filter(|ack| ack.remote_id == remote_id && ack.prefix == prefix)
        .map(|ack| ack.txid)
}

fn capture_blocking(
    source: &Path,
    root: &Path,
    admission: Arc<WriteAdmission>,
    policy: ReplicationPolicy,
) -> Result<(CaptureReport, Uuid), ReplicationError> {
    let gate = ProductGate { admission };
    let mut current = current_generation(root).map_err(map_io)?;
    if let Some(id) = current {
        match checked_generation_dir(root, id) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => current = None,
            Err(error) => return Err(map_io(error)),
        }
    }
    let due = match current.and_then(generation_started_millis) {
        None => true,
        Some(started) => {
            let age = i64::try_from(policy.generation_age.as_millis()).unwrap_or(i64::MAX);
            chrono::Utc::now().timestamp_millis() >= started.saturating_add(age)
        }
    };
    if due {
        match start_generation(source, root, &gate) {
            Ok((generation, captured)) => {
                if let Some(previous) = current {
                    // The new snapshot holds everything the previous generation did.
                    if let Err(error) = std::fs::remove_dir_all(generation_dir(root, previous)) {
                        tracing::warn!(%error, %previous, "previous replication generation was not removed");
                    }
                }
                return Ok((report(captured, true, true)?, generation));
            }
            Err(ReplicationError::Unavailable(error)) if current.is_some() => {
                if current_generation(root).map_err(map_io)? != current {
                    return Err(ReplicationError::Unavailable(error));
                }
                // Keep protecting the database in the generation that still works.
                tracing::warn!(%error, "new replication generation failed; capturing into the current one");
            }
            Err(error) => return Err(error),
        }
    }
    let generation = current.expect("a generation exists when none is due");
    let repository = generation_dir(root, generation);
    let captured =
        sqlite_replication_core::capture_once(source, &repository, &gate).map_err(map_io)?;
    Ok((report(captured, false, false)?, generation))
}

fn start_generation(
    source: &Path,
    root: &Path,
    gate: &ProductGate,
) -> Result<(Uuid, sqlite_replication_core::CaptureResult), ReplicationError> {
    let generation = Uuid::now_v7();
    let repository = generation_dir(root, generation);
    let generations = root.join(GENERATIONS);
    match require_local_directory(&generations) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            crate::db::create_private_directory(&generations).map_err(map_io)?;
        }
        Err(error) => return Err(map_io(error)),
    }
    crate::db::create_private_directory(&repository).map_err(map_io)?;
    let started = sqlite_replication_core::snapshot(source, &repository)
        .and_then(|_| sqlite_replication_core::capture_once(source, &repository, gate))
        .and_then(|captured| {
            std::fs::File::open(root.join(GENERATIONS))?
                .sync_all()
                .map(|()| captured)
        })
        .and_then(|captured| write_current_generation(root, generation).map(|()| captured));
    match started {
        Ok(captured) => {
            // The pointer is visible after rename. A directory sync failure
            // makes its durability uncertain; preserve both generations.
            std::fs::File::open(root)
                .and_then(|dir| dir.sync_all())
                .map_err(map_io)?;
            Ok((generation, captured))
        }
        Err(error) => {
            // An unfinished generation is never pointed to; remove it so it cannot be mistaken for one.
            let _ = std::fs::remove_dir_all(&repository);
            Err(map_io(error))
        }
    }
}

fn report(
    captured: sqlite_replication_core::CaptureResult,
    snapshot_created: bool,
    generation_started: bool,
) -> Result<CaptureReport, ReplicationError> {
    let transactions = u64::try_from(captured.transactions).map_err(|_| {
        ReplicationError::Unavailable(io::Error::other(
            "captured transaction count does not fit in u64",
        ))
    })?;
    Ok(CaptureReport {
        txid: captured.txid.to_string(),
        transactions,
        wal_frames: u64::from(captured.wal_frames),
        snapshot_created,
        generation_started,
        remote: None,
    })
}

fn generation_dir(root: &Path, generation: Uuid) -> PathBuf {
    root.join(GENERATIONS).join(generation.to_string())
}

fn require_local_directory(path: &Path) -> io::Result<()> {
    if !std::fs::symlink_metadata(path)?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "replication generation path is not a directory",
        ));
    }
    Ok(())
}

fn checked_generation_dir(root: &Path, generation: Uuid) -> io::Result<PathBuf> {
    require_local_directory(&root.join(GENERATIONS))?;
    let path = generation_dir(root, generation);
    require_local_directory(&path)?;
    Ok(path)
}

fn parse_generation_id(text: &str) -> Option<Uuid> {
    let generation = Uuid::parse_str(text).ok()?;
    (generation.get_version_num() == 7
        && generation.get_variant() == uuid::Variant::RFC4122
        && generation.hyphenated().to_string() == text)
        .then_some(generation)
}

fn generation_started_millis(generation: Uuid) -> Option<i64> {
    let (seconds, nanos) = generation.get_timestamp()?.to_unix();
    i64::try_from(seconds)
        .ok()?
        .checked_mul(1000)?
        .checked_add(i64::from(nanos / 1_000_000))
}

fn current_generation(root: &Path) -> io::Result<Option<Uuid>> {
    use std::io::Read;

    const MAX_POINTER_BYTES: u64 = 128;
    let file = match rustix::fs::open(
        root.join(CURRENT_GENERATION),
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::NONBLOCK
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    ) {
        Ok(fd) => std::fs::File::from(fd),
        Err(rustix::io::Errno::NOENT) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "current generation pointer is not a regular file",
        ));
    }
    let mut text = String::new();
    file.take(MAX_POINTER_BYTES + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX_POINTER_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "current generation pointer is too large",
        ));
    }
    let generation = parse_generation_id(text.trim())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid current generation"))?;
    Ok(Some(generation))
}

/// Replaces the pointer atomically so a crash leaves the old or the new generation, never neither.
fn write_current_generation(root: &Path, generation: Uuid) -> io::Result<()> {
    use std::io::Write;
    let staged = root.join(format!(".{CURRENT_GENERATION}-{}", Uuid::now_v7()));
    let written = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staged)?;
        file.write_all(generation.to_string().as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&staged, root.join(CURRENT_GENERATION))
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    written
}

fn restore_blocking(
    root: &Path,
    restores: &Path,
    live: &Path,
) -> Result<RestoreReport, ReplicationError> {
    // Before generations existed, the repository lived directly in the root.
    let repository = match current_generation(root).map_err(map_io)? {
        Some(generation) => checked_generation_dir(root, generation).map_err(map_io)?,
        None => root.to_path_buf(),
    };
    let (file_name, destination) = new_restore_destination(restores, live).map_err(map_io)?;
    sqlite_replication_core::restore_to_target(&repository, &destination, latest_target())
        .map_err(map_io)?;
    Ok(RestoreReport { file_name })
}

/// Captures on the policy's interval until `shutdown` changes. A capture in
/// progress finishes before the task ends. Returns `None` when the policy has no interval.
pub fn spawn_scheduler(
    database: Arc<Database>,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) -> Option<tokio::task::JoinHandle<()>> {
    let interval = database.replication_policy().capture_interval?;
    Some(tokio::spawn(async move {
        let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + interval, interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = ticker.tick() => {}
                _ = shutdown.changed() => break,
            }
            match capture(&database).await {
                Ok(report) => tracing::debug!(
                    txid = %report.txid,
                    generation_started = report.generation_started,
                    "scheduled replication capture"
                ),
                Err(ReplicationError::Busy) => {
                    tracing::debug!(
                        "scheduled replication capture skipped: another operation is running"
                    );
                }
                Err(error) => tracing::warn!(?error, "scheduled replication capture failed"),
            }
        }
    }))
}

fn new_restore_destination(
    restores: &Path,
    live: &Path,
) -> io::Result<(String, std::path::PathBuf)> {
    crate::db::create_private_directory(restores)?;
    let file_name = format!("restore-{}.sqlite3", Uuid::now_v7());
    if Path::new(&file_name).components().count() != 1 {
        return Err(invalid_input(
            "restore file name is not a single path component",
        ));
    }
    let destination = restores.join(&file_name);
    if destination == live || destination.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "restore destination is not a new file",
        ));
    }
    Ok((file_name, destination))
}

fn latest_target() -> RestoreTarget {
    // Latest means the highest verified TXID, even if the recovery host's clock is behind.
    RestoreTarget::AtOrBeforeTimestampMillis(i64::MAX)
}

/// Mirrors the library's prefix rule so a bad setting fails at startup, not at the first upload.
fn validate_prefix(prefix: &str) -> io::Result<()> {
    // A successful check under /checks must also leave room for an LTX key.
    const LTX_SUFFIX: &str = "/generations/00000000-0000-0000-0000-000000000000/0000/0000000000000000-0000000000000000.ltx";
    if prefix.len() > 1024 - LTX_SUFFIX.len() {
        return Err(invalid_input(
            "the S3 prefix leaves insufficient space for a replication key within 1024 UTF-8 bytes",
        ));
    }
    if prefix.starts_with('/')
        || prefix.ends_with('/')
        || prefix.chars().any(char::is_control)
        || prefix
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(invalid_input(
            "the S3 prefix must be non-empty relative segments without a leading or trailing slash",
        ));
    }
    Ok(())
}

/// Plain HTTP is accepted only on loopback, for a local S3-compatible test server.
fn validate_endpoint(endpoint: &str) -> io::Result<()> {
    let Some((scheme, rest)) = endpoint.split_once("://") else {
        return Err(invalid_input("the S3 endpoint must be an http(s) URL"));
    };
    if !matches!(scheme, "http" | "https")
        || rest.starts_with('/')
        || endpoint.contains(['\\', '@', '?', '#'])
        || endpoint
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(invalid_input("the S3 endpoint is invalid"));
    }
    let url =
        reqwest::Url::parse(endpoint).map_err(|_| invalid_input("the S3 endpoint is invalid"))?;
    let host = url
        .host_str()
        .ok_or_else(|| invalid_input("the S3 endpoint needs a host"))?;
    if scheme == "http" && !matches!(host, "localhost" | "127.0.0.1" | "[::1]") {
        return Err(invalid_input(
            "the S3 endpoint must use HTTPS unless it is on loopback",
        ));
    }
    Ok(())
}

fn invalid_input(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_owned())
}

fn map_io(error: io::Error) -> ReplicationError {
    if error.kind() == io::ErrorKind::WouldBlock {
        return ReplicationError::Busy;
    }
    ReplicationError::Unavailable(error)
}

fn available_bytes(path: &Path) -> Option<u64> {
    let stat = rustix::fs::statvfs(path).ok()?;
    stat.f_bavail.checked_mul(stat.f_frsize)
}

fn same_filesystem(left: &Path, right: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let Ok(left_metadata) = std::fs::metadata(left) else {
            return true;
        };
        let Ok(right_metadata) = std::fs::metadata(right) else {
            return true;
        };
        left_metadata.dev() == right_metadata.dev()
    }
    #[cfg(not(unix))]
    {
        let _ = (left, right);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn canceled_capture_holds_operation_until_blocking_worker_finishes() {
        let directory = tempfile::TempDir::new().unwrap();
        let database = Database::open(directory.path()).await.unwrap();
        let writer = crate::db::admitted_write(database.pool()).await.unwrap();
        {
            let capture = capture(&database);
            tokio::pin!(capture);
            assert!(futures_util::poll!(capture.as_mut()).is_pending());
        }
        assert!(matches!(
            restore_latest(&database).await,
            Err(ReplicationError::Busy)
        ));
        writer.commit().await.unwrap();
        let operation =
            tokio::time::timeout(Duration::from_secs(10), database.replication_lock().lock())
                .await
                .unwrap();
        assert!(status(&database).await.snapshot);
        drop(operation);
        capture(&database).await.unwrap();
    }

    #[test]
    fn prefix_must_leave_room_for_a_full_replication_key_in_bytes() {
        let suffix = format!(
            "/{GENERATIONS}/{}/0000/{:016x}-{:016x}.ltx",
            Uuid::nil(),
            1,
            2
        );
        let limit = 1024 - suffix.len();
        let prefix = format!("{}{}", "é".repeat(limit / 2), "a".repeat(limit % 2));
        assert!(validate_prefix(&prefix).is_ok());
        assert!(validate_prefix(&format!("{prefix}a")).is_err());
    }

    fn settings() -> RemoteSettings {
        RemoteSettings {
            bucket: "puxiri-replica".into(),
            operation_timeout: Duration::from_secs(30),
            prefix: "installations/main".into(),
            region: "auto".into(),
            endpoint: Some("https://account.r2.example.test".into()),
            path_style: false,
            access_key_id: "AKIDEXAMPLE".into(),
            secret_access_key: "not-a-real-secret".into(),
        }
    }

    #[tokio::test]
    async fn anonymous_probe_sends_no_signed_query_or_credentials() {
        use axum::{
            Router,
            http::{HeaderMap, Uri},
            routing::get,
        };
        let app = Router::new().route(
            "/puxiri-replica/installations/main/checks/disposable",
            get(|uri: Uri, headers: HeaderMap| async move {
                assert!(uri.query().is_none());
                assert!(!headers.contains_key("authorization"));
                assert!(!headers.contains_key("x-amz-security-token"));
                "probe body"
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let remote = RemoteReplica::new(RemoteSettings {
            endpoint: Some(format!("http://{}", listener.local_addr().unwrap())),
            path_style: true,
            ..settings()
        })
        .unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        assert!(matches!(
            remote
                .check_anonymous_read("installations/main/checks/disposable", b"probe body")
                .await,
            AnonymousRead::Readable
        ));
        server.abort();
    }

    #[tokio::test]
    async fn retention_refuses_to_delete_when_the_current_manifest_is_missing() {
        use axum::{Router, http::Method};

        let first = Uuid::now_v7();
        let second = Uuid::now_v7();
        let current = Uuid::now_v7();
        let listing = format!(
            "<ListBucketResult><IsTruncated>false</IsTruncated>\
             <Contents><Key>installations/main/generations/{first}/_meta/repository.json</Key></Contents>\
             <Contents><Key>installations/main/generations/{second}/_meta/repository.json</Key></Contents>\
             </ListBucketResult>"
        );
        let (requests, mut received) = tokio::sync::mpsc::unbounded_channel();
        let app = Router::new().fallback(move |method: Method| async move {
            requests.send(method).unwrap();
            ([("content-type", "application/xml")], listing)
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let remote = RemoteReplica::new(RemoteSettings {
            endpoint: Some(format!("http://{}", listener.local_addr().unwrap())),
            path_style: true,
            ..settings()
        })
        .unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let error = prune_remote(&remote, current, NonZeroUsize::MIN)
            .await
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert_eq!(received.try_recv().unwrap(), Method::GET);
        assert!(received.try_recv().is_err());
        server.abort();
    }

    #[tokio::test]
    async fn interrupted_admin_request_still_cleans_up_the_probe() {
        use axum::{Router, http::StatusCode, routing::put};
        let entered = Arc::new(tokio::sync::Notify::new());
        let resume = Arc::new(tokio::sync::Notify::new());
        let deleted = Arc::new(tokio::sync::Notify::new());
        let store = Router::new().route(
            "/{*key}",
            put(|| async { StatusCode::OK })
                .head({
                    let entered = entered.clone();
                    let resume = resume.clone();
                    move || async move {
                        entered.notify_one();
                        resume.notified().await;
                        StatusCode::FORBIDDEN
                    }
                })
                .get(|| async { StatusCode::FORBIDDEN })
                .delete({
                    let deleted = deleted.clone();
                    move || async move {
                        deleted.notify_one();
                        StatusCode::NO_CONTENT
                    }
                }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut settings = settings();
        settings.endpoint = Some(format!("http://{}", listener.local_addr().unwrap()));
        settings.path_style = true;
        let server = tokio::spawn(async move { axum::serve(listener, store).await.unwrap() });
        let directory = tempfile::tempdir().unwrap();
        let database = Arc::new(
            Database::open(directory.path())
                .await
                .unwrap()
                .with_remote_replica(RemoteReplica::new(settings).unwrap()),
        );
        let request = tokio::spawn(check_remote_access(database.clone()));
        tokio::time::timeout(Duration::from_secs(10), entered.notified())
            .await
            .unwrap();
        request.abort();
        assert!(request.await.is_err());
        assert!(matches!(
            check_remote_access(database.clone()).await,
            Err(ReplicationError::Busy)
        ));
        resume.notify_one();
        tokio::time::timeout(Duration::from_secs(10), deleted.notified())
            .await
            .unwrap();
        server.abort();
    }

    #[tokio::test]
    async fn probe_requires_an_exact_body_even_if_the_endpoint_ignores_range() {
        for (body, matches) in [
            ("probe", true),
            ("prob", false),
            ("probe-extra", false),
            ("wrong", false),
        ] {
            let stream = aws_sdk_s3::primitives::ByteStream::from_static(body.as_bytes());
            assert_eq!(probe_body_matches(stream, b"probe").await, matches);
        }
    }

    #[test]
    fn location_and_remote_id_name_the_destination_without_credentials() {
        let remote = RemoteReplica::new(settings()).unwrap();
        assert_eq!(remote.location(), "s3://puxiri-replica/installations/main");
        assert_eq!(
            remote.remote_id,
            "s3:https://account.r2.example.test:puxiri-replica"
        );
        let shown = format!("{remote:?} {:?}", settings());
        assert!(!shown.contains("not-a-real-secret"));
        assert!(!shown.contains("AKIDEXAMPLE"));
    }

    #[test]
    fn aws_default_endpoint_is_identified_by_region() {
        let mut aws = settings();
        aws.endpoint = None;
        aws.region = "sa-east-1".into();
        let remote = RemoteReplica::new(aws).unwrap();
        assert_eq!(remote.remote_id, "s3:aws:sa-east-1:puxiri-replica");
    }

    #[test]
    fn invalid_prefixes_are_rejected() {
        for prefix in ["", "/a", "a/", "a//b", "a/../b", "./a"] {
            let mut bad = settings();
            bad.prefix = prefix.into();
            assert!(RemoteReplica::new(bad).is_err(), "{prefix:?} was accepted");
        }
    }

    #[test]
    fn plain_http_is_only_accepted_on_loopback() {
        for endpoint in [
            "http://127.0.0.1:9000",
            "http://localhost:9000",
            "http://[::1]:9000",
        ] {
            let mut local = settings();
            local.endpoint = Some(endpoint.into());
            assert!(RemoteReplica::new(local).is_ok(), "{endpoint} was rejected");
        }
        for endpoint in [
            "http://s3.example.test",
            "http://localhost.example.test",
            "ftp://s3.example.test",
            "https://user:pass@s3.example.test",
            "https://s3.example.test/?token=fixture",
            "https://s3.example.test/#fragment",
            "https:///some/path",
            "http://localhost:bad-port",
            "https://",
        ] {
            let mut bad = settings();
            bad.endpoint = Some(endpoint.into());
            assert!(RemoteReplica::new(bad).is_err(), "{endpoint} was accepted");
        }
    }

    #[test]
    fn credentials_and_bucket_are_required() {
        let mut missing = settings();
        missing.secret_access_key.clear();
        assert!(RemoteReplica::new(missing).is_err());
        let mut bucket = settings();
        bucket.bucket = " ".into();
        assert!(RemoteReplica::new(bucket).is_err());
    }
}
