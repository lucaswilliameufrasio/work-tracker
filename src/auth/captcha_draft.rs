use super::{master_key::MasterKey, registration_domains::normalize_domain};
use aws_lc_rs::aead::{AES_256_GCM, Aad, RandomizedNonceKey};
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
    let subkey =
        Zeroizing::new(key.keyed_digest(b"captcha secret encryption v1", revision.as_bytes()));
    let cipher = RandomizedNonceKey::new(&AES_256_GCM, subkey.as_slice())
        .map_err(|_| "cannot protect provider secret")?;
    let aad = format!("puxiri captcha draft v1\0{revision}\0{provider}\0{hostname}\0{sitekey}");
    let mut ciphertext = Zeroizing::new(secret.as_bytes().to_vec());
    let nonce = cipher
        .seal_in_place_append_tag(Aad::from(aad.as_bytes()), &mut *ciphertext)
        .map_err(|_| "cannot protect provider secret")?;
    let mut envelope = nonce.as_ref().to_vec();
    envelope.extend_from_slice(&ciphertext);
    let mut tx = crate::db::admitted_write(pool).await?;
    sqlx::query("INSERT INTO captcha_draft(singleton,revision,provider,hostname,sitekey,encrypted_secret) VALUES(1,?,?,?,?,?)
        ON CONFLICT(singleton) DO UPDATE SET revision=excluded.revision,provider=excluded.provider,hostname=excluded.hostname,sitekey=excluded.sitekey,encrypted_secret=excluded.encrypted_secret")
        .bind(revision.to_string()).bind(provider).bind(hostname).bind(sitekey).bind(envelope).execute(&mut **tx).await?;
    tx.commit().await?;
    Ok(revision)
}
