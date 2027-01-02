import { describe, expect, it } from 'vitest';
import {
  entryFailureMessage,
  parseAuthorizationUrl,
  parseCreatedProject,
  parseInstallationStatus,
  parseSetupAuthenticator,
  parseSetupRecoveryCodes,
} from './entry';

describe('installation status', () => {
  it('accepts setup and an omitted login source', () => {
    expect(parseInstallationStatus({ setup_required: true })).toEqual({
      setup_required: true,
    });
  });

  it('accepts the active login source', () => {
    expect(
      parseInstallationStatus({ setup_required: false, login: 'muira' }),
    ).toEqual({ setup_required: false, login: 'muira' });
  });
  it('exposes the organization locale for anonymous or signed-in screens', () => {
    const status = { setup_required: false, login: 'puxiri', locale: 'en' };
    expect(parseInstallationStatus(status)).toEqual(status);
    expect(() =>
      parseInstallationStatus({ ...status, locale: 'unrecognized' }),
    ).toThrow('Invalid entry API response');
  });
  it('preserves a disabled invitation policy', () => {
    const status = {
      setup_required: false,
      login: 'puxiri',
      invitations_enabled: false,
    };
    expect(parseInstallationStatus(status)).toEqual(status);
    expect(() =>
      parseInstallationStatus({ ...status, invitations_enabled: 'false' }),
    ).toThrow('Invalid entry API response');
  });

  it('rejects an unknown field or login source', () => {
    expect(() =>
      parseInstallationStatus({ setup_required: true, extra: true }),
    ).toThrow('Invalid entry API response');
    expect(() =>
      parseInstallationStatus({ setup_required: false, login: 'google' }),
    ).toThrow('Invalid entry API response');
  });
});

describe('Muira authorization', () => {
  it('accepts only an https URL', () => {
    expect(
      parseAuthorizationUrl({
        authorization_url: 'https://muira.example.test/oauth/authorize',
      }),
    ).toBe('https://muira.example.test/oauth/authorize');
    expect(() =>
      parseAuthorizationUrl({ authorization_url: 'http://muira.example.test' }),
    ).toThrow('Invalid entry API response');
  });
});

describe('created project', () => {
  it('omits an absent description', () => {
    expect(
      parseCreatedProject({
        id: '019a0000-0000-7000-8000-000000000001',
        project_key: 'ENT',
        name: 'Entrada',
        default_view: 'board',
      }).description,
    ).toBeUndefined();
  });
});

describe('callback failure copy', () => {
  it('maps the known redirect codes', () => {
    expect(entryFailureMessage('?erro=identidade')).toContain('Muira');
    expect(entryFailureMessage('?erro=outro')).toBeUndefined();
  });
});

describe('setup authenticator', () => {
  const started = {
    enrollment: 'A'.repeat(43),
    secret: 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567',
    qr_code: { size: 41, path: 'M4 4h7v1h-7z' },
    expires_at: '2027-01-01T00:10:00.000000000Z',
  };

  it('accepts the key, QR path and handle', () => {
    expect(parseSetupAuthenticator(started)).toEqual(started);
  });

  it('rejects markup in the QR path, a malformed key or extra fields', () => {
    for (const value of [
      { ...started, qr_code: { size: 41, path: '<script>' } },
      { ...started, secret: 'abc' },
      { ...started, enrollment: 'short' },
      { ...started, extra: true },
    ]) {
      expect(() => parseSetupAuthenticator(value)).toThrow(
        'Invalid entry API response',
      );
    }
  });

  it('returns the recovery codes of the setup session', () => {
    const session = {
      user_id: '019a0000-0000-7000-8000-000000000001',
      session_id: '019a0000-0000-7000-8000-000000000002',
      csrf_token: 'A'.repeat(43),
      recovery_codes: ['one', 'two'],
    };
    expect(parseSetupRecoveryCodes(session)).toEqual(['one', 'two']);
    expect(() =>
      parseSetupRecoveryCodes({ ...session, recovery_codes: [] }),
    ).toThrow('Invalid entry API response');
  });
});
