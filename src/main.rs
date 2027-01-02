use std::{error::Error, io::IsTerminal, sync::Arc};

use chrono::Utc;
use clap::Parser;
use puxiri::auth::recaptcha::CheckboxProvider;
use puxiri::{
    auth::{master_key::MasterKeyStore, session::SessionPolicy, setup::SetupTokenStore},
    config::{Cli, Command},
    db::Database,
    http,
};
use tracing_subscriber::EnvFilter;

async fn check_checkbox(
    hostname: &str,
    provider: CheckboxProvider<'_>,
) -> Result<(), Box<dyn Error>> {
    use std::io::Read;
    if std::io::stdin().is_terminal() {
        return Err(
            "pipe the secret and challenge response on separate lines from a private source".into(),
        );
    }
    let mut input = zeroize::Zeroizing::new(String::new());
    std::io::stdin().take(16385).read_to_string(&mut input)?;
    let mut lines = input.lines();
    let (Some(secret), Some(response)) = (lines.next(), lines.next()) else {
        return Err("expected two lines on stdin".into());
    };
    if input.len() > 16384 || lines.next().is_some() {
        return Err("invalid challenge input".into());
    }
    provider.redeem(secret, response, hostname).await?;
    let label = match provider {
        CheckboxProvider::RecaptchaV2 => "reCAPTCHA v2 checkbox",
        CheckboxProvider::Hcaptcha(_) => "hCaptcha",
        CheckboxProvider::Turnstile(_) => "Turnstile",
    };
    println!("Verified {label} for {hostname}");
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    match Cli::parse().command {
        Command::Doctor { data_dir, database } => {
            doctor(&database.unwrap_or_else(|| data_dir.join("puxiri.sqlite3"))).await
        }
        Command::CaptchaStatus { data_dir } => {
            use sqlx::{
                Connection,
                sqlite::{SqliteConnectOptions, SqliteConnection},
            };
            let options = SqliteConnectOptions::new()
                .filename(data_dir.join("puxiri.sqlite3"))
                .read_only(true);
            let mut db = SqliteConnection::connect_with(&options).await?;
            let (active, last_revision, change): (Option<String>, Option<String>, i64) =
                sqlx::query_as(
                    "SELECT (SELECT revision FROM signup_captcha WHERE singleton=1),
                        (SELECT revision FROM signup_captcha_changes ORDER BY id DESC LIMIT 1),
                        (SELECT coalesce(max(id),0) FROM signup_captcha_changes)",
                )
                .fetch_one(&mut db)
                .await?;
            println!(
                "{}",
                serde_json::json!({"active_revision":active,"last_change_revision":last_revision,"change_number":change})
            );
            Ok(())
        }
        Command::SignupCaptcha {
            protect_recovery,
            protect_login,
            skip_signup,
            expected_change,
            data_dir,
            revision,
            action,
        } => {
            let db = Database::open(&data_dir).await?;
            if action == "rollback" {
                if protect_recovery || protect_login || skip_signup {
                    return Err("rollback restores the saved flows; omit protection flags".into());
                }
                puxiri::auth::captcha_draft::rollback_if_current(
                    db.pool(),
                    revision,
                    expected_change,
                )
                .await?;
            } else {
                puxiri::auth::captcha_draft::configure_if_current(
                    db.pool(),
                    revision,
                    action == "activate",
                    puxiri::auth::captcha_draft::CaptchaFlows {
                        signup: !skip_signup,
                        recovery: protect_recovery,
                        login: protect_login,
                    },
                    expected_change,
                )
                .await?;
            }
            db.close().await;
            println!("Signup CAPTCHA: {action} {revision}");
            Ok(())
        }
        Command::TestCaptchaDraft {
            data_dir,
            master_key_path,
            revision,
        } => {
            use std::io::Read;
            if std::io::stdin().is_terminal() {
                return Err("pipe a fresh widget response on stdin".into());
            }
            let mut input = zeroize::Zeroizing::new(String::new());
            std::io::stdin().take(8195).read_to_string(&mut input)?;
            let token = input
                .strip_suffix("\r\n")
                .or_else(|| input.strip_suffix('\n'))
                .unwrap_or(&input);
            if token.is_empty()
                || token.len() > 8192
                || !token.bytes().all(|b| b.is_ascii_graphic())
            {
                return Err("invalid widget response".into());
            }
            let key = installation_key(
                &master_key_path.unwrap_or_else(|| data_dir.join("master.key")),
                false,
            )?;
            let db = Database::open(&data_dir).await?;
            puxiri::auth::captcha_draft::test(db.pool(), &key, revision, token).await?;
            db.close().await;
            println!("Verified inactive CAPTCHA draft {revision}");
            Ok(())
        }
        Command::DraftCaptcha {
            data_dir,
            master_key_path,
            provider,
            hostname,
            sitekey,
        } => {
            use std::io::Read;
            if std::io::stdin().is_terminal() {
                return Err("supply the provider secret using private standard input".into());
            }
            let mut input = zeroize::Zeroizing::new(String::new());
            std::io::stdin().take(4099).read_to_string(&mut input)?;
            let secret = input
                .strip_suffix("\r\n")
                .or_else(|| input.strip_suffix('\n'))
                .unwrap_or(&input);
            let key = installation_key(
                &master_key_path.unwrap_or_else(|| data_dir.join("master.key")),
                false,
            )?;
            let db = Database::open(&data_dir).await?;
            let revision = puxiri::auth::captcha_draft::save(
                db.pool(),
                &key,
                &provider,
                &hostname,
                &sitekey,
                secret,
            )
            .await?;
            db.close().await;
            println!("Saved inactive CAPTCHA draft {revision}");
            Ok(())
        }
        Command::CheckRecaptcha { hostname } => {
            check_checkbox(&hostname, CheckboxProvider::RecaptchaV2).await
        }
        Command::CheckTurnstile { hostname, action } => {
            check_checkbox(&hostname, CheckboxProvider::Turnstile(&action)).await
        }
        Command::CheckHcaptcha { hostname, sitekey } => {
            check_checkbox(&hostname, CheckboxProvider::Hcaptcha(sitekey)).await
        }
        Command::Serve {
            bind,
            data_dir,
            master_key_path,
            browser_origin,
            browser_api_concurrency,
            replication_dir,
            replication_s3,
            replication_schedule,
        } => {
            let remote_replica = remote_replica(*replication_s3)?;
            let database = match replication_dir {
                Some(path) => Database::open_with_replication(&data_dir, &path).await?,
                None => Database::open(&data_dir).await?,
            };
            let database = database.with_replication_policy(replication_schedule.policy());
            let database = Arc::new(match remote_replica {
                Some(remote) => {
                    tracing::info!(location = %remote.location(), "replication uploads to S3");
                    database.with_remote_replica(remote)
                }
                None => database,
            });
            let master_key_path = master_key_path.unwrap_or_else(|| data_dir.join("master.key"));
            // A secret manager can supply the key so it does not live only beside the database.
            let master_key = installation_key(&master_key_path, true)?;
            let browser_entry = browser_origin.is_some();
            let activity_origin = browser_origin.clone();
            let mail =
                puxiri::mail::MailSenderStore::new(database.pool().clone(), master_key.clone());
            let router = match browser_origin {
                Some(origin) => http::router_with_entry_and_concurrency(
                    database.clone(),
                    http::browser_session::BrowserSessionSecurity::from_origin(origin, master_key),
                    SessionPolicy::initial(chrono::TimeDelta::minutes(5))?,
                    Arc::new(puxiri::auth::muira_exchange::HttpMuiraExchange),
                    browser_api_concurrency,
                ),
                None => http::router(database.clone()),
            };
            let listener = tokio::net::TcpListener::bind(bind).await?;
            let router = match std::env::var_os("PUXIRI_RESEND_WEBHOOK_KEYS_FILE") {
                Some(path) => {
                    let secrets = zeroize::Zeroizing::new(std::fs::read_to_string(path)?);
                    router.merge(http::resend_feedback::routes(database.clone(), &secrets).await?)
                }
                None => router,
            };
            tracing::info!(
                address = %listener.local_addr()?,
                browser_entry,
                "development server listening"
            );
            let (stop_replication, replication_shutdown) = tokio::sync::watch::channel(false);
            let mut mail_shutdown = replication_shutdown.clone();
            let mut trash_shutdown = replication_shutdown.clone();
            let trash_db = database.clone();
            let trash_worker = tokio::spawn(async move {
                loop {
                    if let Err(error) =
                        puxiri::issues::trash::purge_expired(trash_db.pool(), chrono::Utc::now())
                            .await
                    {
                        tracing::warn!(%error,"trash retention failed");
                    }
                    if let Err(error) =
                        puxiri::issues::notifications::expire(trash_db.pool(), chrono::Utc::now())
                            .await
                    {
                        tracing::warn!(%error,"notification retention failed");
                    }
                    if let Err(error) = puxiri::auth::rate_limit::purge_password_windows(
                        trash_db.pool(),
                        chrono::Utc::now(),
                    )
                    .await
                    {
                        tracing::warn!(%error,"password rate-limit retention failed");
                    }
                    tokio::select! {
                        _=trash_shutdown.changed()=>break,
                        _=tokio::time::sleep(std::time::Duration::from_secs(300))=>{}
                    }
                }
            });
            let mail_worker = tokio::spawn(async move {
                if let Some(origin) = activity_origin {
                    loop {
                        if let Err(error) = mail.resume_invitations().await {
                            tracing::warn!(%error, "invitation delivery recovery failed");
                        }
                        if let Err(error) = mail.resume_activity(&origin).await {
                            tracing::warn!(%error,"activity email dispatch failed");
                        }
                        if let Err(error) = mail.resume_password_resets(origin.as_str()).await {
                            tracing::warn!(%error,"password reset delivery failed");
                        }
                        if let Err(error) = mail.resume_signups(origin.as_str()).await {
                            tracing::warn!(%error,"signup email delivery failed");
                        }
                        tokio::select! {
                            _ = mail_shutdown.changed() => break,
                            _ = tokio::time::sleep(std::time::Duration::from_secs(30)) => {}
                        }
                    }
                }
            });
            let scheduler =
                puxiri::replication::spawn_scheduler(database.clone(), replication_shutdown);
            let served = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .with_graceful_shutdown(shutdown_signal())
            .await;
            // A capture in progress finishes; no new one starts.
            let _ = stop_replication.send(true);
            mail_worker.await?;
            trash_worker.await?;
            if let Some(scheduler) = scheduler
                && let Err(error) = scheduler.await
            {
                tracing::warn!(%error, "replication scheduler stopped abnormally");
            }
            database.close().await;
            served?;
            Ok(())
        }
        Command::TrashRetention { data_dir, days } => {
            let database = Database::open(&data_dir).await?;
            let mut tx = puxiri::db::admitted_write(database.pool()).await?;
            sqlx::query("UPDATE trash_retention SET days=? WHERE id=1")
                .bind(days)
                .execute(&mut **tx)
                .await?;
            tx.commit().await?;
            database.close().await;
            println!("Issue trash retention: {days} days");
            Ok(())
        }
        Command::ActivityEmailBudget { data_dir, limit } => {
            let database = Database::open(&data_dir).await?;
            let mut tx = puxiri::db::admitted_write(database.pool()).await?;
            sqlx::query("UPDATE activity_email_budget SET daily_limit=? WHERE id=1")
                .bind(limit)
                .execute(&mut **tx)
                .await?;
            tx.commit().await?;
            database.close().await;
            println!("Daily activity email attempt limit: {limit}");
            Ok(())
        }
        Command::RegistrationMode { data_dir, mode } => {
            let database = Database::open(&data_dir).await?;
            let mut tx = puxiri::db::admitted_write(database.pool()).await?;
            if !puxiri::auth::registration_policy::set_mode(&mut tx, &mode).await? {
                return Err(
                    "open registration requires Muira or local login with a configured mail sender"
                        .into(),
                );
            }
            tx.commit().await?;
            database.close().await;
            println!("Registration mode: {mode}");
            Ok(())
        }
        Command::ImportRegistrationDomains {
            data_dir,
            file,
            list_version,
        } => {
            let db = Database::open(&data_dir).await?;
            let count =
                puxiri::auth::registration_domains::import_list(db.pool(), &file, &list_version)
                    .await?;
            db.close().await;
            println!("Imported {count} disposable domains (version {list_version})");
            Ok(())
        }
        Command::RegistrationDomain {
            data_dir,
            domain,
            action,
        } => {
            let domain = puxiri::auth::registration_domains::normalize_domain(&domain)
                .ok_or("expected a DNS domain")?;
            let database = Database::open(&data_dir).await?;
            let mut tx = puxiri::db::admitted_write(database.pool()).await?;
            if action == "check" {
                match puxiri::auth::registration_domains::matching_rule(&mut tx, &domain).await? {
                    Some(rule) => {
                        let source = if rule.imported {
                            "imported list"
                        } else {
                            "explicit rule"
                        };
                        println!(
                            "{domain}: {} (rule: {}) — {source}",
                            rule.action, rule.domain
                        );
                    }
                    None => println!("{domain}: allow (no matching rule)"),
                }
            } else if action == "remove" {
                sqlx::query("DELETE FROM registration_domain_rules WHERE domain=?")
                    .bind(&domain)
                    .execute(&mut **tx)
                    .await?;
            } else {
                sqlx::query("INSERT INTO registration_domain_rules(domain,action) VALUES(?,?) ON CONFLICT(domain) DO UPDATE SET action=excluded.action").bind(&domain).bind(&action).execute(&mut **tx).await?;
            }
            tx.commit().await?;
            database.close().await;
            if action != "check" {
                println!("Registration domain rule: {action} {domain}");
            }
            Ok(())
        }
        Command::InvitationLifetime { data_dir, days } => {
            let database = Database::open(&data_dir).await?;
            let mut tx = puxiri::db::admitted_write(database.pool()).await?;
            sqlx::query("INSERT INTO invitation_lifetime(id,days) VALUES(1,?) ON CONFLICT(id) DO UPDATE SET days=excluded.days")
                .bind(days)
                .execute(&mut **tx)
                .await?;
            tx.commit().await?;
            database.close().await;
            println!("New invitation lifetime: {days} days");
            Ok(())
        }
        Command::CheckReplicationS3 { replication_s3 } => {
            let remote = remote_replica(*replication_s3)?.ok_or("S3 destination is required")?;
            println!("{}", remote.check_access().await?);
            Ok(())
        }
        Command::ListReplicationGenerations { replication_s3 } => {
            let remote = remote_replica(*replication_s3)?.ok_or("S3 destination is required")?;
            for generation in puxiri::replication::published_generations(&remote).await? {
                println!("{generation}");
            }
            Ok(())
        }
        Command::RestoreRemote {
            generation,
            txid,
            output,
            replication_s3,
        } => {
            check_restore_output(&output)?;
            let remote = remote_replica(*replication_s3)?.ok_or("S3 destination is required")?;
            let parent = output
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(std::path::Path::new("."));
            let stage = tempfile::tempdir_in(parent)?;
            let scratch = Database::open(stage.path())
                .await?
                .with_remote_replica(remote);
            let restored =
                puxiri::replication::restore_remote_generation(&scratch, generation, txid).await?;
            scratch.close().await;
            let file = stage.path().join("restores").join(restored.file_name);
            // Publish a complete restore without replacing an existing database.
            std::fs::File::open(&file)?.sync_all()?;
            check_restore_output(&output)?;
            std::fs::hard_link(file, &output)?;
            std::fs::File::open(parent)?.sync_all()?;
            println!("Recovered database: {}", output.display());
            Ok(())
        }
        Command::SetupToken { data_dir } => {
            if !std::io::stdout().is_terminal() {
                return Err("setup token is only displayed to an interactive terminal".into());
            }
            let database = Database::open(&data_dir).await?;
            let token = SetupTokenStore::new(database.pool().clone())
                .issue(Utc::now())
                .await?;
            println!("One-time setup token (save it now; it will not be shown again):");
            println!("{}", token.expose());
            database.close().await;
            Ok(())
        }
        Command::EnrollTotp {
            data_dir,
            master_key_path,
            email,
        } => {
            use puxiri::auth::{
                mfa::{TotpSecretBox, store::TotpCredentialStore},
                normalize_email_address,
            };
            if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
                return Err("authenticator enrollment requires an interactive terminal".into());
            }
            let email = normalize_email_address(&email)?;
            let db = Database::open(&data_dir).await?;
            let id:String=sqlx::query_scalar("SELECT e.user_id FROM user_emails e JOIN users u ON u.id=e.user_id JOIN password_credentials p ON p.user_id=e.user_id JOIN organization_members m ON m.user_id=e.user_id AND m.organization_id=1 WHERE e.address_key=? AND e.confirmed_at IS NOT NULL AND u.state='active' AND EXISTS(SELECT 1 FROM installation_login WHERE source='puxiri')").bind(email.key).fetch_optional(db.pool()).await?.ok_or("active local password account not found")?;
            let key = installation_key(
                &master_key_path.unwrap_or_else(|| data_dir.join("master.key")),
                false,
            )?;
            let store = TotpCredentialStore::new(db.pool().clone(), TotpSecretBox::new(key));
            let user = uuid::Uuid::parse_str(&id)?;
            let enrollment = store.begin_enrollment(user, Utc::now()).await?;
            println!(
                "Enter this setup key in your authenticator (TOTP, SHA-1, 6 digits, 30 seconds):\n{}",
                enrollment.secret_for_display()
            );
            println!("Enter the current six-digit code to activate:");
            let mut code = zeroize::Zeroizing::new(String::new());
            std::io::stdin().read_line(&mut code)?;
            let Some(codes) = store
                .confirm_with_recovery_codes(
                    user,
                    code.trim(),
                    Utc::now(),
                    puxiri::auth::recovery::RecoveryCodePolicy::new(8)?,
                )
                .await?
            else {
                return Err("code not accepted; authenticator was not activated".into());
            };
            db.close().await;
            println!("Authenticator activated.");
            println!("Save these single-use recovery codes offline. They will not be shown again:");
            for recovery_code in codes.codes() {
                println!("{recovery_code}");
            }
            Ok(())
        }
        Command::RecoverAdminMfa {
            data_dir,
            master_key_path,
            email,
            without_recovery_codes,
        } => {
            use puxiri::auth::mfa::admin_recovery::{
                AdminMfaRecovery, AdminRecoveryPath, AdminRecoveryRefusal, Language,
                ProcessTerminal, hidden_input::SavedModes,
            };
            let language = Language::from_environment();
            // Plain text for the operator, not the debug form of an error.
            let refuse = |message: &str| -> ! {
                eprintln!("{message}");
                std::process::exit(1)
            };
            if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
                refuse(match language {
                    Language::PtBr => {
                        "A recuperação de administrador exige um terminal interativo. Nada foi alterado."
                    }
                    Language::En => {
                        "Administrator recovery requires an interactive terminal. Nothing was changed."
                    }
                });
            }
            let db = match Database::open(&data_dir).await {
                Ok(db) => db,
                Err(puxiri::db::OpenError::AlreadyRunning) => {
                    refuse(&AdminRecoveryRefusal::ServerRunning.message(language))
                }
                Err(error) => return Err(error.into()),
            };
            let key = installation_key(
                &master_key_path.unwrap_or_else(|| data_dir.join("master.key")),
                false,
            )?;
            let recovery = AdminMfaRecovery::open(db.pool().clone(), key).await?;
            // Ctrl+C cancels before anything is written; put echo back first.
            let modes = SavedModes::capture()?;
            let confirmation = recovery.confirmation();
            tokio::spawn(async move {
                if tokio::signal::ctrl_c().await.is_ok() {
                    // Waits for a confirmation in progress, and forever after a success.
                    let _confirmation = confirmation.lock().await;
                    modes.restore();
                    eprintln!("\n{}", AdminRecoveryRefusal::Cancelled.message(language));
                    std::process::exit(130);
                }
            });
            let path = if without_recovery_codes {
                AdminRecoveryPath::Password
            } else {
                AdminRecoveryPath::RecoveryCode
            };
            let result = recovery
                .run(&mut ProcessTerminal, &email, path, language, &Utc::now)
                .await;
            db.close().await;
            match result {
                Ok(()) => Ok(()),
                Err(error) => match error.refusal() {
                    Some(refusal) => refuse(&refusal.message(language)),
                    None => Err(error.into()),
                },
            }
        }
    }
}

fn installation_key(
    path: &std::path::Path,
    allow_create: bool,
) -> Result<puxiri::auth::master_key::MasterKey, Box<dyn Error>> {
    if let Ok(encoded) = std::env::var("PUXIRI_MASTER_KEY_BASE64")
        && !encoded.trim().is_empty()
    {
        return Ok(MasterKeyStore::from_base64(&encoded, path)?);
    }
    if !allow_create && !path.try_exists()? {
        return Err("original installation master key required".into());
    }
    Ok(MasterKeyStore::load_or_create(path)?)
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("could not install Ctrl+C handler");
    };
    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("could not install SIGTERM handler")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}

async fn doctor(database: &std::path::Path) -> Result<(), Box<dyn Error>> {
    use sqlx::{
        Connection,
        sqlite::{SqliteConnectOptions, SqliteConnection},
    };
    let options = SqliteConnectOptions::new()
        .filename(database)
        .read_only(true);
    let mut db = SqliteConnection::connect_with(&options).await?;
    let mut tx = db.begin().await?;
    let check: String = sqlx::query_scalar("PRAGMA quick_check(1)")
        .fetch_one(&mut *tx)
        .await?;
    let foreign_key_error: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check)")
            .fetch_one(&mut *tx)
            .await?;
    let has_history: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='_sqlx_migrations')",
    )
    .fetch_one(&mut *tx)
    .await?;
    let mut applied: Vec<(i64, bool, Vec<u8>)> = Vec::new();
    if has_history {
        applied = sqlx::query_as(
            "SELECT version,success,checksum FROM _sqlx_migrations ORDER BY version",
        )
        .fetch_all(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    let expected = sqlx::migrate!("./migrations");
    let schema_matches = has_history
        && applied
            .iter()
            .map(|(v, success, sum)| (*v, *success, sum.as_slice()))
            .eq(expected
                .iter()
                .map(|m| (m.version, true, m.checksum.as_ref())));
    let healthy = check == "ok" && !foreign_key_error && schema_matches;
    println!(
        "{}",
        serde_json::json!({"ok":healthy,"sqlite_quick_check_ok":check=="ok","foreign_keys_ok":!foreign_key_error,"migration_history_matches":schema_matches})
    );
    if !healthy {
        return Err("database diagnostics failed".into());
    }
    Ok(())
}

fn check_restore_output(output: &std::path::Path) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut path = output.as_os_str().to_owned();
        path.push(suffix);
        match std::fs::symlink_metadata(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
            Ok(_) => {
                let reason = if suffix.is_empty() {
                    "destination already exists"
                } else {
                    "destination has an existing SQLite sidecar"
                };
                return Err(Error::new(ErrorKind::AlreadyExists, reason));
            }
        }
    }
    Ok(())
}

fn remote_replica(
    args: puxiri::config::ReplicationS3Args,
) -> Result<Option<puxiri::replication::RemoteReplica>, Box<dyn Error>> {
    // Compose and env files pass unset settings as empty strings.
    let Some(bucket) = args.bucket.filter(|bucket| !bucket.trim().is_empty()) else {
        return Ok(None);
    };
    if args.prefix.is_empty() {
        return Ok(None);
    }
    let credential = |name: &str| {
        std::env::var(name)
            .ok()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| format!("{name} is required when the replication S3 bucket is set"))
    };
    let settings = puxiri::replication::RemoteSettings {
        operation_timeout: std::time::Duration::from_secs(args.timeout_seconds),
        bucket,
        prefix: args.prefix,
        region: args.region,
        endpoint: args.endpoint.filter(|endpoint| !endpoint.trim().is_empty()),
        path_style: args.path_style,
        access_key_id: credential("PUXIRI_REPLICATION_S3_ACCESS_KEY_ID")?,
        secret_access_key: credential("PUXIRI_REPLICATION_S3_SECRET_ACCESS_KEY")?,
    };
    Ok(Some(puxiri::replication::RemoteReplica::new(settings)?))
}
