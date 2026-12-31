import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { join } from 'node:path';
import { expect } from '@playwright/test';

// The issues/search selector reads one member page of 100. The detail editor
// reads one roster page of 50. This journey must not continue either page.
function boundedMemberCatalog(url) {
  const pageSize = url.searchParams.get('page_size');
  return (
    url.pathname.endsWith('/members') &&
    url.searchParams.get('cursor') === null &&
    [...url.searchParams.keys()].length === 1 &&
    (pageSize === '100' || pageSize === '50')
  );
}

function boundedWorkCatalog(address) {
  const url = new URL(address);
  return (
    /\/(statuses|issue-types)\/[0-9a-f-]{36}$/.test(url.pathname) ||
    (url.pathname.endsWith('/statuses') &&
      url.searchParams.get('page_size') === '4' &&
      url.searchParams.get('include_archived') === 'false') ||
    (url.pathname.endsWith('/issue-types') &&
      url.searchParams.get('page_size') === '100' &&
      url.searchParams.get('include_archived') === 'false' &&
      url.searchParams.get('cursor') === null) ||
    (url.pathname.endsWith('/statuses') &&
      url.searchParams.get('page_size') === '100' &&
      url.searchParams.get('include_archived') === 'false' &&
      url.searchParams.get('cursor') === null) ||
    boundedMemberCatalog(url) ||
    /\/members\/[0-9a-f-]{36}$/.test(url.pathname)
  );
}

// Called only by the synthetic loopback HTTPS/SQLite fixture.
export async function readWork(context, origin, fixture, artifacts) {
  const page = await context.newPage();
  const errors = [];
  const metadataRequests = [];
  page.on('request', (request) => {
    const path = new URL(request.url()).pathname;
    if (
      path.includes('/statuses') ||
      path.includes('/issue-types') ||
      path.includes('/members')
    ) {
      metadataRequests.push(request.url());
    }
  });
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto(`${origin}/itens`);
  await expect(page.getByRole('status')).toContainText(
    'Nenhum item está atribuído a você.',
  );
  await page.screenshot({
    path: join(artifacts, `${fixture.kind}-items.png`),
    fullPage: true,
  });

  const guest = await context.browser().newContext({ ignoreHTTPSErrors: true });
  try {
    const guestPage = await guest.newPage();
    await guestPage.goto(`${origin}/itens`);
    await expect(guestPage.getByRole('status')).toHaveText(
      'Entre na sua conta para acessar seus itens.',
    );
    await expect(
      guestPage.getByRole('link', { name: 'Ir para a entrada' }),
    ).toHaveAttribute('href', '/');
  } finally {
    await guest.close();
  }

  await page.goto(`${origin}/convites`);
  const inviteEmail = fixture.applicant_email;
  await page.getByRole('button', { name: 'Consultar cadastros' }).click();
  const applicant = page
    .getByRole('region', { name: 'Cadastros aguardando aprovação' })
    .getByRole('listitem')
    .filter({ hasText: inviteEmail });
  await applicant.getByRole('button', { name: 'Usar no convite' }).click();
  await expect(page.getByLabel('Email', { exact: true })).toHaveValue(
    inviteEmail,
  );
  await page.getByLabel('Papel', { exact: true }).selectOption('guest');
  await page.getByLabel('Projeto 1', { exact: true }).fill(fixture.project_id);
  await page
    .getByLabel('Papel no projeto 1', { exact: true })
    .selectOption('member');
  await expect(
    page.getByRole('button', { name: 'Remover projeto 1' }),
  ).toBeDisabled();
  await page.getByRole('button', { name: 'Emitir convite' }).click();
  await expect(
    page.getByText('Token de uso único:', { exact: false }),
  ).toBeVisible();
  await page
    .getByRole('button', { name: 'Consultar convites recentes' })
    .click();
  const invite = page
    .getByRole('region', { name: 'Histórico de convites' })
    .getByRole('listitem')
    .filter({ hasText: inviteEmail });
  await expect(invite).toContainText('Pendente');
  await invite.getByRole('button', { name: 'Cancelar convite' }).click();
  await invite.getByRole('button', { name: 'Confirmar cancelamento' }).click();
  await expect(invite).toContainText('Cancelado');
  await page.reload();
  await page
    .getByRole('button', { name: 'Consultar convites recentes' })
    .click();
  await expect(invite).toContainText('Cancelado');
  const response = await page.goto(`${origin}/projects`);
  assert.equal(response.headers()['cache-control'], 'no-store');
  await expect(page.locator('[data-project-id]').first()).toBeVisible();
  await page.screenshot({
    path: join(artifacts, `${fixture.kind}-projects.png`),
    fullPage: true,
  });
  await page.locator('summary').filter({ hasText: 'Notificações' }).click();
  await page.getByRole('button', { name: /Comentário · READ-3/ }).click();
  await expect(page.locator('[data-issue-detail] h2')).toHaveText(
    'Synthetic work issue 3',
  );
  await page.goto(`${origin}/projects`);
  await page.locator('summary').filter({ hasText: 'Notificações' }).click();
  await expect(
    page.getByRole('button', { name: /^Lida · Comentário · READ-3/ }),
  ).toBeVisible();
  await page.getByText('Minhas preferências de email', { exact: true }).click();
  await expect(
    page.getByRole('checkbox', { name: 'Comentários', exact: true }),
  ).toBeDisabled();
  // The inbox is a popover over the page; Escape closes it.
  await page.keyboard.press('Escape');
  await expect(
    page.getByRole('button', { name: /^Lida · Comentário · READ-3/ }),
  ).toBeHidden();
  await expect(page.locator('[data-project-id]')).toHaveCount(1);
  await expect(
    page.getByText('Private outsider project', { exact: true }),
  ).toHaveCount(0);
  await page
    .getByRole('link', { name: 'Incluir projetos arquivados', exact: true })
    .click();
  await expect(page.locator('[data-project-id]')).toHaveCount(2);
  await page
    .locator(
      `[data-project-id="${fixture.project_id}"] a[href="/projects/${fixture.project_id}/issues"]`,
    )
    .click();
  await expect(page.locator('[data-issue-id]')).toHaveCount(20);
  await page.getByLabel('Critério de prazo').selectOption('missing');
  await page.getByLabel('Filtrar por responsável').selectOption('unassigned');
  await page.getByRole('button', { name: 'Buscar', exact: true }).click();
  await expect(
    page.getByRole('link', { name: 'Limpar busca e filtros' }),
  ).toBeVisible();
  assert.equal(new URL(page.url()).searchParams.get('due_date'), 'missing');
  assert.equal(
    new URL(page.url()).searchParams.get('assignee_user_id'),
    'unassigned',
  );
  await page.getByRole('link', { name: 'Limpar busca e filtros' }).click();
  await page
    .getByRole('navigation', { name: 'Visualizações do projeto' })
    .getByRole('link', { name: 'Board', exact: true })
    .click();
  await expect(page.locator('[data-board-column]')).toHaveCount(3);
  await page.locator('summary', { hasText: 'Configurar projeto' }).click();
  await page.getByText('Labels do projeto', { exact: true }).click();
  const labelName = `Revisão ${fixture.kind}`;
  await page.getByLabel('Nome da label').fill(labelName);
  await page.getByRole('button', { name: 'Criar label' }).click();
  const filter = page.getByRole('link', {
    name: `Filtrar quadro por ${labelName}`,
  });
  const href = await filter.getAttribute('href');
  await page.goto(`${origin}/projects/${fixture.project_id}/issues/1`);
  await page.getByText('Labels do projeto', { exact: true }).click();
  await page.getByRole('button', { name: `Aplicar ${labelName}` }).click();
  await expect(
    page.getByRole('button', { name: `Remover ${labelName}` }),
  ).toBeVisible();
  await page.goto(new URL(href, origin).href);
  await expect(page.locator('[data-board-card]')).toHaveCount(1);
  await expect(
    page.locator('[data-board-card] .badge').filter({ hasText: labelName }),
  ).toBeVisible();
  await page.locator('summary', { hasText: 'Configurar projeto' }).click();
  await page.getByText('Labels do projeto', { exact: true }).click();
  await page.getByRole('link', { name: 'Limpar filtro de label' }).click();
  await expect(page.locator('[data-board-card]')).toHaveCount(20);
  await expect(
    page.getByText('21 issues fora da lixeira', { exact: true }),
  ).toHaveCount(1);
  assert.equal(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= globalThis.innerWidth,
    ),
    true,
  );
  await page.screenshot({
    path: join(artifacts, `${fixture.kind}-board.png`),
    fullPage: true,
  });
  const sourceColumn = page.locator('[data-board-column]').filter({
    has: page.getByRole('heading', { name: 'A fazer', exact: true }),
  });
  const targetColumn = page.locator('[data-board-column]').filter({
    has: page.getByRole('heading', { name: 'Em progresso', exact: true }),
  });
  const targetStatusId = await targetColumn.getAttribute('data-board-column');
  const sourceStatusId = await sourceColumn.getAttribute('data-board-column');
  const movingCard = page
    .getByRole('link', {
      name: 'READ-1 Synthetic work issue 1',
      exact: true,
    })
    .locator('xpath=ancestor::li[@data-board-card]');
  const movingIssueId = await movingCard.getAttribute('data-board-card');
  assert.ok(targetStatusId);
  assert.ok(sourceStatusId);
  assert.ok(movingIssueId);
  const issueResponse = await page.request.get(
    `${origin}/api/v1/projects/${fixture.project_id}/issues/1`,
  );
  assert.equal(issueResponse.status(), 200);
  const issueState = await issueResponse.json();
  const moveEndpoint = `${origin}/api/v1/projects/${fixture.project_id}/issues/1/move`;
  const moveCommands = [];
  const replayHeaders = [];
  await page.route(moveEndpoint, async (route) => {
    moveCommands.push({
      key: route.request().headers()['idempotency-key'],
      body: route.request().postData(),
    });
    if (moveCommands.length === 1) {
      const committed = await route.fetch();
      assert.equal(committed.status(), 200);
      assert.equal(committed.headers()['idempotency-replayed'], 'false');
      await route.fulfill({ response: committed, body: '{' });
      return;
    }
    await route.continue();
  });
  page.on('response', (moveResponse) => {
    if (moveResponse.url() === moveEndpoint) {
      replayHeaders.push(moveResponse.headers()['idempotency-replayed']);
    }
  });
  await movingCard.locator('summary').filter({ hasText: 'Movimentar' }).focus();
  await page.keyboard.press('Enter');
  await page.keyboard.press('Tab');
  const destination = movingCard.getByLabel('Coluna de destino');
  await expect(destination).toBeFocused();
  await page.keyboard.press('Home');
  const options = await destination
    .locator('option')
    .evaluateAll((nodes) => nodes.map((node) => node.value));
  const targetIndex = options.indexOf(targetStatusId);
  assert.ok(targetIndex >= 0);
  for (let index = 0; index < targetIndex; index++) {
    await page.keyboard.press('ArrowDown');
  }
  await expect(destination).toHaveValue(targetStatusId);
  await page.keyboard.press('Tab');
  await expect(
    movingCard.getByRole('button', { name: 'Mover para o topo' }),
  ).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('alert')).toContainText(
    'Não foi possível confirmar o movimento',
  );
  await page
    .getByRole('button', { name: 'Repetir o mesmo comando com a mesma chave' })
    .click();
  await expect(
    page
      .getByRole('status')
      .filter({ hasText: 'Movimento de READ-1 confirmado.' }),
  ).toBeVisible();
  assert.equal(moveCommands.length, 2);
  assert.deepEqual(moveCommands[0], moveCommands[1]);
  assert.deepEqual(replayHeaders, ['false', 'true']);
  const submittedMove = JSON.parse(moveCommands[0].body);
  assert.deepEqual(submittedMove, {
    expected_version: issueState.version,
    target_status_id: targetStatusId,
  });
  await expect(sourceColumn.locator('[data-board-card]')).toHaveCount(20);
  await expect(targetColumn.locator('[data-board-card]')).toHaveCount(1);
  await expect(
    targetColumn.locator(`[data-board-card="${movingIssueId}"]`),
  ).toHaveCount(1);
  await expect(
    sourceColumn.locator(`[data-board-card="${movingIssueId}"]`),
  ).toHaveCount(0);
  const movedCard = targetColumn.locator(
    `[data-board-card="${movingIssueId}"]`,
  );
  const restoredIssueResponse = await page.request.get(
    `${origin}/api/v1/projects/${fixture.project_id}/issues/1`,
  );
  assert.equal(restoredIssueResponse.status(), 200);
  const movedIssueState = await restoredIssueResponse.json();
  const restoreNeighborId = await sourceColumn
    .locator('[data-board-card]')
    .first()
    .getAttribute('data-board-card');
  assert.ok(restoreNeighborId);
  await movedCard.locator('summary').filter({ hasText: 'Movimentar' }).click();
  await movedCard.getByLabel('Coluna de destino').selectOption(sourceStatusId);
  const commandCountBeforeRestore = moveCommands.length;
  await movedCard.getByRole('button', { name: 'Mover para o topo' }).click();
  await expect(sourceColumn.locator('[data-board-card]')).toHaveCount(20);
  await expect(sourceColumn.getByText('21 issues fora da lixeira')).toHaveCount(
    1,
  );
  await expect(targetColumn.locator('[data-board-card]')).toHaveCount(0);
  assert.equal(moveCommands.length, commandCountBeforeRestore + 1);
  assert.deepEqual(replayHeaders, ['false', 'true', 'false']);
  assert.notEqual(moveCommands[0].key, moveCommands[2].key);
  assert.deepEqual(JSON.parse(moveCommands[commandCountBeforeRestore].body), {
    expected_version: movedIssueState.version,
    target_status_id: sourceStatusId,
    next_issue_id: restoreNeighborId,
  });
  await page
    .getByRole('link', { name: 'Continuar nesta coluna', exact: true })
    .click();
  await expect(page.locator('[data-board-column]')).toHaveCount(1);
  await expect(page.locator('[data-board-card]')).toHaveCount(1);
  await expect(
    page.getByRole('link', {
      name: 'READ-22 Synthetic work issue 22',
      exact: true,
    }),
  ).toBeVisible();
  await page.goto(`${origin}/projects/${fixture.project_id}/issues`);
  await expect(page.locator('[data-issue-id]')).toHaveCount(20);
  await page.screenshot({
    path: join(artifacts, `${fixture.kind}-list.png`),
    fullPage: true,
  });
  await expect(
    page.getByText('Synthetic work issue 2', { exact: true }),
  ).toHaveCount(0);
  await page
    .getByRole('link', { name: 'Próxima página de issues', exact: true })
    .click();
  await expect(page.locator('[data-issue-id]')).toHaveCount(2);
  await page
    .getByRole('link', { name: 'READ-23 Synthetic work issue 23', exact: true })
    .focus();
  await page.keyboard.press('Enter');
  await expect(page.locator('[data-issue-detail]')).toHaveCount(1);
  await expect(
    page.getByRole('heading', { name: 'Synthetic work issue 23', exact: true }),
  ).toBeVisible();
  await expect(
    page
      .locator('.prop-value')
      .filter({ hasText: /^Referenced status beyond page100$/ }),
  ).toHaveCount(1);
  await expect(
    page
      .locator('.prop-value')
      .filter({ hasText: /^Referenced type beyond page100$/ }),
  ).toHaveCount(1);
  await expect(page.locator('pre')).toContainText('<script>throw new Error');
  await expect(page.locator('pre')).toContainText(
    'https://forbidden.example.test/private.png',
  );
  await expect(page.locator('[data-private-work] img')).toHaveCount(0);
  await expect(page.locator('.journal li')).toHaveCount(4);
  for (const label of [
    'Issue criada',
    'Título alterado',
    'Descrição alterada',
    'Título e descrição alterados',
  ]) {
    await expect(
      page.locator('.journal').getByText(label, { exact: true }),
    ).toBeVisible();
  }
  assert.equal(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= globalThis.innerWidth,
    ),
    true,
  );
  await page.screenshot({
    path: join(artifacts, `${fixture.kind}-detail.png`),
    fullPage: true,
  });
  await page
    .getByRole('link', { name: 'Voltar à lista de issues', exact: true })
    .click();
  assert.ok(page.url().endsWith('/issues?cursor=21'));
  await expect(page.locator('[data-issue-id]')).toHaveCount(2);
  await page.goto(`${origin}/projects/${fixture.project_id}/issues/2`);
  await expect(
    page.getByRole('status').filter({ hasText: 'Na lixeira' }),
  ).toBeVisible();
  await page.goto(`${origin}/projects/${fixture.private_project_id}/issues`);
  await expect(
    page.getByRole('heading', { name: 'Conteúdo indisponível', exact: true }),
  ).toBeVisible();
  await expect(page.locator('[data-private-work]')).toHaveCount(0);
  await page.goto(`${origin}/projects/${fixture.project_id}/issues/999`);
  await expect(
    page.getByRole('heading', { name: 'Conteúdo indisponível', exact: true }),
  ).toBeVisible();
  await page.goto(`${origin}/projects/${fixture.project_id}/issues/23`);
  await expect(page.locator('[data-issue-detail]')).toHaveCount(1);
  await page.getByRole('link', { name: 'Ver board', exact: true }).click();
  await expect(page.locator('[data-board-column]')).toHaveCount(3);
  const remaining = await page.evaluate(() => {
    globalThis.dispatchEvent(
      new globalThis.PageTransitionEvent('pagehide', { persisted: true }),
    );
    return document.querySelectorAll('[data-private-work]').length;
  });
  assert.equal(remaining, 0);
  const current = await context.request.get(`${origin}/api/v1/auth/session`);
  assert.equal(current.status(), 200);
  const session = await current.json();
  const invitation = await context.request.post(
    `${origin}/api/v1/invitations`,
    {
      headers: { origin, 'x-csrf-token': session.csrf_token },
      data: {
        email: `register-${randomUUID()}@example.test`,
        role: 'guest',
        projects: [{ project_id: fixture.project_id, role: 'viewer' }],
      },
    },
  );
  assert.equal(invitation.status(), 201);
  const registrationToken = (await invitation.json()).token;
  const revoked = await context.request.delete(
    `${origin}/api/v1/auth/session`,
    { headers: { origin, 'x-csrf-token': session.csrf_token } },
  );
  assert.equal(revoked.status(), 204);
  await page.evaluate(() =>
    globalThis.dispatchEvent(
      new globalThis.PageTransitionEvent('pageshow', { persisted: true }),
    ),
  );
  await expect(
    page.getByRole('heading', {
      name: 'Sessão encerrada ou expirada',
      exact: true,
    }),
  ).toBeVisible();
  await expect(page.locator('[data-private-work]')).toHaveCount(0);
  assert.equal(
    await page.evaluate(
      () => globalThis.localStorage.length + globalThis.sessionStorage.length,
    ),
    0,
  );
  assert.deepEqual(errors, []);
  await page.goto(origin);
  await page.getByRole('button', { name: 'Tenho um convite' }).click();
  await page.getByLabel('Token do convite').fill(registrationToken);
  await page.getByLabel('Seu nome').fill('Pessoa convidada');
  await page
    .getByLabel('Senha', { exact: true })
    .fill('fixture-invite-passphrase');
  await page.getByRole('button', { name: 'Criar conta', exact: true }).click();
  await page.waitForURL('**/itens');
  assert.equal(
    (await context.request.get(`${origin}/api/v1/auth/session`)).status(),
    200,
  );
  if (fixture.reset_token) {
    await context.clearCookies();
    await page.goto(origin);
    await page
      .getByRole('button', { name: 'Solicitar cadastro', exact: true })
      .click();
    await page
      .getByLabel('E-mail', { exact: true })
      .fill('browser-signup@example.test');
    const signupPath = '**/api/v1/auth/puxiri/signup/request';
    await page.route(
      signupPath,
      (route) =>
        route.fulfill({
          status: 403,
          contentType: 'application/json',
          body: JSON.stringify({ code: 'permission_denied' }),
        }),
      { times: 1 },
    );
    await page
      .getByRole('button', { name: 'Enviar token de cadastro' })
      .click();
    await expect(page.getByRole('alert')).toContainText(
      'Não foi possível concluir o acesso.',
    );
    await page.route(
      signupPath,
      (route) =>
        route.fulfill({
          status: 409,
          contentType: 'application/json',
          body: JSON.stringify({ code: 'captcha_changed' }),
        }),
      { times: 1 },
    );
    await page
      .getByRole('button', { name: 'Enviar token de cadastro' })
      .click();
    await expect(page.getByRole('alert')).toContainText(
      'Recarregue a página antes de solicitar outro token.',
    );
    await page.reload();
    await page
      .getByRole('button', { name: 'Solicitar cadastro', exact: true })
      .click();
    await page
      .getByLabel('E-mail', { exact: true })
      .fill('browser-signup@example.test');
    await page
      .getByRole('button', { name: 'Enviar token de cadastro' })
      .click();
    await page
      .getByLabel('Token de cadastro', { exact: true })
      .fill(fixture.signup_token);
    await page.getByLabel('Seu nome').fill('Pessoa aguardando');
    await page
      .getByLabel('Senha', { exact: true })
      .fill('browser-signup-passphrase');
    await page.getByRole('button', { name: 'Concluir cadastro' }).click();
    await expect(
      page
        .getByRole('status')
        .filter({ hasText: 'Cadastro aguardando aprovação' }),
    ).toBeVisible();
    assert.equal(
      (await context.request.get(`${origin}/api/v1/auth/session`)).status(),
      401,
    );
    const verify = page.getByRole('button', {
      name: 'Tenho um token de confirmação de e-mail',
    });
    await page
      .getByLabel('E-mail', { exact: true })
      .fill('browser-signup@example.test');
    await page
      .getByLabel('Senha', { exact: true })
      .fill('browser-signup-passphrase');
    await page.getByRole('button', { name: 'Entrar', exact: true }).click();
    await expect(page.getByRole('alert')).toBeVisible();
    assert.equal(
      (await context.request.get(`${origin}/api/v1/auth/session`)).status(),
      401,
    );

    await context.addCookies([
      {
        name: '__Host-puxiri_session',
        value: fixture.approval_session,
        url: origin,
        secure: true,
        httpOnly: true,
        sameSite: 'Lax',
      },
    ]);
    await page.goto(`${origin}/convites`);
    await page.getByRole('button', { name: 'Consultar cadastros' }).click();
    await page
      .getByRole('listitem')
      .filter({ hasText: 'browser-signup@example.test' })
      .getByRole('button', { name: 'Usar no convite' })
      .click();
    await page.getByLabel('Papel', { exact: true }).selectOption('guest');
    await page
      .getByLabel('Projeto 1', { exact: true })
      .fill(fixture.project_id);
    await page.getByRole('button', { name: 'Emitir convite' }).click();
    const approvalToken = await page
      .getByText('Token de uso único:', { exact: false })
      .locator('code')
      .innerText();

    await context.clearCookies();
    await page.goto(origin);
    await page
      .getByLabel('E-mail', { exact: true })
      .fill('browser-signup@example.test');
    await page
      .getByLabel('Senha', { exact: true })
      .fill('browser-signup-passphrase');
    await page
      .getByText('Já tenho conta e recebi um convite', { exact: true })
      .click();
    await page
      .getByLabel('Token para entrar na organização')
      .fill(approvalToken);
    for (const [code, expected] of [
      ['setup_unavailable', 'Não foi possível concluir o acesso.'],
      ['authenticator_required', 'ative o autenticador no servidor'],
    ]) {
      await page.route(
        '**/api/v1/auth/puxiri/login',
        (route) =>
          route.fulfill({
            status: 409,
            contentType: 'application/json',
            body: JSON.stringify({ code }),
          }),
        { times: 1 },
      );
      await page.getByRole('button', { name: 'Entrar', exact: true }).click();
      await expect(page.getByRole('alert')).toContainText(expected);
    }
    await page.getByRole('button', { name: 'Entrar', exact: true }).click();
    await page.waitForURL('**/itens');
    await page.goto(`${origin}/projects`);
    await expect(page.locator('[data-project-id]')).toHaveCount(1);
    await expect(page.locator('[data-project-id]')).toHaveAttribute(
      'data-project-id',
      fixture.project_id,
    );
    await context.clearCookies();
    await page.goto(origin);
    await verify.click();
    await page
      .getByLabel('Token de confirmação de e-mail', { exact: true })
      .fill(fixture.email_verification);
    await page
      .getByRole('button', { name: 'Confirmar e-mail', exact: true })
      .click();
    await expect(
      page.getByRole('status').filter({ hasText: 'E-mail confirmado.' }),
    ).toBeVisible();
    assert.equal(
      (await context.request.get(`${origin}/api/v1/auth/session`)).status(),
      401,
    );
    await verify.click();
    await page
      .getByLabel('Token de confirmação de e-mail', { exact: true })
      .fill(fixture.email_verification);
    await page
      .getByRole('button', { name: 'Confirmar e-mail', exact: true })
      .click();
    await expect(
      page
        .getByRole('alert')
        .filter({ hasText: 'Esses dados não foram aceitos.' }),
    ).toBeVisible();
    await page.getByRole('button', { name: 'Voltar ao login' }).click();
    // Exercise the widget lifecycle without contacting an external provider.
    await page.route(
      '**/api/v1/setup/status',
      async (route) => {
        const response = await route.fetch();
        await route.fulfill({
          response,
          json: {
            ...(await response.json()),
            recovery_captcha: {
              provider: 'turnstile',
              sitekey: 'fixture-public',
              language: 'pt-BR',
            },
          },
        });
      },
      { times: 1 },
    );
    await page.addInitScript(() => {
      globalThis.turnstile = {
        render(node, options) {
          for (const [label, callback] of [
            [
              `Resolver ${options.action} ${options.language}`,
              () => options.callback('fixture-response'),
            ],
            ['Expirar desafio', options['expired-callback']],
          ]) {
            const button = document.createElement('button');
            button.type = 'button';
            button.textContent = label;
            button.onclick = callback;
            node.append(button);
          }
          return 0;
        },
        remove() {},
      };
    });
    await page.reload();
    await page.getByRole('button', { name: 'Esqueci minha senha' }).click();
    await page.getByLabel('E-mail', { exact: true }).fill(fixture.reset_email);
    const submitReset = page.getByRole('button', { name: 'Solicitar token' });
    const solve = page.getByRole('button', {
      name: 'Resolver password_reset pt-BR',
    });
    await expect(submitReset).toBeDisabled();
    await solve.click();
    await expect(submitReset).toBeEnabled();
    await page.getByRole('button', { name: 'Expirar desafio' }).click();
    await expect(submitReset).toBeDisabled();
    await solve.click();
    const resetRequest = page.waitForRequest(
      (request) =>
        new URL(request.url()).pathname === '/api/v1/auth/puxiri/reset/request',
    );
    await page.getByRole('button', { name: 'Solicitar token' }).click();
    assert.equal(
      (await resetRequest).postDataJSON().captcha_response,
      'fixture-response',
    );
    await expect(
      page.getByRole('status').filter({ hasText: 'enviaremos um token' }),
    ).toBeVisible();
    await page.getByRole('button', { name: 'Voltar ao login' }).click();
    await page
      .getByRole('button', { name: 'Tenho um token de recuperação' })
      .click();
    await page.getByLabel('Token de recuperação').fill(fixture.reset_token);
    await page
      .getByLabel('Senha', { exact: true })
      .fill('fixture-replaced-passphrase');
    await page
      .getByRole('button', { name: 'Redefinir senha', exact: true })
      .click();
    await expect(
      page.getByRole('status').filter({ hasText: 'Senha redefinida.' }),
    ).toBeVisible();
    assert.equal(
      (await context.request.get(`${origin}/api/v1/auth/session`)).status(),
      401,
    );
    await page.getByLabel('E-mail', { exact: true }).fill(fixture.reset_email);
    await page
      .getByText('Já tenho conta e recebi um convite', { exact: true })
      .click();
    await page
      .getByLabel('Token para entrar na organização')
      .fill(fixture.existing_invite);
    await page
      .getByLabel('Senha', { exact: true })
      .fill('fixture-replaced-passphrase');
    await page.getByRole('button', { name: 'Entrar', exact: true }).click();
    await page.waitForURL('**/itens');
  }
  assert.ok(metadataRequests.length > 0);
  const unexpectedMetadata = [];
  for (const address of metadataRequests) {
    if (!boundedWorkCatalog(address)) {
      unexpectedMetadata.push(address);
    }
  }
  assert.deepEqual(unexpectedMetadata, []);
  assert.ok(
    metadataRequests.some((address) => {
      const url = new URL(address);
      return (
        url.pathname.endsWith('/issue-types') &&
        url.searchParams.get('page_size') === '100' &&
        url.searchParams.get('include_archived') === 'false' &&
        url.searchParams.get('cursor') === null
      );
    }),
  );
  assert.ok(
    metadataRequests.some((address) => {
      const url = new URL(address);
      return (
        url.pathname.endsWith('/statuses') &&
        url.searchParams.get('page_size') === '100' &&
        url.searchParams.get('include_archived') === 'false' &&
        url.searchParams.get('cursor') === null
      );
    }),
  );
  assert.ok(
    metadataRequests.some((address) => {
      const url = new URL(address);
      return (
        url.pathname.endsWith('/members') &&
        url.searchParams.get('page_size') === '100' &&
        url.searchParams.get('cursor') === null
      );
    }),
  );
  await page.close();
}
