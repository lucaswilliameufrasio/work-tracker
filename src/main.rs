use std::{error::Error, io::IsTerminal, sync::Arc};

use chrono::Utc;
use clap::Parser;
use puxiri::{
    auth::{master_key::MasterKeyStore, session::SessionPolicy, setup::SetupTokenStore},
    config::{Cli, Command},
    db::Database,
    http,
};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    match Cli::parse().command {
        Command::Serve {
            bind,
            data_dir,
            master_key_path,
            browser_origin,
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
            let master_key = match std::env::var("PUXIRI_MASTER_KEY_BASE64")
                .ok()
                .filter(|value| !value.trim().is_empty())
            {
                Some(encoded) => MasterKeyStore::from_base64(&encoded, &master_key_path)?,
                None => MasterKeyStore::load_or_create(&master_key_path)?,
            };
            let browser_entry = browser_origin.is_some();
            let activity_origin = browser_origin.clone();
            let mail =
                puxiri::mail::MailSenderStore::new(database.pool().clone(), master_key.clone());
            let router = match browser_origin {
                Some(origin) => http::router_with_entry(
                    database.clone(),
                    http::browser_session::BrowserSessionSecurity::from_origin(origin, master_key),
                    SessionPolicy::initial(chrono::TimeDelta::minutes(5))?,
                    Arc::new(puxiri::auth::muira_exchange::HttpMuiraExchange),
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
        Command::RestoreRemote {
            output,
            replication_s3,
        } => {
            let remote = remote_replica(*replication_s3)?.ok_or("S3 destination is required")?;
            let parent = output
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(std::path::Path::new("."));
            let stage = tempfile::tempdir_in(parent)?;
            let scratch = Database::open(stage.path())
                .await?
                .with_remote_replica(remote);
            let restored = puxiri::replication::restore_latest_from_remote(&scratch).await?;
            scratch.close().await;
            let file = stage.path().join("restores").join(restored.file_name);
            for suffix in ["-wal", "-shm", "-journal"] {
                let mut sidecar = output.as_os_str().to_os_string();
                sidecar.push(suffix);
                match std::fs::symlink_metadata(sidecar) {
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                    Ok(_) => return Err("destination has an existing SQLite sidecar".into()),
                }
            }
            // Publish a complete restore without replacing an existing database.
            std::fs::File::open(&file)?.sync_all()?;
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
    }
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

fn remote_replica(
    args: puxiri::config::ReplicationS3Args,
) -> Result<Option<puxiri::replication::RemoteReplica>, Box<dyn Error>> {
    // Compose and env files pass unset settings as empty strings.
    let Some(bucket) = args.bucket.filter(|bucket| !bucket.trim().is_empty()) else {
        return Ok(None);
    };
    let credential = |name: &str| {
        std::env::var(name)
            .ok()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| format!("{name} is required when the replication S3 bucket is set"))
    };
    let settings = puxiri::replication::RemoteSettings {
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
