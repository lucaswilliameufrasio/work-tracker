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
  await page.getByLabel('E-mail').fill('ada@example.test');
  await page.getByLabel('Senha', { exact: true }).fill('a long password');
  const code = page.getByLabel('Código do autenticador (se ativado)');
  await expect(code).toHaveAttribute('pattern', '[0-9]{6}');
  await code.fill('123456');
  await page.getByRole('button', { name: 'Entrar', exact: true }).click();
  await expect(page).toHaveURL('/projects');
  expect(state.logins).toHaveLength(1);
  expect(state.logins[0]).toMatchObject({ totp: '123456' });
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
