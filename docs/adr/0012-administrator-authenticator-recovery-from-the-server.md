# ADR 0012: Recover an administrator's authenticator from the server terminal

- **Status:** Accepted
- **Date:** 2027-01-02
- **Context:** [MFA recovery](../mfa-recovery-design.md), [TOTP and recovery codes](../mfa-design.md), [ADR 0003](0003-totp-secret-encryption.md), [ADR 0011](0011-authenticator-enrollment-during-setup.md)

## Context

An installation administrator signs in with a password and an authenticator
code. Setup and `puxiri enroll-totp` give eight recovery codes, but nothing
accepted them: the account recovery flow (`MfaRecoveryService`) refuses
installation administrators on purpose, and `enroll-totp` refuses an account
that already has an active authenticator. An administrator who lost or reset
the phone was locked out for good. `mfa-recovery-design.md` promised a
separate host recovery path that was never built.

## Decision

- **Only the server terminal.** `puxiri recover-admin-mfa --data-dir …
  [--master-key …] --email …` is the only entry point. There is no HTTP or MCP
  route. It needs the installation master key and the data directory lock,
  so the server must be stopped (`Database::open` refuses while it runs), and
  it refuses unless both stdin and stdout are a terminal.
- **Secrets are typed, never passed.** The recovery code and the password are
  read with terminal echo turned off. None of them is accepted as an argument
  or environment variable, and none is printed, logged, or audited. Ctrl+C
  restores the terminal and exits without changes; once an authenticator
  code is accepted it is ignored, so the new recovery codes are always shown.
- **Default path: one unused recovery code.** The code is only checked when
  typed. It is consumed in the confirming transaction, so cancelling, a wrong
  authenticator code, or a crash leave it valid.
- **Explicit path for lost codes: `--without-recovery-codes`.** The command
  shows what will happen, asks the operator to type the account email again,
  then asks for the account's current password. It is never chosen without
  the flag, and it does not apply to an account without a local password.
- **Nothing changes before confirmation.** The new TOTP secret stays in
  memory until the operator types a valid six-digit code from it. Then one
  write transaction rechecks that the account is still active, still an
  installation administrator, still has the same active authenticator and,
  on the password path, the same password hash; consumes the recovery code
  on the default path; replaces the authenticator (ADR 0003 envelope, matched
  step stored as the replay counter); issues eight new recovery codes and
  invalidates the old ones; revokes every session of the account and clears
  its MFA markers; clears the identity rate-limit bucket; and appends the
  audit event. Any refusal rolls everything back.
- **The same limits as web entry.** `AuthRateLimiter` with the web entry
  policies (per source, per normalized email, and per installation). The
  terminal has no client address, so its source is loopback. Wrong recovery
  codes, wrong passwords and wrong authenticator codes count as failures,
  and a block shows when it ends.
- **The audit event names the path.** `auth.mfa.admin_recovery_with_recovery_code`
  or `auth.mfa.admin_recovery_with_password`, with `success` (target: the new
  credential) or `failure` (target: the account). No free text is stored.

## Why the password is accepted when the codes are lost

Without this path, an administrator who lost both the phone and the printed
codes could only edit the database by hand, which is riskier and leaves no
audit trail. The password alone is not what authorizes the change. The
operator must also:

1. have a shell on the host that can read the data directory;
2. have the installation master key (the file or `PUXIRI_MASTER_KEY_BASE64`);
3. stop the server, which takes the installation offline and is visible;
4. type the account email as a deliberate confirmation after the warning.

Anyone with items 1 and 2 can already read and change the whole database, so
the password path grants nothing that host access does not already grant.
The password keeps a local operator from silently taking over a *different*
administrator's account with a supported tool.

## Risk

- Someone who controls the host and knows or guesses an administrator's
  password can replace that administrator's authenticator without the phone
  or the codes. Host and master key protection are what defend against this.
- The two factors stop being independent on this path: a leaked password
  plus host access is enough. The audit event marks every use of the password
  path so it can be reviewed, and all sessions of the account end.
- Password guessing is bounded by the rate limiter, but the terminal shares
  one loopback source, so a local attacker is mostly slowed by the identity
  and installation buckets.

## Consequences

- `MfaRecoveryService` still refuses installation administrators; this ADR
  adds no web recovery. `enroll-totp` and setup are unchanged.
- The setup recovery codes screen now says what the codes are for.
- Recovery for people who are not administrators, passkeys, Muira login and
  the data recovery kit (ADR 0002) are out of scope.
