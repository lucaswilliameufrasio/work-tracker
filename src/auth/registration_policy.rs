use sqlx::{Sqlite, Transaction};

/// Opening local signup requires a sender for mailbox verification.
pub async fn set_mode(tx: &mut Transaction<'_, Sqlite>, mode: &str) -> Result<bool, sqlx::Error> {
    let changed = sqlx::query(
        "UPDATE registration_policy SET mode=?1 WHERE id=1
         AND ?1 IN ('open','invite_only','disabled')
         AND (?1<>'open' OR EXISTS(SELECT 1 FROM installation_login WHERE source='muira'
              OR (source='puxiri' AND EXISTS(SELECT 1 FROM mail_sender))))",
    )
    .bind(mode)
    .execute(&mut **tx)
    .await?;
    Ok(changed.rows_affected() == 1)
}
