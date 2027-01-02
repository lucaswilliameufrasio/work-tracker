//! Server-terminal recovery for an installation administrator who lost the
//! authenticator (ADR 0012).
//!
//! There is deliberately no HTTP route for this flow. It runs only from
//! `puxiri recover-admin-mfa`, which requires the stopped server's data
//! directory lock, the installation master key and an interactive terminal.
//! Nothing is written before the new authenticator is confirmed: the old
//! factor and the recovery code stay valid if the operator cancels, types a
//! wrong code or the process dies. Confirmation consumes the recovery code,
//! swaps the factor, rotates recovery codes, revokes sessions and appends the
//! audit event in one transaction.

use std::io;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use chrono::{DateTime, SecondsFormat, Utc};
use sqlx::{Row, SqlitePool};
use thiserror::Error;
use tokio::sync::Mutex;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::audit::{self, AuditEventError, AuditEventKind, AuditEventResult, AuditEventTarget};

use super::super::{
    PasswordError, PasswordService,
    master_key::MasterKey,
    normalize_email_address,
    rate_limit::{AuthRateLimitError, AuthRateLimiter, installation_entry_policies},
    recovery::{RecoveryCodeBatch, RecoveryCodeError, RecoveryCodePolicy, RecoveryCodeStore},
};
use super::{TotpError, TotpPolicy, TotpSecret, TotpSecretBox, TotpSecretBoxError};
use crate::auth::time::format_timestamp;

/// The terminal has no client address. Every attempt shares one loopback
/// subject, the normalized account identity and the installation bucket.
const TERMINAL_SUBJECT: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const RECOVERY_CODE_COUNT: u8 = 8;
const AUTHENTICATOR_CODE_ATTEMPTS: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdminRecoveryPath {
    /// Default: one unused recovery code from the administrator's batch.
    RecoveryCode,
    /// Explicit `--without-recovery-codes`: the current account password and
    /// a typed confirmation. See ADR 0012 for why and for the risk.
    Password,
}

impl AdminRecoveryPath {
    fn audit_kind(self) -> AuditEventKind {
        match self {
            Self::RecoveryCode => AuditEventKind::AdminMfaRecoveryWithRecoveryCode,
            Self::Password => AuditEventKind::AdminMfaRecoveryWithPassword,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    PtBr,
    En,
}

impl Language {
    /// Picks pt-BR for a Portuguese POSIX locale, English otherwise.
    pub fn from_locale(locale: Option<&str>) -> Self {
        match locale {
            Some(value) if value.to_ascii_lowercase().starts_with("pt") => Self::PtBr,
            _ => Self::En,
        }
    }

    pub fn from_environment() -> Self {
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|name| std::env::var(name).ok())
            .find(|value| !value.is_empty());
        Self::from_locale(locale.as_deref())
    }
}

/// Operator input and output. Secret prompts must not echo what is typed.
/// Both readers return `UnexpectedEof` when input ends, which cancels the
/// recovery without changes.
pub trait AdminRecoveryTerminal {
    fn show(&mut self, text: &str) -> io::Result<()>;
    fn read_line(&mut self, prompt: &str) -> io::Result<Zeroizing<String>>;
    fn read_hidden(&mut self, prompt: &str) -> io::Result<Zeroizing<String>>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdminRecoveryRefusal {
    ServerRunning,
    InvalidEmail,
    AccountNotFound,
    AccountDisabled,
    NotAdministrator,
    NoAuthenticator,
    NoPassword,
    InvalidRecoveryCode,
    InvalidPassword,
    ConfirmationMismatch,
    InvalidAuthenticatorCode,
    AccountChanged,
    Throttled { until: DateTime<Utc> },
    Cancelled,
}

impl AdminRecoveryRefusal {
    pub fn message(self, language: Language) -> String {
        let pt = language == Language::PtBr;
        let text = match self {
            Self::ServerRunning => {
                if pt {
                    "O servidor do Puxiri está ligado neste diretório de dados, ou outro comando do Puxiri está usando o diretório. Pare o servidor ou feche o outro comando e tente de novo. Nada foi alterado."
                } else {
                    "The Puxiri server is running on this data directory, or another Puxiri command is using it. Stop the server or close the other command and try again. Nothing was changed."
                }
            }
            Self::InvalidEmail => {
                if pt {
                    "O e-mail informado não é válido. Nada foi alterado."
                } else {
                    "The email address is not valid. Nothing was changed."
                }
            }
            Self::AccountNotFound => {
                if pt {
                    "Nenhuma conta com e-mail confirmado usa este endereço. Nada foi alterado."
                } else {
                    "No account with a confirmed email uses this address. Nothing was changed."
                }
            }
            Self::AccountDisabled => {
                if pt {
                    "Esta conta está desativada. Reative a conta antes de recuperar o autenticador. Nada foi alterado."
                } else {
                    "This account is disabled. Reactivate it before recovering the authenticator. Nothing was changed."
                }
            }
            Self::NotAdministrator => {
                if pt {
                    "Esta conta não administra a instalação. Quem não é administrador recupera o acesso com um administrador. Nada foi alterado."
                } else {
                    "This account is not an installation administrator. Other people recover access through an administrator. Nothing was changed."
                }
            }
            Self::NoAuthenticator => {
                if pt {
                    "Esta conta não tem autenticador ativo. Use `puxiri enroll-totp` para cadastrar um. Nada foi alterado."
                } else {
                    "This account has no active authenticator. Use `puxiri enroll-totp` to add one. Nothing was changed."
                }
            }
            Self::NoPassword => {
                if pt {
                    "Esta conta não tem senha local, então o caminho sem códigos de recuperação não se aplica. Nada foi alterado."
                } else {
                    "This account has no local password, so the path without recovery codes does not apply. Nothing was changed."
                }
            }
            Self::InvalidRecoveryCode => {
                if pt {
                    "Código de recuperação errado ou já usado. Nada foi alterado. Você pode tentar de novo com outro código."
                } else {
                    "The recovery code is wrong or already used. Nothing was changed. You can try again with another code."
                }
            }
            Self::InvalidPassword => {
                if pt {
                    "Senha não aceita. Nada foi alterado."
                } else {
                    "The password was not accepted. Nothing was changed."
                }
            }
            Self::ConfirmationMismatch => {
                if pt {
                    "A confirmação não confere com o e-mail da conta. Nada foi alterado."
                } else {
                    "The confirmation does not match the account email. Nothing was changed."
                }
            }
            Self::InvalidAuthenticatorCode => {
                if pt {
                    "O código do autenticador novo não foi aceito. O autenticador antigo continua valendo e o código de recuperação não foi usado."
                } else {
                    "The new authenticator code was not accepted. The old authenticator still works and the recovery code was not used."
                }
            }
            Self::AccountChanged => {
                if pt {
                    "A conta mudou durante a recuperação (senha, autenticador ou situação). Nada foi alterado. Rode o comando de novo."
                } else {
                    "The account changed during recovery (password, authenticator or status). Nothing was changed. Run the command again."
                }
            }
            Self::Throttled { until } => {
                let until = until.to_rfc3339_opts(SecondsFormat::Secs, true);
                return if pt {
                    format!(
                        "Tentativas demais. Tente de novo depois de {until}. Nada foi alterado."
                    )
                } else {
                    format!("Too many attempts. Try again after {until}. Nothing was changed.")
                };
            }
            Self::Cancelled => {
                if pt {
                    "Recuperação cancelada. O autenticador antigo continua valendo."
                } else {
                    "Recovery cancelled. The old authenticator still works."
                }
            }
        };
        text.to_owned()
    }
}

#[derive(Debug, Error)]
pub enum AdminRecoveryError {
    #[error("administrator recovery refused: {0:?}")]
    Refused(AdminRecoveryRefusal),
    #[error("administrator recovery persistence failed: {0}")]
    Database(#[from] sqlx::Error),
    #[error("administrator recovery code operation failed: {0}")]
    RecoveryCode(#[from] RecoveryCodeError),
    #[error("administrator recovery rate-limit operation failed: {0}")]
    RateLimit(#[from] AuthRateLimitError),
    #[error("administrator recovery audit persistence failed: {0}")]
    Audit(#[from] AuditEventError),
    #[error("administrator recovery password check failed: {0}")]
    Password(#[from] PasswordError),
    #[error("administrator recovery terminal failed: {0}")]
    Terminal(#[from] io::Error),
    #[error("administrator recovery state is malformed")]
    InvalidState,
    #[error(transparent)]
    Totp(#[from] TotpError),
    #[error(transparent)]
    SecretBox(#[from] TotpSecretBoxError),
}

impl AdminRecoveryError {
    pub fn refusal(&self) -> Option<AdminRecoveryRefusal> {
        match self {
            Self::Refused(refusal) => Some(*refusal),
            _ => None,
        }
    }
}

fn refused<T>(refusal: AdminRecoveryRefusal) -> Result<T, AdminRecoveryError> {
    Err(AdminRecoveryError::Refused(refusal))
}

/// An installation administrator eligible for recovery. Holds no secret.
pub struct AdminRecoveryAccount {
    user_id: String,
    email_key: String,
    active_credential_id: String,
    password_hash: Option<String>,
}

/// Proof that the operator passed one recovery path. It grants nothing until
/// `complete` revalidates the account in the confirming transaction.
pub struct VerifiedAdminRecovery {
    account: AdminRecoveryAccount,
    path: AdminRecoveryPath,
    recovery_code: Option<Zeroizing<String>>,
}

impl VerifiedAdminRecovery {
    pub fn path(&self) -> AdminRecoveryPath {
        self.path
    }
}

/// The replacement authenticator lives only in memory until confirmation.
pub struct PendingAuthenticator {
    credential_id: Uuid,
    secret: TotpSecret,
}

impl PendingAuthenticator {
    pub fn generate() -> Result<Self, AdminRecoveryError> {
        Ok(Self {
            credential_id: Uuid::now_v7(),
            secret: TotpSecret::generate()?,
        })
    }

    /// Display once to the operator's terminal; never log or persist it.
    pub fn setup_key(&self) -> Zeroizing<String> {
        self.secret.reveal_for_enrollment()
    }
}

#[derive(Clone)]
pub struct AdminMfaRecovery {
    pool: SqlitePool,
    secret_box: TotpSecretBox,
    rate_limiter: AuthRateLimiter,
    recovery_codes: RecoveryCodeStore,
    passwords: PasswordService,
    confirmation: Arc<Mutex<()>>,
}

impl AdminMfaRecovery {
    /// Uses the same attempt limits as web entry. Opening fails when the
    /// master key does not match the one that created the rate-limit state.
    pub async fn open(pool: SqlitePool, master_key: MasterKey) -> Result<Self, AdminRecoveryError> {
        let rate_limiter = AuthRateLimiter::open(
            pool.clone(),
            master_key.clone(),
            installation_entry_policies()?,
        )
        .await?;
        Ok(Self {
            recovery_codes: RecoveryCodeStore::new(pool.clone()),
            secret_box: TotpSecretBox::new(master_key),
            passwords: PasswordService::default(),
            confirmation: Arc::default(),
            rate_limiter,
            pool,
        })
    }

    /// Held while a typed authenticator code is being confirmed, and kept once
    /// recovery succeeds. An interrupt handler must take it before it reports
    /// a cancellation: after the commit, the old factor no longer works and
    /// the new recovery codes still have to be shown.
    pub fn confirmation(&self) -> Arc<Mutex<()>> {
        Arc::clone(&self.confirmation)
    }

    pub async fn find_account(
        &self,
        email_address: &str,
    ) -> Result<AdminRecoveryAccount, AdminRecoveryError> {
        let Ok(email) = normalize_email_address(email_address) else {
            return refused(AdminRecoveryRefusal::InvalidEmail);
        };
        let row = sqlx::query(
            "SELECT users.id, users.state, \
                    EXISTS(SELECT 1 FROM installation_admins \
                           WHERE installation_admins.user_id = users.id) AS admin, \
                    (SELECT mfa_credentials.id FROM mfa_credentials \
                     WHERE mfa_credentials.user_id = users.id \
                       AND mfa_credentials.activated_at IS NOT NULL) AS credential_id, \
                    (SELECT password_credentials.password_hash FROM password_credentials \
                     WHERE password_credentials.user_id = users.id) AS password_hash \
             FROM user_emails JOIN users ON users.id = user_emails.user_id \
             WHERE user_emails.address_key = ? AND user_emails.confirmed_at IS NOT NULL",
        )
        .bind(&email.key)
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row else {
            return refused(AdminRecoveryRefusal::AccountNotFound);
        };
        let state: String = row.try_get("state")?;
        if state != "active" {
            return refused(AdminRecoveryRefusal::AccountDisabled);
        }
        let admin: bool = row.try_get("admin")?;
        if !admin {
            return refused(AdminRecoveryRefusal::NotAdministrator);
        }
        let Some(active_credential_id) = row.try_get::<Option<String>, _>("credential_id")? else {
            return refused(AdminRecoveryRefusal::NoAuthenticator);
        };
        Ok(AdminRecoveryAccount {
            user_id: row.try_get("id")?,
            email_key: email.key,
            active_credential_id,
            password_hash: row.try_get("password_hash")?,
        })
    }

    /// Checks one unused recovery code without consuming it.
    pub async fn verify_recovery_code(
        &self,
        account: AdminRecoveryAccount,
        recovery_code: Zeroizing<String>,
        now: DateTime<Utc>,
    ) -> Result<VerifiedAdminRecovery, AdminRecoveryError> {
        let path = AdminRecoveryPath::RecoveryCode;
        self.refuse_if_blocked(&account, now).await?;
        if !self
            .recovery_codes
            .is_unused(&account.user_id, recovery_code.as_str())
            .await?
        {
            return self
                .reject(
                    &account,
                    path,
                    AdminRecoveryRefusal::InvalidRecoveryCode,
                    now,
                )
                .await;
        }
        Ok(VerifiedAdminRecovery {
            account,
            path,
            recovery_code: Some(recovery_code),
        })
    }

    /// Checks the current account password for the explicit path without
    /// recovery codes. The caller must already have shown the warning and
    /// received the typed confirmation.
    pub async fn verify_password(
        &self,
        account: AdminRecoveryAccount,
        mut password: Zeroizing<String>,
        now: DateTime<Utc>,
    ) -> Result<VerifiedAdminRecovery, AdminRecoveryError> {
        let path = AdminRecoveryPath::Password;
        let Some(password_hash) = account.password_hash.clone() else {
            return refused(AdminRecoveryRefusal::NoPassword);
        };
        self.refuse_if_blocked(&account, now).await?;
        let password = std::mem::take(&mut *password);
        if !self.passwords.verify(password, password_hash).await? {
            return self
                .reject(&account, path, AdminRecoveryRefusal::InvalidPassword, now)
                .await;
        }
        Ok(VerifiedAdminRecovery {
            account,
            path,
            recovery_code: None,
        })
    }

    /// Confirms the replacement authenticator and commits the whole recovery
    /// atomically. Any refusal leaves the factor, codes and sessions intact.
    pub async fn complete(
        &self,
        verified: &VerifiedAdminRecovery,
        pending: &PendingAuthenticator,
        authenticator_code: &str,
        now: DateTime<Utc>,
    ) -> Result<RecoveryCodeBatch, AdminRecoveryError> {
        let account = &verified.account;
        self.refuse_if_blocked(account, now).await?;
        let Some(matched_step) = pending.secret.matching_step(
            authenticator_code,
            now,
            None,
            TotpPolicy::authenticator_default(),
        ) else {
            return self
                .reject(
                    account,
                    verified.path,
                    AdminRecoveryRefusal::InvalidAuthenticatorCode,
                    now,
                )
                .await;
        };
        let matched_step =
            i64::try_from(matched_step).map_err(|_| AdminRecoveryError::InvalidState)?;
        let user_id =
            Uuid::parse_str(&account.user_id).map_err(|_| AdminRecoveryError::InvalidState)?;
        let envelope =
            self.secret_box
                .encrypt(&user_id, &pending.credential_id, &pending.secret)?;
        let credential_id = pending.credential_id.to_string();
        let now_text = format_timestamp(now);
        let checked_password_hash = match verified.path {
            AdminRecoveryPath::Password => account.password_hash.as_deref(),
            AdminRecoveryPath::RecoveryCode => None,
        };

        let mut transaction = crate::db::admitted_write(&self.pool).await?;
        if let Some(until) = self
            .rate_limiter
            .blocked_until_in_transaction(
                &mut transaction,
                TERMINAL_SUBJECT,
                &account.email_key,
                now,
            )
            .await?
        {
            transaction.rollback().await?;
            return refused(AdminRecoveryRefusal::Throttled { until });
        }
        let unchanged: i64 = sqlx::query_scalar(
            "SELECT EXISTS( \
                 SELECT 1 FROM users \
                 JOIN user_emails ON user_emails.user_id = users.id \
                 WHERE users.id = ?1 AND users.state = 'active' \
                   AND user_emails.address_key = ?2 \
                   AND user_emails.confirmed_at IS NOT NULL \
                   AND EXISTS (SELECT 1 FROM installation_admins \
                               WHERE installation_admins.user_id = users.id) \
                   AND EXISTS (SELECT 1 FROM mfa_credentials \
                               WHERE mfa_credentials.id = ?3 \
                                 AND mfa_credentials.user_id = users.id \
                                 AND mfa_credentials.activated_at IS NOT NULL) \
                   AND (?4 IS NULL OR EXISTS ( \
                        SELECT 1 FROM password_credentials \
                        WHERE password_credentials.user_id = users.id \
                          AND password_credentials.password_hash = ?4)))",
        )
        .bind(&account.user_id)
        .bind(&account.email_key)
        .bind(&account.active_credential_id)
        .bind(checked_password_hash)
        .fetch_one(&mut **transaction)
        .await?;
        if unchanged != 1 {
            transaction.rollback().await?;
            return refused(AdminRecoveryRefusal::AccountChanged);
        }

        if let Some(recovery_code) = &verified.recovery_code
            && !self
                .recovery_codes
                .consume_in_transaction(
                    &mut transaction,
                    &account.user_id,
                    recovery_code.as_str(),
                    now,
                )
                .await?
        {
            transaction.rollback().await?;
            return self
                .reject(
                    account,
                    verified.path,
                    AdminRecoveryRefusal::InvalidRecoveryCode,
                    now,
                )
                .await;
        }

        let deleted = sqlx::query(
            "DELETE FROM mfa_credentials \
             WHERE id = ? AND user_id = ? AND activated_at IS NOT NULL",
        )
        .bind(&account.active_credential_id)
        .bind(&account.user_id)
        .execute(&mut **transaction)
        .await?;
        if deleted.rows_affected() != 1 {
            transaction.rollback().await?;
            return refused(AdminRecoveryRefusal::AccountChanged);
        }
        sqlx::query(
            "INSERT INTO mfa_credentials \
             (id, user_id, secret_envelope, created_at, expires_at, activated_at, last_accepted_step) \
             VALUES (?, ?, ?, ?, NULL, ?, ?)",
        )
        .bind(&credential_id)
        .bind(&account.user_id)
        .bind(envelope.as_bytes())
        .bind(&now_text)
        .bind(&now_text)
        .bind(matched_step)
        .execute(&mut **transaction)
        .await?;

        let recovery_codes = self
            .recovery_codes
            .issue_in_transaction(
                &mut transaction,
                &account.user_id,
                RecoveryCodePolicy::new(RECOVERY_CODE_COUNT)?,
                now,
            )
            .await?;
        sqlx::query(
            "UPDATE sessions SET revoked_at = COALESCE(revoked_at, ?), \
                                  mfa_authenticated_at = NULL \
             WHERE user_id = ?",
        )
        .bind(&now_text)
        .bind(&account.user_id)
        .execute(&mut **transaction)
        .await?;
        self.rate_limiter
            .record_success_in_transaction(&mut transaction, &account.email_key)
            .await?;
        audit::append_in_transaction(
            &mut transaction,
            Some(&account.user_id),
            verified.path.audit_kind(),
            AuditEventResult::Success,
            &AuditEventTarget::mfa_credential(&credential_id),
            now,
        )
        .await?;
        transaction.commit().await?;
        Ok(recovery_codes)
    }

    /// Drives the whole recovery through an interactive terminal. `now` is
    /// read at every check so a slow operator is judged at the real time.
    pub async fn run(
        &self,
        terminal: &mut dyn AdminRecoveryTerminal,
        email_address: &str,
        path: AdminRecoveryPath,
        language: Language,
        now: &(dyn Fn() -> DateTime<Utc> + Sync),
    ) -> Result<(), AdminRecoveryError> {
        let result = self
            .run_steps(terminal, email_address, path, language, now)
            .await;
        match result {
            Err(AdminRecoveryError::Terminal(error))
                if matches!(
                    error.kind(),
                    io::ErrorKind::UnexpectedEof | io::ErrorKind::Interrupted
                ) =>
            {
                refused(AdminRecoveryRefusal::Cancelled)
            }
            other => other,
        }
    }

    async fn run_steps(
        &self,
        terminal: &mut dyn AdminRecoveryTerminal,
        email_address: &str,
        path: AdminRecoveryPath,
        language: Language,
        now: &(dyn Fn() -> DateTime<Utc> + Sync),
    ) -> Result<(), AdminRecoveryError> {
        let text = Prompts(language);
        let account = self.find_account(email_address).await?;
        self.refuse_if_blocked(&account, now()).await?;
        let verified = match path {
            AdminRecoveryPath::RecoveryCode => {
                let code = terminal.read_hidden(text.recovery_code())?;
                let code = Zeroizing::new(code.trim().to_owned());
                self.verify_recovery_code(account, code, now()).await?
            }
            AdminRecoveryPath::Password => {
                if account.password_hash.is_none() {
                    return refused(AdminRecoveryRefusal::NoPassword);
                }
                terminal.show(text.password_path_warning())?;
                let typed = terminal.read_line(text.confirmation())?;
                let confirmed = normalize_email_address(typed.as_str())
                    .is_ok_and(|email| email.key == account.email_key);
                if !confirmed {
                    return refused(AdminRecoveryRefusal::ConfirmationMismatch);
                }
                let mut password = terminal.read_hidden(text.password())?;
                strip_line_ending(&mut password);
                self.verify_password(account, password, now()).await?
            }
        };

        let pending = PendingAuthenticator::generate()?;
        terminal.show(text.setup_key())?;
        terminal.show(pending.setup_key().as_str())?;
        let mut attempt = 1;
        let recovery_codes = loop {
            let code = terminal.read_line(text.authenticator_code())?;
            let confirming = Arc::clone(&self.confirmation).lock_owned().await;
            match self.complete(&verified, &pending, code.trim(), now()).await {
                Ok(codes) => {
                    std::mem::forget(confirming);
                    break codes;
                }
                Err(AdminRecoveryError::Refused(
                    AdminRecoveryRefusal::InvalidAuthenticatorCode,
                )) if attempt < AUTHENTICATOR_CODE_ATTEMPTS => {
                    attempt += 1;
                    terminal.show(text.retry_authenticator_code())?;
                }
                Err(error) => return Err(error),
            }
        };
        terminal.show(text.completed())?;
        for code in recovery_codes.codes() {
            terminal.show(code)?;
        }
        Ok(())
    }

    async fn refuse_if_blocked(
        &self,
        account: &AdminRecoveryAccount,
        now: DateTime<Utc>,
    ) -> Result<(), AdminRecoveryError> {
        match self
            .rate_limiter
            .blocked_until(TERMINAL_SUBJECT, &account.email_key, now)
            .await?
        {
            Some(until) => refused(AdminRecoveryRefusal::Throttled { until }),
            None => Ok(()),
        }
    }

    /// Records a failed secret check in the attempt limits and the audit log
    /// together. Only the path and the account are recorded, never the value.
    async fn reject<T>(
        &self,
        account: &AdminRecoveryAccount,
        path: AdminRecoveryPath,
        refusal: AdminRecoveryRefusal,
        now: DateTime<Utc>,
    ) -> Result<T, AdminRecoveryError> {
        let mut transaction = crate::db::admitted_write(&self.pool).await?;
        let blocked_until = self
            .rate_limiter
            .record_failure_in_transaction(
                &mut transaction,
                TERMINAL_SUBJECT,
                &account.email_key,
                now,
            )
            .await?;
        audit::append_in_transaction(
            &mut transaction,
            Some(&account.user_id),
            path.audit_kind(),
            AuditEventResult::Failure,
            &AuditEventTarget::user(&account.user_id),
            now,
        )
        .await?;
        transaction.commit().await?;
        match blocked_until {
            Some(until) => refused(AdminRecoveryRefusal::Throttled { until }),
            None => refused(refusal),
        }
    }
}

fn strip_line_ending(value: &mut Zeroizing<String>) {
    while value.ends_with(['\n', '\r']) {
        value.pop();
    }
}

struct Prompts(Language);

impl Prompts {
    fn pick(&self, pt: &'static str, en: &'static str) -> &'static str {
        match self.0 {
            Language::PtBr => pt,
            Language::En => en,
        }
    }

    fn recovery_code(&self) -> &'static str {
        self.pick(
            "Código de recuperação ainda não usado (a digitação não aparece): ",
            "Unused recovery code (typing is hidden): ",
        )
    }

    fn password_path_warning(&self) -> &'static str {
        self.pick(
            "ATENÇÃO: recuperação sem códigos de recuperação.\n\
             Ela aceita só a senha atual da conta, por isso existe apenas aqui no servidor.\n\
             Se você confirmar um autenticador novo: o antigo deixa de valer, todos os\n\
             códigos de recuperação antigos deixam de valer, todas as sessões desta conta\n\
             são encerradas e a auditoria registra que a senha foi usada no lugar do código.",
            "WARNING: recovery without recovery codes.\n\
             It accepts only the current account password, so it exists only here on the server.\n\
             If you confirm a new authenticator: the old one stops working, every old\n\
             recovery code stops working, every session of this account is ended and the\n\
             audit log records that the password was used instead of a recovery code.",
        )
    }

    fn confirmation(&self) -> &'static str {
        self.pick(
            "Para continuar, digite de novo o e-mail da conta: ",
            "To continue, type the account email address again: ",
        )
    }

    fn password(&self) -> &'static str {
        self.pick(
            "Senha atual da conta (a digitação não aparece): ",
            "Current account password (typing is hidden): ",
        )
    }

    fn setup_key(&self) -> &'static str {
        self.pick(
            "Cadastre esta chave no autenticador novo (TOTP, SHA-1, 6 dígitos, 30 segundos):",
            "Enter this setup key in the new authenticator (TOTP, SHA-1, 6 digits, 30 seconds):",
        )
    }

    fn authenticator_code(&self) -> &'static str {
        self.pick(
            "Código atual de seis dígitos do autenticador novo: ",
            "Current six-digit code from the new authenticator: ",
        )
    }

    fn retry_authenticator_code(&self) -> &'static str {
        self.pick(
            "Código não aceito. O autenticador antigo continua valendo. Tente de novo.",
            "Code not accepted. The old authenticator still works. Try again.",
        )
    }

    fn completed(&self) -> &'static str {
        self.pick(
            "Autenticador novo ativado. O antigo não vale mais e todas as sessões desta conta foram encerradas.\n\
             Guarde estes códigos de recuperação fora do computador. Os antigos não valem mais e estes não serão mostrados de novo:",
            "New authenticator activated. The old one no longer works and every session of this account was ended.\n\
             Save these recovery codes offline. The old ones no longer work and these will not be shown again:",
        )
    }
}

/// The process's own terminal. Secret prompts turn local echo off and
/// restore it before returning.
pub struct ProcessTerminal;

impl ProcessTerminal {
    fn prompt(prompt: &str) -> io::Result<()> {
        use std::io::Write;
        let mut output = io::stdout().lock();
        output.write_all(prompt.as_bytes())?;
        output.flush()
    }

    /// Blocks outside the async workers so the Ctrl+C handler keeps running.
    /// Requires the multi-threaded Tokio runtime used by the binary.
    fn line() -> io::Result<Zeroizing<String>> {
        tokio::task::block_in_place(|| {
            let mut line = Zeroizing::new(String::new());
            if io::stdin().read_line(&mut line)? == 0 {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
            }
            strip_line_ending(&mut line);
            Ok(line)
        })
    }
}

impl AdminRecoveryTerminal for ProcessTerminal {
    fn show(&mut self, text: &str) -> io::Result<()> {
        use std::io::Write;
        let mut output = io::stdout().lock();
        writeln!(output, "{text}")?;
        output.flush()
    }

    fn read_line(&mut self, prompt: &str) -> io::Result<Zeroizing<String>> {
        Self::prompt(prompt)?;
        Self::line()
    }

    fn read_hidden(&mut self, prompt: &str) -> io::Result<Zeroizing<String>> {
        Self::prompt(prompt)?;
        let _echo = hidden_input::EchoOff::enable()?;
        Self::line()
    }
}

#[cfg(unix)]
pub mod hidden_input {
    use std::io;

    use rustix::termios::{LocalModes, OptionalActions, Termios, tcgetattr, tcsetattr};

    fn io_error(error: rustix::io::Errno) -> io::Error {
        io::Error::from_raw_os_error(error.raw_os_error())
    }

    /// Saved terminal modes, restored on drop. `capture` also lets the
    /// interrupt handler put echo back if Ctrl+C arrives mid-prompt.
    pub struct SavedModes(Termios);

    impl SavedModes {
        pub fn capture() -> io::Result<Self> {
            tcgetattr(io::stdin()).map(Self).map_err(io_error)
        }

        pub fn restore(&self) {
            let _ = tcsetattr(io::stdin(), OptionalActions::Now, &self.0);
        }
    }

    pub struct EchoOff(SavedModes);

    impl EchoOff {
        pub fn enable() -> io::Result<Self> {
            let saved = SavedModes::capture()?;
            let mut hidden = saved.0.clone();
            hidden.local_modes.remove(LocalModes::ECHO);
            // Still move to the next line when Enter is pressed.
            hidden.local_modes.insert(LocalModes::ECHONL);
            tcsetattr(io::stdin(), OptionalActions::Flush, &hidden).map_err(io_error)?;
            Ok(Self(saved))
        }
    }

    impl Drop for EchoOff {
        fn drop(&mut self) {
            self.0.restore();
        }
    }
}

#[cfg(not(unix))]
pub mod hidden_input {
    use std::io;

    pub struct SavedModes;

    impl SavedModes {
        pub fn capture() -> io::Result<Self> {
            Ok(Self)
        }

        pub fn restore(&self) {}
    }

    pub struct EchoOff;

    impl EchoOff {
        pub fn enable() -> io::Result<Self> {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "hidden terminal input is only supported on Unix",
            ))
        }
    }
}
