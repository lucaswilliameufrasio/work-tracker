# ADR 0011: Enroll the first administrator's authenticator during setup

- **Status:** Accepted
- **Date:** 2027-01-01
- **Context:** [setup bootstrap](../setup-bootstrap-design.md), [MFA enrollment](../mfa-enrollment-design.md), [ADR 0003](0003-totp-secret-encryption.md)

## Context

An installation administrator can sign in with a password only with an active
authenticator. Browser setup with a password created the owner and issued a
session without MFA, and the only way to enroll was `puxiri enroll-totp` in
the server terminal with the server stopped. Once that first session ended,
the person who had just set up the installation from the browser was locked
out.

Enrolling the authenticator of an administrator account is as strong as the
account itself, so knowing the password alone must never be enough.

## Decision

- **The setup token is the proof.** It comes only from the local terminal
  (`puxiri setup-token`) and stays valid until setup commits. Browser
  enrollment is available only before setup completes and only to whoever
  presents the current token. No route enrolls an authenticator from a
  password or from an existing session.
- **Setup finishes only with a confirmed authenticator.**
  `POST /api/v1/setup/puxiri/authenticator` starts a key; `POST
  /api/v1/setup/puxiri` requires its handle and a current code, and creates the
  organization, owner, active credential, eight recovery codes (the
  `enroll-totp` rule), audit events, and an MFA-verified session in one write
  transaction. There is no "half set up" state: until that commit the
  installation is unconfigured and the token still works, so reloading or
  closing the page means starting again with the same token.
- **The start authorization is short and single-use.** One pending row at
  most, 10 minutes, five wrong codes, replaced by a new start and removed when
  setup completes. It stores the ADR 0003 envelope (AAD bound to pre-generated
  user and credential IDs), the owner email key, and domain-separated SHA-256
  digests of a 32-byte handle and of the setup token. The start opens no
  session and sets no cookie. Confirmation also rejects a handle from a
  replaced start, a different token, or a different email.
- **Existing rules are reused:** `TotpSecret`, `TotpPolicy::authenticator_default`,
  `TotpSecretBox`, `RecoveryCodeStore`, the installation `AuthRateLimiter`
  (identity `installation-setup` plus the peer IP, 429 `login_throttled`), the
  accepted step stored as the replay counter, and same-origin anonymous
  mutation checks.
- **Nothing secret leaves memory.** Key, QR, handle, and recovery codes travel
  only in JSON bodies with `Cache-Control: no-store`; never in a URL, cookie,
  log, or browser storage. The browser keeps them in component state only.
- **QR code:** `otpauth://totp/Puxiri:<email>?secret=…&issuer=Puxiri&algorithm=SHA1&digits=6&period=30`.
  The issuer is the product name and the label the owner's email, which
  settles the naming `mfa-enrollment-design.md` had left open. The server
  encodes it with the `qrcode` crate (no default features, no image stack) and
  returns SVG path data; the browser draws it in an inline SVG with a text
  alternative, next to the key for manual entry. No external service is used.

## Consequences

- Installations already set up with a password whose administrator has no
  authenticator keep the terminal path: there only the password is available,
  so the login message now explains how to run `puxiri enroll-totp`. That
  command is unchanged.
- Replacing or removing an active authenticator, passkeys, and Muira setup are
  unaffected.
- `InstallationEntry::complete_puxiri_setup` remains as the library path that
  creates a password administrator without an authenticator (the legacy state
  above); the browser route no longer uses it.
