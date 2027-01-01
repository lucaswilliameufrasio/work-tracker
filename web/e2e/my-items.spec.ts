import { expect, test, type Page, type Route } from '@playwright/test';

const projectId = '019a0000-0000-7000-8000-000000000001';
const statusId = '019a0000-0000-7000-8000-000000000002';
const issueTypeId = '019a0000-0000-7000-8000-000000000003';
const actorId = '019a0000-0000-7000-8000-000000000004';
const now = '2026-10-24T10:00:00.000000000Z';
// Today in the organization timezone, as /me/issues reports it.
const today = '2026-10-24';

function issueId(number: number): string {
  return `019a0000-0000-7000-8000-${String(number).padStart(12, '0')}`;
}

function issue(number: number): Record<string, unknown> {
  return {
    id: issueId(number),
    project_id: projectId,
    issue_number: String(number),
    issue_key: `DEV-${number}`,
    issue_type_id: issueTypeId,
    status_id: statusId,
    title: `Assigned item ${number}`,
    assignee_user_id: actorId,
    creator_user_id: actorId,
    priority: 'medium',
    is_overdue: false,
    version: '1',
    created_at: now,
    updated_at: now,
  };
}

function boundary(number: number): string {
  return btoa(`${number}/${issueId(number)}`)
    .replaceAll('+', '-')
    .replaceAll('/', '_')
    .replaceAll('=', '');
}

const firstPage = {
  data: Array.from({ length: 50 }, (_, index) => issue(index + 1)),
  has_more: true,
  next_cursor: boundary(50),
  today,
};

function apiError(code: string): Record<string, unknown> {
  return {
    code,
    message: 'Request failed',
    request_id: '019a0000-0000-7000-8000-000000000999',
    field_errors: {},
    retryable: false,
  };
}

// The second page repeats item 50 to prove the screen does not show it twice.
const lastPage = { data: [issue(50), issue(51)], has_more: false, today };

async function mockApi(
  page: Page,
  myIssues: (route: Route, cursor: string | null) => Promise<void>,
  organizationLocale?: 'pt-BR' | 'en',
): Promise<string[]> {
  const requests: string[] = [];
  await page.route('**/api/v1/**', async (route) => {
    const url = new URL(route.request().url());
    if (
      url.pathname === '/api/v1/setup/status' &&
      organizationLocale !== undefined
    ) {
      await route.fulfill({
        json: {
          setup_required: false,
          login: 'puxiri',
          locale: organizationLocale,
        },
      });
      return;
    }
    if (url.pathname === '/api/v1/me/issues') {
      expect(url.searchParams.get('page_size')).toBe('50');
      const cursor = url.searchParams.get('cursor');
      requests.push(cursor ?? '');
      await myIssues(route, cursor);
      return;
    }
    if (url.pathname === '/api/v1/auth/session') {
      await route.fulfill({
        json: {
          user_id: actorId,
          session_id: actorId,
          csrf_token: 'A'.repeat(43),
        },
      });
      return;
    }
    await route.fulfill({ status: 404, json: { code: 'not_found' } });
  });
  return requests;
}

function itemLinks(page: Page) {
  return page.locator('main ul > li > a');
}

test('loads the next page at the end of the list without repeating items', async ({
  page,
}) => {
  const requests = await mockApi(page, async (route, cursor) => {
    if (cursor === null) {
      await route.fulfill({ json: firstPage });
      return;
    }
    expect(cursor).toBe(boundary(50));
    await route.fulfill({ json: lastPage });
  });

  await page.goto('/itens');
  await expect(itemLinks(page)).toHaveCount(50);
  const loadMore = page.getByRole('button', { name: 'Carregar mais itens' });
  await loadMore.focus();
  await page.keyboard.press('Enter');

  await expect(itemLinks(page)).toHaveCount(51);
  await expect(itemLinks(page)).toHaveText(
    Array.from({ length: 51 }, (_, index) => `DEV-${index + 1}`),
  );
  await expect(page.getByRole('main').getByRole('status')).toHaveText(
    'Itens carregados: 1.',
  );
  await expect(loadMore).toHaveCount(0);
  // The button left the page, so focus moves to the first new item.
  await expect(page.getByRole('link', { name: 'DEV-51' })).toBeFocused();
  expect(requests).toEqual(['', boundary(50)]);
});

test('ignores a repeated click while the next page is loading', async ({
  page,
}) => {
  let release: () => void = () => undefined;
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  const requests = await mockApi(page, async (route, cursor) => {
    if (cursor === null) {
      await route.fulfill({ json: firstPage });
      return;
    }
    await held;
    await route.fulfill({ json: lastPage });
  });

  await page.goto('/itens');
  const loadMore = page.getByRole('button', { name: 'Carregar mais itens' });
  await loadMore.click();
  const loading = page.getByRole('button', { name: 'Carregando mais itens…' });
  await expect(loading).toHaveAttribute('aria-disabled', 'true');
  await expect(page.getByRole('main').getByRole('status')).toHaveText(
    'Carregando mais itens…',
  );
  // Playwright waits for aria-disabled buttons to become enabled; force the
  // click so it lands while the request is still in flight, as a person would.
  await loading.click({ force: true });
  await page.keyboard.press('Enter');
  await expect(loading).toBeFocused();
  expect(requests).toEqual(['', boundary(50)]);

  release();
  await expect(itemLinks(page)).toHaveCount(51);
  expect(requests).toEqual(['', boundary(50)]);
});

test('keeps the shown items when loading more fails and retries', async ({
  page,
}) => {
  let failures = 1;
  const requests = await mockApi(page, async (route, cursor) => {
    if (cursor === null) {
      await route.fulfill({ json: firstPage });
      return;
    }
    if (failures > 0) {
      failures -= 1;
      await route.fulfill({ status: 500, json: apiError('internal') });
      return;
    }
    await route.fulfill({ json: lastPage });
  });

  await page.goto('/itens');
  await page.getByRole('button', { name: 'Carregar mais itens' }).click();
  await expect(page.getByRole('main').getByRole('alert')).toHaveText(
    'Não foi possível carregar mais itens. Os itens já mostrados continuam aqui.',
  );
  await expect(itemLinks(page)).toHaveCount(50);

  const retry = page.getByRole('button', { name: 'Tentar de novo' });
  await expect(retry).toBeFocused();
  await retry.click();
  await expect(itemLinks(page)).toHaveCount(51);
  await expect(page.getByRole('link', { name: 'DEV-51' })).toBeVisible();
  await expect(page.getByRole('main').getByRole('alert')).toHaveCount(0);
  expect(requests).toEqual(['', boundary(50), boundary(50)]);
});

test('shows the sign-in message when the session expires while loading more', async ({
  page,
}) => {
  await mockApi(page, async (route, cursor) => {
    if (cursor === null) {
      await route.fulfill({ json: firstPage });
      return;
    }
    await route.fulfill({ status: 401, json: apiError('unauthenticated') });
  });

  await page.goto('/itens');
  await page.getByRole('button', { name: 'Carregar mais itens' }).click();
  await expect(
    page.getByText('Entre na sua conta para acessar seus itens.'),
  ).toBeVisible();
  await expect(
    page.getByRole('link', { name: 'Ir para a entrada' }),
  ).toBeVisible();
});

test('shows no load-more button on the last page', async ({ page }) => {
  const requests = await mockApi(page, async (route) => {
    await route.fulfill({
      json: { data: [issue(1), issue(2)], has_more: false, today },
    });
  });

  await page.goto('/itens');
  await expect(itemLinks(page)).toHaveCount(2);
  await expect(page.getByRole('button', { name: /Carregar mais/ })).toHaveCount(
    0,
  );
  expect(requests).toEqual(['']);
});

for (const { locale, intro, empty } of [
  {
    locale: 'pt-BR',
    intro:
      'Issues em aberto em que você é o responsável, nos projetos que ainda pode ler.',
    empty: 'Nada em aberto para você.',
  },
  {
    locale: 'en',
    intro: 'Open issues assigned to you in projects you can still access.',
    empty: 'Nothing open for you.',
  },
] as const) {
  test(`says nothing is open when the list is empty (${locale})`, async ({
    page,
  }) => {
    await mockApi(
      page,
      async (route) => {
        await route.fulfill({ json: { data: [], has_more: false, today } });
      },
      locale,
    );

    await page.goto('/itens');
    await expect(page.locator('main .intro')).toHaveText(intro);
    await expect(page.getByRole('status')).toHaveText(empty);
    await expect(itemLinks(page)).toHaveCount(0);
  });
}

test('keeps the load-more button in the list column on wide screens', async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await mockApi(page, async (route, cursor) => {
    if (cursor === null) {
      await route.fulfill({ json: firstPage });
      return;
    }
    await route.fulfill({ status: 500, json: apiError('internal') });
  });

  await page.goto('/itens');
  const list = page.getByRole('main').getByRole('list');
  const loadMore = page.getByRole('button', { name: 'Carregar mais itens' });
  await expect(loadMore).toBeVisible();
  const listX = (await list.boundingBox())?.x;
  expect(listX).toBeGreaterThan(0);
  expect((await loadMore.boundingBox())?.x).toBe(listX);

  await loadMore.click();
  const retry = page.getByRole('button', { name: 'Tentar de novo' });
  await expect(retry).toBeVisible();
  expect((await retry.boundingBox())?.x).toBe(listX);
  expect(
    (await page.getByRole('main').getByRole('alert').boundingBox())?.x,
  ).toBe(listX);
});

for (const viewport of [
  { width: 390, height: 844 },
  { width: 360, height: 640 },
  { width: 844, height: 390 },
  { width: 1440, height: 900 },
]) {
  test(`wraps a long title without spaces at ${viewport.width}x${viewport.height}`, async ({
    page,
  }) => {
    const longTitle = 'a'.repeat(240);
    const normalTitle = 'Corrigir login no Safari';
    await page.setViewportSize(viewport);
    await mockApi(page, async (route) => {
      await route.fulfill({
        json: {
          data: [
            {
              ...issue(1),
              title: longTitle,
              priority: 'urgent',
              due_date: '2026-10-20',
              is_overdue: true,
            },
            { ...issue(2), title: normalTitle, priority: 'high' },
          ],
          has_more: false,
          today,
        },
      });
    });

    await page.goto('/itens');
    const items = page.locator('main ul > li');
    await expect(items).toHaveCount(2);
    await page.waitForFunction(
      () => document.documentElement.scrollWidth <= window.innerWidth,
    );

    // The whole title is there, wrapped over several lines, not cut.
    const title = items.nth(0).locator('.title');
    await expect(title).toHaveText(longTitle);
    await expect(title).not.toHaveCSS('text-overflow', 'ellipsis');
    const lineHeight = await items
      .nth(1)
      .locator('.title')
      .evaluate((element) => element.getBoundingClientRect().height);
    const titleBox = await title.boundingBox();
    expect(titleBox).not.toBeNull();
    expect(titleBox!.height).toBeGreaterThan(lineHeight * 1.5);
    expect(
      await title.evaluate(
        (element) => element.scrollWidth <= element.clientWidth,
      ),
    ).toBe(true);

    // The key, priority and due date stay on screen beside or below it.
    for (const part of [
      items.nth(0).getByRole('link', { name: 'DEV-1' }),
      items.nth(0).locator('.chip'),
      items.nth(0).getByText('Prazo 20/10/2026 · Atrasada'),
      title,
    ]) {
      await expect(part).toBeInViewport();
      const box = await part.boundingBox();
      expect(box).not.toBeNull();
      expect(box!.x).toBeGreaterThanOrEqual(0);
      expect(box!.x + box!.width).toBeLessThanOrEqual(viewport.width);
    }
    await expect(items.nth(0).locator('.chip')).toHaveText('Urgente');

    // A normal title keeps its words whole and on one line.
    const normal = items.nth(1).locator('.title');
    await expect(normal).toHaveText(normalTitle);
    const rects = await normal.evaluate((element) => {
      const range = document.createRange();
      range.selectNodeContents(element);
      return new Set(
        [...range.getClientRects()].map((rect) => Math.round(rect.top)),
      ).size;
    });
    expect(rects).toBe(1);
  });
}

for (const viewport of [
  { width: 390, height: 844 },
  { width: 360, height: 640 },
]) {
  for (const count of [0, 2]) {
    test(`fills the screen height with ${count} items at ${viewport.width}x${viewport.height}`, async ({
      page,
    }) => {
      await page.setViewportSize(viewport);
      await mockApi(
        page,
        async (route) => {
          await route.fulfill({
            json: {
              data: Array.from({ length: count }, (_, index) =>
                issue(index + 1),
              ),
              has_more: false,
              today,
            },
          });
        },
        'pt-BR',
      );

      await page.goto('/itens');
      await expect(page.locator('.shell > .workspace')).toBeVisible();
      await expect(itemLinks(page)).toHaveCount(count);
      const workspaceBottom = () =>
        page
          .locator('#workspace')
          .evaluate((element) => element.getBoundingClientRect().bottom);
      const pageHeight = () =>
        page.evaluate(() => document.documentElement.scrollHeight);
      // The workspace reaches the bottom edge and nothing scrolls past it.
      expect(await workspaceBottom()).toBeGreaterThanOrEqual(viewport.height);
      expect(await pageHeight()).toBe(viewport.height);

      // With the menu open the workspace moves down and still reaches the end.
      const toggle = page.getByRole('button', { name: 'Menu' });
      await toggle.click();
      await expect(toggle).toHaveAttribute('aria-expanded', 'true');
      const navigationBottom = await page
        .locator('#primary-navigation')
        .evaluate((element) => element.getBoundingClientRect().bottom);
      const workspaceTop = await page
        .locator('#workspace')
        .evaluate((element) => element.getBoundingClientRect().top);
      expect(workspaceTop).toBeGreaterThanOrEqual(navigationBottom);
      expect(await workspaceBottom()).toBeGreaterThanOrEqual(viewport.height);
    });
  }

  test(`scrolls to the last of many items at ${viewport.width}x${viewport.height}`, async ({
    page,
  }) => {
    await page.setViewportSize(viewport);
    await mockApi(
      page,
      async (route) => {
        await route.fulfill({
          json: {
            data: firstPage.data.slice(0, 30),
            has_more: false,
            today,
          },
        });
      },
      'pt-BR',
    );

    await page.goto('/itens');
    await expect(page.locator('.shell > .workspace')).toBeVisible();
    await expect(itemLinks(page)).toHaveCount(30);
    const workspace = page.locator('#workspace');
    const { pageHeight, workspaceBottom, mainBottom } =
      await workspace.evaluate((element) => ({
        pageHeight: document.documentElement.scrollHeight,
        workspaceBottom:
          element.getBoundingClientRect().bottom + window.scrollY,
        mainBottom:
          element.querySelector('main')!.getBoundingClientRect().bottom +
          window.scrollY,
      }));
    // The workspace ends with the content and the page ends with it.
    expect(pageHeight).toBeGreaterThan(viewport.height);
    expect(workspaceBottom).toBe(mainBottom);
    expect(pageHeight).toBe(Math.round(workspaceBottom));
    const last = page.locator('main ul > li').last();
    await last.scrollIntoViewIfNeeded();
    await expect(last).toBeInViewport({ ratio: 1 });
  });
}

test('marks overdue items next to their due date', async ({ page }) => {
  await mockApi(page, async (route) => {
    await route.fulfill({
      json: {
        data: [
          { ...issue(1), due_date: '2026-10-20', is_overdue: true },
          { ...issue(2), due_date: '2026-11-20', is_overdue: false },
          { ...issue(3), is_overdue: false },
        ],
        has_more: false,
        today,
      },
    });
  });

  await page.goto('/itens');
  const items = page.locator('main ul > li');
  await expect(items).toHaveCount(3);

  const overdue = items.nth(0).getByText('Prazo 20/10/2026 · Atrasada');
  await expect(overdue).toHaveClass(/overdue/);
  const danger = await page.evaluate(() => {
    const probe = document.createElement('span');
    probe.style.color = 'var(--danger)';
    document.body.append(probe);
    const color = getComputedStyle(probe).color;
    probe.remove();
    return color;
  });
  await expect(overdue).toHaveCSS('color', danger);

  const onTime = items.nth(1).getByText('Prazo 20/11/2026');
  await expect(onTime).toBeVisible();
  await expect(onTime).not.toHaveClass(/overdue/);
  await expect(items.nth(1)).not.toContainText('Atrasada');

  await expect(items.nth(2)).not.toContainText('Prazo');
  await expect(items.nth(2)).not.toContainText('Atrasada');
});

function dueTodaySection(page: Page) {
  return page.getByRole('region', { name: /^Vence hoje/ });
}

// The normal list sits directly in <main>; the group's list is in a section.
function otherLinks(page: Page) {
  return page.locator('main > ul > li > a');
}

test('groups items due today above the rest of the list', async ({ page }) => {
  await mockApi(page, async (route) => {
    await route.fulfill({
      json: {
        data: [
          { ...issue(1), due_date: '2026-10-24' },
          { ...issue(2), due_date: '2026-10-25' },
          issue(3),
        ],
        has_more: false,
        today,
      },
    });
  });

  await page.goto('/itens');
  const section = dueTodaySection(page);
  await expect(
    section.getByRole('heading', { name: 'Vence hoje (1)' }),
  ).toBeVisible();
  await expect(section.locator('li > a')).toHaveText(['DEV-1']);
  await expect(otherLinks(page)).toHaveText(['DEV-2', 'DEV-3']);

  // The group must visibly end: a thin rule and clearly more space than
  // between its own items, so the normal list does not read as part of it.
  await expect(section).not.toHaveCSS('border-bottom-width', '0px');
  const itemGap = Number.parseFloat(
    await section
      .locator('ul')
      .evaluate((list) => getComputedStyle(list).rowGap),
  );
  const lastToday = await section.locator('li').last().boundingBox();
  const firstOther = await page.locator('main > ul > li').first().boundingBox();
  expect(lastToday).not.toBeNull();
  expect(firstOther).not.toBeNull();
  const separation = firstOther!.y - (lastToday!.y + lastToday!.height);
  expect(separation).toBeGreaterThanOrEqual(itemGap + 24);
});

test('counts every item due today and shows the group first', async ({
  page,
}) => {
  await mockApi(page, async (route) => {
    await route.fulfill({
      json: {
        data: [
          { ...issue(1), due_date: '2026-10-24' },
          { ...issue(2), due_date: '2026-10-24' },
          { ...issue(3), due_date: '2026-11-02' },
        ],
        has_more: false,
        today,
      },
    });
  });

  await page.goto('/itens');
  await expect(
    page.getByRole('heading', { name: 'Vence hoje (2)' }),
  ).toBeVisible();
  await expect(dueTodaySection(page).locator('li > a')).toHaveText([
    'DEV-1',
    'DEV-2',
  ]);
  // Document order: the group comes before the normal list.
  await expect(itemLinks(page)).toHaveText(['DEV-1', 'DEV-2', 'DEV-3']);
});

test('shows no due-today group when nothing is due today', async ({ page }) => {
  await mockApi(page, async (route) => {
    await route.fulfill({
      json: {
        data: [{ ...issue(1), due_date: '2026-10-25' }, issue(2)],
        has_more: false,
        today,
      },
    });
  });

  await page.goto('/itens');
  await expect(itemLinks(page)).toHaveCount(2);
  await expect(page.getByRole('heading', { name: /Vence hoje/ })).toHaveCount(
    0,
  );
});

test('uses the organization day, not the browser or UTC day', async ({
  page,
}) => {
  // Already the 25th in UTC, still the 24th in the organization timezone.
  await page.clock.setFixedTime(new Date('2026-10-25T01:30:00Z'));
  await mockApi(page, async (route) => {
    await route.fulfill({
      json: {
        data: [
          { ...issue(1), due_date: '2026-10-24' },
          { ...issue(2), due_date: '2026-10-25' },
        ],
        has_more: false,
        today: '2026-10-24',
      },
    });
  });

  await page.goto('/itens');
  await expect(
    page.getByRole('heading', { name: 'Vence hoje (1)' }),
  ).toBeVisible();
  await expect(dueTodaySection(page).locator('li > a')).toHaveText(['DEV-1']);
  await expect(otherLinks(page)).toHaveText(['DEV-2']);
});

test('adds items due today from a later page to the group', async ({
  page,
}) => {
  await mockApi(page, async (route, cursor) => {
    if (cursor === null) {
      await route.fulfill({ json: firstPage });
      return;
    }
    await route.fulfill({
      json: {
        data: [{ ...issue(51), due_date: '2026-10-24' }],
        has_more: false,
        today,
      },
    });
  });

  await page.goto('/itens');
  await expect(itemLinks(page)).toHaveCount(50);
  await expect(page.getByRole('heading', { name: /Vence hoje/ })).toHaveCount(
    0,
  );
  await page.getByRole('button', { name: 'Carregar mais itens' }).click();

  await expect(
    page.getByRole('heading', { name: 'Vence hoje (1)' }),
  ).toBeVisible();
  await expect(dueTodaySection(page).locator('li > a')).toHaveText(['DEV-51']);
  await expect(otherLinks(page)).toHaveCount(50);
  await expect(page.getByRole('link', { name: 'DEV-51' })).toBeFocused();
});

function cssColor(page: Page, value: string): Promise<string> {
  return page.evaluate((color) => {
    const probe = document.createElement('span');
    probe.style.color = color;
    document.body.append(probe);
    const computed = getComputedStyle(probe).color;
    probe.remove();
    return computed;
  }, value);
}

test('shows each item priority with the project list mark', async ({
  page,
}) => {
  await mockApi(page, async (route) => {
    await route.fulfill({
      json: {
        data: [
          { ...issue(1), priority: 'urgent' },
          { ...issue(2), priority: 'high' },
          { ...issue(3), priority: 'medium' },
          { ...issue(4), priority: 'low' },
          { ...issue(5), priority: 'none' },
        ],
        has_more: false,
        today,
      },
    });
  });

  await page.goto('/itens');
  const items = page.locator('main ul > li');
  await expect(items).toHaveCount(5);

  const urgent = items.nth(0).locator('.chip[data-priority]');
  await expect(urgent).toHaveText('Urgente');
  await expect(urgent).toHaveAttribute('data-priority', 'urgent');
  await expect(urgent).toHaveCSS(
    'color',
    await cssColor(page, 'var(--danger)'),
  );
  await expect(urgent).not.toHaveCSS(
    'border-top-color',
    await cssColor(page, 'var(--border)'),
  );

  const high = items.nth(1).locator('.chip[data-priority]');
  await expect(high).toHaveText('Alta');
  await expect(high).toHaveCSS('color', await cssColor(page, 'var(--text)'));
  const muted = await cssColor(page, 'var(--muted)');
  await expect(items.nth(2).locator('.chip[data-priority]')).toHaveText(
    'Média',
  );
  await expect(items.nth(2).locator('.chip[data-priority]')).toHaveCSS(
    'color',
    muted,
  );
  await expect(items.nth(3).locator('.chip[data-priority]')).toHaveText(
    'Baixa',
  );

  // No priority: no mark at all, not an empty one.
  await expect(items.nth(4).locator('.chip')).toHaveCount(0);
  await expect(items.nth(4).locator('span')).toHaveText(['Assigned item 5']);

  // The mark is plain text inside the item, so assistive tech reads it.
  await expect(items.nth(0)).toMatchAriaSnapshot(`
    - listitem:
      - link "DEV-1"
      - text: Assigned item 1 Urgente
  `);
});

test('names the priority in the organization language', async ({ page }) => {
  await mockApi(
    page,
    async (route) => {
      await route.fulfill({
        json: {
          data: [
            { ...issue(1), priority: 'urgent' },
            { ...issue(2), priority: 'low' },
            { ...issue(3), priority: 'none' },
          ],
          has_more: false,
          today,
        },
      });
    },
    'en',
  );

  await page.goto('/itens');
  const items = page.locator('main ul > li');
  await expect(items).toHaveCount(3);
  await expect(items.nth(0).locator('.chip')).toHaveText('Urgent');
  await expect(items.nth(1).locator('.chip')).toHaveText('Low');
  await expect(items.nth(2).locator('.chip')).toHaveCount(0);
});

test('shows the priority in the due-today group and after loading more', async ({
  page,
}) => {
  await mockApi(page, async (route, cursor) => {
    if (cursor === null) {
      await route.fulfill({
        json: {
          ...firstPage,
          data: [
            { ...issue(1), due_date: today, priority: 'urgent' },
            ...firstPage.data.slice(1),
          ],
        },
      });
      return;
    }
    await route.fulfill({
      json: {
        data: [{ ...issue(51), priority: 'high' }],
        has_more: false,
        today,
      },
    });
  });

  await page.goto('/itens');
  await expect(
    dueTodaySection(page).locator('li .chip[data-priority="urgent"]'),
  ).toHaveText('Urgente');
  await page.getByRole('button', { name: 'Carregar mais itens' }).click();
  const loaded = page.locator('main > ul > li').last();
  await expect(loaded.locator('a')).toHaveText('DEV-51');
  await expect(loaded.locator('.chip[data-priority="high"]')).toHaveText(
    'Alta',
  );
});

test('shows the new priority after changing it and coming back', async ({
  page,
}) => {
  let priority = 'low';
  await mockApi(page, async (route) => {
    await route.fulfill({
      json: {
        data: [{ ...issue(1), priority }],
        has_more: false,
        today,
      },
    });
  });

  await page.goto('/itens');
  const chip = page.locator('main ul > li .chip');
  await expect(chip).toHaveText('Baixa');

  // The priority changes in the issue detail; leaving and opening /itens
  // again (menu links are full page loads) fetches the items anew.
  priority = 'urgent';
  await page.goto('/');
  await page.goto('/itens');
  await expect(chip).toHaveText('Urgente');
});
