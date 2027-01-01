use chrono::{TimeDelta, Utc};
use puxiri::{
    auth::{
        PasswordService, SessionToken,
        entry::{
            BuiltinSetup, EntryError, InstallationEntry, LoginSource, MuiraInstallation,
            MuiraLoginOutcome, VerifiedMuiraIdentity,
        },
        master_key::MasterKeyStore,
        session::{SessionPolicy, SessionStore},
        setup::{SetupToken, SetupTokenStore},
    },
    db::Database,
    invitations::{InvitationPolicy, OrganizationInvitationStore, OrganizationInviteRole},
};
use tempfile::TempDir;
#[path = "support/totp.rs"]
mod totp;

// These three journeys share the process-wide password hashing admission limit.
static PASSWORD_JOURNEY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[cfg(unix)]
#[tokio::test]
async fn terminal_enrollment_activates_only_after_confirmation() {
    let _guard = PASSWORD_JOURNEY.lock().await;
    let (directory, db, entry) = harness().await;
    let now = Utc::now();
    let token = SetupTokenStore::new(db.pool().clone())
        .issue(now)
        .await
        .unwrap();
    entry
        .complete_puxiri_setup(&token, builtin("enrollment-passphrase"), now)
        .await
        .unwrap();
    drop(entry);
    db.close().await;
    drop(db);
    let args = ["enroll-totp", "--email", "ada@example.test", "--data-dir"];
    let denied = std::process::Command::new(env!("CARGO_BIN_EXE_puxiri"))
        .args(args)
        .arg(directory.path())
        .output()
        .unwrap();
    assert!(!denied.status.success() && denied.stdout.is_empty());
    // A private pseudo-terminal drives the actual operator prompts. No key
    // or code is included in diagnostics, command arguments or test output.
    let check = std::process::Command::new("python3")
        .args([
            "-c",
            r#"
import base64, hashlib, hmac, os, pty, re, select, subprocess, sys, time
master, slave = pty.openpty()
proc = subprocess.Popen(sys.argv[1:], stdin=slave, stdout=slave, stderr=slave)
os.close(slave)
try:
    output = b''
    while b'code to activate:' not in output:
        assert select.select([master], [], [], 10)[0]
        output += os.read(master, 4096)
    secret = re.search(rb'\r?\n([A-Z2-7]{32})\r?\n', output).group(1)
    step = int(time.time()) // 30
    digest = hmac.digest(base64.b32decode(secret), step.to_bytes(8,'big'), hashlib.sha1)
    offset = digest[-1] & 15
    code = (int.from_bytes(digest[offset:offset+4], 'big') & 0x7fffffff) % 1000000
    os.write(master, f'{code:06d}\n'.encode())
    assert proc.wait(timeout=10) == 0
finally:
    proc.kill()
    proc.wait()
    os.close(master)
"#,
            env!("CARGO_BIN_EXE_puxiri"),
        ])
        .args(args)
        .arg(directory.path())
        .status()
        .unwrap();
    assert!(check.success());
    let db = Database::open(directory.path()).await.unwrap();
    let active: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM mfa_credentials WHERE activated_at IS NOT NULL")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(active, 1);
    let codes:i64=sqlx::query_scalar("SELECT COUNT(DISTINCT code_hash) FROM recovery_codes WHERE consumed_at IS NULL AND invalidated_at IS NULL").fetch_one(db.pool()).await.unwrap();
    assert_eq!(codes, 8);
}

#[tokio::test]
async fn enrolled_local_login_requires_a_fresh_code() {
    let _guard = PASSWORD_JOURNEY.lock().await;
    use puxiri::auth::mfa::{TotpSecretBox, store::TotpCredentialStore};
    let (directory, db, entry) = harness().await;
    let now = Utc::now();
    let password = "local-authenticator-passphrase";
    let token = SetupTokenStore::new(db.pool().clone())
        .issue(now)
        .await
        .unwrap();
    entry
        .complete_puxiri_setup(&token, builtin(password), now)
        .await
        .unwrap();
    let id: String = sqlx::query_scalar("SELECT user_id FROM installation_admins")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let user = uuid::Uuid::parse_str(&id).unwrap();
    let store = TotpCredentialStore::new(
        db.pool().clone(),
        TotpSecretBox::new(
            MasterKeyStore::load_or_create(&directory.path().join("master.key")).unwrap(),
        ),
    );
    let enrollment = store.begin_enrollment(user, now).await.unwrap();
    let secret = enrollment.secret_for_display();
    assert!(
        store
            .confirm_enrollment(user, &totp::code_for_secret(secret, now), now)
            .await
            .unwrap()
    );
    let later = now + TimeDelta::seconds(30);
    let peer = "127.0.0.1".parse().unwrap();
    let code = totp::code_for_secret(secret, later);
    for factor in [None, Some("invalid")] {
        assert!(matches!(
            entry
                .login_puxiri_with_factor("ada@example.test", password.into(), factor, peer, later)
                .await,
            Err(EntryError::LoginUnavailable)
        ));
    }
    let session = entry
        .login_puxiri_with_factor(
            "ada@example.test",
            password.into(),
            Some(&code),
            peer,
            later,
        )
        .await
        .unwrap();
    let verified: bool =
        sqlx::query_scalar("SELECT mfa_authenticated_at IS NOT NULL FROM sessions WHERE id=?")
            .bind(session.id)
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert!(verified);
    assert!(matches!(
        entry
            .login_puxiri_with_factor(
                "ada@example.test",
                password.into(),
                Some(&code),
                peer,
                later
            )
            .await,
        Err(EntryError::LoginUnavailable)
    ));
}

fn policy() -> SessionPolicy {
    SessionPolicy::initial(TimeDelta::minutes(5)).unwrap()
}

fn muira(issuer: &str) -> MuiraInstallation<'_> {
    MuiraInstallation {
        organization_name: "Puxiri",
        locale: "pt-BR",
        timezone: "America/Sao_Paulo",
        display_name: "Ada",
        email: "ada@example.test",
        issuer,
        client_id: "puxiri",
        client_secret: "muira-test-secret",
        redirect_uri: "https://tracker.example.test/api/v1/auth/muira/callback",
    }
}

fn builtin(password: &str) -> BuiltinSetup<'_> {
    BuiltinSetup {
        organization_name: "Puxiri",
        locale: "en",
        timezone: "UTC",
        display_name: "Ada",
        email: "ada@example.test",
        password: password.to_owned(),
    }
}

async fn harness() -> (TempDir, Database, InstallationEntry) {
    let directory = TempDir::new().unwrap();
    let database = Database::open(directory.path()).await.unwrap();
    let entry = InstallationEntry::new(
        database.pool().clone(),
        MasterKeyStore::load_or_create(&directory.path().join("master.key")).unwrap(),
        PasswordService::default(),
        SessionStore::new(database.pool().clone(), policy()),
    );
    (directory, database, entry)
}

fn state_from(url: &str) -> String {
    let query = url.split_once('?').expect("authorization url").1;
    for pair in query.split('&') {
        if let Some(value) = pair.strip_prefix("state=") {
            return value.to_owned();
        }
    }
    panic!("authorization url has no state");
}

fn identity(subject: &str, email: Option<&str>, verified: bool) -> VerifiedMuiraIdentity {
    VerifiedMuiraIdentity {
        issuer: "https://muira.example.test".to_owned(),
        subject: subject.to_owned(),
        email: email.map(str::to_owned),
        email_verified: verified,
    }
}

macro_rules! count {
    ($database:expr, $sql:literal) => {
        sqlx::query_scalar::<_, i64>($sql)
            .fetch_one($database.pool())
            .await
            .unwrap()
    };
}

#[tokio::test]
async fn muira_setup_login_requires_membership_or_an_invitation() {
    let (_directory, database, entry) = harness().await;
    let now = Utc::now();
    let status = entry.status().await.unwrap();
    assert!(status.setup_required);
    assert!(status.login.is_none());
    let token = SetupTokenStore::new(database.pool().clone())
        .issue(now)
        .await
        .unwrap();
    let unknown = SetupToken::parse(SessionToken::generate().unwrap().expose()).unwrap();
    let Err(rejected) = entry
        .begin_muira_setup(&unknown, muira("https://muira.example.test"), now)
        .await
    else {
        panic!("unknown setup token must be rejected");
    };
    assert!(matches!(rejected, EntryError::SetupUnavailable));
    assert_eq!(count!(&database, "SELECT COUNT(*) FROM users"), 0);

    let started = entry
        .begin_muira_setup(&token, muira("https://muira.example.test/"), now)
        .await
        .unwrap();
    let Err(wrong) = entry
        .finish_muira_callback(
            &state_from(&started.url),
            &identity("owner-subject", Some("other@example.test"), true),
            now,
        )
        .await
    else {
        panic!("wrong email must be rejected");
    };
    assert!(matches!(wrong, EntryError::IdentityRejected));
    assert_eq!(count!(&database, "SELECT COUNT(*) FROM users"), 0);
    assert!(
        SetupTokenStore::new(database.pool().clone())
            .is_current(&token)
            .await
            .unwrap()
    );

    let started = entry
        .begin_muira_setup(&token, muira("https://muira.example.test"), now)
        .await
        .unwrap();
    let session = match entry
        .finish_muira_callback(
            &state_from(&started.url),
            &identity("owner-subject", Some("Ada@Example.test"), true),
            now,
        )
        .await
        .unwrap()
    {
        MuiraLoginOutcome::SetupSession(session) => session,
        _ => panic!("owner setup must issue a session"),
    };
    assert_eq!(session.token.expose().len(), 43);
    let status = entry.status().await.unwrap();
    assert!(!status.setup_required);
    assert!(matches!(status.login, Some(LoginSource::Muira)));
    assert!(
        !SetupTokenStore::new(database.pool().clone())
            .is_current(&token)
            .await
            .unwrap()
    );
    assert_eq!(count!(&database, "SELECT COUNT(*) FROM users"), 1);
    assert_eq!(
        count!(&database, "SELECT COUNT(*) FROM password_credentials"),
        0
    );
    assert_eq!(
        count!(
            &database,
            "SELECT COUNT(*) FROM auth_identities WHERE provider = 'muira'"
        ),
        1
    );
    let source: String = sqlx::query_scalar("SELECT source FROM installation_login")
        .fetch_one(database.pool())
        .await
        .unwrap();
    assert_eq!(source, "muira");

    let stranger = entry
        .begin_muira_login(
            "https://tracker.example.test/api/v1/auth/muira/callback",
            now,
        )
        .await
        .unwrap();
    // A visitor without an invitation must never reach account creation,
    // even transiently in a transaction that would later be rolled back.
    sqlx::query("CREATE TRIGGER no_stranger_insert BEFORE INSERT ON users WHEN NEW.display_name='stranger@example.test' BEGIN SELECT RAISE(ABORT,'unexpected account insert'); END").execute(database.pool()).await.unwrap();
    let outcome = entry
        .finish_muira_callback(
            &state_from(&stranger.url),
            &identity("stranger-subject", Some("stranger@example.test"), true),
            now,
        )
        .await
        .unwrap();
    assert!(matches!(outcome, MuiraLoginOutcome::InvitationRequired));
    assert!(
        entry
            .finish_muira_callback(
                &state_from(&stranger.url),
                &identity("stranger-subject", Some("stranger@example.test"), true),
                now
            )
            .await
            .is_err()
    );
    assert_eq!(count!(&database, "SELECT COUNT(*) FROM users"), 1);

    let owner: String = sqlx::query_scalar("SELECT id FROM users")
        .fetch_one(database.pool())
        .await
        .unwrap();
    OrganizationInvitationStore::new(database.pool().clone(), InvitationPolicy::initial())
        .issue(
            &owner,
            "guest@example.test",
            OrganizationInviteRole::Member,
            &[],
            now,
        )
        .await
        .unwrap();
    let invited = entry
        .begin_muira_login(
            "https://tracker.example.test/api/v1/auth/muira/callback",
            now,
        )
        .await
        .unwrap();
    let invited_session = match entry
        .finish_muira_callback(
            &state_from(&invited.url),
            &identity("guest-subject", Some("guest@example.test"), true),
            now,
        )
        .await
        .unwrap()
    {
        MuiraLoginOutcome::Session(session) => session,
        _ => panic!("matching invite must issue a session"),
    };
    assert_eq!(invited_session.token.expose().len(), 43);
    assert_eq!(count!(&database, "SELECT COUNT(*) FROM users"), 2);
    assert_eq!(
        count!(&database, "SELECT COUNT(*) FROM organization_members"),
        2
    );

    let repeat = entry
        .begin_muira_login(
            "https://tracker.example.test/api/v1/auth/muira/callback",
            now,
        )
        .await
        .unwrap();
    assert!(matches!(
        entry
            .finish_muira_callback(
                &state_from(&repeat.url),
                &identity("guest-subject", Some("guest@example.test"), true),
                now,
            )
            .await
            .unwrap(),
        MuiraLoginOutcome::Session(_)
    ));
    sqlx::query("DELETE FROM organization_members WHERE user_id=(SELECT user_id FROM auth_identities WHERE subject='guest-subject')").execute(database.pool()).await.unwrap();
    let invites =
        OrganizationInvitationStore::new(database.pool().clone(), InvitationPolicy::initial());
    for email in ["other@example.test", "guest@example.test"] {
        invites
            .issue(&owner, email, OrganizationInviteRole::Member, &[], now)
            .await
            .unwrap();
    }
    let unrelated = entry
        .begin_muira_login(
            "https://tracker.example.test/api/v1/auth/muira/callback",
            now,
        )
        .await
        .unwrap();
    let state = state_from(&unrelated.url);
    let different_subject = identity("different-subject", Some("Guest@Example.test"), true);
    assert!(matches!(
        entry
            .finish_muira_callback(&state, &different_subject, now)
            .await
            .unwrap(),
        MuiraLoginOutcome::InvitationRequired
    ));
    assert!(
        entry
            .finish_muira_callback(&state, &different_subject, now)
            .await
            .is_err()
    );
    assert_eq!(
        count!(
            &database,
            "SELECT COUNT(*) FROM auth_identities WHERE subject='different-subject'"
        ),
        0
    );
    for (email, verified, allowed) in [
        ("other@example.test", true, false),
        ("guest@example.test", false, false),
        ("Guest@Example.test", true, true),
    ] {
        let start = entry
            .begin_muira_login(
                "https://tracker.example.test/api/v1/auth/muira/callback",
                now,
            )
            .await
            .unwrap();
        let outcome = entry
            .finish_muira_callback(
                &state_from(&start.url),
                &identity("guest-subject", Some(email), verified),
                now,
            )
            .await
            .unwrap();
        assert_eq!(matches!(outcome, MuiraLoginOutcome::Session(_)), allowed);
    }
    assert_eq!(count!(&database, "SELECT COUNT(*) FROM users"), 2);
    assert_eq!(
        count!(
            &database,
            "SELECT COUNT(*) FROM organization_invites WHERE email_key='other@example.test' AND accepted_at IS NULL"
        ),
        1
    );
    sqlx::query("UPDATE registration_policy SET mode='open' WHERE id=1")
        .execute(database.pool())
        .await
        .unwrap();
    let callback = "https://tracker.example.test/api/v1/auth/muira/callback";
    let waiting = identity("pending-subject", Some("pending@example.test"), true);
    let sessions_before = count!(&database, "SELECT COUNT(*) FROM sessions");
    for _ in 0..2 {
        let start = entry.begin_muira_login(callback, now).await.unwrap();
        assert!(matches!(
            entry
                .finish_muira_callback(&state_from(&start.url), &waiting, now)
                .await
                .unwrap(),
            MuiraLoginOutcome::AwaitingApproval
        ));
    }
    assert_eq!(
        count!(&database, "SELECT COUNT(*) FROM pending_registrations"),
        1
    );
    assert_eq!(
        count!(&database, "SELECT COUNT(*) FROM organization_members"),
        2
    );
    assert_eq!(
        count!(&database, "SELECT COUNT(*) FROM sessions"),
        sessions_before
    );
    invites
        .issue(
            &owner,
            "pending@example.test",
            OrganizationInviteRole::Member,
            &[],
            now,
        )
        .await
        .unwrap();
    let start = entry.begin_muira_login(callback, now).await.unwrap();
    assert!(matches!(
        entry
            .finish_muira_callback(&state_from(&start.url), &waiting, now)
            .await
            .unwrap(),
        MuiraLoginOutcome::Session(_)
    ));
    assert_eq!(
        count!(&database, "SELECT COUNT(*) FROM pending_registrations"),
        0
    );
}

#[tokio::test]
async fn local_signup_requires_mailbox_proof_and_creates_no_membership_or_session() {
    let _guard = PASSWORD_JOURNEY.lock().await;
    let (_dir, db, entry) = harness().await;
    let now = Utc::now();
    let setup = SetupTokenStore::new(db.pool().clone())
        .issue(now)
        .await
        .unwrap();
    entry
        .complete_puxiri_setup(&setup, builtin("initial-owner-passphrase"), now)
        .await
        .unwrap();
    let email = "applicant@example.test";
    use puxiri::auth::signup;
    assert!(
        signup::issue(db.pool(), email, now)
            .await
            .unwrap()
            .is_none()
    );
    sqlx::query("UPDATE registration_policy SET mode='open'")
        .execute(db.pool())
        .await
        .unwrap();
    let token = signup::issue(db.pool(), email, now).await.unwrap().unwrap();
    sqlx::query("INSERT INTO registration_domain_rules(domain) VALUES('example.test')")
        .execute(db.pool())
        .await
        .unwrap();
    assert!(
        signup::issue(db.pool(), "other@sub.EXAMPLE.test", now)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        signup::issue(db.pool(), "other@notexample.test", now)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        !signup::register(
            db.pool(),
            &token,
            "Applicant",
            "applicant-passphrase".into(),
            now
        )
        .await
        .unwrap()
    );
    sqlx::query("INSERT INTO registration_domain_rules(domain,action) VALUES('school.example.test','allow')").execute(db.pool()).await.unwrap();
    assert!(
        signup::issue(db.pool(), "person@dept.school.example.test", now)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        signup::issue(db.pool(), "person@otherschool.example.test", now)
            .await
            .unwrap()
            .is_none()
    );
    sqlx::query("DELETE FROM registration_domain_rules")
        .execute(db.pool())
        .await
        .unwrap();
    assert!(
        signup::issue(db.pool(), email, now)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(count!(&db, "SELECT COUNT(*) FROM users"), 1);
    assert!(
        signup::register(
            db.pool(),
            &token,
            "Applicant",
            "applicant-passphrase".into(),
            now
        )
        .await
        .unwrap()
    );
    assert!(
        !signup::register(
            db.pool(),
            &token,
            "Applicant",
            "different-passphrase".into(),
            now
        )
        .await
        .unwrap()
    );
    assert_eq!(count!(&db, "SELECT COUNT(*) FROM pending_registrations"), 1);
    assert_eq!(count!(&db, "SELECT COUNT(*) FROM organization_members"), 1);
    assert_eq!(count!(&db, "SELECT COUNT(*) FROM sessions"), 1);
    assert!(matches!(
        entry
            .login_puxiri(email, "applicant-passphrase".into(), now)
            .await,
        Err(EntryError::LoginUnavailable)
    ));
}

#[tokio::test]
async fn built_in_setup_and_password_login_share_one_credential() {
    let _guard = PASSWORD_JOURNEY.lock().await;
    let (_directory, database, entry) = harness().await;
    let now = Utc::now();
    let token = SetupTokenStore::new(database.pool().clone())
        .issue(now)
        .await
        .unwrap();
    let session = entry
        .complete_puxiri_setup(&token, builtin("puxiri-entry-passphrase"), now)
        .await
        .unwrap();
    assert_eq!(session.token.expose().len(), 43);
    let again = entry
        .login_puxiri(
            "Ada@Example.test",
            "puxiri-entry-passphrase".to_owned(),
            now,
        )
        .await;
    assert!(matches!(again, Err(EntryError::EnrollmentRequired)));
    let Err(rejected_password) = entry
        .login_puxiri("ada@example.test", "wrong-passphrase-value".to_owned(), now)
        .await
    else {
        panic!("wrong password must be rejected");
    };
    assert!(matches!(rejected_password, EntryError::LoginUnavailable));
    for address in ["ada@example.test", "missing@example.test"] {
        assert!(matches!(
            entry.login_puxiri(address, "short".to_owned(), now).await,
            Err(EntryError::LoginUnavailable)
        ));
    }
    let Err(second_setup) = entry
        .complete_puxiri_setup(&token, builtin("puxiri-entry-passphrase"), now)
        .await
    else {
        panic!("setup must not run twice");
    };
    assert!(matches!(second_setup, EntryError::SetupUnavailable));
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM password_credentials")
        .fetch_one(database.pool())
        .await
        .unwrap();
    assert!(hash.starts_with("$argon2id$"));
    // Two failures for Ada above. Three more reach the identity threshold,
    // independently of the email's spelling or the socket peer.
    for _ in 0..3 {
        assert!(matches!(
            entry
                .login_puxiri("ADA@example.test", "wrong".into(), now)
                .await,
            Err(EntryError::LoginUnavailable)
        ));
    }
    assert!(matches!(
        entry
            .login_puxiri_from(
                "ada@example.test",
                "puxiri-entry-passphrase".into(),
                "192.0.2.1".parse().unwrap(),
                now
            )
            .await,
        Err(EntryError::Throttled)
    ));
    assert!(matches!(
        entry
            .login_puxiri(
                "ada@example.test",
                "puxiri-entry-passphrase".into(),
                now + chrono::TimeDelta::minutes(1)
            )
            .await,
        Err(EntryError::EnrollmentRequired)
    ));
}
