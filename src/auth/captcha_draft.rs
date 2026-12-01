use super::{master_key::MasterKey, registration_domains::normalize_domain};
use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use sqlx::SqlitePool;
use uuid::Uuid;
use zeroize::Zeroizing;

/// Replace only the untested draft. Its revision binds the secret to this
/// particular configuration even when the operator reuses the same site key.
pub async fn save(
    pool: &SqlitePool,
    key: &MasterKey,
    provider: &str,
    hostname: &str,
    sitekey: &str,
    secret: &str,
) -> Result<Uuid, Box<dyn std::error::Error>> {
    let mut tx = crate::db::admitted_write(pool).await?;
    let revision = save_in_transaction(&mut tx, key, provider, hostname, sitekey, secret).await?;
    tx.commit().await?;
    Ok(revision)
}
pub(crate) async fn save_in_transaction(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    key: &MasterKey,
    provider: &str,
    hostname: &str,
    sitekey: &str,
    secret: &str,
) -> Result<Uuid, Box<dyn std::error::Error>> {
    let hostname = normalize_domain(hostname).ok_or("expected a DNS hostname")?;
    if !matches!(provider, "turnstile" | "hcaptcha" | "recaptcha_v2")
        || sitekey.is_empty()
        || sitekey.len() > 256
        || !sitekey
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        || (provider == "hcaptcha" && Uuid::parse_str(sitekey).is_err())
    {
        return Err("invalid provider or public site key".into());
    }
    if secret.is_empty() || secret.len() > 4096 || !secret.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("invalid provider secret".into());
    }
    let revision = Uuid::now_v7();
    let cipher = cipher_for(key, revision)?;
    let aad = associated_data(revision, provider, &hostname, sitekey);
    let mut ciphertext = Zeroizing::new(secret.as_bytes().to_vec());
    let nonce = cipher
        .seal_in_place_append_tag(Aad::from(aad.as_bytes()), &mut *ciphertext)
        .map_err(|_| "cannot protect provider secret")?;
    let mut envelope = nonce.as_ref().to_vec();
    envelope.extend_from_slice(&ciphertext);
    sqlx::query("INSERT INTO captcha_draft(singleton,revision,provider,hostname,sitekey,encrypted_secret) VALUES(1,?,?,?,?,?)
        ON CONFLICT(singleton) DO UPDATE SET revision=excluded.revision,provider=excluded.provider,hostname=excluded.hostname,sitekey=excluded.sitekey,encrypted_secret=excluded.encrypted_secret,tested_at=NULL")
        .bind(revision.to_string()).bind(provider).bind(hostname).bind(sitekey).bind(envelope).execute(&mut **tx).await?;
    Ok(revision)
}

fn cipher_for(key: &MasterKey, revision: Uuid) -> Result<RandomizedNonceKey, &'static str> {
    let subkey =
        Zeroizing::new(key.keyed_digest(b"captcha secret encryption v1", revision.as_bytes()));
    RandomizedNonceKey::new(&AES_256_GCM, subkey.as_slice())
        .map_err(|_| "cannot initialize provider secret encryption")
}

fn associated_data(revision: Uuid, provider: &str, hostname: &str, sitekey: &str) -> String {
    format!("puxiri captcha draft v1\0{revision}\0{provider}\0{hostname}\0{sitekey}")
}

pub async fn test(
    pool: &SqlitePool,
    key: &MasterKey,
    revision: Uuid,
    response: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    test_revision(
        pool,
        key,
        revision,
        response,
        #[cfg(test)]
        None,
    )
    .await
}

async fn test_revision(
    pool: &SqlitePool,
    key: &MasterKey,
    revision: Uuid,
    response: &str,
    #[cfg(test)] fixture_endpoint: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let verified = verify_draft(
        pool,
        key,
        revision,
        response,
        #[cfg(test)]
        fixture_endpoint,
    )
    .await?;
    let mut tx = crate::db::admitted_write(pool).await?;
    if !verified.mark(&mut tx).await? {
        return Err("draft changed during verification".into());
    }
    tx.commit().await?;
    Ok(())
}
pub(crate) struct VerifiedDraft(Uuid);
pub(crate) async fn verify_draft(
    pool: &SqlitePool,
    key: &MasterKey,
    revision: Uuid,
    response: &str,
    #[cfg(test)] fixture_endpoint: Option<&str>,
) -> Result<VerifiedDraft, Box<dyn std::error::Error>> {
    let stored:StoredCaptcha=sqlx::query_as("SELECT revision,provider,hostname,sitekey,encrypted_secret FROM captcha_draft WHERE revision=?").bind(revision.to_string()).fetch_one(pool).await?;
    stored
        .verify(
            key,
            response,
            "config_test",
            #[cfg(test)]
            fixture_endpoint,
        )
        .await?;
    Ok(VerifiedDraft(revision))
}
impl VerifiedDraft {
    pub(crate) async fn mark(
        self,
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    ) -> Result<bool, sqlx::Error> {
        let marked = sqlx::query("UPDATE captcha_draft SET tested_at=? WHERE revision=?")
            .bind(super::time::format_timestamp(chrono::Utc::now()))
            .bind(self.0.to_string())
            .execute(&mut **tx)
            .await?;
        Ok(marked.rows_affected() == 1)
    }
}

#[derive(sqlx::FromRow)]
struct StoredCaptcha {
    revision: String,
    provider: String,
    hostname: String,
    sitekey: String,
    encrypted_secret: Vec<u8>,
}
impl StoredCaptcha {
    async fn verify(
        &self,
        key: &MasterKey,
        response: &str,
        action: &str,
        #[cfg(test)] fixture_endpoint: Option<&str>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        use super::recaptcha::CheckboxProvider;
        let Self {
            revision,
            provider,
            hostname,
            sitekey,
            encrypted_secret: envelope,
        } = self;
        let revision = Uuid::parse_str(revision)?;
        let (nonce, body) = envelope
            .split_at_checked(NONCE_LEN)
            .ok_or("invalid provider secret envelope")?;
        let nonce =
            Nonce::try_assume_unique_for_key(nonce).map_err(|_| "invalid provider secret nonce")?;
        let mut body = Zeroizing::new(body.to_vec());
        let aad = associated_data(revision, provider, hostname, sitekey);
        let plain = cipher_for(key, revision)?
            .open_in_place(nonce, Aad::from(aad.as_bytes()), &mut body)
            .map_err(|_| "cannot open provider secret")?;
        let secret = std::str::from_utf8(plain)?;
        let verifier = match provider.as_str() {
            "turnstile" => CheckboxProvider::Turnstile(action),
            "recaptcha_v2" => CheckboxProvider::RecaptchaV2,
            "hcaptcha" => CheckboxProvider::Hcaptcha(Uuid::parse_str(sitekey)?),
            _ => return Err("unsupported provider".into()),
        };
        #[cfg(test)]
        let verified = match fixture_endpoint {
            Some(endpoint) => {
                super::recaptcha::verify_at(endpoint, secret, response, hostname, verifier).await
            }
            None => verifier.redeem(secret, response, hostname).await,
        };
        #[cfg(not(test))]
        let verified = verifier.redeem(secret, response, hostname).await;
        verified?;
        Ok(())
    }
}

pub async fn set_signup(
    pool: &SqlitePool,
    revision: Uuid,
    enable: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    configure(pool, revision, enable, false).await
}

pub async fn configure(
    pool: &SqlitePool,
    revision: Uuid,
    enable: bool,
    recovery: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    configure_flows(
        pool,
        revision,
        enable,
        CaptchaFlows {
            signup: true,
            recovery,
            login: false,
        },
    )
    .await
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptchaFlows {
    pub signup: bool,
    pub recovery: bool,
    pub login: bool,
}
pub async fn configure_flows(
    pool: &SqlitePool,
    revision: Uuid,
    enable: bool,
    flows: CaptchaFlows,
) -> Result<(), Box<dyn std::error::Error>> {
    configure_if_current(pool, revision, enable, flows, None).await
}

pub async fn configure_if_current(
    pool: &SqlitePool,
    revision: Uuid,
    enable: bool,
    flows: CaptchaFlows,
    expected_change: Option<i64>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut tx = crate::db::admitted_write(pool).await?;
    configure_in_transaction(&mut tx, revision, enable, flows, expected_change, None).await?;
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn configure_in_transaction(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    revision: Uuid,
    enable: bool,
    flows: CaptchaFlows,
    expected_change: Option<i64>,
    actor: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let CaptchaFlows {
        signup,
        recovery,
        login,
    } = flows;
    if enable && !(signup || recovery || login) {
        return Err("select at least one CAPTCHA flow".into());
    }
    check_change(tx, expected_change).await?;
    let query = if enable {
        let unchanged:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM signup_captcha a JOIN captcha_draft d ON d.revision=a.revision WHERE a.revision=? AND d.tested_at IS NOT NULL AND a.protect_recovery=? AND a.protect_login=? AND a.protect_signup=?)")
            .bind(revision.to_string()).bind(recovery).bind(login).bind(signup).fetch_one(&mut **tx).await?;
        if unchanged {
            return Ok(());
        }
        "INSERT OR REPLACE INTO signup_captcha(singleton,revision,provider,hostname,sitekey,encrypted_secret,protect_recovery,protect_login,protect_signup) SELECT singleton,revision,provider,hostname,sitekey,encrypted_secret,?2,?3,?4 FROM captcha_draft WHERE revision=?1 AND tested_at IS NOT NULL"
    } else {
        "DELETE FROM signup_captcha WHERE revision=?"
    };
    let mut change = sqlx::query(query).bind(revision.to_string());
    sqlx::query("DELETE FROM previous_captcha")
        .execute(&mut **tx)
        .await?;
    sqlx::query("INSERT INTO previous_captcha SELECT singleton,revision,provider,hostname,sitekey,encrypted_secret,protect_recovery,protect_login,protect_signup FROM signup_captcha").execute(&mut **tx).await?;
    if enable {
        change = change.bind(recovery).bind(login).bind(signup);
    }
    if change.execute(&mut **tx).await?.rows_affected() != 1 {
        return Err("no matching tested draft or active revision".into());
    }
    sqlx::query("INSERT INTO signup_captcha_changes(revision,action,changed_at,protect_recovery,protect_login,protect_signup,change_origin,actor_user_id) VALUES(?,?,?,?,?,?,?,?)")
        .bind(revision.to_string())
        .bind(if enable { "activate" } else { "disable" })
        .bind(super::time::format_timestamp(chrono::Utc::now()))
        .bind(enable && recovery)
        .bind(enable && login)
        .bind(enable && signup)
        .bind(if actor.is_some(){"panel"}else{"cli"}).bind(actor)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn rollback(pool: &SqlitePool, expected: Uuid) -> Result<(), Box<dyn std::error::Error>> {
    rollback_if_current(pool, expected, None).await
}
async fn check_change(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    expected: Option<i64>,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(expected) = expected {
        let actual: i64 =
            sqlx::query_scalar("SELECT coalesce(max(id),0) FROM signup_captcha_changes")
                .fetch_one(&mut **tx)
                .await?;
        if actual != expected {
            return Err(
                "CAPTCHA configuration changed; review the latest change before retrying".into(),
            );
        }
    }
    Ok(())
}
pub async fn rollback_if_current(
    pool: &SqlitePool,
    expected: Uuid,
    expected_change: Option<i64>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut tx = crate::db::admitted_write(pool).await?;
    rollback_in_transaction(&mut tx, expected, expected_change, None).await?;
    tx.commit().await?;
    Ok(())
}
pub(crate) async fn rollback_in_transaction(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    expected: Uuid,
    expected_change: Option<i64>,
    actor: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    check_change(tx, expected_change).await?;
    let latest: Option<(String, bool)> = sqlx::query_as(
        "SELECT revision,is_rollback FROM signup_captcha_changes ORDER BY id DESC LIMIT 1",
    )
    .fetch_optional(&mut **tx)
    .await?;
    if latest != Some((expected.to_string(), false)) {
        return Err("latest CAPTCHA change does not match the requested revision".into());
    }
    let restored=sqlx::query("INSERT OR REPLACE INTO signup_captcha(singleton,revision,provider,hostname,sitekey,encrypted_secret,protect_recovery,protect_login,protect_signup)
        SELECT singleton,revision,provider,hostname,sitekey,encrypted_secret,protect_recovery,protect_login,protect_signup FROM previous_captcha").execute(&mut **tx).await?;
    if restored.rows_affected() != 1 {
        return Err("no previous active CAPTCHA configuration".into());
    }
    sqlx::query("INSERT INTO signup_captcha_changes(revision,action,changed_at,protect_recovery,protect_login,is_rollback,protect_signup,change_origin,actor_user_id)
        SELECT revision,'activate',?,protect_recovery,protect_login,1,protect_signup,?,? FROM previous_captcha").bind(super::time::format_timestamp(chrono::Utc::now())).bind(if actor.is_some(){"panel"}else{"cli"}).bind(actor).execute(&mut **tx).await?;
    sqlx::query("DELETE FROM previous_captcha")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn verify_signup(
    pool: &SqlitePool,
    key: &MasterKey,
    response: Option<&str>,
) -> Result<Option<String>, super::recaptcha::VerificationError> {
    verify_request(pool, key, response, false).await
}
pub async fn verify_request(
    pool: &SqlitePool,
    key: &MasterKey,
    response: Option<&str>,
    recovery: bool,
) -> Result<Option<String>, super::recaptcha::VerificationError> {
    use super::recaptcha::VerificationError;
    let active:Option<StoredCaptcha>=sqlx::query_as("SELECT revision,provider,hostname,sitekey,encrypted_secret FROM signup_captcha WHERE singleton=1 AND CASE WHEN ? THEN protect_recovery ELSE protect_signup END").bind(recovery).fetch_optional(pool).await.map_err(|_|VerificationError::Unavailable)?;
    verify_active(
        active,
        key,
        response,
        if recovery { "password_reset" } else { "signup" },
    )
    .await
}
pub(crate) async fn suspicious_login(
    pool: &SqlitePool,
    key: &MasterKey,
    peer: std::net::IpAddr,
    response: Option<&str>,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<(), super::recaptcha::VerificationError> {
    let hash = key.keyed_digest(b"client-ip", peer.to_string().as_bytes());
    let active=sqlx::query_as("SELECT revision,provider,hostname,sitekey,encrypted_secret FROM signup_captcha WHERE protect_login=1 AND EXISTS(SELECT 1 FROM auth_rate_limit_buckets WHERE subject_hash=? AND failure_count>=3 AND window_started_at>?)")
        .bind(hash.as_slice()).bind(super::time::format_timestamp(now-super::rate_limit::PASSWORD_WINDOW)).fetch_optional(pool).await.map_err(|_|super::recaptcha::VerificationError::Unavailable)?;
    verify_active(active, key, response, "login")
        .await
        .map(|_| ())
}
async fn verify_active(
    active: Option<StoredCaptcha>,
    key: &MasterKey,
    response: Option<&str>,
    action: &str,
) -> Result<Option<String>, super::recaptcha::VerificationError> {
    use super::recaptcha::VerificationError;
    if let Some(active) = active {
        active
            .verify(
                key,
                response.ok_or(VerificationError::Rejected)?,
                action,
                #[cfg(test)]
                None,
            )
            .await
            .map_err(|err| {
                err.downcast::<VerificationError>()
                    .map(|err| *err)
                    .unwrap_or(VerificationError::Unavailable)
            })?;
        return Ok(Some(active.revision));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Form, Json, Router, routing::post};
    use std::collections::HashMap;
    #[tokio::test]
    async fn verifies_stored_secret_and_rejects_a_replaced_draft() {
        let dir = tempfile::TempDir::new().unwrap();
        let db = crate::db::Database::open(dir.path()).await.unwrap();
        let pool = db.pool();
        let key =
            crate::auth::master_key::MasterKeyStore::load_or_create(&dir.path().join("master.key"))
                .unwrap();
        let revision = save(
            pool,
            &key,
            "turnstile",
            "tracker.test",
            "fixture-site",
            "fixture-secret",
        )
        .await
        .unwrap();
        let server_pool = pool.clone();
        let server_key = key.clone();
        let app=Router::new().route("/",post(move |Form(fields):Form<HashMap<String,String>>|{
            let pool=server_pool.clone();
            let key=server_key.clone();
            async move {
                assert_eq!(fields["secret"],"fixture-secret");
                if fields["response"]=="replace"{
                    save(&pool,&key,"turnstile","tracker.test","other-site","other-secret").await.unwrap();
                }
                Json(serde_json::json!({"success":true,"action":"config_test","hostname":"tracker.test","challenge_ts":chrono::Utc::now().to_rfc3339()}))
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        assert!(set_signup(pool, revision, true).await.is_err());
        verify_signup(pool, &key, None).await.unwrap();
        test_revision(pool, &key, revision, "verify", Some(&url))
            .await
            .unwrap();
        let tested = || {
            sqlx::query_scalar::<_, bool>("SELECT tested_at IS NOT NULL FROM captcha_draft")
                .fetch_one(pool)
        };
        assert!(tested().await.unwrap());
        set_signup(pool, revision, true).await.unwrap();
        let flows = || CaptchaFlows {
            signup: true,
            login: false,
            recovery: false,
        };
        assert!(
            configure_if_current(pool, revision, false, flows(), Some(0))
                .await
                .is_err()
        );
        configure_if_current(pool, revision, true, flows(), Some(1))
            .await
            .unwrap();
        assert!(
            verify_request(pool, &key, None, true)
                .await
                .unwrap()
                .is_none()
        );
        configure_flows(
            pool,
            revision,
            true,
            CaptchaFlows {
                signup: false,
                recovery: true,
                login: false,
            },
        )
        .await
        .unwrap();
        assert!(verify_signup(pool, &key, None).await.unwrap().is_none());
        assert!(verify_request(pool, &key, None, true).await.is_err());
        configure_flows(
            pool,
            revision,
            true,
            CaptchaFlows {
                signup: true,
                recovery: true,
                login: true,
            },
        )
        .await
        .unwrap();
        let now = chrono::Utc::now();
        let peer = "127.0.0.1".parse().unwrap();
        suspicious_login(pool, &key, peer, None, now).await.unwrap();
        sqlx::query("INSERT INTO auth_rate_limit_buckets(subject_hash,failure_count,window_started_at) VALUES(?,3,?)").bind(key.keyed_digest(b"client-ip",b"127.0.0.1").as_slice()).bind(super::super::time::format_timestamp(now)).execute(pool).await.unwrap();
        assert!(matches!(
            suspicious_login(pool, &key, peer, None, now).await,
            Err(super::super::recaptcha::VerificationError::Rejected)
        ));
        suspicious_login(
            pool,
            &key,
            peer,
            None,
            now + super::super::rate_limit::PASSWORD_WINDOW,
        )
        .await
        .unwrap();
        assert!(matches!(
            verify_request(pool, &key, None, true).await,
            Err(super::super::recaptcha::VerificationError::Rejected)
        ));
        let mail = crate::mail::MailSenderStore::new(pool.clone(), key.clone());
        assert!(
            !mail
                .request_reset_for_revision("test@example.test", None)
                .await
                .unwrap()
        );
        assert!(
            !mail
                .request_signup_for_revision("test@example.test", None)
                .await
                .unwrap()
        );
        assert!(matches!(
            verify_signup(pool, &key, None).await,
            Err(super::super::recaptcha::VerificationError::Rejected)
        ));
        let error = test_revision(pool, &key, revision, "replace", Some(&url))
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), "draft changed during verification");
        assert!(!tested().await.unwrap());
        assert!(verify_signup(pool, &key, None).await.is_err());
        set_signup(pool, revision, false).await.unwrap();
        assert!(
            !mail
                .request_signup_for_revision("test@example.test", Some(&revision.to_string()))
                .await
                .unwrap()
        );
        verify_signup(pool, &key, None).await.unwrap();
        server.abort();
        assert!(rollback(pool, Uuid::now_v7()).await.is_err());
        assert!(rollback_if_current(pool, revision, Some(1)).await.is_err());
        let latest: i64 = sqlx::query_scalar("SELECT max(id) FROM signup_captcha_changes")
            .fetch_one(pool)
            .await
            .unwrap();
        rollback_if_current(pool, revision, Some(latest))
            .await
            .unwrap();
        assert!(verify_request(pool, &key, None, true).await.is_err());
        assert!(suspicious_login(pool, &key, peer, None, now).await.is_err());
        assert!(rollback(pool, revision).await.is_err());
    }
}
