import { expect, test, type Page } from '@playwright/test';

const projectId = '019a0000-0000-7000-8000-000000000001';
const issueTypeId = '019a0000-0000-7000-8000-000000000003';
const actorId = '019a0000-0000-7000-8000-000000000004';
const createdId = '019a0000-0000-7000-8000-000000000005';

const viewports = [
  { width: 390, height: 844 },
  { width: 360, height: 640 },
  { width: 844, height: 390 },
  { width: 1440, height: 900 },
];

const copy = {
  'pt-BR': {
    heading: 'Criar issue',
    title: 'Título',
    created: 'Criação confirmada',
    readOnly: 'Projeto somente leitura para este acesso',
  },
  en: {
    heading: 'Create issue',
    title: 'Title',
    created: 'Issue created',
    readOnly: 'You have read-only access to this project',
  },
} as const;

type Access = 'member' | 'read-only';

async function mockApi(
  page: Page,
  locale: 'pt-BR' | 'en',
  access: Access,
): Promise<string[]> {
  const created: string[] = [];
  await page.route('**/api/v1/**', async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (path === '/api/v1/setup/status') {
      await route.fulfill({
        json: { setup_required: false, login: 'puxiri', locale },
      });
      return;
    }
    if (path === '/api/v1/auth/session') {
      await route.fulfill({
        json: {
          user_id: actorId,
          session_id: actorId,
          csrf_token: 'A'.repeat(43),
        },
      });
      return;
    }
    if (path === `/api/v1/projects/${projectId}/capabilities`) {
      await route.fulfill({
        json: {
          project_id: projectId,
          can_create_issues: access === 'member',
          can_update_issue_fields: false,
          can_replace_issue_text: false,
          can_move_issues: false,
        },
      });
      return;
    }
    if (path === `/api/v1/projects/${projectId}/issue-types`) {
      await route.fulfill({
        json: {
          data: [{ id: issueTypeId, project_id: projectId, name: 'Tarefa' }],
          has_more: false,
        },
      });
      return;
    }
    if (path === `/api/v1/projects/${projectId}/fields`) {
      await route.fulfill({ json: { fields: [], manage: false, edit: false } });
      return;
    }
    if (
      path === `/api/v1/projects/${projectId}/issues` &&
      request.method() === 'POST'
    ) {
      created.push(request.postDataJSON().title);
      await route.fulfill({
        status: 201,
        headers: {
          location: `/api/v1/projects/${projectId}/issues/7`,
          'idempotency-replayed': 'false',
        },
        json: {
          id: createdId,
          project_id: projectId,
          issue_number: '7',
          issue_key: 'DEV-7',
          created_version: '1',
        },
      });
      return;
    }
    await route.fulfill({ status: 404, json: { code: 'not_found' } });
  });
  return created;
}

/** The first thing after the page header sits right below it. */
async function expectNoGapBelowHeader(page: Page): Promise<void> {
  const header = await page.locator('main > header').boundingBox();
  const next = await page.locator('main > header + *').boundingBox();
  expect(header).not.toBeNull();
  expect(next).not.toBeNull();
  const gap = next!.y - (header!.y + header!.height);
  expect(gap).toBeGreaterThanOrEqual(0);
  expect(gap).toBeLessThan(40);
}

async function expectNoDevelopmentNotice(page: Page): Promise<void> {
  await expect(page.getByRole('main')).not.toContainText(
    /desenvolvimento|development/i,
  );
}

for (const locale of ['pt-BR', 'en'] as const) {
  const text = copy[locale];

  test(`members create an issue without a development notice (${locale})`, async ({
    page,
  }) => {
    const created = await mockApi(page, locale, 'member');
    await page.goto(`/projects/${projectId}/issues/new`);
    const title = page.getByLabel(text.title, { exact: false });
    await expect(title).toBeVisible();
    await expect(
      page.getByRole('heading', { level: 1, name: text.heading }),
    ).toBeVisible();
    await expectNoDevelopmentNotice(page);
    for (const viewport of viewports) {
      await page.setViewportSize(viewport);
      await expectNoGapBelowHeader(page);
    }

    await title.fill('First issue');
    await page.getByRole('button', { name: text.heading }).click();
    await expect(
      page.getByRole('heading', { name: text.created }),
    ).toBeVisible();
    await expect(page.getByRole('status')).toHaveText('DEV-7');
    expect(created).toEqual(['First issue']);
    await expectNoDevelopmentNotice(page);
  });

  // Viewers and archived projects both get can_create_issues: false.
  test(`people who cannot create issues see why (${locale})`, async ({
    page,
  }) => {
    await mockApi(page, locale, 'read-only');
    await page.goto(`/projects/${projectId}/issues/new`);
    await expect(
      page.getByRole('heading', { level: 2, name: text.readOnly }),
    ).toBeVisible();
    await expect(page.getByLabel(text.title, { exact: false })).toHaveCount(0);
    await expectNoDevelopmentNotice(page);
    for (const viewport of viewports) {
      await page.setViewportSize(viewport);
      await expectNoGapBelowHeader(page);
    }
  });
}
