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
    let mut tx = crate::db::admitted_write(pool).await?;
    sqlx::query("INSERT INTO captcha_draft(singleton,revision,provider,hostname,sitekey,encrypted_secret) VALUES(1,?,?,?,?,?)
        ON CONFLICT(singleton) DO UPDATE SET revision=excluded.revision,provider=excluded.provider,hostname=excluded.hostname,sitekey=excluded.sitekey,encrypted_secret=excluded.encrypted_secret,tested_at=NULL")
        .bind(revision.to_string()).bind(provider).bind(hostname).bind(sitekey).bind(envelope).execute(&mut **tx).await?;
    tx.commit().await?;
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
    use super::recaptcha::CheckboxProvider;
    let (provider, hostname, sitekey, envelope): (String, String, String, Vec<u8>) =
        sqlx::query_as(
            "SELECT provider,hostname,sitekey,encrypted_secret FROM captcha_draft WHERE revision=?",
        )
        .bind(revision.to_string())
        .fetch_optional(pool)
        .await?
        .ok_or("draft revision not found")?;
    let (nonce, body) = envelope
        .split_at_checked(NONCE_LEN)
        .ok_or("invalid provider secret envelope")?;
    let nonce =
        Nonce::try_assume_unique_for_key(nonce).map_err(|_| "invalid provider secret nonce")?;
    let mut body = Zeroizing::new(body.to_vec());
    let aad = associated_data(revision, &provider, &hostname, &sitekey);
    let plain = cipher_for(key, revision)?
        .open_in_place(nonce, Aad::from(aad.as_bytes()), &mut body)
        .map_err(|_| "cannot open provider secret")?;
    let secret = std::str::from_utf8(plain)?;
    let verifier = match provider.as_str() {
        "turnstile" => CheckboxProvider::Turnstile("config_test"),
        "recaptcha_v2" => CheckboxProvider::RecaptchaV2,
        "hcaptcha" => CheckboxProvider::Hcaptcha(Uuid::parse_str(&sitekey)?),
        _ => return Err("unsupported provider".into()),
    };
    verifier.redeem(secret, response, &hostname).await?;
    let mut tx = crate::db::admitted_write(pool).await?;
    let marked = sqlx::query("UPDATE captcha_draft SET tested_at=? WHERE revision=?")
        .bind(super::time::format_timestamp(chrono::Utc::now()))
        .bind(revision.to_string())
        .execute(&mut **tx)
        .await?;
    if marked.rows_affected() != 1 {
        return Err("draft changed during verification".into());
    }
    tx.commit().await?;
    Ok(())
}
