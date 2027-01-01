import { expect, test, type Page } from '@playwright/test';

const userId = '019a0000-0000-7000-8000-000000000101';

// Mocks a configured installation that signs in with a password. The session
// answers 401 until `signedIn` turns true. When `logins` is given, each login
// request body is pushed onto it.
async function installation(
  page: Page,
  state: { signedIn: boolean; logins?: unknown[] },
) {
  await page.route('**/api/v1/**', async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (path === '/api/v1/setup/status') {
      await route.fulfill({
        json: { setup_required: false, login: 'puxiri', locale: 'pt-BR' },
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
      state.logins?.push(request.postDataJSON());
      state.signedIn = true;
      await route.fulfill({ json: {} });
      return;
    }
    if (path === '/api/v1/me/issues') {
      await route.fulfill({
        json: { data: [], has_more: false, today: '2026-10-24' },
      });
      return;
    }
    await route.fulfill({
      status: 404,
      json: { code: 'not_found', message: 'Not found.' },
    });
  });
}

async function openMenu(page: Page) {
  const toggle = page.getByRole('button', { name: 'Menu' });
  if (await toggle.isVisible()) await toggle.click();
}

test('signed in, the root opens Meus itens and Projetos stays one click away', async ({
  page,
}) => {
  await installation(page, { signedIn: true });
  await page.goto('/');
  await expect(page).toHaveURL('/itens');
  await expect(
    page.getByRole('heading', { name: 'Meus itens', level: 1 }),
  ).toBeVisible();
  await openMenu(page);
  await expect(page.getByRole('link', { name: 'Meus itens' })).toHaveAttribute(
    'aria-current',
    'page',
  );
  await page.getByRole('link', { name: 'Projetos' }).click();
  await expect(page).toHaveURL('/projects');
});

test('signing in with a password lands on Meus itens', async ({ page }) => {
  await installation(page, { signedIn: false });
  await page.goto('/');
  await page.getByLabel('E-mail').fill('ada@example.test');
  await page.getByLabel('Senha', { exact: true }).fill('a long password');
  await page.getByRole('button', { name: 'Entrar', exact: true }).click();
  await expect(page).toHaveURL('/itens');
});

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
  await expect(page).toHaveURL('/itens');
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

test('signed out, the root keeps showing the entry', async ({ page }) => {
  await installation(page, { signedIn: false });
  await page.goto('/');
  await expect(
    page.getByRole('button', { name: 'Entrar', exact: true }),
  ).toBeVisible();
  await expect(page).toHaveURL('/');
});

for (const path of [
  '/projects/019a0000-0000-7000-8000-000000000001/issues/1',
  '/projects/019a0000-0000-7000-8000-000000000001/board',
  '/gestao',
  '/convite',
]) {
  test(`signed in, a direct link to ${path} opens that page`, async ({
    page,
  }) => {
    await installation(page, { signedIn: true });
    const settled = page.waitForResponse('**/api/v1/auth/session');
    await page.goto(path);
    await settled;
    await expect(page).toHaveURL(path);
  });
}
