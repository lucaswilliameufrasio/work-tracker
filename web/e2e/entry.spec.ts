import { expect, test, type Page } from '@playwright/test';

const userId = '019a0000-0000-7000-8000-000000000101';

// Mocks a configured installation that signs in with a password. The session
// answers 401 until `signedIn` turns true. Each login request body is pushed onto
// `logins`.
async function installation(
  page: Page,
  state: { signedIn: boolean; logins: unknown[] },
) {
  await page.route('**/api/v1/**', async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (path === '/api/v1/setup/status') {
      await route.fulfill({
        json: { setup_required: false, login: 'puxiri' },
      });
      return;
    }
    if (path === '/api/v1/auth/session') {
      if (state.signedIn) {
        await route.fulfill({
          json: {
            user_id: userId,
            session_id: userId,
            csrf_token: 'A'.repeat(43),
          },
        });
      } else {
        await route.fulfill({
          status: 401,
          json: { code: 'unauthenticated', message: 'Sign in.' },
        });
      }
      return;
    }
    if (path === '/api/v1/auth/puxiri/login' && request.method() === 'POST') {
      state.logins.push(request.postDataJSON());
      state.signedIn = true;
      await route.fulfill({ json: {} });
      return;
    }
    await route.fulfill({
      status: 404,
      json: { code: 'not_found', message: 'Not found.' },
    });
  });
}

test('signing in with a six-digit authenticator code sends it', async ({
  page,
}) => {
  const state = { signedIn: false, logins: [] as unknown[] };
  await installation(page, state);
  await page.goto('/');
  const code = page.getByLabel('Código do autenticador (se ativado)');
  // Fixed guidance, shown before any account is typed, so it reveals nothing.
  await expect(code).toHaveAccessibleDescription(
    'Perdeu o autenticador? Quem administra a instalação recupera o acesso pelo servidor com puxiri recover-admin-mfa. Os demais: procurem um administrador.',
  );
  await page.getByLabel('E-mail').fill('ada@example.test');
  await page.getByLabel('Senha', { exact: true }).fill('a long password');
  await expect(code).toHaveAttribute('pattern', '[0-9]{6}');
  await code.fill('123456');
  await page.getByRole('button', { name: 'Entrar', exact: true }).click();
  await expect(page).toHaveURL('/itens');
  expect(state.logins).toHaveLength(1);
  expect(state.logins[0]).toMatchObject({ totp: '123456' });
});

const setupToken = 'S'.repeat(43);
const enrollment = 'E'.repeat(43);
const secret = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
const recoveryCodes = [
  'rc-one',
  'rc-two',
  'rc-three',
  'rc-four',
  'rc-five',
  'rc-six',
  'rc-seven',
  'rc-eight',
];

// Mocks a new installation. `answers` lists the responses to successive setup
// confirmations; each start or confirmation body is recorded.
async function newInstallation(
  page: Page,
  state: {
    starts: unknown[];
    setups: Record<string, unknown>[];
    answers: { status: number; code?: string }[];
  },
) {
  await page.route('**/api/v1/**', async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (path === '/api/v1/setup/status') {
      await route.fulfill({ json: { setup_required: true } });
      return;
    }
    if (path === '/api/v1/setup/puxiri/authenticator') {
      state.starts.push(request.postDataJSON());
      await route.fulfill({
        headers: { 'cache-control': 'no-store' },
        json: {
          enrollment,
          secret,
          qr_code: { size: 29, path: 'M4 4h7v1h-7zM4 10h3v1h-3z' },
          expires_at: '2027-01-01T00:10:00.000000000Z',
        },
      });
      return;
    }
    if (path === '/api/v1/setup/puxiri') {
      state.setups.push(request.postDataJSON());
      const answer = state.answers.shift() ?? { status: 200 };
      if (answer.status === 200) {
        await route.fulfill({
          headers: { 'cache-control': 'no-store' },
          json: {
            user_id: userId,
            session_id: userId,
            csrf_token: 'A'.repeat(43),
            recovery_codes: recoveryCodes,
          },
        });
      } else {
        await route.fulfill({
          status: answer.status,
          json: { code: answer.code, message: 'Rejected.' },
        });
      }
      return;
    }
    await route.fulfill({
      status: 404,
      json: { code: 'not_found', message: 'Not found.' },
    });
  });
}

async function fillSetupData(page: Page, labels = ptLabels) {
  await page.getByLabel(labels.token).fill(setupToken);
  await page.getByLabel(labels.organization).fill('Puxiri');
  await page.getByRole('button', { name: labels.continue }).click();
  await page.getByRole('button', { name: labels.continue }).click();
  await page.getByLabel(labels.name).fill('Ada');
  await page.getByLabel(labels.email).fill('ada@example.test');
  await page
    .getByLabel(labels.password, { exact: true })
    .fill('a long password');
  await page.getByRole('button', { name: labels.continue }).click();
}

const ptLabels = {
  token: 'Token de setup',
  organization: 'Nome da organização',
  continue: 'Continuar',
  name: 'Seu nome',
  email: 'E-mail',
  password: 'Senha',
};

async function nothingStored(page: Page) {
  const stored = await page.evaluate(() =>
    JSON.stringify([
      Object.entries(localStorage),
      Object.entries(sessionStorage),
      location.href,
    ]),
  );
  for (const value of [secret, enrollment, setupToken, ...recoveryCodes]) {
    expect(stored).not.toContain(value);
  }
}

test('setup enrolls the authenticator, retries a wrong code and shows the recovery codes once', async ({
  page,
}) => {
  const state = {
    starts: [] as unknown[],
    setups: [] as Record<string, unknown>[],
    answers: [{ status: 422, code: 'authenticator_code_rejected' }],
  };
  await newInstallation(page, state);
  await page.goto('/');
  await fillSetupData(page);

  await expect(
    page.getByRole('heading', { name: 'Autenticador' }),
  ).toBeVisible();
  expect(state.starts).toEqual([
    { setup_token: setupToken, email: 'ada@example.test' },
  ]);
  await expect(
    page.getByRole('img', { name: /QR code com a chave/ }),
  ).toBeVisible();
  await expect(page.getByText('ABCD EFGH IJKL MNOP')).toBeVisible();
  const code = page.getByLabel('Código de seis dígitos do app');
  await expect(code).toBeFocused();
  await expect(code).toHaveAttribute('autocomplete', 'one-time-code');
  await nothingStored(page);

  await code.fill('111111');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('alert')).toContainText(
    'Esse código não foi aceito',
  );
  await expect(code).toHaveValue('');
  await expect(code).toBeFocused();

  await code.fill('222222');
  await page.keyboard.press('Enter');
  expect(state.setups).toHaveLength(2);
  expect(state.setups[1]).toMatchObject({
    setup_token: setupToken,
    email: 'ada@example.test',
    enrollment,
    totp: '222222',
  });

  await expect(
    page.getByRole('heading', { name: 'Códigos de recuperação' }),
  ).toBeVisible();
  await expect(page.getByText('Guarde estes códigos agora')).toBeVisible();
  await expect(
    page.getByText(/recuperar o acesso pelo servidor.*recover-admin-mfa/),
  ).toBeVisible();
  await expect(page.getByText('ainda não permite usá-los')).toHaveCount(0);
  for (const recovery of recoveryCodes) {
    await expect(page.getByText(recovery, { exact: true })).toBeVisible();
  }
  await expect(page.getByRole('button', { name: 'Voltar' })).toHaveCount(0);
  await nothingStored(page);

  // Keyboard only: the checkbox must be ticked before leaving.
  const saved = page.getByLabel('Guardei estes códigos em um lugar seguro');
  await saved.focus();
  await page.keyboard.press('Space');
  await expect(saved).toBeChecked();
  await page.getByRole('button', { name: 'Ir para o Puxiri' }).focus();
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL('/projects');
  expect(state.starts).toHaveLength(1);
});

test('an expired setup key offers a new one', async ({ page }) => {
  const state = {
    starts: [] as unknown[],
    setups: [] as Record<string, unknown>[],
    answers: [{ status: 409, code: 'authenticator_enrollment_expired' }],
  };
  await newInstallation(page, state);
  await page.goto('/');
  await fillSetupData(page);
  await page.getByLabel('Código de seis dígitos do app').fill('333333');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('alert')).toContainText(
    'Esta chave não vale mais',
  );
  const renew = page.getByRole('button', { name: 'Gerar nova chave' });
  await expect(renew).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.getByLabel('Código de seis dígitos do app')).toBeFocused();
  expect(state.starts).toHaveLength(2);
});

test.describe('landscape phone in English', () => {
  test.use({ viewport: { width: 844, height: 390 } });

  test('the authenticator step fits and reads in English', async ({ page }) => {
    const state = {
      starts: [] as unknown[],
      setups: [] as Record<string, unknown>[],
      answers: [],
    };
    await newInstallation(page, state);
    await page.goto('/');
    await page.getByLabel('Idioma').selectOption('en');
    await fillSetupData(page, {
      token: 'Setup token',
      organization: 'Organization name',
      continue: 'Continue',
      name: 'Your name',
      email: 'Email',
      password: 'Password',
    });
    await expect(
      page.getByRole('heading', { name: 'Authenticator' }),
    ).toBeVisible();
    await expect(page.getByText('Key to type by hand')).toBeVisible();
    await expect(page.getByLabel('Six-digit code from the app')).toBeFocused();
    const overflow = await page.evaluate(
      () =>
        document.documentElement.scrollWidth >
        document.documentElement.clientWidth,
    );
    expect(overflow).toBe(false);
  });
});

for (const invalid of ['12a456', '12345']) {
  test(`the browser blocks the authenticator code ${invalid}`, async ({
    page,
  }) => {
    const state = { signedIn: false, logins: [] as unknown[] };
    await installation(page, state);
    await page.goto('/');
    await page.getByLabel('E-mail').fill('ada@example.test');
    await page.getByLabel('Senha', { exact: true }).fill('a long password');
    const code = page.getByLabel('Código do autenticador (se ativado)');
    await code.fill(invalid);
    await page.getByRole('button', { name: 'Entrar', exact: true }).click();
    expect(
      await code.evaluate(
        (input: HTMLInputElement) => input.validity.patternMismatch,
      ),
    ).toBe(true);
    await expect(page).toHaveURL('/');
    expect(state.logins).toHaveLength(0);
  });
}
