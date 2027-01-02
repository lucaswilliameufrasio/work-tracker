import { get } from 'svelte/store';
import { locale, type Locale } from './locale';
import { m } from '../paraglide/messages.js';

export type InstallationStatus = {
  locale?: Locale;
  recovery_captcha?: InstallationStatus['signup_captcha'];
  login_captcha?: InstallationStatus['signup_captcha'];
  signup_captcha?: {
    provider: 'turnstile' | 'hcaptcha' | 'recaptcha_v2';
    sitekey: string;
    language?: 'en' | 'pt-BR';
  };
  setup_required: boolean;
  invitations_enabled?: boolean;
  open_registration?: boolean;
  login?: 'puxiri' | 'muira';
};

export type MuiraSetupInput = {
  setup_token: string;
  organization_name: string;
  locale: 'pt-BR' | 'en';
  timezone: string;
  display_name: string;
  email: string;
  issuer: string;
  client_id: string;
  client_secret: string;
};

export type PuxiriSetupInput = {
  setup_token: string;
  organization_name: string;
  locale: 'pt-BR' | 'en';
  timezone: string;
  display_name: string;
  email: string;
  password: string;
  enrollment: string;
  totp: string;
};

// Returned once by the server. Keep it in component memory only: never in a
// URL, localStorage, sessionStorage or a log.
export type SetupAuthenticator = {
  enrollment: string;
  secret: string;
  qr_code: { size: number; path: string };
  expires_at: string;
};

export type CreatedProject = {
  id: string;
  project_key: string;
  name: string;
  description?: string;
  default_view: 'board' | 'list';
};

export class EntryRequestError extends Error {
  readonly status: number;

  constructor(
    status: number,
    readonly code?:
      | 'captcha_rejected'
      | 'captcha_changed'
      | 'authenticator_required'
      | 'authenticator_code_rejected'
      | 'authenticator_enrollment_expired',
  ) {
    super('Entry request failed');
    this.name = 'EntryRequestError';
    this.status = status;
  }
}

async function entryRequestError(
  response: Response,
): Promise<EntryRequestError> {
  if (
    response.status === 403 ||
    response.status === 409 ||
    response.status === 422
  ) {
    const payload: unknown = await response.json().catch(() => undefined);
    if (record(payload)) {
      if (response.status === 403 && payload.code === 'captcha_rejected')
        return new EntryRequestError(403, payload.code);
      if (
        response.status === 409 &&
        (payload.code === 'captcha_changed' ||
          payload.code === 'authenticator_required' ||
          payload.code === 'authenticator_enrollment_expired')
      )
        return new EntryRequestError(409, payload.code);
      if (
        response.status === 422 &&
        payload.code === 'authenticator_code_rejected'
      )
        return new EntryRequestError(422, payload.code);
    }
  }
  return new EntryRequestError(response.status);
}

export class EntryClosed extends Error {
  constructor() {
    super('Browser entry is not mounted');
    this.name = 'EntryClosed';
  }
}

function invalid(): never {
  throw new Error('Invalid entry API response');
}

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function fields(
  value: unknown,
  allowed: readonly string[],
): Record<string, unknown> {
  if (!record(value)) {
    return invalid();
  }
  const result: Record<string, unknown> = {};
  for (const [key, item] of Object.entries(value)) {
    if (!allowed.includes(key)) {
      return invalid();
    }
    result[key] = item;
  }
  return result;
}

function uuid(value: unknown): string {
  if (
    typeof value !== 'string' ||
    !/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(
      value,
    )
  ) {
    return invalid();
  }
  return value;
}

export function parseInstallationStatus(value: unknown): InstallationStatus {
  const body = fields(value, [
    'locale',
    'setup_required',
    'login',
    'invitations_enabled',
    'open_registration',
    'signup_captcha',
    'recovery_captcha',
    'login_captcha',
  ]);
  if (typeof body.setup_required !== 'boolean') {
    return invalid();
  }
  if (
    body.login !== undefined &&
    body.login !== 'puxiri' &&
    body.login !== 'muira'
  ) {
    return invalid();
  }
  const result: InstallationStatus = { setup_required: body.setup_required };
  if (body.locale !== undefined) {
    if (body.locale !== 'pt-BR' && body.locale !== 'en') {
      return invalid();
    }
    result.locale = body.locale;
  }
  for (const key of [
    'signup_captcha',
    'recovery_captcha',
    'login_captcha',
  ] as const) {
    if (body[key] === undefined) continue;
    const { provider, sitekey, language } = fields(body[key], [
      'provider',
      'sitekey',
      'language',
    ]);
    if (language !== undefined && language !== 'en' && language !== 'pt-BR')
      return invalid();
    if (
      (provider !== 'turnstile' &&
        provider !== 'hcaptcha' &&
        provider !== 'recaptcha_v2') ||
      typeof sitekey !== 'string' ||
      !sitekey
    )
      return invalid();
    result[key] = { provider, sitekey, language };
  }
  if (body.open_registration !== undefined) {
    if (typeof body.open_registration !== 'boolean') return invalid();
    result.open_registration = body.open_registration;
  }
  if (body.login !== undefined) result.login = body.login;
  if (body.invitations_enabled !== undefined) {
    if (typeof body.invitations_enabled !== 'boolean') return invalid();
    result.invitations_enabled = body.invitations_enabled;
  }
  return result;
}

export function parseAuthorizationUrl(value: unknown): string {
  const body = fields(value, ['authorization_url']);
  if (
    typeof body.authorization_url !== 'string' ||
    !body.authorization_url.startsWith('https://')
  ) {
    return invalid();
  }
  return body.authorization_url;
}

export function parseSetupAuthenticator(value: unknown): SetupAuthenticator {
  const body = fields(value, ['enrollment', 'secret', 'qr_code', 'expires_at']);
  const qr = fields(body.qr_code, ['size', 'path']);
  if (
    typeof body.enrollment !== 'string' ||
    !/^[A-Za-z0-9_-]{43}$/.test(body.enrollment) ||
    typeof body.secret !== 'string' ||
    !/^[A-Z2-7]{32}$/.test(body.secret) ||
    typeof body.expires_at !== 'string' ||
    typeof qr.size !== 'number' ||
    !Number.isInteger(qr.size) ||
    qr.size < 29 ||
    typeof qr.path !== 'string' ||
    !/^[Mhvz0-9 -]+$/.test(qr.path)
  ) {
    return invalid();
  }
  return {
    enrollment: body.enrollment,
    secret: body.secret,
    qr_code: { size: qr.size, path: qr.path },
    expires_at: body.expires_at,
  };
}

export function parseSetupRecoveryCodes(value: unknown): string[] {
  const body = fields(value, [
    'user_id',
    'session_id',
    'csrf_token',
    'recovery_codes',
  ]);
  uuid(body.user_id);
  uuid(body.session_id);
  if (
    typeof body.csrf_token !== 'string' ||
    !Array.isArray(body.recovery_codes) ||
    body.recovery_codes.length === 0 ||
    !body.recovery_codes.every(
      (code): code is string => typeof code === 'string' && code.length > 0,
    )
  ) {
    return invalid();
  }
  return body.recovery_codes;
}

export function parseCreatedProject(value: unknown): CreatedProject {
  const body = fields(value, [
    'id',
    'project_key',
    'name',
    'description',
    'default_view',
  ]);
  if (typeof body.project_key !== 'string' || typeof body.name !== 'string') {
    return invalid();
  }
  if (body.default_view !== 'board' && body.default_view !== 'list') {
    return invalid();
  }
  const project: CreatedProject = {
    id: uuid(body.id),
    project_key: body.project_key,
    name: body.name,
    default_view: body.default_view,
  };
  if (body.description !== undefined) {
    if (typeof body.description !== 'string') {
      return invalid();
    }
    project.description = body.description;
  }
  return project;
}

export function entryFailureMessage(search: string): string | undefined {
  const code = new URLSearchParams(search).get('erro');

  if (code === 'identidade') {
    return m.muira_could_not_verify_this_identity_start(
      {},
      { locale: get(locale) },
    );
  }
  if (code === 'setup') {
    return m.setup_could_not_be_completed_generate_another(
      {},
      { locale: get(locale) },
    );
  }
  if (code === 'login') {
    return m.could_not_sign_in_please_try_again({}, { locale: get(locale) });
  }
  if (code === 'indisponivel') {
    return m.the_installation_is_temporarily_unavailable(
      {},
      { locale: get(locale) },
    );
  }
  return undefined;
}

async function send(
  path: string,
  method: 'GET' | 'POST',
  signal: AbortSignal,
  body?: unknown,
  csrf?: string,
): Promise<Response> {
  const headers: Record<string, string> = { Accept: 'application/json' };
  if (body !== undefined) {
    headers['Content-Type'] = 'application/json';
  }
  if (csrf !== undefined) {
    headers['x-csrf-token'] = csrf;
  }
  try {
    return await fetch(path, {
      method,
      credentials: 'same-origin',
      cache: 'no-store',
      redirect: 'error',
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
      signal,
    });
  } catch {
    signal.throwIfAborted();
    throw new Error('Entry request could not be completed');
  }
}

export async function getInstallationStatus(
  signal: AbortSignal,
): Promise<InstallationStatus> {
  const response = await send('/api/v1/setup/status', 'GET', signal);
  if (response.status === 404) {
    throw new EntryClosed();
  }
  if (response.status !== 200) {
    throw new EntryRequestError(response.status);
  }
  return parseInstallationStatus(await response.json());
}

export async function startMuiraSetup(
  input: MuiraSetupInput,
  signal: AbortSignal,
): Promise<string> {
  const response = await send('/api/v1/setup/muira', 'POST', signal, input);
  if (response.status !== 200) {
    throw new EntryRequestError(response.status);
  }
  return parseAuthorizationUrl(await response.json());
}

export async function startSetupAuthenticator(
  input: { setup_token: string; email: string },
  signal: AbortSignal,
): Promise<SetupAuthenticator> {
  const response = await send(
    '/api/v1/setup/puxiri/authenticator',
    'POST',
    signal,
    input,
  );
  if (response.status !== 200) {
    throw await entryRequestError(response);
  }
  return parseSetupAuthenticator(await response.json());
}

// Resolves to the recovery codes, which the server returns only this once.
export async function completePuxiriSetup(
  input: PuxiriSetupInput,
  signal: AbortSignal,
): Promise<string[]> {
  const response = await send('/api/v1/setup/puxiri', 'POST', signal, input);
  if (response.status !== 200) {
    throw await entryRequestError(response);
  }
  return parseSetupRecoveryCodes(await response.json());
}

export async function startMuiraLogin(signal: AbortSignal): Promise<string> {
  const response = await send('/api/v1/auth/muira/login', 'POST', signal, {});
  if (response.status !== 200) {
    throw new EntryRequestError(response.status);
  }
  return parseAuthorizationUrl(await response.json());
}

export async function loginPuxiri(
  email: string,
  password: string,
  signal: AbortSignal,
  totp?: string,
  invitation_token?: string,
  captcha_response?: string,
): Promise<void> {
  const response = await send('/api/v1/auth/puxiri/login', 'POST', signal, {
    email,
    password,
    totp,
    invitation_token,
    captcha_response,
  });
  if (response.status !== 200) {
    throw await entryRequestError(response);
  }
}
export async function registerPuxiri(
  token: string,
  display_name: string,
  password: string,
  signal: AbortSignal,
): Promise<void> {
  const response = await send('/api/v1/auth/puxiri/register', 'POST', signal, {
    token,
    display_name,
    password,
  });
  if (response.status !== 200) throw new EntryRequestError(response.status);
}

export async function resetPassword(
  token: string,
  password: string,
  signal: AbortSignal,
): Promise<void> {
  const response = await send('/api/v1/auth/puxiri/reset', 'POST', signal, {
    token,
    password,
  });
  if (response.status !== 200) throw new EntryRequestError(response.status);
}
export async function requestPasswordReset(
  email: string,
  signal: AbortSignal,
  captcha_response?: string,
): Promise<void> {
  const response = await send(
    '/api/v1/auth/puxiri/reset/request',
    'POST',
    signal,
    { email, captcha_response },
  );
  if (response.status !== 200) throw await entryRequestError(response);
}

export async function confirmEmail(
  token: string,
  signal: AbortSignal,
): Promise<void> {
  const response = await send('/api/v1/auth/email/confirm', 'POST', signal, {
    token,
  });
  if (response.status !== 200) throw new EntryRequestError(response.status);
}

export async function requestLocalSignup(
  email: string,
  signal: AbortSignal,
  captcha_response?: string,
) {
  const response = await send(
    '/api/v1/auth/puxiri/signup/request',
    'POST',
    signal,
    { email, captcha_response },
  );
  if (response.status !== 200) throw await entryRequestError(response);
}
export async function completeLocalSignup(
  token: string,
  display_name: string,
  password: string,
  signal: AbortSignal,
) {
  const response = await send('/api/v1/auth/puxiri/signup', 'POST', signal, {
    token,
    display_name,
    password,
  });
  if (response.status !== 200) throw new EntryRequestError(response.status);
}

export async function createProject(
  input: { project_key: string; name: string; description?: string },
  csrf: string,
  signal: AbortSignal,
): Promise<CreatedProject> {
  const response = await send('/api/v1/projects', 'POST', signal, input, csrf);
  if (response.status !== 201) {
    throw new EntryRequestError(response.status);
  }
  return parseCreatedProject(await response.json());
}
