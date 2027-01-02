use std::{net::SocketAddr, path::PathBuf};

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(version, about = "Puxiri — self-hosted work tracking")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Start the Puxiri server.
    Serve {
        #[arg(long, env = "PUXIRI_BIND", default_value = "127.0.0.1:3000")]
        bind: SocketAddr,
        #[arg(long, env = "PUXIRI_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
        #[arg(long = "master-key", env = "PUXIRI_MASTER_KEY")]
        master_key_path: Option<PathBuf>,
        /// Enable browser session and read-only project APIs for this explicit HTTPS origin.
        #[arg(long, env = "PUXIRI_BROWSER_ORIGIN")]
        browser_origin: Option<crate::http::browser_session::BrowserOrigin>,
        /// Maximum simultaneous browser API requests; a full limit returns 503 and Retry-After.
        #[arg(long, env = "PUXIRI_BROWSER_API_CONCURRENCY", default_value_t = crate::http::DEFAULT_BROWSER_API_CONCURRENCY, value_parser = clap::value_parser!(u16).range(1..=64))]
        browser_api_concurrency: u16,
        /// Local sqlite-replication repository. Another filesystem is required to survive loss of the data disk.
        #[arg(long, env = "PUXIRI_REPLICATION_DIR")]
        replication_dir: Option<PathBuf>,
        #[command(flatten)]
        replication_s3: Box<ReplicationS3Args>,
        #[command(flatten)]
        replication_schedule: ReplicationScheduleArgs,
    },
    /// Issue and display a one-time installation setup token to a local terminal.
    SetupToken {
        #[arg(long, env = "PUXIRI_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
    },
    /// Enroll a local password account in authenticator verification from an interactive terminal.
    EnrollTotp {
        #[arg(long, env = "PUXIRI_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
        #[arg(long = "master-key", env = "PUXIRI_MASTER_KEY")]
        master_key_path: Option<PathBuf>,
        #[arg(long)]
        email: String,
    },
    /// Replace a lost authenticator of an installation administrator, with the server stopped.
    ///
    /// Asks for an unused recovery code with hidden input, then for a code from the new
    /// authenticator. Nothing changes until that code is accepted.
    RecoverAdminMfa {
        #[arg(long, env = "PUXIRI_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
        #[arg(long = "master-key", env = "PUXIRI_MASTER_KEY")]
        master_key_path: Option<PathBuf>,
        #[arg(long)]
        email: String,
        /// The recovery codes were lost too: ask for the current password and a typed
        /// confirmation instead (see docs/adr/0012). Never the default.
        #[arg(long)]
        without_recovery_codes: bool,
    },
    /// Set issue trash retention for this installation (default: 30 days).
    TrashRetention {
        #[arg(long, env = "PUXIRI_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
        #[arg(long,value_parser=clap::value_parser!(i64).range(1..=3650))]
        days: i64,
    },
    /// Set the lifetime of newly issued invitations (default: seven days).
    InvitationLifetime {
        #[arg(long, env = "PUXIRI_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
        #[arg(long,value_parser=clap::value_parser!(i64).range(1..=365))]
        days: i64,
    },
    /// Read the current CAPTCHA revision and last change without starting the server.
    CaptchaStatus {
        #[arg(long, env = "PUXIRI_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
    },
    /// Check the existing SQLite database and migration history without running migrations.
    Doctor {
        #[arg(long, env = "PUXIRI_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
        /// Inspect this SQLite file instead of the installation's puxiri.sqlite3.
        #[arg(long)]
        database: Option<PathBuf>,
    },
    /// Activate a tested CAPTCHA, disable it, or restore the preceding configuration.
    SignupCaptcha {
        /// Also require the widget when requesting a password reset.
        #[arg(long)]
        protect_recovery: bool,
        /// Challenge local logins after repeated failures from the same peer.
        #[arg(long)]
        protect_login: bool,
        /// Leave signup unprotected when activating a recovery or login challenge.
        #[arg(long)]
        skip_signup: bool,
        /// Apply only if this is still the latest change number (zero before first activation).
        #[arg(long,value_parser=clap::value_parser!(i64).range(0..))]
        expected_change: Option<i64>,
        #[arg(long, env = "PUXIRI_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
        #[arg(long)]
        revision: uuid::Uuid,
        #[arg(long,value_parser=["activate","disable","rollback"])]
        action: String,
    },
    /// Test the saved draft revision using a fresh widget response on stdin.
    TestCaptchaDraft {
        #[arg(long, env = "PUXIRI_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
        #[arg(long = "master-key", env = "PUXIRI_MASTER_KEY")]
        master_key_path: Option<PathBuf>,
        #[arg(long)]
        revision: uuid::Uuid,
    },
    /// Save an inactive CAPTCHA configuration; supply the secret through stdin.
    DraftCaptcha {
        #[arg(long, env = "PUXIRI_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
        #[arg(long = "master-key", env = "PUXIRI_MASTER_KEY")]
        master_key_path: Option<PathBuf>,
        #[arg(long,value_parser=["turnstile","hcaptcha","recaptcha_v2"])]
        provider: String,
        #[arg(long)]
        hostname: String,
        #[arg(long)]
        sitekey: String,
    },
    /// Test a reCAPTCHA v2 checkbox without enabling it. Read secret and response on stdin.
    CheckRecaptcha {
        #[arg(long)]
        hostname: String,
    },
    /// Test Turnstile for an expected hostname and action. Read secret and response on stdin.
    CheckTurnstile {
        #[arg(long)]
        hostname: String,
        #[arg(long)]
        action: String,
    },
    /// Test hCaptcha with its expected site key. Read secret and response on stdin.
    CheckHcaptcha {
        #[arg(long)]
        hostname: String,
        #[arg(long)]
        sitekey: uuid::Uuid,
    },
    /// Replace the local list of disposable email domains; preserve explicit rules.
    ImportRegistrationDomains {
        #[arg(long, env = "PUXIRI_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
        #[arg(long)]
        file: PathBuf,
        #[arg(long)]
        list_version: String,
    },
    /// Allow, deny, remove, or check a new-account domain rule.
    RegistrationDomain {
        #[arg(long, env = "PUXIRI_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
        #[arg(long)]
        domain: String,
        #[arg(long,value_parser=["allow","deny","remove","check"])]
        action: String,
    },
    /// Set the installation's registration mode.
    RegistrationMode {
        #[arg(long, env = "PUXIRI_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
        #[arg(long,value_parser=["invite_only","disabled","open"])]
        mode: String,
    },
    /// Set the installation's daily activity email attempt limit.
    ActivityEmailBudget {
        #[arg(long, env = "PUXIRI_DATA_DIR", default_value = "data")]
        data_dir: PathBuf,
        #[arg(long,value_parser=clap::value_parser!(i64).range(0..=1000000))]
        limit: i64,
    },
    /// Check object access and cleanup using one disposable key under the configured prefix.
    CheckReplicationS3 {
        #[command(flatten)]
        replication_s3: Box<ReplicationS3Args>,
    },
    /// List published remote replication generations, newest first.
    ListReplicationGenerations {
        #[command(flatten)]
        replication_s3: Box<ReplicationS3Args>,
    },
    /// Recover a remote database to a new file; defaults to the latest generation.
    RestoreRemote {
        #[arg(long)]
        generation: Option<uuid::Uuid>,
        /// Restore this exact captured transaction in the selected generation.
        #[arg(long, requires = "generation", value_parser = clap::value_parser!(u64).range(1..))]
        txid: Option<u64>,
        #[arg(long)]
        output: PathBuf,
        #[command(flatten)]
        replication_s3: Box<ReplicationS3Args>,
    },
}

/// Scheduled capture and how much replication history is kept.
#[derive(Debug, Clone, Copy, clap::Args)]
pub struct ReplicationScheduleArgs {
    /// Seconds between automatic captures. 0 leaves capture to an administrator.
    #[arg(
        long = "replication-interval-seconds",
        env = "PUXIRI_REPLICATION_INTERVAL_SECONDS",
        default_value_t = 300
    )]
    pub interval_seconds: u64,
    /// Hours after which the next capture starts a new generation from a fresh snapshot.
    #[arg(
        long = "replication-generation-hours",
        env = "PUXIRI_REPLICATION_GENERATION_HOURS",
        default_value_t = 24,
        value_parser = clap::value_parser!(u64).range(1..=8760)
    )]
    pub generation_hours: u64,
    /// Generations kept at the S3 destination, the current one included.
    #[arg(
        long = "replication-retain-generations",
        env = "PUXIRI_REPLICATION_RETAIN_GENERATIONS",
        default_value_t = 7,
        value_parser = clap::value_parser!(u64).range(1..=1000)
    )]
    pub retained_generations: u64,
}

impl ReplicationScheduleArgs {
    pub fn policy(self) -> crate::replication::ReplicationPolicy {
        crate::replication::ReplicationPolicy {
            capture_interval: (self.interval_seconds > 0)
                .then(|| std::time::Duration::from_secs(self.interval_seconds)),
            generation_age: std::time::Duration::from_secs(self.generation_hours * 60 * 60),
            retained_generations: std::num::NonZeroUsize::new(
                usize::try_from(self.retained_generations).unwrap_or(usize::MAX),
            )
            .unwrap_or(std::num::NonZeroUsize::MIN),
        }
    }
}

/// Optional S3-compatible destination for each replication capture.
///
/// Credentials are read only from `PUXIRI_REPLICATION_S3_ACCESS_KEY_ID` and
/// `PUXIRI_REPLICATION_S3_SECRET_ACCESS_KEY`, never from command-line flags.
#[derive(Debug, Clone, clap::Args)]
pub struct ReplicationS3Args {
    /// Deadline in seconds for each S3 SDK operation, including retries.
    #[arg(long="replication-s3-timeout-seconds",env="PUXIRI_REPLICATION_S3_TIMEOUT_SECONDS",default_value_t=300,value_parser=clap::value_parser!(u64).range(1..=86400))]
    pub timeout_seconds: u64,
    /// Bucket that receives the replication chain. Uploads stay off when unset.
    #[arg(long = "replication-s3-bucket", env = "PUXIRI_REPLICATION_S3_BUCKET")]
    pub bucket: Option<String>,
    /// Key prefix reserved for replication. An explicit empty value disables remote replication.
    #[arg(
        long = "replication-s3-prefix",
        env = "PUXIRI_REPLICATION_S3_PREFIX",
        default_value = "puxiri"
    )]
    pub prefix: String,
    #[arg(
        long = "replication-s3-region",
        env = "PUXIRI_REPLICATION_S3_REGION",
        default_value = "us-east-1"
    )]
    pub region: String,
    /// S3-compatible endpoint URL. HTTPS is required unless the host is loopback.
    #[arg(
        long = "replication-s3-endpoint",
        env = "PUXIRI_REPLICATION_S3_ENDPOINT"
    )]
    pub endpoint: Option<String>,
    /// Address the bucket in the path instead of the host name.
    #[arg(
        long = "replication-s3-path-style",
        env = "PUXIRI_REPLICATION_S3_PATH_STYLE"
    )]
    pub path_style: bool,
}

#[cfg(test)]
mod tests {
    #[test]
    fn browser_api_concurrency_accepts_only_the_supported_range() {
        use super::{Cli, Command};
        use clap::Parser;

        for count in ["0", "65", "-1", "invalid"] {
            assert!(
                Cli::try_parse_from(["puxiri", "serve", "--browser-api-concurrency", count])
                    .is_err()
            );
        }
        for (count, expected) in [("1", 1), ("64", 64)] {
            let cli = Cli::try_parse_from(["puxiri", "serve", "--browser-api-concurrency", count])
                .unwrap();
            assert!(
                matches!(cli.command, Command::Serve { browser_api_concurrency, .. } if browser_api_concurrency == expected)
            );
        }
    }
    use super::*;

    #[test]
    fn explicit_options_are_parsed_without_loading_functional_settings() {
        let cli = Cli::try_parse_from([
            "puxiri",
            "serve",
            "--bind",
            "127.0.0.1:4567",
            "--data-dir",
            "a directory",
        ])
        .unwrap();
        let Command::Serve {
            bind,
            data_dir,
            master_key_path,
            browser_origin,
            browser_api_concurrency,
            replication_dir,
            replication_s3,
            replication_schedule,
        } = cli.command
        else {
            panic!("expected serve command");
        };
        assert_eq!(bind.port(), 4567);
        assert!(bind.ip().is_loopback());
        assert_eq!(data_dir, PathBuf::from("a directory"));
        assert_eq!(master_key_path, None);
        assert_eq!(browser_origin, None);
        assert_eq!(
            browser_api_concurrency,
            crate::http::DEFAULT_BROWSER_API_CONCURRENCY
        );
        assert_eq!(replication_dir, None);
        assert_eq!(replication_s3.bucket, None);
        assert_eq!(replication_s3.prefix, "puxiri");
        assert!(!replication_s3.path_style);
        assert_eq!(
            replication_schedule.policy(),
            crate::replication::ReplicationPolicy::default()
        );
    }

    #[test]
    fn replication_schedule_can_be_disabled_and_rejects_zero_retention() {
        let cli = Cli::try_parse_from([
            "puxiri",
            "serve",
            "--replication-interval-seconds",
            "0",
            "--replication-generation-hours",
            "6",
            "--replication-retain-generations",
            "2",
        ])
        .unwrap();
        let Command::Serve {
            replication_schedule,
            ..
        } = cli.command
        else {
            panic!("expected serve command");
        };
        let policy = replication_schedule.policy();
        assert_eq!(policy.capture_interval, None);
        assert_eq!(policy.generation_age.as_secs(), 6 * 60 * 60);
        assert_eq!(policy.retained_generations.get(), 2);
        for (flag, value) in [
            ("--replication-retain-generations", "0"),
            ("--replication-generation-hours", "0"),
        ] {
            assert!(Cli::try_parse_from(["puxiri", "serve", flag, value]).is_err());
        }
    }

    #[test]
    fn s3_destination_is_parsed_without_credential_flags() {
        let cli = Cli::try_parse_from([
            "puxiri",
            "serve",
            "--replication-s3-bucket",
            "replica",
            "--replication-s3-endpoint",
            "http://127.0.0.1:9000",
            "--replication-s3-path-style",
            "--replication-s3-timeout-seconds",
            "15",
        ])
        .unwrap();
        let Command::Serve { replication_s3, .. } = cli.command else {
            panic!("expected serve command");
        };
        assert_eq!(replication_s3.bucket.as_deref(), Some("replica"));
        assert_eq!(
            replication_s3.endpoint.as_deref(),
            Some("http://127.0.0.1:9000")
        );
        assert!(replication_s3.path_style);
        assert_eq!(replication_s3.timeout_seconds, 15);
        for value in ["0", "86401"] {
            assert!(
                Cli::try_parse_from([
                    "puxiri",
                    "check-replication-s3",
                    "--replication-s3-timeout-seconds",
                    value
                ])
                .is_err()
            );
        }
        assert!(
            Cli::try_parse_from(["puxiri", "serve", "--replication-s3-secret-access-key", "x"])
                .is_err()
        );
    }

    #[test]
    fn master_key_path_can_be_configured_explicitly() {
        let cli = Cli::try_parse_from(["puxiri", "serve", "--master-key", "secrets/instance.key"])
            .unwrap();
        let Command::Serve {
            master_key_path, ..
        } = cli.command
        else {
            panic!("expected serve command");
        };
        assert_eq!(master_key_path, Some(PathBuf::from("secrets/instance.key")));
    }

    #[test]
    fn invalid_bind_is_rejected() {
        assert!(Cli::try_parse_from(["puxiri", "serve", "--bind", "invalid"]).is_err());
    }

    #[test]
    fn browser_origin_is_explicit_canonical_and_rejects_insecure_or_malformed_input() {
        let cli = Cli::try_parse_from([
            "puxiri",
            "serve",
            "--browser-origin",
            "https://TRACKER.example.test:443/",
        ])
        .unwrap();
        let Command::Serve { browser_origin, .. } = cli.command else {
            panic!("expected serve command");
        };
        assert_eq!(
            browser_origin.unwrap().as_str(),
            "https://tracker.example.test"
        );
        for origin in [
            "http://tracker.example.test",
            "https://tracker.example.test/path",
            "https://tracker.example.test:99999",
        ] {
            assert!(Cli::try_parse_from(["puxiri", "serve", "--browser-origin", origin]).is_err());
        }
    }

    #[test]
    fn unimplemented_commands_are_not_advertised_as_working() {
        assert!(Cli::try_parse_from(["puxiri", "admin", "recover"]).is_err());
    }

    #[test]
    fn setup_token_command_uses_the_configured_data_directory() {
        let cli =
            Cli::try_parse_from(["puxiri", "setup-token", "--data-dir", "a directory"]).unwrap();
        let Command::SetupToken { data_dir } = cli.command else {
            panic!("expected setup-token command");
        };
        assert_eq!(data_dir, PathBuf::from("a directory"));
    }
}
