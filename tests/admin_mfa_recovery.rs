//! Server-terminal recovery of an installation administrator who lost the
//! authenticator (ADR 0012). The library flow runs through a scripted
//! terminal; the last test drives the real command on a pseudo-terminal.

use std::collections::VecDeque;
use std::io;

use chrono::{DateTime, TimeDelta, Utc};
use puxiri::{
    auth::{
        PasswordService,
        credentials::CredentialStore,
        master_key::{MasterKey, MasterKeyStore},
        mfa::{
            TotpSecretBox,
            admin_recovery::{
                AdminMfaRecovery, AdminRecoveryError, AdminRecoveryPath, AdminRecoveryRefusal,
                AdminRecoveryTerminal, Language, PendingAuthenticator,
            },
            store::TotpCredentialStore,
        },
        recovery::RecoveryCodePolicy,
    },
    db::Database,
};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio::sync::Mutex;
use uuid::Uuid;
use zeroize::Zeroizing;

#[path = "support/totp.rs"]
mod totp;

// Fixtures hash passwords; the process-wide KDF admission limit is small.
static KDF_TEST_LOCK: Mutex<()> = Mutex::const_new(());
const EMAIL: &str = "admin@example.test";
const PASSWORD: &str = "administrator recovery passphrase";

struct Fixture {
    _directory: TempDir,
    database: Database,
    master_key: MasterKey,
    recovery: AdminMfaRecovery,
    user_id: String,
    old_secret: Zeroizing<String>,
    codes: Vec<Zeroizing<String>>,
    enrolled_at: DateTime<Utc>,
    now: DateTime<Utc>,
}

fn at(value: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(value)
        .unwrap()
        .with_timezone(&Utc)
}

async fn insert_user(
    database: &Database,
    email: &str,
    state: &str,
    admin: bool,
    password_hash: &str,
) -> String {
    let user_id = Uuid::now_v7().to_string();
    let now_text = "2026-10-13T12:00:00.000000000Z";
    sqlx::query(
        "INSERT INTO users (id, display_name, state, created_at, updated_at) \
         VALUES (?, 'Admin recovery test', ?, ?, ?)",
    )
    .bind(&user_id)
    .bind(state)
    .bind(now_text)
    .bind(now_text)
    .execute(database.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_emails \
         (id, user_id, address, address_key, is_primary, confirmed_at, created_at) \
         VALUES (?, ?, ?, ?, 1, ?, ?)",
    )
    .bind(Uuid::now_v7().to_string())
    .bind(&user_id)
    .bind(email)
    .bind(email)
    .bind(now_text)
    .bind(now_text)
    .execute(database.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO password_credentials (user_id, password_hash, changed_at) VALUES (?, ?, ?)",
    )
    .bind(&user_id)
    .bind(password_hash)
    .bind(now_text)
    .execute(database.pool())
    .await
    .unwrap();
    if admin {
        sqlx::query(
            "INSERT OR IGNORE INTO organizations \
             (id, name, locale, timezone, created_at, updated_at) \
             VALUES (1, 'Admin recovery test', 'en', 'UTC', ?, ?)",
        )
        .bind(now_text)
        .bind(now_text)
        .execute(database.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO organization_members \
             (organization_id, user_id, role, created_at) VALUES (1, ?, 'admin', ?)",
        )
        .bind(&user_id)
        .bind(now_text)
        .execute(database.pool())
        .await
        .unwrap();
        sqlx::query("INSERT INTO installation_admins (user_id, created_at) VALUES (?, ?)")
            .bind(&user_id)
            .bind(now_text)
            .execute(database.pool())
            .await
            .unwrap();
    }
    user_id
}

/// Enrolls TOTP and issues eight recovery codes, as setup does.
async fn enroll(
    database: &Database,
    master_key: &MasterKey,
    user_id: &str,
    now: DateTime<Utc>,
) -> (Zeroizing<String>, Vec<Zeroizing<String>>) {
    let store = TotpCredentialStore::new(
        database.pool().clone(),
        TotpSecretBox::new(master_key.clone()),
    );
    let user = Uuid::parse_str(user_id).unwrap();
    let enrollment = store.begin_enrollment(user, now).await.unwrap();
    let secret = Zeroizing::new(enrollment.secret_for_display().to_owned());
    let batch = store
        .confirm_with_recovery_codes(
            user,
            &totp::code_for_secret(&secret, now),
            now,
            RecoveryCodePolicy::new(8).unwrap(),
        )
        .await
        .unwrap()
        .unwrap();
    let codes = batch
        .codes()
        .map(|code| Zeroizing::new(code.to_owned()))
        .collect();
    (secret, codes)
}

async fn fixture() -> Fixture {
    let directory = TempDir::new().unwrap();
    let database = Database::open(directory.path()).await.unwrap();
    let master_key = MasterKeyStore::load_or_create(&directory.path().join("master.key")).unwrap();
    let password_hash = PasswordService::default()
        .hash(PASSWORD.to_owned())
        .await
        .unwrap();
    let user_id = insert_user(&database, EMAIL, "active", true, &password_hash).await;
    let enrolled_at = at("2026-10-13T12:00:00Z");
    let (old_secret, codes) = enroll(&database, &master_key, &user_id, enrolled_at).await;
    let recovery = AdminMfaRecovery::open(database.pool().clone(), master_key.clone())
        .await
        .unwrap();
    Fixture {
        _directory: directory,
        database,
        master_key,
        recovery,
        user_id,
        old_secret,
        codes,
        enrolled_at,
        now: enrolled_at + TimeDelta::minutes(10),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Input {
    Line(String),
    Hidden(String),
    /// Computes the current code of the setup key shown last.
    NewAuthenticatorCode,
    WrongAuthenticatorCode,
    Eof,
}

struct ScriptedTerminal {
    inputs: VecDeque<Input>,
    output: Vec<String>,
    now: DateTime<Utc>,
}

impl ScriptedTerminal {
    fn new(now: DateTime<Utc>, inputs: Vec<Input>) -> Self {
        Self {
            inputs: inputs.into(),
            output: Vec::new(),
            now,
        }
    }

    fn setup_key(&self) -> Option<&str> {
        self.output
            .iter()
            .rev()
            .find(|line| line.len() == 32 && line.bytes().all(|b| b.is_ascii_alphanumeric()))
            .map(String::as_str)
    }

    /// The display-once recovery codes after the completion message.
    fn recovery_codes(&self) -> Vec<String> {
        let Some(start) = self
            .output
            .iter()
            .position(|line| line.contains("Save these recovery codes offline"))
        else {
            return Vec::new();
        };
        self.output[start + 1..].to_vec()
    }

    fn next(&mut self, hidden: bool) -> io::Result<Zeroizing<String>> {
        let input = self.inputs.pop_front().expect("unexpected prompt");
        let value = match input {
            Input::Line(value) if !hidden => value,
            Input::Hidden(value) if hidden => value,
            Input::NewAuthenticatorCode if !hidden => {
                totp::code_for_secret(self.setup_key().unwrap(), self.now)
            }
            Input::WrongAuthenticatorCode if !hidden => {
                let right = totp::code_for_secret(self.setup_key().unwrap(), self.now);
                let wrong = (right.parse::<u32>().unwrap() + 1) % 1_000_000;
                format!("{wrong:06}")
            }
            Input::Eof => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
            other => panic!("prompt hidden={hidden} got {other:?}"),
        };
        Ok(Zeroizing::new(value))
    }
}

impl AdminRecoveryTerminal for ScriptedTerminal {
    fn show(&mut self, text: &str) -> io::Result<()> {
        self.output.extend(text.lines().map(str::to_owned));
        Ok(())
    }

    fn read_line(&mut self, _prompt: &str) -> io::Result<Zeroizing<String>> {
        self.next(false)
    }

    fn read_hidden(&mut self, _prompt: &str) -> io::Result<Zeroizing<String>> {
        self.next(true)
    }
}

async fn run(
    fixture: &Fixture,
    email: &str,
    path: AdminRecoveryPath,
    inputs: Vec<Input>,
) -> (Result<(), AdminRecoveryError>, ScriptedTerminal) {
    let now = fixture.now;
    let mut terminal = ScriptedTerminal::new(now, inputs);
    let result = fixture
        .recovery
        .run(&mut terminal, email, path, Language::En, &move || now)
        .await;
    (result, terminal)
}

fn refusal(result: Result<(), AdminRecoveryError>) -> AdminRecoveryRefusal {
    result
        .expect_err("recovery should be refused")
        .refusal()
        .expect("a refusal, not an operational error")
}

/// Everything recovery may change, to prove a refusal changed none of it.
async fn protected_state(fixture: &Fixture) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT 'mfa:' || id || ':' || coalesce(activated_at, '') || ':' \
                || coalesce(last_accepted_step, '') FROM mfa_credentials \
         UNION ALL SELECT 'code:' || id || ':' || coalesce(consumed_at, '') || ':' \
                || coalesce(invalidated_at, '') FROM recovery_codes \
         UNION ALL SELECT 'session:' || id || ':' || coalesce(revoked_at, '') || ':' \
                || coalesce(mfa_authenticated_at, '') FROM sessions \
         ORDER BY 1",
    )
    .fetch_all(fixture.database.pool())
    .await
    .unwrap()
}

async fn insert_session(fixture: &Fixture) -> String {
    let session_id = Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO sessions \
         (id, token_hash, user_id, created_at, last_activity_at, expires_at, \
          reauthenticated_at, revoked_at, mfa_authenticated_at) \
         VALUES (?, ?, ?, '2026-10-13T12:00:00.000000000Z', \
                 '2026-10-13T12:00:00.000000000Z', '2026-10-20T12:00:00.000000000Z', \
                 NULL, NULL, '2026-10-13T12:00:00.000000000Z')",
    )
    .bind(&session_id)
    .bind(Sha256::digest(session_id.as_bytes()).as_slice())
    .bind(&fixture.user_id)
    .execute(fixture.database.pool())
    .await
    .unwrap();
    session_id
}

async fn code_is_unused(fixture: &Fixture, user_id: &str, code: &str) -> bool {
    let unused: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM recovery_codes WHERE user_id = ? AND code_hash = ? \
         AND consumed_at IS NULL AND invalidated_at IS NULL",
    )
    .bind(user_id)
    .bind(Sha256::digest(code.as_bytes()).as_slice())
    .fetch_one(fixture.database.pool())
    .await
    .unwrap();
    unused == 1
}

/// Verifies a TOTP code against the active factor, as login does.
async fn totp_accepted(fixture: &Fixture, secret: &str, when: DateTime<Utc>) -> bool {
    let store = TotpCredentialStore::new(
        fixture.database.pool().clone(),
        TotpSecretBox::new(fixture.master_key.clone()),
    );
    let mut transaction = fixture.database.pool().begin().await.unwrap();
    let accepted = store
        .verify_in_transaction(
            &mut transaction,
            Uuid::parse_str(&fixture.user_id).unwrap(),
            &totp::code_for_secret(secret, when),
            when,
        )
        .await
        .unwrap();
    transaction.rollback().await.unwrap();
    accepted
}

async fn audit_events(fixture: &Fixture) -> Vec<(String, String, String)> {
    sqlx::query_as(
        "SELECT event_kind, result, target_kind FROM audit_events \
         WHERE event_kind LIKE 'auth.mfa.admin_recovery%' ORDER BY id",
    )
    .fetch_all(fixture.database.pool())
    .await
    .unwrap()
}

fn code_input(code: &str) -> Input {
    Input::Hidden(code.to_owned())
}

#[tokio::test]
async fn recovery_code_replaces_the_authenticator_rotates_codes_and_ends_sessions() {
    let _guard = KDF_TEST_LOCK.lock().await;
    let fixture = fixture().await;
    let session = insert_session(&fixture).await;

    let (result, terminal) = run(
        &fixture,
        EMAIL,
        AdminRecoveryPath::RecoveryCode,
        vec![code_input(&fixture.codes[0]), Input::NewAuthenticatorCode],
    )
    .await;
    result.unwrap();

    let new_codes = terminal.recovery_codes();
    assert_eq!(new_codes.len(), 8);
    let new_secret = terminal.setup_key().unwrap().to_owned();
    assert!(
        !terminal
            .output
            .iter()
            .any(|line| line.contains(fixture.codes[0].as_str())),
        "the typed recovery code is never printed"
    );
    for old in &fixture.codes {
        assert!(!code_is_unused(&fixture, &fixture.user_id, old).await);
    }
    for new in &new_codes {
        assert!(code_is_unused(&fixture, &fixture.user_id, new).await);
    }
    let (revoked, mfa_at): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT revoked_at, mfa_authenticated_at FROM sessions WHERE id = ?")
            .bind(&session)
            .fetch_one(fixture.database.pool())
            .await
            .unwrap();
    assert!(revoked.is_some() && mfa_at.is_none());

    let later = fixture.now + TimeDelta::minutes(1);
    assert!(
        !totp_accepted(&fixture, &fixture.old_secret, later).await,
        "the old authenticator stops working after the swap"
    );
    assert!(totp_accepted(&fixture, &new_secret, later).await);
    assert!(
        !totp_accepted(&fixture, &new_secret, fixture.now).await,
        "the confirming code cannot be replayed"
    );
    assert_eq!(
        audit_events(&fixture).await,
        vec![(
            "auth.mfa.admin_recovery_with_recovery_code".to_owned(),
            "success".to_owned(),
            "mfa_credential".to_owned()
        )]
    );
    let reason: Option<String> = sqlx::query_scalar(
        "SELECT reason FROM audit_events WHERE event_kind LIKE 'auth.mfa.admin_recovery%'",
    )
    .fetch_one(fixture.database.pool())
    .await
    .unwrap();
    assert!(reason.is_none(), "audit keeps no free text or secret");
}

#[tokio::test]
async fn reused_wrong_and_other_account_codes_change_nothing() {
    let _guard = KDF_TEST_LOCK.lock().await;
    let fixture = fixture().await;
    let other_hash = PasswordService::default()
        .hash("another account passphrase".to_owned())
        .await
        .unwrap();
    let other_id = insert_user(
        &fixture.database,
        "other@example.test",
        "active",
        true,
        &other_hash,
    )
    .await;
    let (_, other_codes) = enroll(
        &fixture.database,
        &fixture.master_key,
        &other_id,
        fixture.enrolled_at,
    )
    .await;

    let (result, _) = run(
        &fixture,
        EMAIL,
        AdminRecoveryPath::RecoveryCode,
        vec![code_input(&fixture.codes[0]), Input::NewAuthenticatorCode],
    )
    .await;
    result.unwrap();
    let before = protected_state(&fixture).await;

    for candidate in [
        fixture.codes[0].as_str(),
        fixture.codes[1].as_str(),
        other_codes[0].as_str(),
        "not-a-recovery-code",
    ] {
        let (result, terminal) = run(
            &fixture,
            EMAIL,
            AdminRecoveryPath::RecoveryCode,
            vec![code_input(candidate)],
        )
        .await;
        assert_eq!(refusal(result), AdminRecoveryRefusal::InvalidRecoveryCode);
        assert!(terminal.setup_key().is_none(), "no key before a valid code");
    }
    assert_eq!(protected_state(&fixture).await, before);
    assert!(code_is_unused(&fixture, &other_id, &other_codes[0]).await);
    let failures = audit_events(&fixture)
        .await
        .into_iter()
        .filter(|(_, result, target)| result == "failure" && target == "user")
        .count();
    assert_eq!(failures, 4);
}

#[tokio::test]
async fn ineligible_accounts_receive_distinct_refusals_without_changes() {
    let _guard = KDF_TEST_LOCK.lock().await;
    let fixture = fixture().await;
    let hash = PasswordService::default()
        .hash("ineligible account passphrase".to_owned())
        .await
        .unwrap();
    insert_user(
        &fixture.database,
        "off@example.test",
        "disabled",
        true,
        &hash,
    )
    .await;
    insert_user(
        &fixture.database,
        "member@example.test",
        "active",
        false,
        &hash,
    )
    .await;
    insert_user(
        &fixture.database,
        "nototp@example.test",
        "active",
        true,
        &hash,
    )
    .await;
    let before = protected_state(&fixture).await;

    for (email, expected) in [
        (
            "missing@example.test",
            AdminRecoveryRefusal::AccountNotFound,
        ),
        ("not an email", AdminRecoveryRefusal::InvalidEmail),
        ("off@example.test", AdminRecoveryRefusal::AccountDisabled),
        (
            "member@example.test",
            AdminRecoveryRefusal::NotAdministrator,
        ),
        ("nototp@example.test", AdminRecoveryRefusal::NoAuthenticator),
    ] {
        let (result, _) = run(&fixture, email, AdminRecoveryPath::RecoveryCode, vec![]).await;
        assert_eq!(refusal(result), expected, "{email}");
        assert!(!expected.message(Language::En).is_empty());
        assert!(!expected.message(Language::PtBr).is_empty());
    }
    assert!(
        AdminRecoveryRefusal::NoAuthenticator
            .message(Language::En)
            .contains("enroll-totp")
    );
    assert_eq!(protected_state(&fixture).await, before);
}

#[tokio::test]
async fn wrong_authenticator_codes_or_cancel_keep_the_old_factor_and_the_code() {
    let _guard = KDF_TEST_LOCK.lock().await;
    let fixture = fixture().await;
    let before = protected_state(&fixture).await;

    let (result, terminal) = run(
        &fixture,
        EMAIL,
        AdminRecoveryPath::RecoveryCode,
        vec![
            code_input(&fixture.codes[0]),
            Input::WrongAuthenticatorCode,
            Input::WrongAuthenticatorCode,
            Input::WrongAuthenticatorCode,
        ],
    )
    .await;
    assert_eq!(
        refusal(result),
        AdminRecoveryRefusal::InvalidAuthenticatorCode
    );
    assert!(terminal.recovery_codes().is_empty());

    let (result, _) = run(
        &fixture,
        EMAIL,
        AdminRecoveryPath::RecoveryCode,
        vec![code_input(&fixture.codes[0]), Input::Eof],
    )
    .await;
    assert_eq!(refusal(result), AdminRecoveryRefusal::Cancelled);
    // Nothing was confirmed, so an interrupt may still report a cancellation.
    assert!(fixture.recovery.confirmation().try_lock().is_ok());

    assert_eq!(protected_state(&fixture).await, before);
    assert!(code_is_unused(&fixture, &fixture.user_id, &fixture.codes[0]).await);
    assert!(totp_accepted(&fixture, &fixture.old_secret, fixture.now).await);
}

#[tokio::test]
async fn a_crash_before_confirmation_leaves_recovery_repeatable() {
    let _guard = KDF_TEST_LOCK.lock().await;
    let fixture = fixture().await;
    let before = protected_state(&fixture).await;

    // The process dies after the code is checked and the key is shown.
    {
        let account = fixture.recovery.find_account(EMAIL).await.unwrap();
        let _verified = fixture
            .recovery
            .verify_recovery_code(account, fixture.codes[0].clone(), fixture.now)
            .await
            .unwrap();
        let _pending = PendingAuthenticator::generate().unwrap();
    }
    assert_eq!(protected_state(&fixture).await, before);
    assert!(totp_accepted(&fixture, &fixture.old_secret, fixture.now).await);

    let (result, _) = run(
        &fixture,
        EMAIL,
        AdminRecoveryPath::RecoveryCode,
        vec![code_input(&fixture.codes[0]), Input::NewAuthenticatorCode],
    )
    .await;
    result.unwrap();
    // From here on an interrupt must not claim that the old factor still works.
    assert!(fixture.recovery.confirmation().try_lock().is_err());
}

#[tokio::test]
async fn concurrent_recoveries_with_the_same_code_let_only_one_win() {
    let _guard = KDF_TEST_LOCK.lock().await;
    let fixture = fixture().await;
    let now = fixture.now;
    let mut attempts = Vec::new();
    for _ in 0..2 {
        let account = fixture.recovery.find_account(EMAIL).await.unwrap();
        let verified = fixture
            .recovery
            .verify_recovery_code(account, fixture.codes[0].clone(), now)
            .await
            .unwrap();
        let pending = PendingAuthenticator::generate().unwrap();
        let code = totp::code_for_secret(&pending.setup_key(), now);
        attempts.push((verified, pending, code));
    }
    let (first, second) = tokio::join!(
        fixture
            .recovery
            .complete(&attempts[0].0, &attempts[0].1, &attempts[0].2, now),
        fixture
            .recovery
            .complete(&attempts[1].0, &attempts[1].1, &attempts[1].2, now),
    );
    assert_eq!(
        [first.is_ok(), second.is_ok()]
            .iter()
            .filter(|w| **w)
            .count(),
        1
    );
    let loser = if first.is_ok() { second } else { first };
    assert!(matches!(
        loser.err().unwrap().refusal(),
        Some(AdminRecoveryRefusal::AccountChanged | AdminRecoveryRefusal::InvalidRecoveryCode)
    ));
    let (active, unused): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM mfa_credentials WHERE user_id = ?1 \
                 AND activated_at IS NOT NULL), \
                (SELECT count(*) FROM recovery_codes WHERE user_id = ?1 \
                 AND consumed_at IS NULL AND invalidated_at IS NULL)",
    )
    .bind(&fixture.user_id)
    .fetch_one(fixture.database.pool())
    .await
    .unwrap();
    assert_eq!((active, unused), (1, 8));
}

#[tokio::test]
async fn concurrent_recoveries_with_different_codes_let_only_one_win() {
    let _guard = KDF_TEST_LOCK.lock().await;
    let fixture = fixture().await;
    let now = fixture.now;
    let mut attempts = Vec::new();
    for index in [1, 2] {
        let account = fixture.recovery.find_account(EMAIL).await.unwrap();
        let verified = fixture
            .recovery
            .verify_recovery_code(account, fixture.codes[index].clone(), now)
            .await
            .unwrap();
        let pending = PendingAuthenticator::generate().unwrap();
        let code = totp::code_for_secret(&pending.setup_key(), now);
        attempts.push((verified, pending, code));
    }
    let (first, second) = tokio::join!(
        fixture
            .recovery
            .complete(&attempts[0].0, &attempts[0].1, &attempts[0].2, now),
        fixture
            .recovery
            .complete(&attempts[1].0, &attempts[1].1, &attempts[1].2, now),
    );
    assert_eq!(
        [first.is_ok(), second.is_ok()]
            .iter()
            .filter(|w| **w)
            .count(),
        1
    );
    let loser = if first.is_ok() { second } else { first };
    assert_eq!(
        loser.err().unwrap().refusal(),
        Some(AdminRecoveryRefusal::AccountChanged)
    );
}

#[tokio::test]
async fn password_path_needs_the_flag_confirmation_and_current_password() {
    let _guard = KDF_TEST_LOCK.lock().await;
    let fixture = fixture().await;
    let before = protected_state(&fixture).await;

    let (result, terminal) = run(
        &fixture,
        EMAIL,
        AdminRecoveryPath::Password,
        vec![Input::Line("someone-else@example.test".to_owned())],
    )
    .await;
    assert_eq!(refusal(result), AdminRecoveryRefusal::ConfirmationMismatch);
    assert!(
        terminal
            .output
            .iter()
            .any(|line| line.starts_with("WARNING"))
    );

    let (result, _) = run(
        &fixture,
        EMAIL,
        AdminRecoveryPath::Password,
        vec![
            Input::Line(EMAIL.to_owned()),
            Input::Hidden("a wrong password for this admin".to_owned()),
        ],
    )
    .await;
    assert_eq!(refusal(result), AdminRecoveryRefusal::InvalidPassword);
    assert_eq!(protected_state(&fixture).await, before);

    // The default path never accepts a password in place of a code.
    let (result, _) = run(
        &fixture,
        EMAIL,
        AdminRecoveryPath::RecoveryCode,
        vec![Input::Hidden(PASSWORD.to_owned())],
    )
    .await;
    assert_eq!(refusal(result), AdminRecoveryRefusal::InvalidRecoveryCode);

    let (result, terminal) = run(
        &fixture,
        EMAIL,
        AdminRecoveryPath::Password,
        vec![
            Input::Line(EMAIL.to_uppercase()),
            Input::Hidden(PASSWORD.to_owned()),
            Input::NewAuthenticatorCode,
        ],
    )
    .await;
    result.unwrap();
    assert_eq!(terminal.recovery_codes().len(), 8);
    assert!(
        !terminal.output.iter().any(|line| line.contains(PASSWORD)),
        "the password is never printed"
    );
    for old in &fixture.codes {
        assert!(!code_is_unused(&fixture, &fixture.user_id, old).await);
    }
    let events = audit_events(&fixture).await;
    assert_eq!(
        events.last().unwrap(),
        &(
            "auth.mfa.admin_recovery_with_password".to_owned(),
            "success".to_owned(),
            "mfa_credential".to_owned()
        )
    );
}

#[tokio::test]
async fn a_password_change_between_check_and_confirmation_is_refused() {
    let _guard = KDF_TEST_LOCK.lock().await;
    let fixture = fixture().await;
    let account = fixture.recovery.find_account(EMAIL).await.unwrap();
    let verified = fixture
        .recovery
        .verify_password(account, Zeroizing::new(PASSWORD.to_owned()), fixture.now)
        .await
        .unwrap();
    CredentialStore::new(fixture.database.pool().clone(), PasswordService::default())
        .set_password(
            Some(&fixture.user_id),
            &fixture.user_id,
            "a freshly changed passphrase".to_owned(),
            fixture.now,
            None,
        )
        .await
        .unwrap();
    let before = protected_state(&fixture).await;

    let pending = PendingAuthenticator::generate().unwrap();
    let code = totp::code_for_secret(&pending.setup_key(), fixture.now);
    let refused = fixture
        .recovery
        .complete(&verified, &pending, &code, fixture.now)
        .await
        .err()
        .unwrap();
    assert_eq!(
        refused.refusal(),
        Some(AdminRecoveryRefusal::AccountChanged)
    );
    assert_eq!(protected_state(&fixture).await, before);
    assert!(totp_accepted(&fixture, &fixture.old_secret, fixture.now).await);
}

#[tokio::test]
async fn repeated_failures_are_throttled_with_a_release_time() {
    let _guard = KDF_TEST_LOCK.lock().await;
    let fixture = fixture().await;
    let mut last = None;
    for _ in 0..6 {
        let (result, _) = run(
            &fixture,
            EMAIL,
            AdminRecoveryPath::RecoveryCode,
            vec![code_input("not-a-recovery-code")],
        )
        .await;
        last = Some(refusal(result));
        if matches!(last, Some(AdminRecoveryRefusal::Throttled { .. })) {
            break;
        }
    }
    let Some(AdminRecoveryRefusal::Throttled { until }) = last else {
        panic!("expected throttling, got {last:?}");
    };
    assert!(until > fixture.now);
    assert!(
        AdminRecoveryRefusal::Throttled { until }
            .message(Language::PtBr)
            .contains("Tente de novo depois de")
    );
    // A valid code is refused while blocked, and is not spent.
    let (result, _) = run(
        &fixture,
        EMAIL,
        AdminRecoveryPath::RecoveryCode,
        vec![code_input(&fixture.codes[0])],
    )
    .await;
    assert!(matches!(
        refusal(result),
        AdminRecoveryRefusal::Throttled { .. }
    ));
    assert!(code_is_unused(&fixture, &fixture.user_id, &fixture.codes[0]).await);
}

#[test]
fn language_follows_the_terminal_locale() {
    assert_eq!(Language::from_locale(Some("pt_BR.UTF-8")), Language::PtBr);
    assert_eq!(Language::from_locale(Some("en_US.UTF-8")), Language::En);
    assert_eq!(Language::from_locale(Some("C")), Language::En);
    assert_eq!(Language::from_locale(None), Language::En);
}

#[cfg(unix)]
#[tokio::test]
async fn the_command_recovers_on_a_terminal_and_refuses_otherwise() {
    use puxiri::auth::{
        entry::{BuiltinSetup, InstallationEntry},
        session::{SessionPolicy, SessionStore},
        setup::SetupTokenStore,
    };
    let _guard = KDF_TEST_LOCK.lock().await;
    let directory = TempDir::new().unwrap();
    let database = Database::open(directory.path()).await.unwrap();
    let master_key = MasterKeyStore::load_or_create(&directory.path().join("master.key")).unwrap();
    let policy = SessionPolicy::initial(TimeDelta::minutes(5)).unwrap();
    let entry = InstallationEntry::new(
        database.pool().clone(),
        master_key.clone(),
        PasswordService::default(),
        SessionStore::new(database.pool().clone(), policy),
    );
    let now = Utc::now();
    let token = SetupTokenStore::new(database.pool().clone())
        .issue(now)
        .await
        .unwrap();
    entry
        .complete_puxiri_setup(
            &token,
            BuiltinSetup {
                organization_name: "Puxiri",
                locale: "en",
                timezone: "UTC",
                display_name: "Ada",
                email: "ada@example.test",
                password: PASSWORD.to_owned(),
            },
            now,
        )
        .await
        .unwrap();
    let user_id: String = sqlx::query_scalar("SELECT user_id FROM installation_admins")
        .fetch_one(database.pool())
        .await
        .unwrap();
    let (old_secret, codes) = enroll(&database, &master_key, &user_id, now).await;
    let args = [
        "recover-admin-mfa",
        "--email",
        "ada@example.test",
        "--data-dir",
    ];

    // With the server holding the data directory, nothing runs.
    let script = r#"
import base64, fcntl, hashlib, hmac, os, pty, re, select, subprocess, sys, termios, time
mode, code = sys.argv[1], sys.stdin.readline().strip()
master, slave = pty.openpty()
env = dict(os.environ, LANG='C', LC_ALL='C')
proc = subprocess.Popen(sys.argv[2:], stdin=slave, stdout=slave, stderr=slave, env=env,
                        start_new_session=True,
                        preexec_fn=lambda: fcntl.ioctl(0, termios.TIOCSCTTY, 0))
os.close(slave)
def read_until(marker):
    global output
    while marker not in output:
        ready = select.select([master], [], [], 15)[0]
        assert ready, output
        try:
            chunk = os.read(master, 4096)
        except OSError:
            chunk = b''
        assert chunk, output
        output += chunk
output = b''
try:
    if mode == 'running':
        assert proc.wait(timeout=15) != 0
        read_until(b'server is running')
        assert not output.startswith(b'Error'), output
        sys.exit(0)
    read_until(b'(typing is hidden): ')
    if mode == 'cancel':
        os.write(master, b'\x03')
        assert proc.wait(timeout=15) == 130
        read_until(b'The old authenticator still works.')
        assert termios.tcgetattr(master)[3] & termios.ECHO, 'echo stays off'
        sys.exit(0)
    os.write(master, code.encode() + b'\n')
    read_until(b'new authenticator: ')
    secret = re.search(rb'\r?\n([A-Z2-7]{32})\r?\n', output).group(1)
    step = int(time.time()) // 30
    digest = hmac.digest(base64.b32decode(secret), step.to_bytes(8, 'big'), hashlib.sha1)
    offset = digest[-1] & 15
    totp = (int.from_bytes(digest[offset:offset+4], 'big') & 0x7fffffff) % 1000000
    os.write(master, f'{totp:06d}\n'.encode())
    read_until(b'will not be shown again:')
    assert proc.wait(timeout=15) == 0
    try:
        while True:
            chunk = os.read(master, 4096)
            if not chunk:
                break
            output += chunk
    except OSError:
        pass
    assert code.encode() not in output, 'recovery code was echoed'
    print(secret.decode())
finally:
    proc.kill()
    proc.wait()
    os.close(master)
"#;
    let drive = |mode: &str, code: &str| {
        use std::io::Write;
        let mut child = std::process::Command::new("python3")
            .args(["-c", script, mode, env!("CARGO_BIN_EXE_puxiri")])
            .args(args)
            .arg(directory.path())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // The code reaches the helper on a pipe, never as an argument.
        child
            .stdin
            .take()
            .unwrap()
            .write_all(format!("{code}\n").as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    };
    let running = drive("running", "");
    assert!(running.status.success());

    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events")
        .fetch_one(database.pool())
        .await
        .unwrap();
    drop(entry);
    database.close().await;
    drop(database);

    // Not a terminal: refused before touching the database.
    let denied = std::process::Command::new(env!("CARGO_BIN_EXE_puxiri"))
        .args(args)
        .arg(directory.path())
        .stdin(std::process::Stdio::piped())
        .output()
        .unwrap();
    assert!(!denied.status.success() && denied.stdout.is_empty());

    assert!(drive("cancel", "").status.success());

    let recovered = drive("recover", &codes[0]);
    assert!(recovered.status.success());
    let new_secret = String::from_utf8(recovered.stdout)
        .unwrap()
        .trim()
        .to_owned();
    assert_eq!(new_secret.len(), 32);

    let database = Database::open(directory.path()).await.unwrap();
    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events")
        .fetch_one(database.pool())
        .await
        .unwrap();
    assert_eq!(after, before + 1);
    let entry = InstallationEntry::new(
        database.pool().clone(),
        master_key,
        PasswordService::default(),
        SessionStore::new(database.pool().clone(), policy),
    );
    let later = Utc::now() + TimeDelta::seconds(60);
    let peer = std::net::IpAddr::from([192, 0, 2, 10]);
    assert!(
        entry
            .login_puxiri_with_factor(
                "ada@example.test",
                PASSWORD.to_owned(),
                Some(&totp::code_for_secret(&old_secret, later)),
                peer,
                later,
            )
            .await
            .is_err(),
        "the old authenticator no longer signs in"
    );
    entry
        .login_puxiri_with_factor(
            "ada@example.test",
            PASSWORD.to_owned(),
            Some(&totp::code_for_secret(&new_secret, later)),
            peer,
            later,
        )
        .await
        .expect("password and the new authenticator sign in");
}
