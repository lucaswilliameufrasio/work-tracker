use super::{
    PasswordService, SessionToken, entry::EntryError, normalize_email_address,
    time::format_timestamp,
};
use chrono::{DateTime, TimeDelta, Utc};
use sqlx::SqlitePool;
use uuid::Uuid;

/// Prove mailbox ownership before choosing credentials. An unsolicited request
/// must not reserve the address or set a password for its eventual owner.
pub async fn issue(
    pool: &SqlitePool,
    address: &str,
    now: DateTime<Utc>,
) -> Result<Option<SessionToken>, EntryError> {
    let mut tx = crate::db::admitted_write(pool).await?;
    let token = issue_in_transaction(&mut tx, address, now).await?;
    tx.commit().await?;
    Ok(token)
}

pub(crate) async fn issue_in_transaction(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    address: &str,
    now: DateTime<Utc>,
) -> Result<Option<SessionToken>, EntryError> {
    let Ok(email) = normalize_email_address(address) else {
        return Ok(None);
    };
    if email.address.len() > 254 {
        return Ok(None);
    }
    if super::registration_domains::denied(tx, &email.key).await? {
        return Ok(None);
    }
    let token = SessionToken::generate().map_err(|_| EntryError::LoginUnavailable)?;
    let result=sqlx::query("INSERT INTO local_signup_tokens(address_key,address,token_hash,issued_at,expires_at)
        SELECT ?1,?2,?3,?4,?5 WHERE EXISTS(SELECT 1 FROM registration_policy WHERE mode='open')
        AND EXISTS(SELECT 1 FROM installation_login WHERE source='puxiri')
        AND NOT EXISTS(SELECT 1 FROM user_emails WHERE address_key=?1)
        ON CONFLICT(address_key) DO UPDATE SET address=excluded.address,token_hash=excluded.token_hash,issued_at=excluded.issued_at,expires_at=excluded.expires_at
        WHERE local_signup_tokens.expires_at<=excluded.issued_at")
        .bind(email.key).bind(email.address).bind(token.digest().to_vec()).bind(format_timestamp(now)).bind(format_timestamp(now+TimeDelta::minutes(30))).execute(&mut **tx).await?;
    Ok((result.rows_affected() == 1).then_some(token))
}

pub async fn register(
    pool: &SqlitePool,
    token: &SessionToken,
    name: &str,
    password: String,
    now: DateTime<Utc>,
) -> Result<bool, EntryError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Ok(false);
    }
    let digest = token.digest();
    let timestamp = format_timestamp(now);
    let eligible:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM local_signup_tokens WHERE token_hash=? AND issued_at<=? AND expires_at>?)").bind(digest.as_slice()).bind(&timestamp).bind(&timestamp).fetch_one(pool).await?;
    if !eligible {
        return Ok(false);
    }
    let hash = PasswordService::default().hash(password).await?;
    let mut tx = crate::db::admitted_write(pool).await?;
    let email:Option<(String,String)>=sqlx::query_as("DELETE FROM local_signup_tokens WHERE token_hash=? AND issued_at<=? AND expires_at>?
        AND EXISTS(SELECT 1 FROM registration_policy WHERE mode='open')
        AND EXISTS(SELECT 1 FROM installation_login WHERE source='puxiri')
        AND NOT EXISTS(SELECT 1 FROM user_emails WHERE user_emails.address_key=local_signup_tokens.address_key)
        RETURNING address,address_key").bind(digest.as_slice()).bind(&timestamp).bind(&timestamp).fetch_optional(&mut **tx).await?;
    let Some((address, key)) = email else {
        return Ok(false);
    };
    if super::registration_domains::denied(&mut tx, &key).await? {
        return Ok(false);
    }
    let user = Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO users(id,display_name,state,created_at,updated_at) VALUES(?,?,'active',?,?)",
    )
    .bind(&user)
    .bind(name)
    .bind(&timestamp)
    .bind(&timestamp)
    .execute(&mut **tx)
    .await?;
    sqlx::query("INSERT INTO user_emails(id,user_id,address,address_key,is_primary,confirmed_at,created_at) VALUES(?,?,?,?,1,?,?)").bind(Uuid::now_v7().to_string()).bind(&user).bind(address).bind(key).bind(&timestamp).bind(&timestamp).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO password_credentials(user_id,password_hash,changed_at) VALUES(?,?,?)")
        .bind(&user)
        .bind(hash)
        .bind(&timestamp)
        .execute(&mut **tx)
        .await?;
    sqlx::query("INSERT INTO pending_registrations(user_id,requested_at) VALUES(?,?)")
        .bind(&user)
        .bind(&timestamp)
        .execute(&mut **tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}
