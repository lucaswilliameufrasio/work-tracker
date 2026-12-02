use std::time::Duration;

use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use reqwest::{Url, redirect::Policy};
use serde_json::{Value, json};
use sqlx::SqlitePool;
use thiserror::Error;
use zeroize::Zeroizing;

use crate::auth::{master_key::MasterKey, time::format_timestamp};

const BODY_LIMIT: usize = 65_536;
const KEY_LIMIT: usize = 512;
mod activity;

struct Content {
    locale: &'static str,
    subject: String,
    text: String,
    template: Option<&'static str>,
    variables: Value,
}
impl Content {
    fn html(&self) -> String {
        // Issue titles and other user-provided text belong in a text node.
        let escaped = self
            .text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let mut action = String::new();
        // Only URLs supplied by the application get a link. Never linkify
        // user-provided issue titles or project names.
        if let Some(url) = ["invite_url", "issue_url", "origin"]
            .iter()
            .find_map(|key| self.variables.get(key)?.as_str())
            .and_then(|value| Url::parse(value).ok())
            .filter(|url| {
                url.scheme() == "https"
                    && url.host().is_some()
                    && url.username().is_empty()
                    && url.password().is_none()
            })
        {
            let href = url
                .as_str()
                .replace('&', "&amp;")
                .replace('"', "&quot;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            let label = if self.locale == "en" {
                "Open Puxiri"
            } else {
                "Abrir o Puxiri"
            };
            action = format!("<p><a href=\"{href}\">{label}</a></p>");
        }
        format!(
            "<html lang=\"{}\"><body><p>{}</p>{action}</body></html>",
            self.locale,
            escaped.replace('\n', "<br>\n")
        )
    }

    fn invitation(url: &str, locale: &str) -> Self {
        if locale == "en" {
            return Self {
                locale: "en",
                subject: "Invitation to Puxiri".into(),
                text: format!(
                    "You have been invited to Puxiri. Open {url} and use the invited email address and the invitation token supplied by the organizer."
                ),
                template: None,
                variables: json!({"invite_url":url}),
            };
        }
        Self {
            locale: "pt-BR",
            subject: "Convite para o Puxiri".into(),
            text: format!(
                "Você recebeu um convite para o Puxiri. Abra {url} e entre com o mesmo email. Um login sem convite não abre o trabalho."
            ),
            template: None,
            variables: json!({"invite_url":url}),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MailProvider {
    Sabia,
    Resend,
    MillionSend,
    SendGrid,
    Cloudflare,
}

impl MailProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sabia => "sabia",
            Self::Resend => "resend",
            Self::MillionSend => "millionsend",
            Self::SendGrid => "sendgrid",
            Self::Cloudflare => "cloudflare",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "sabia" => Some(Self::Sabia),
            "resend" => Some(Self::Resend),
            "millionsend" => Some(Self::MillionSend),
            "sendgrid" => Some(Self::SendGrid),
            "cloudflare" => Some(Self::Cloudflare),
            _ => None,
        }
    }
}

#[derive(Debug, Error)]
pub enum MailError {
    #[error("the configured mail sender changed")]
    SenderChanged,
    #[error("the provider temporarily refused the message")]
    Temporary { retry_after: u64 },
    #[error("mail sender is not configured")]
    NotConfigured,
    #[error("mail sender configuration was rejected")]
    InvalidConfiguration,
    #[error("the provider rejected the message")]
    Rejected,
    #[error("the provider did not confirm acceptance")]
    Unknown,
    #[error("mail configuration could not be stored")]
    Database(#[from] sqlx::Error),
    #[error("mail key protection failed")]
    Secret,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailSenderStatus {
    pub revision: i64,
    pub provider: MailProvider,
    pub from_address: Option<String>,
    pub from_name: Option<String>,
    pub template_key: Option<String>,
    pub sabia_origin: Option<String>,
    pub cloudflare_account_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvitationMail {
    pub to: String,
    pub invite_url: String,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailReceipt {
    pub provider_message_id: String,
}

pub struct MailSenderConfiguration {
    pub provider: MailProvider,
    pub api_key: Zeroizing<String>,
    pub from_address: Option<String>,
    pub from_name: Option<String>,
    pub template_key: Option<String>,
    pub sabia_origin: Option<String>,
    pub cloudflare_account_id: Option<String>,
}

#[derive(Clone)]
pub struct MailSenderStore {
    pool: SqlitePool,
    master_key: MasterKey,
}

impl MailSenderStore {
    pub async fn request_signup(&self, address: &str) -> Result<(), MailError> {
        self.request_signup_for_revision(address, None)
            .await
            .map(|_| ())
    }

    pub(crate) async fn request_signup_for_revision(
        &self,
        address: &str,
        revision: Option<&str>,
    ) -> Result<bool, MailError> {
        let mut tx = crate::db::admitted_write(&self.pool).await?;
        let active: Option<String> = sqlx::query_scalar(
            "SELECT revision FROM signup_captcha WHERE singleton=1 AND protect_signup=1",
        )
        .fetch_optional(&mut **tx)
        .await?;
        if active.as_deref() != revision {
            return Ok(false);
        }
        let Ok(email) = crate::auth::normalize_email_address(address) else {
            return Ok(true);
        };
        if email.address.len() > 254 {
            return Ok(true);
        }
        let now = chrono::Utc::now();
        if crate::auth::registration_domains::denied(&mut tx, &email.key).await? {
            return Ok(true);
        }
        sqlx::query("INSERT INTO signup_mail_requests(address_key,address,requested_at,pending)
            SELECT ?1,?2,?3,1 WHERE EXISTS(SELECT 1 FROM mail_sender)
            AND EXISTS(SELECT 1 FROM registration_policy WHERE mode='open')
            AND EXISTS(SELECT 1 FROM installation_login WHERE source='puxiri')
            AND NOT EXISTS(SELECT 1 FROM user_emails WHERE address_key=?1)
            AND NOT EXISTS(SELECT 1 FROM blocked_mail_addresses WHERE address_key=?1)
            AND (SELECT count(*) FROM signup_mail_requests WHERE requested_at>?4)<100
            ON CONFLICT(address_key) DO UPDATE SET requested_at=excluded.requested_at,address=excluded.address,pending=1
            WHERE signup_mail_requests.requested_at<=?4")
            .bind(email.key).bind(email.address).bind(format_timestamp(now)).bind(format_timestamp(now-chrono::TimeDelta::hours(1))).execute(&mut **tx).await?;
        tx.commit().await?;
        Ok(true)
    }

    pub async fn resume_signups(&self, origin: &str) -> Result<(), MailError> {
        let now = chrono::Utc::now();
        let mut tx = crate::db::admitted_write(&self.pool).await?;
        sqlx::query("DELETE FROM signup_mail_requests WHERE requested_at<=?")
            .bind(format_timestamp(now - chrono::TimeDelta::hours(1)))
            .execute(&mut **tx)
            .await?;
        sqlx::query("DELETE FROM local_signup_tokens WHERE expires_at<=?")
            .bind(format_timestamp(now))
            .execute(&mut **tx)
            .await?;
        tx.commit().await?;
        for _ in 0..8 {
            let mut tx = crate::db::admitted_write(&self.pool).await?;
            let recipient:Option<String>=sqlx::query_scalar("UPDATE signup_mail_requests SET pending=0 WHERE address_key=(SELECT address_key FROM signup_mail_requests WHERE pending=1 ORDER BY requested_at LIMIT 1) RETURNING address").fetch_optional(&mut **tx).await?;
            let Some(address) = recipient else {
                tx.commit().await?;
                break;
            };
            let revision:Option<i64>=sqlx::query_scalar("SELECT MAX(revision) FROM mail_sender_revisions WHERE EXISTS(SELECT 1 FROM mail_sender)").fetch_one(&mut **tx).await?;
            let Some(revision) = revision else { break };
            let english: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM organizations WHERE id=1 AND locale='en')",
            )
            .fetch_one(&mut **tx)
            .await?;
            let token =
                crate::auth::signup::issue_in_transaction(&mut tx, &address, chrono::Utc::now())
                    .await
                    .map_err(|_| MailError::Unknown)?;
            tx.commit().await?;
            let Some(token) = token else {
                continue;
            };
            let content = Content {
                locale: if english { "en" } else { "pt-BR" },
                subject: if english {
                    "Sign up for Puxiri"
                } else {
                    "Cadastro no Puxiri"
                }
                .into(),
                text: if english {
                    format!(
                        "Open {origin} and enter your sign-up token {} within 30 minutes. If you did not request this, ignore this email.",
                        token.expose()
                    )
                } else {
                    format!(
                        "Abra {origin}, escolha Tenho um token de cadastro e use {} em até 30 minutos. Se não solicitou o cadastro, ignore esta mensagem.",
                        token.expose()
                    )
                },
                template: Some("puxiri-signup"),
                variables: json!({"origin":origin,"token":token.expose()}),
            };
            let receipt = self
                .send_message(
                    Some(revision),
                    &address,
                    &uuid::Uuid::now_v7().to_string(),
                    content,
                )
                .await?;
            let mut tx = crate::db::admitted_write(&self.pool).await?;
            Self::record_receipt(&mut tx, revision, &receipt.provider_message_id, &address).await?;
            tx.commit().await?;
        }
        Ok(())
    }
    /// Only queue confirmed accounts. The HTTP response never reports whether
    /// this inserted a row; the provider is contacted by the periodic worker.
    pub async fn request_password_reset(&self, address: &str) -> Result<(), MailError> {
        self.request_reset_for_revision(address, None)
            .await
            .map(|_| ())
    }
    pub(crate) async fn request_reset_for_revision(
        &self,
        address: &str,
        revision: Option<&str>,
    ) -> Result<bool, MailError> {
        let mut tx = crate::db::admitted_write(&self.pool).await?;
        let active: Option<String> =
            sqlx::query_scalar("SELECT revision FROM signup_captcha WHERE protect_recovery=1")
                .fetch_optional(&mut **tx)
                .await?;
        if active.as_deref() != revision {
            return Ok(false);
        }
        let Ok(email) = crate::auth::normalize_email_address(address) else {
            return Ok(true);
        };
        let now = chrono::Utc::now();
        sqlx::query("INSERT INTO password_reset_requests(email_id,requested_at,pending)
            SELECT e.id,?,1 FROM user_emails e JOIN users u ON u.id=e.user_id
            JOIN password_credentials p ON p.user_id=u.id WHERE e.address_key=? AND e.confirmed_at IS NOT NULL AND u.state='active'
            AND EXISTS(SELECT 1 FROM installation_login WHERE source='puxiri')
            AND EXISTS(SELECT 1 FROM mail_sender)
            AND NOT EXISTS(SELECT 1 FROM blocked_mail_addresses WHERE address_key=e.address_key)
            ON CONFLICT(email_id) DO UPDATE SET requested_at=excluded.requested_at,pending=1
            WHERE password_reset_requests.requested_at<=?")
            .bind(format_timestamp(now)).bind(email.key).bind(format_timestamp(now-chrono::TimeDelta::minutes(15))).execute(&mut **tx).await?;
        tx.commit().await?;
        Ok(true)
    }

    pub async fn resume_password_resets(&self, origin: &str) -> Result<(), MailError> {
        use crate::auth::{
            PasswordService,
            password_reset::{PasswordResetPolicy, PasswordResetStore},
        };
        let resets = PasswordResetStore::new(
            self.pool.clone(),
            PasswordService::default(),
            PasswordResetPolicy::new(chrono::TimeDelta::minutes(30))
                .map_err(|_| MailError::InvalidConfiguration)?,
        );
        for _ in 0..8 {
            let now = chrono::Utc::now();
            let mut tx = crate::db::admitted_write(&self.pool).await?;
            let claimed:Option<(String,String)>=sqlx::query_as("UPDATE password_reset_requests SET pending=0 WHERE email_id=(SELECT email_id FROM password_reset_requests WHERE pending=1 ORDER BY requested_at LIMIT 1) RETURNING email_id,requested_at").fetch_optional(&mut **tx).await?;
            let Some((id, requested)) = claimed else {
                tx.commit().await?;
                break;
            };
            let recipient: Option<String> =
                sqlx::query_scalar("SELECT address FROM user_emails WHERE id=?")
                    .bind(&id)
                    .fetch_optional(&mut **tx)
                    .await?;
            let Some(address) = recipient else {
                tx.commit().await?;
                continue;
            };
            if requested < format_timestamp(now - chrono::TimeDelta::minutes(30)) {
                tx.commit().await?;
                continue;
            }
            let revision:Option<i64>=sqlx::query_scalar("SELECT MAX(revision) FROM mail_sender_revisions WHERE EXISTS(SELECT 1 FROM mail_sender)").fetch_one(&mut **tx).await?;
            let Some(revision) = revision else {
                tx.rollback().await?;
                break;
            };
            let reset = resets
                .issue_for_recipient(&mut tx, &address, Some(&id), now)
                .await
                .map_err(|_| MailError::Unknown)?;
            let english: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM organizations WHERE id=1 AND locale='en')",
            )
            .fetch_one(&mut **tx)
            .await?;
            tx.commit().await?;
            let Some(reset) = reset else {
                continue;
            };
            let token = reset.token.expose();
            let content = Content {
                locale: if english { "en" } else { "pt-BR" },
                subject: if english {
                    "Reset your Puxiri password"
                } else {
                    "Redefinição de senha do Puxiri"
                }
                .into(),
                text: if english {
                    format!(
                        "Open {origin} and enter your password recovery token {token} within 30 minutes. If you did not request this, ignore this email."
                    )
                } else {
                    format!(
                        "Abra {origin}, escolha Tenho um token de recuperação e use {token} em até 30 minutos. Se você não solicitou a troca, ignore esta mensagem."
                    )
                },
                template: Some("puxiri-password-reset"),
                variables: json!({"origin":origin,"token":token}),
            };
            let receipt = self
                .send_message(Some(revision), &address, &reset.id, content)
                .await?;
            let mut tx = crate::db::admitted_write(&self.pool).await?;
            Self::record_receipt(&mut tx, revision, &receipt.provider_message_id, &address).await?;
            tx.commit().await?;
        }
        Ok(())
    }
    /// Mark acceptance unknown before crossing the provider boundary. A crash
    /// after dispatch must never cause a silent second send.
    pub async fn dispatch_invitation(
        &self,
        id: &str,
    ) -> Result<(String, Option<String>), MailError> {
        let mut write = crate::db::admitted_write(&self.pool).await?;
        let claimed: Option<(String, String)> = sqlx::query_as(
            "UPDATE invitation_delivery SET state = CASE WHEN EXISTS (
                SELECT 1 FROM organization_invites WHERE id = ? AND accepted_at IS NULL
                AND canceled_at IS NULL AND expires_at > ?
             ) THEN 'unknown' ELSE 'canceled' END WHERE invite_id = ? AND state = 'pending'
             AND EXISTS(SELECT 1 FROM registration_policy WHERE mode<>'disabled')
             RETURNING state, invite_url",
        )
        .bind(id)
        .bind(format_timestamp(chrono::Utc::now()))
        .bind(id)
        .fetch_optional(&mut **write)
        .await?;
        let Some((state, url)) = claimed else {
            let result = sqlx::query_as(
                "SELECT state, provider_message_id FROM invitation_delivery WHERE invite_id = ?",
            )
            .bind(id)
            .fetch_one(&mut **write)
            .await?;
            write.commit().await?;
            return Ok(result);
        };
        if state == "canceled" {
            write.commit().await?;
            return Ok((state, None));
        }
        let (to,locale): (String,String) = sqlx::query_as("SELECT i.email,o.locale FROM organization_invites i JOIN organizations o ON o.id=1 WHERE i.id = ?")
            .bind(id)
            .fetch_one(&mut **write)
            .await?;
        let revision:Option<i64>=sqlx::query_scalar("SELECT MAX(revision) FROM mail_sender_revisions WHERE EXISTS(SELECT 1 FROM mail_sender)").fetch_one(&mut **write).await?;
        write.commit().await?;
        let outcome = match revision {
            Some(revision) => {
                self.send_message(Some(revision), &to, id, Content::invitation(&url, &locale))
                    .await
            }
            None => Err(MailError::NotConfigured),
        };
        let result = match outcome {
            Ok(receipt) => ("queued", Some(receipt.provider_message_id)),
            Err(MailError::NotConfigured) => ("unconfigured", None),
            Err(MailError::Rejected) => ("rejected", None),
            Err(MailError::Temporary { .. }) => ("rejected", None),
            Err(_) => ("unknown", None),
        };
        let mut write = crate::db::admitted_write(&self.pool).await?;
        if let (Some(revision), Some(message)) = (revision, &result.1) {
            Self::record_receipt(&mut write, revision, message, &to).await?;
        }
        sqlx::query(
            "UPDATE invitation_delivery SET state = ?, provider_message_id = ? WHERE invite_id = ?",
        )
        .bind(result.0)
        .bind(&result.1)
        .bind(id)
        .execute(&mut **write)
        .await?;
        write.commit().await?;
        Ok((result.0.to_owned(), result.1))
    }

    pub async fn resume_invitations(&self) -> Result<(), MailError> {
        let pending: Vec<String> = sqlx::query_scalar(
            "SELECT invite_id FROM invitation_delivery WHERE state = 'pending' AND EXISTS(SELECT 1 FROM registration_policy WHERE mode<>'disabled') ORDER BY invite_id LIMIT 32"
        ).fetch_all(&self.pool).await?;
        for id in pending {
            self.dispatch_invitation(&id).await?;
        }
        Ok(())
    }
    async fn record_receipt(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        revision: i64,
        message: &str,
        address: &str,
    ) -> Result<(), sqlx::Error> {
        sqlx::query("INSERT INTO mail_dispatch_receipts(sender_revision,message_id,address_key,accepted_at) VALUES(?,?,?,?)")
            .bind(revision).bind(message).bind(address.to_ascii_lowercase()).bind(format_timestamp(chrono::Utc::now())).execute(&mut **tx).await?;
        Ok(())
    }

    pub fn new(pool: SqlitePool, master_key: MasterKey) -> Self {
        Self { pool, master_key }
    }

    pub async fn status(&self) -> Result<Option<MailSenderStatus>, MailError> {
        let row = sqlx::query(
            "SELECT (SELECT max(revision) FROM mail_sender_revisions) AS revision, provider, from_address, from_name, template_key, sabia_origin, cloudflare_account_id \
             FROM mail_sender WHERE id = 1",
        )
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        use sqlx::Row;
        Ok(Some(MailSenderStatus {
            revision: row.try_get("revision")?,
            provider: MailProvider::parse(row.try_get("provider")?)
                .ok_or(MailError::InvalidConfiguration)?,
            from_address: row.try_get("from_address")?,
            from_name: row.try_get("from_name")?,
            template_key: row.try_get("template_key")?,
            sabia_origin: row.try_get("sabia_origin")?,
            cloudflare_account_id: row.try_get("cloudflare_account_id")?,
        }))
    }

    pub async fn replace(
        &self,
        configuration: MailSenderConfiguration,
        now: chrono::DateTime<chrono::Utc>,
    ) -> Result<MailSenderStatus, MailError> {
        self.replace_if_current(configuration, now, None).await
    }

    pub(crate) async fn replace_if_current(
        &self,
        configuration: MailSenderConfiguration,
        now: chrono::DateTime<chrono::Utc>,
        expected_revision: Option<i64>,
    ) -> Result<MailSenderStatus, MailError> {
        validate_configuration(&configuration)?;
        let envelope = encrypt_api_key(&self.master_key, &configuration.api_key)?;
        let mut transaction = crate::db::admitted_write(&self.pool).await?;
        if let Some(expected) = expected_revision {
            let current: i64 = sqlx::query_scalar(
                "SELECT COALESCE(max(revision), 0) FROM mail_sender_revisions
                 WHERE EXISTS (SELECT 1 FROM mail_sender WHERE id=1)",
            )
            .fetch_one(&mut **transaction)
            .await?;
            if current != expected {
                return Err(MailError::SenderChanged);
            }
        }
        sqlx::query("DELETE FROM mail_sender WHERE id = 1")
            .execute(&mut **transaction)
            .await?;
        sqlx::query(
            "INSERT INTO mail_sender \
             (id, provider, api_key_envelope, from_address, from_name, template_key, \
              sabia_origin, updated_at, cloudflare_account_id) \
              VALUES (1, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(configuration.provider.as_str())
        .bind(envelope)
        .bind(&configuration.from_address)
        .bind(&configuration.from_name)
        .bind(&configuration.template_key)
        .bind(&configuration.sabia_origin)
        .bind(format_timestamp(now))
        .bind(&configuration.cloudflare_account_id)
        .execute(&mut **transaction)
        .await?;
        let revision = sqlx::query_scalar("SELECT max(revision) FROM mail_sender_revisions")
            .fetch_one(&mut **transaction)
            .await?;
        transaction.commit().await?;
        Ok(MailSenderStatus {
            revision,
            provider: configuration.provider,
            from_address: configuration.from_address,
            from_name: configuration.from_name,
            template_key: configuration.template_key,
            sabia_origin: configuration.sabia_origin,
            cloudflare_account_id: configuration.cloudflare_account_id,
        })
    }

    pub async fn send_invitation(
        &self,
        message: &InvitationMail,
    ) -> Result<MailReceipt, MailError> {
        let locale: Option<String> =
            sqlx::query_scalar("SELECT locale FROM organizations WHERE id=1")
                .fetch_optional(&self.pool)
                .await?;
        self.send_message(
            None,
            &message.to,
            &message.idempotency_key,
            Content::invitation(&message.invite_url, locale.as_deref().unwrap_or("pt-BR")),
        )
        .await
    }
    async fn send_message(
        &self,
        revision: Option<i64>,
        to: &str,
        key: &str,
        content: Content,
    ) -> Result<MailReceipt, MailError> {
        let blocked: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM blocked_mail_addresses WHERE address_key=?)",
        )
        .bind(to.to_ascii_lowercase())
        .fetch_one(&self.pool)
        .await?;
        if blocked {
            return Err(MailError::Rejected);
        }
        let row = if let Some(revision) = revision {
            sqlx::query("SELECT * FROM mail_sender_revisions WHERE revision=?")
                .bind(revision)
                .fetch_optional(&self.pool)
                .await?
        } else {
            sqlx::query("SELECT * FROM mail_sender WHERE id=1")
                .fetch_optional(&self.pool)
                .await?
        };
        let Some(row) = row else {
            return Err(MailError::NotConfigured);
        };
        use sqlx::Row;
        let provider =
            MailProvider::parse(row.try_get("provider")?).ok_or(MailError::InvalidConfiguration)?;
        let envelope: Vec<u8> = row.try_get("api_key_envelope")?;
        let api_key = decrypt_api_key(&self.master_key, &envelope)?;
        let from_address: Option<String> = row.try_get("from_address")?;
        let from_name: Option<String> = row.try_get("from_name")?;
        let template_key: Option<String> = row.try_get("template_key")?;
        let sabia_origin: Option<String> = row.try_get("sabia_origin")?;
        match provider {
            MailProvider::Sabia => {
                send_sabia(
                    sabia_origin
                        .as_deref()
                        .ok_or(MailError::InvalidConfiguration)?,
                    &api_key,
                    content
                        .template
                        .or(template_key.as_deref())
                        .ok_or(MailError::InvalidConfiguration)?,
                    to,
                    key,
                    &content.variables,
                    content.locale,
                )
                .await
            }
            MailProvider::Resend => {
                send_direct(
                    DirectMailEndpoint {
                        url: "https://api.resend.com/emails",
                        include_html: true,
                    },
                    &api_key,
                    from_address
                        .as_deref()
                        .ok_or(MailError::InvalidConfiguration)?,
                    from_name.as_deref().unwrap_or("Puxiri"),
                    to,
                    key,
                    &content,
                )
                .await
            }
            MailProvider::SendGrid => {
                send_sendgrid(
                    "https://api.sendgrid.com/v3/mail/send",
                    &api_key,
                    from_address
                        .as_deref()
                        .ok_or(MailError::InvalidConfiguration)?,
                    from_name.as_deref().unwrap_or("Puxiri"),
                    to,
                    &content,
                )
                .await
            }
            MailProvider::Cloudflare => {
                let account: Option<String> = row.try_get("cloudflare_account_id")?;
                let account = account
                    .as_deref()
                    .filter(|id| valid_cloudflare_account(id))
                    .ok_or(MailError::InvalidConfiguration)?;
                send_cloudflare(
                    &format!(
                        "https://api.cloudflare.com/client/v4/accounts/{account}/email/sending/send"
                    ),
                    &api_key,
                    from_address
                        .as_deref()
                        .ok_or(MailError::InvalidConfiguration)?,
                    from_name.as_deref().unwrap_or("Puxiri"),
                    to,
                    &content,
                )
                .await
            }
            MailProvider::MillionSend => {
                send_direct(
                    DirectMailEndpoint {
                        url: "https://api.millionsend.com/emails",
                        include_html: false,
                    },
                    &api_key,
                    from_address
                        .as_deref()
                        .ok_or(MailError::InvalidConfiguration)?,
                    from_name.as_deref().unwrap_or("Puxiri"),
                    to,
                    key,
                    &content,
                )
                .await
            }
        }
    }
}

pub fn validate_configuration(configuration: &MailSenderConfiguration) -> Result<(), MailError> {
    match (
        configuration.provider,
        configuration.cloudflare_account_id.as_deref(),
    ) {
        (MailProvider::Cloudflare, Some(id)) if valid_cloudflare_account(id) => {}
        (MailProvider::Cloudflare, _) | (_, Some(_)) => {
            return Err(MailError::InvalidConfiguration);
        }
        (_, None) => {}
    }
    if configuration.api_key.is_empty()
        || configuration.api_key.len() > KEY_LIMIT
        || configuration
            .api_key
            .chars()
            .any(|character| character.is_control())
    {
        return Err(MailError::InvalidConfiguration);
    }
    match configuration.provider {
        MailProvider::Sabia => {
            if configuration.from_address.is_some() || configuration.from_name.is_some() {
                return Err(MailError::InvalidConfiguration);
            }
            let template = configuration
                .template_key
                .as_deref()
                .ok_or(MailError::InvalidConfiguration)?;
            if !valid_template_key(template) {
                return Err(MailError::InvalidConfiguration);
            }
            let origin = configuration
                .sabia_origin
                .as_deref()
                .ok_or(MailError::InvalidConfiguration)?;
            if allowed_origin(origin).is_none() {
                return Err(MailError::InvalidConfiguration);
            }
        }
        MailProvider::Resend
        | MailProvider::MillionSend
        | MailProvider::SendGrid
        | MailProvider::Cloudflare => {
            if configuration.template_key.is_some() || configuration.sabia_origin.is_some() {
                return Err(MailError::InvalidConfiguration);
            }
            let address = configuration
                .from_address
                .as_deref()
                .ok_or(MailError::InvalidConfiguration)?;
            if !valid_mailbox(address) {
                return Err(MailError::InvalidConfiguration);
            }
            if configuration.from_name.as_deref().is_some_and(|name| {
                name.trim().is_empty()
                    || name.len() > 120
                    || name.contains(['<', '>', '"'])
                    || name.chars().any(char::is_control)
            }) {
                return Err(MailError::InvalidConfiguration);
            }
        }
    }
    Ok(())
}

fn valid_cloudflare_account(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

async fn send_cloudflare(
    url: &str,
    api_key: &str,
    from_address: &str,
    from_name: &str,
    to: &str,
    content: &Content,
) -> Result<MailReceipt, MailError> {
    let body = json!({
        "to": to,
        "from": {"address": from_address, "name": from_name},
        "subject": content.subject,
        "text": content.text,
        "html": content.html()
    });
    let response = post_mail(url, api_key, None, &body).await?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(MailError::Unknown);
    }
    let payload = read_payload(response).await?;
    if payload["success"] != true
        || payload["errors"]
            .as_array()
            .is_none_or(|errors| !errors.is_empty())
    {
        return Err(MailError::Unknown);
    }
    let result = &payload["result"];
    let mut disposition = None;
    for field in [
        "delivered",
        "queued",
        "permanent_bounces",
        "suppressed_recipients",
    ] {
        let recipients = result[field].as_array().ok_or(MailError::Unknown)?;
        if recipients.is_empty() {
            continue;
        }
        if disposition.is_some() || recipients.len() != 1 || recipients[0] != to {
            return Err(MailError::Unknown);
        }
        disposition = Some(field);
    }
    match disposition {
        Some("delivered" | "queued") => json_receipt(result, "message_id"),
        Some("permanent_bounces" | "suppressed_recipients") => Err(MailError::Rejected),
        _ => Err(MailError::Unknown),
    }
}

async fn send_sabia(
    origin: &str,
    api_key: &str,
    template: &str,
    to: &str,
    key: &str,
    variables: &Value,
    locale: &str,
) -> Result<MailReceipt, MailError> {
    let origin = allowed_origin(origin).ok_or(MailError::InvalidConfiguration)?;
    let url = format!("{origin}/v1/messages");
    let body = json!({
        "channel": "email",
        "to": to,
        "template": template,
        "locale": locale,
        "message_type": "transactional",
        "data": variables
    });
    let (status, payload) = post_json(&url, api_key, key, &body).await?;
    if status != 202 {
        return Err(MailError::Unknown);
    }
    if payload.get("status").and_then(Value::as_str) != Some("queued") {
        return Err(MailError::Unknown);
    }
    json_receipt(&payload, "delivery_id")
}

struct DirectMailEndpoint<'a> {
    url: &'a str,
    include_html: bool,
}

async fn send_direct(
    endpoint: DirectMailEndpoint<'_>,
    api_key: &str,
    from_address: &str,
    from_name: &str,
    to: &str,
    key: &str,
    content: &Content,
) -> Result<MailReceipt, MailError> {
    let from = if from_name.is_empty() {
        from_address.to_owned()
    } else {
        if from_name.chars().any(char::is_control) {
            return Err(MailError::InvalidConfiguration);
        }
        let escaped_name = from_name.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped_name}\" <{from_address}>")
    };
    let mut body = json!({
        "from": from,
        "to": [to],
        "subject":content.subject,
        "text":content.text
    });
    if endpoint.include_html {
        body["html"] = json!(content.html());
    }
    let (status, payload) = post_json(endpoint.url, api_key, key, &body).await?;
    if status != 200 {
        return Err(MailError::Unknown);
    }
    json_receipt(&payload, "id")
}

fn json_receipt(payload: &Value, field: &str) -> Result<MailReceipt, MailError> {
    let id = payload
        .get(field)
        .and_then(Value::as_str)
        .filter(|value| {
            !value.is_empty()
                && value.len() <= 256
                && !value.chars().any(|c| c.is_control() || c.is_whitespace())
        })
        .ok_or(MailError::Unknown)?;
    Ok(MailReceipt {
        provider_message_id: id.to_owned(),
    })
}

async fn post_json(
    url: &str,
    api_key: &str,
    idempotency_key: &str,
    body: &Value,
) -> Result<(u16, Value), MailError> {
    let response = post_mail(url, api_key, Some(idempotency_key), body).await?;
    let status = response.status().as_u16();
    Ok((status, read_payload(response).await?))
}

async fn send_sendgrid(
    url: &str,
    api_key: &str,
    from_address: &str,
    from_name: &str,
    to: &str,
    content: &Content,
) -> Result<MailReceipt, MailError> {
    let body = json!({
        "personalizations": [{"to": [{"email": to}]}],
        "from": {"email": from_address, "name": from_name},
        "subject": content.subject,
        "content": [
            {"type": "text/plain", "value": content.text},
            {"type": "text/html", "value": content.html()}
        ],
        "tracking_settings": {
            "click_tracking": {"enable": false, "enable_text": false},
            "open_tracking": {"enable": false}
        }
    });
    let mut response = post_mail(url, api_key, None, &body).await?;
    if response.status() != reqwest::StatusCode::ACCEPTED {
        return Err(MailError::Unknown);
    }
    let mut ids = response.headers().get_all("x-message-id").iter();
    let id = ids
        .next()
        .and_then(|v| v.to_str().ok())
        .filter(|v| {
            !v.is_empty() && v.len() <= 256 && v.bytes().all(|b| b.is_ascii_graphic() && b != b',')
        })
        .ok_or(MailError::Unknown)?
        .to_owned();
    if ids.next().is_some() {
        return Err(MailError::Unknown);
    }
    while let Some(chunk) = response.chunk().await.map_err(|_| MailError::Unknown)? {
        if !chunk.is_empty() {
            return Err(MailError::Unknown);
        }
    }
    Ok(MailReceipt {
        provider_message_id: id,
    })
}

async fn post_mail(
    url: &str,
    api_key: &str,
    idempotency_key: Option<&str>,
    body: &Value,
) -> Result<reqwest::Response, MailError> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .map_err(|_| MailError::Unknown)?;
    let mut request = client
        .post(url)
        .header(reqwest::header::AUTHORIZATION, format!("Bearer {api_key}"))
        .header(reqwest::header::CONTENT_TYPE, "application/json");
    if let Some(key) = idempotency_key {
        request = request.header("idempotency-key", key);
    }
    let response = request
        .json(body)
        .send()
        .await
        .map_err(|_| MailError::Unknown)?;
    let status = response.status().as_u16();
    if status == 429 {
        let retry_after = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| {
                value.parse().ok().or_else(|| {
                    chrono::DateTime::parse_from_rfc2822(value)
                        .ok()
                        .map(|deadline| {
                            (deadline.timestamp() - chrono::Utc::now().timestamp()).max(0) as u64
                        })
                })
            })
            .unwrap_or(0);
        return Err(MailError::Temporary { retry_after });
    }
    // A provider can reject a request with plain text or an empty body.
    // Only a successful response needs parsing for a delivery receipt.
    if !response.status().is_success() {
        return Err(if response.status().is_client_error() && status != 408 {
            MailError::Rejected
        } else {
            MailError::Unknown
        });
    }
    Ok(response)
}
async fn read_payload(mut response: reqwest::Response) -> Result<Value, MailError> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| MailError::Unknown)? {
        if bytes.len().saturating_add(chunk.len()) > BODY_LIMIT {
            return Err(MailError::Unknown);
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    let payload = serde_json::from_slice(&bytes).map_err(|_| MailError::Unknown)?;
    Ok(payload)
}

fn allowed_origin(value: &str) -> Option<String> {
    let url = Url::parse(value).ok()?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    if url.path() != "/" && url.path() != "" {
        return None;
    }
    let host = url.host_str()?;
    // URL serialization retains the brackets on IPv6 literals.
    let loopback = matches!(host, "localhost" | "127.0.0.1" | "[::1]");
    let scheme_ok = url.scheme() == "https" || (url.scheme() == "http" && loopback);
    if !scheme_ok {
        return None;
    }
    Some(url.origin().ascii_serialization())
}

fn valid_template_key(value: &str) -> bool {
    let mut previous_separator = true;
    if value.is_empty() || value.len() > 128 {
        return false;
    }
    for byte in value.bytes() {
        let separator = byte == b'.' || byte == b'-';
        if separator && previous_separator {
            return false;
        }
        if !separator && !byte.is_ascii_lowercase() && !byte.is_ascii_digit() {
            return false;
        }
        previous_separator = separator;
    }
    !previous_separator
}

fn valid_mailbox(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    value.len() <= 254
        && local.len() <= 64
        && local.split('.').all(|atom| {
            !atom.is_empty()
                && atom
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-/=?^_`{|}~".contains(&b))
        })
        && domain.contains('.')
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn encrypt_api_key(master_key: &MasterKey, secret: &str) -> Result<Vec<u8>, MailError> {
    let key_material = master_key
        .derive_mail_api_key()
        .map_err(|_| MailError::Secret)?;
    let cipher = RandomizedNonceKey::new(&AES_256_GCM, key_material.as_slice())
        .map_err(|_| MailError::Secret)?;
    let key_id = master_key.key_id();
    let mut ciphertext = Zeroizing::new(secret.as_bytes().to_vec());
    let nonce = cipher
        .seal_in_place_append_tag(Aad::from(mail_aad(&key_id)), &mut *ciphertext)
        .map_err(|_| MailError::Secret)?;
    let mut envelope = Vec::with_capacity(1 + 16 + NONCE_LEN + ciphertext.len());
    envelope.push(1);
    envelope.extend_from_slice(&key_id);
    envelope.extend_from_slice(nonce.as_ref());
    envelope.extend_from_slice(ciphertext.as_slice());
    Ok(envelope)
}

fn decrypt_api_key(
    master_key: &MasterKey,
    envelope: &[u8],
) -> Result<Zeroizing<String>, MailError> {
    if envelope.first() != Some(&1) || envelope.len() < 1 + 16 + NONCE_LEN + 16 {
        return Err(MailError::Secret);
    }
    let key_id = master_key.key_id();
    if envelope[1..17] != key_id {
        return Err(MailError::Secret);
    }
    let key_material = master_key
        .derive_mail_api_key()
        .map_err(|_| MailError::Secret)?;
    let cipher = RandomizedNonceKey::new(&AES_256_GCM, key_material.as_slice())
        .map_err(|_| MailError::Secret)?;
    let nonce_bytes: &[u8; NONCE_LEN] = envelope[17..17 + NONCE_LEN]
        .try_into()
        .map_err(|_| MailError::Secret)?;
    let nonce = Nonce::try_assume_unique_for_key(nonce_bytes).map_err(|_| MailError::Secret)?;
    let mut plaintext = Zeroizing::new(envelope[17 + NONCE_LEN..].to_vec());
    let opened = cipher
        .open_in_place(nonce, Aad::from(mail_aad(&key_id)), &mut plaintext)
        .map_err(|_| MailError::Secret)?;
    let text = std::str::from_utf8(opened).map_err(|_| MailError::Secret)?;
    Ok(Zeroizing::new(text.to_owned()))
}

fn mail_aad(key_id: &[u8; 16]) -> Vec<u8> {
    let mut aad = b"puxiri mail api key envelope v1\0".to_vec();
    aad.extend_from_slice(key_id);
    aad
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[tokio::test]
    async fn cloudflare_confirms_only_unambiguous_acceptance_of_the_requested_recipient() {
        use axum::{Json, Router, extract::Path, http::HeaderMap, routing::post};
        const RECIPIENT: &str = "recipient@example.test";
        let app = Router::new().route(
            "/{outcome}",
            post(|Path(outcome): Path<String>, headers: HeaderMap, Json(body): Json<Value>| async move {
                assert_eq!(headers["authorization"], "Bearer synthetic-key");
                assert!(!headers.contains_key("idempotency-key"));
                assert_eq!(body["to"], RECIPIENT);
                assert_eq!(body["from"], json!({"address":"sender@example.test","name":"Puxiri"}));
                assert!(body["text"].is_string() && body["html"].is_string());
                let mut result = json!({
                    "message_id":"<fixture-id@example.test>",
                    "delivered":[], "queued":[], "permanent_bounces":[], "suppressed_recipients":[]
                });
                match outcome.as_str() {
                    "ambiguous" => {
                        result["queued"] = json!([RECIPIENT]);
                        result["permanent_bounces"] = json!([RECIPIENT]);
                    }
                    "different" => result["queued"] = json!(["other@example.test"]),
                    "missing_id" => {
                        result["queued"] = json!([RECIPIENT]);
                        result.as_object_mut().unwrap().remove("message_id");
                    }
                    field => result[field] = json!([RECIPIENT]),
                }
                Json(json!({"success":true,"errors":[],"result":result}))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let content = Content::invitation("https://example.test", "en");
        for outcome in [
            "queued",
            "delivered",
            "permanent_bounces",
            "suppressed_recipients",
            "ambiguous",
            "different",
            "missing_id",
        ] {
            let result = send_cloudflare(
                &format!("http://{address}/{outcome}"),
                "synthetic-key",
                "sender@example.test",
                "Puxiri",
                RECIPIENT,
                &content,
            )
            .await;
            match outcome {
                "queued" | "delivered" => assert_eq!(
                    result.unwrap().provider_message_id,
                    "<fixture-id@example.test>"
                ),
                "permanent_bounces" | "suppressed_recipients" => {
                    assert!(matches!(result, Err(MailError::Rejected)))
                }
                _ => assert!(matches!(result, Err(MailError::Unknown))),
            }
        }
        server.abort();
    }

    #[test]
    fn html_alternative_preserves_locale_and_renders_user_content_as_text() {
        let mut content = Content::invitation("https://example.test/?a=1&b=2", "pt-BR");
        content.text = "Título: <rascunho> & revisão\nSegunda linha".to_owned();
        assert_eq!(
            content.html(),
            "<html lang=\"pt-BR\"><body><p>Título: &lt;rascunho&gt; &amp; revisão<br>\nSegunda linha</p><p><a href=\"https://example.test/?a=1&amp;b=2\">Abrir o Puxiri</a></p></body></html>"
        );
        content.variables =
            json!({"invite_url": "javascript:example", "title": "https://project.example.test"});
        assert!(!content.html().contains("<a "));
    }

    #[test]
    fn unusable_json_receipt_ids_leave_delivery_unknown() {
        for field in ["delivery_id", "id"] {
            for id in [" ", "a\0b", "id\n", " id"] {
                assert!(matches!(
                    json_receipt(&json!({(field): id}), field),
                    Err(MailError::Unknown)
                ));
            }
            assert_eq!(
                json_receipt(&json!({(field): "mail:opaque-123"}), field)
                    .unwrap()
                    .provider_message_id,
                "mail:opaque-123"
            );
        }
    }

    #[test]
    fn local_sabia_origin_preserves_ipv6_brackets_and_port() {
        assert_eq!(
            allowed_origin("http://[::1]:8080/").as_deref(),
            Some("http://[::1]:8080")
        );
        assert!(allowed_origin("http://[2001:db8::1]:8080/").is_none());
        assert!(allowed_origin("http://[::1]:8080/messages").is_none());
    }

    #[test]
    fn sender_configuration_requires_one_plain_mailbox() {
        assert!(valid_mailbox("ops.team+alerts@us-east.example.test"));
        for address in [
            "a@@example.test",
            "a,b@example.test",
            "a\nb@example.test",
            "a..b@example.test",
            "a@example..test",
            "a@-mail.example",
            "a@example.test,other@example.test",
        ] {
            assert!(!valid_mailbox(address), "{address:?}");
        }
    }

    #[tokio::test]
    async fn sendgrid_acceptance_uses_the_header_receipt_and_one_personalization() {
        use axum::{
            Json, Router,
            http::{HeaderMap, StatusCode},
            routing::post,
        };
        let app = Router::new().route(
            "/v3/mail/send",
            post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                assert_eq!(headers["authorization"], "Bearer fixture");
                assert!(headers.get("idempotency-key").is_none());
                assert_eq!(
                    body["personalizations"],
                    json!([{"to":[{"email":"recipient@example.test"}]}])
                );
                assert_eq!(body["from"]["email"], "sender@example.test");
                assert_eq!(body["content"][0]["type"], "text/plain");
                assert_eq!(body["content"][1]["type"], "text/html");
                assert!(
                    body["content"][1]["value"]
                        .as_str()
                        .unwrap()
                        .contains("lang=\"en\"")
                );
                assert_eq!(
                    body["tracking_settings"],
                    json!({
                        "click_tracking": {"enable": false, "enable_text": false},
                        "open_tracking": {"enable": false}
                    })
                );
                (StatusCode::ACCEPTED, [("x-message-id", "fixture-id")])
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}/v3/mail/send", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let receipt = send_sendgrid(
            &endpoint,
            "fixture",
            "sender@example.test",
            "Puxiri",
            "recipient@example.test",
            &Content::invitation("https://example.test", "en"),
        )
        .await
        .unwrap();
        assert_eq!(receipt.provider_message_id, "fixture-id");
        server.abort();
    }

    #[tokio::test]
    async fn sendgrid_ambiguous_receipts_are_unknown() {
        use axum::{Router, http::StatusCode, routing::post};
        let app = Router::new()
            .route(
                "/body",
                post(|| async { (StatusCode::ACCEPTED, [("x-message-id", "id")], "unexpected") }),
            )
            .route(
                "/duplicate",
                post(|| async {
                    (
                        StatusCode::ACCEPTED,
                        axum::response::AppendHeaders([
                            ("x-message-id", "first"),
                            ("x-message-id", "second"),
                        ]),
                    )
                }),
            )
            .route("/missing", post(|| async { StatusCode::ACCEPTED }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        for path in ["body", "duplicate", "missing"] {
            let result = send_sendgrid(
                &format!("http://{address}/{path}"),
                "fixture",
                "sender@example.test",
                "Puxiri",
                "recipient@example.test",
                &Content::invitation("https://example.test", "en"),
            )
            .await;
            assert!(matches!(result, Err(MailError::Unknown)), "{path}");
        }
        server.abort();
    }

    #[tokio::test]
    async fn non_json_mail_errors_distinguish_rejection_from_uncertain_delivery() {
        use axum::{Router, http::StatusCode, routing::post};
        let router = Router::new()
            .route(
                "/invalid",
                post(|| async { (StatusCode::UNPROCESSABLE_ENTITY, "invalid sender") }),
            )
            .route(
                "/timeout",
                post(|| async { (StatusCode::REQUEST_TIMEOUT, "timed out") }),
            )
            .route(
                "/gateway",
                post(|| async { (StatusCode::BAD_GATEWAY, "bad gateway") }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        for path in ["invalid", "timeout", "gateway"] {
            let result = post_json(
                &format!("http://{address}/{path}"),
                "fixture",
                "fixture",
                &json!({}),
            )
            .await;
            if path == "invalid" {
                assert!(matches!(result, Err(MailError::Rejected)));
            } else {
                assert!(matches!(result, Err(MailError::Unknown)));
            }
        }
        server.abort();
    }

    #[tokio::test]
    async fn direct_providers_use_separate_hosts_and_send_text_only() {
        let captured = Arc::new(Mutex::new(Vec::new()));
        let captured_server = captured.clone();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let app = axum::Router::new().fallback(axum::routing::post(
                |headers: axum::http::HeaderMap, body: axum::body::Bytes| async move {
                    captured_server.lock().unwrap().push((
                        headers
                            .get(axum::http::header::AUTHORIZATION)
                            .and_then(|value| value.to_str().ok())
                            .unwrap_or("")
                            .to_owned(),
                        String::from_utf8(body.to_vec()).unwrap_or_default(),
                    ));
                    axum::Json(serde_json::json!({"id": "provider-message"}))
                },
            ));
            axum::serve(listener, app).await.unwrap();
        });
        let message = InvitationMail {
            to: "person@example.test".to_owned(),
            invite_url: "https://tracker.example.test/".to_owned(),
            idempotency_key: "01890f3e-7b1c-7cc4-98a7-123456789abc".to_owned(),
        };
        let resend = format!("http://{address}/emails");
        let content = Content::invitation(&message.invite_url, "pt-BR");
        let millionsend = format!("http://{address}/emails");
        let first = send_direct(
            DirectMailEndpoint {
                url: &resend,
                include_html: true,
            },
            "resend-key",
            "puxiri@example.test",
            "Puxiri, Equipe \\ Sul",
            &message.to,
            &message.idempotency_key,
            &content,
        )
        .await
        .unwrap();
        let second = send_direct(
            DirectMailEndpoint {
                url: &millionsend,
                include_html: false,
            },
            "millionsend-key",
            "puxiri@example.test",
            "Puxiri",
            &message.to,
            &message.idempotency_key,
            &content,
        )
        .await
        .unwrap();
        assert_eq!(first.provider_message_id, "provider-message");
        assert_eq!(second.provider_message_id, "provider-message");
        let calls = captured.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert!(calls[0].0.contains("resend-key"));
        let envelope: Value = serde_json::from_str(&calls[0].1).unwrap();
        assert_eq!(
            envelope["from"],
            r#""Puxiri, Equipe \\ Sul" <puxiri@example.test>"#
        );
        assert!(calls[1].0.contains("millionsend-key"));
        let html = envelope["html"].as_str().unwrap();
        assert!(html.contains("lang=\"pt-BR\""));
        assert!(html.contains("href=\"https://tracker.example.test/\""));
        assert_eq!(envelope["text"], content.text);
        assert!(!calls[1].1.contains("\"html\""));
        assert!(calls[0].1.contains("\"text\""));
    }
}
