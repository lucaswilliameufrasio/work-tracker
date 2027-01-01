import assert from 'node:assert/strict';
import { join } from 'node:path';
import { expect } from '@playwright/test';
import { editWork } from './issue-text-screen.integration.mjs';

export async function createWork(context, origin, fixture, artifacts) {
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  let posts = 0;
  let fault = 'none';
  let release;
  let entered;
  let waiting;
  const postKeys = [];
  await page.route(
    `**/api/v1/projects/${fixture.project_id}/issues`,
    async (route) => {
      if (route.request().method() !== 'POST') {
        return route.continue();
      }
      posts += 1;
      postKeys.push(route.request().headers()['idempotency-key']);
      if (fault === 'none') {
        return route.continue();
      }
      const mode = fault;
      fault = 'none';
      const response = await route.fetch();
      assert.equal(response.status(), 201);
      if (mode === 'hold') {
        entered?.();
        await waiting;
        try {
          await route.fulfill({ response });
        } catch {
          // The browser deliberately aborted on pagehide; backend already committed.
          assert.equal(mode, 'hold');
        }
      } else {
        await route.fulfill({ response, body: '{' });
      }
    },
  );
  const url = `${origin}/projects/${fixture.project_id}/issues/new`;
  const fieldName = `Esforço ${fixture.kind}`;
  await page.clock.install();
  await page.goto(`${origin}/projects/${fixture.project_id}/board`);
  await page.locator('summary', { hasText: 'Configurar projeto' }).click();
  await page.getByText('Status do projeto', { exact: true }).click();
  await page.getByLabel('Nome do status').fill('Em revisão');
  await page.getByRole('button', { name: 'Criar status' }).click();
  await expect(page.getByText('Status salvo.', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Editar status Em revisão' }).click();
  await expect(
    page.getByRole('heading', { name: 'Em revisão', exact: true }),
  ).toBeVisible();
  await expect(
    page.getByText('Issues fora da lixeira: 0. Na lixeira: 0.'),
  ).toBeVisible();
  await page.getByLabel('Arquivar status').check();
  await page.getByRole('button', { name: 'Salvar status' }).click();
  await expect(
    page.getByText('Em revisão (arquivado)', { exact: false }).first(),
  ).toBeVisible();
  await page.getByText('Campos customizados', { exact: true }).click();
  await page.getByLabel('Nome do campo').fill(fieldName);
  await page.getByLabel('Tipo do campo').selectOption('integer');
  await page.getByLabel('Mostrar no card').check();
  await page.getByRole('button', { name: 'Criar campo', exact: true }).click();
  await expect(page.getByText('Campo salvo.', { exact: true })).toBeVisible();
  await page.getByText('Tipos de issue', { exact: true }).click();
  await page.getByLabel('Nome do tipo', { exact: true }).fill('Incidente');
  await page.getByRole('button', { name: 'Criar tipo', exact: true }).click();
  await expect(page.getByText('Tipo salvo.', { exact: true })).toBeVisible();
  await page.goto(url);
  await expect(page.locator('[data-issue-create-form]')).toBeVisible();
  await page
    .getByLabel('Título', { exact: false })
    .fill('Unsaved private draft');
  const remaining = await page.evaluate(() => {
    globalThis.dispatchEvent(new globalThis.Event('blur'));
    return document.querySelectorAll('[data-private-creation]').length;
  });
  assert.equal(remaining, 0);
  await page.evaluate(() =>
    globalThis.dispatchEvent(new globalThis.Event('focus')),
  );
  // The private DOM leaves on blur; the draft returns after the access check.
  await expect(page.getByLabel('Título', { exact: false })).toHaveValue(
    'Unsaved private draft',
  );
  await page.reload();
  await expect(page.getByLabel('Título', { exact: false })).toHaveValue(
    'Unsaved private draft',
  );
  assert.equal(posts, 0);
  await page.getByLabel('Título', { exact: false }).fill('   ');
  await page.getByRole('button', { name: 'Criar issue', exact: true }).click();
  await expect(page.getByRole('alert')).toContainText('Confira o título');
  assert.equal(posts, 0);
  const title = 'Created <script>not executable</script>';
  await page.screenshot({
    path: join(artifacts, `${fixture.kind}-form.png`),
    fullPage: true,
  });
  await page.getByLabel('Título', { exact: false }).fill(title);
  await page.getByLabel(fieldName, { exact: true }).fill('8');
  await page
    .getByLabel('Tipo de issue', { exact: true })
    .selectOption({ label: 'Incidente' });
  await page
    .getByLabel('Descrição', { exact: false })
    .fill('# Plain source\n<script>throw new Error("not executable")</script>');
  await page.evaluate(() => {
    const form = document.querySelector('[data-issue-create-form]');
    if (!(form instanceof globalThis.HTMLFormElement)) {
      throw new Error('Missing form');
    }
    form.requestSubmit();
    form.requestSubmit();
  });
  await expect(
    page.getByRole('heading', { name: 'Criação confirmada' }),
  ).toBeVisible();
  assert.equal(posts, 1);
  await page.getByRole('link', { name: 'Abrir issue criada' }).click();
  await expect(page.locator('[data-issue-detail] h2')).toHaveText(title);
  await expect(page.getByText('Incidente', { exact: true })).toBeVisible();
  await page.getByText('Campos customizados', { exact: true }).click();
  await expect(page.getByLabel(fieldName, { exact: true })).toHaveValue('8');
  await page.getByLabel(fieldName, { exact: true }).fill('13');
  await page.getByRole('button', { name: 'Salvar valores' }).click();
  await expect(
    page.getByText('Valores salvos.', { exact: true }),
  ).toBeVisible();
  await expect(page.locator('pre')).toContainText('Plain source');
  const detailUrl = page.url();
  await page.goto(`${origin}/projects`);
  await page.getByLabel('Buscar issues nos meus projetos').fill('Created');
  await page.getByRole('button', { name: 'Buscar entre projetos' }).click();
  await page.getByRole('link', { name: /Created <script>/ }).click();
  await expect(page).toHaveURL(detailUrl);
  await page.goto(`${origin}/projects/${fixture.project_id}/issues`);
  await page
    .getByText('Filtrar por campo customizado', { exact: true })
    .click();
  await page.getByLabel('Campo do projeto').selectOption({ label: fieldName });
  await page.getByLabel('Valor do campo').fill('13');
  await page.getByRole('button', { name: 'Buscar', exact: true }).click();
  await page
    .getByRole('link', { name: new RegExp('Created <script>') })
    .click();
  await page
    .getByRole('link', { name: 'Voltar aos resultados da busca' })
    .click();
  await expect(page.getByLabel('Valor do campo')).toHaveValue('13');
  await page.getByText('Contagens dos resultados', { exact: true }).click();
  await expect(
    page.getByText('Total de issues: 1', { exact: true }),
  ).toBeVisible();
  await page.getByLabel('Valor do campo').fill('8');
  await page.getByRole('button', { name: 'Buscar', exact: true }).click();
  await expect(page.getByLabel('Valor do campo')).toHaveValue('8');
  await page.getByText('Contagens dos resultados', { exact: true }).click();
  await expect(
    page.getByText('Total de issues: 0', { exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole('link', { name: new RegExp('Created <script>') }),
  ).toHaveCount(0);
  await page.goto(`${origin}/projects/${fixture.project_id}/board`);
  await page.locator('summary', { hasText: 'Configurar projeto' }).click();
  await page.getByText('Tipos de issue', { exact: true }).click();
  await page.getByRole('button', { name: 'Editar tipo Incidente' }).click();
  await page.getByLabel('Arquivar tipo').check();
  await page.getByRole('button', { name: 'Salvar tipo', exact: true }).click();
  await expect(page.getByText('Tipo salvo.', { exact: true })).toBeVisible();
  await page.goto(detailUrl);
  await expect(page.locator('[data-issue-detail]')).toContainText('Incidente');
  await page.goto(url);
  await expect(page.locator('[data-issue-create-form]')).toBeVisible();
  // A confirmed creation removes its draft.
  await expect(page.getByLabel('Título', { exact: false })).toHaveValue('');
  const typeSelector = page.getByLabel('Tipo de issue', { exact: true });
  await expect(typeSelector.locator('option').nth(1)).toBeAttached();
  await expect(
    typeSelector.getByRole('option', { name: 'Incidente' }),
  ).toHaveCount(0);
  await page
    .getByLabel('Título', { exact: false })
    .fill('Uncertain private issue');
  fault = 'malformed';
  await page.getByRole('button', { name: 'Criar issue', exact: true }).click();
  await expect(
    page.getByRole('heading', { name: 'Resultado não confirmado' }),
  ).toBeVisible();
  assert.equal(posts, 2);
  await expect(page.locator('[data-issue-create-form]')).toHaveCount(0);
  // A reload keeps the unconfirmed request and its key in the tab.
  await page.reload();
  await expect(
    page.getByRole('heading', { name: 'Resultado não confirmado' }),
  ).toBeVisible();
  await expect(page.locator('[data-issue-create-form]')).toHaveCount(0);
  assert.equal(posts, 2);
  await page
    .getByRole('button', { name: 'Reenviar a mesma solicitação' })
    .click();
  await expect(
    page.getByRole('heading', { name: 'Criação confirmada' }),
  ).toBeVisible();
  assert.equal(posts, 3);
  assert.equal(postKeys[2], postKeys[1]);
  await page.goto(url);
  await expect(page.locator('[data-issue-create-form]')).toBeVisible();
  await page
    .getByLabel('Título', { exact: false })
    .fill('Interrupted private issue');
  waiting = new Promise((resolve) => {
    release = resolve;
  });
  const committed = new Promise((resolve) => {
    entered = resolve;
  });
  fault = 'hold';
  await page.getByRole('button', { name: 'Criar issue', exact: true }).click();
  await committed;
  const hidden = await page.evaluate(() => {
    globalThis.dispatchEvent(
      new globalThis.PageTransitionEvent('pagehide', { persisted: true }),
    );
    return document.querySelectorAll('[data-private-creation]').length;
  });
  assert.equal(hidden, 0);
  release?.();
  await page.evaluate(() =>
    globalThis.dispatchEvent(
      new globalThis.PageTransitionEvent('pageshow', { persisted: true }),
    ),
  );
  await expect(
    page.getByRole('heading', { name: 'Resultado não confirmado' }),
  ).toBeVisible();
  assert.equal(posts, 4);
  await page
    .getByRole('button', { name: 'Reenviar a mesma solicitação' })
    .click();
  await expect(
    page.getByRole('heading', { name: 'Criação confirmada' }),
  ).toBeVisible();
  assert.equal(posts, 5);
  await page.screenshot({
    path: join(artifacts, `${fixture.kind}.png`),
    fullPage: true,
  });
  assert.equal(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= globalThis.innerWidth,
    ),
    true,
  );
  assert.equal(
    await page.evaluate(
      () => globalThis.localStorage.length + globalThis.sessionStorage.length,
    ),
    0,
  );
  await page.goto(
    `${origin}/projects/${fixture.private_project_id}/issues/new`,
  );
  await expect(
    page.getByRole('heading', { name: 'Conteúdo indisponível' }),
  ).toBeVisible();
  await expect(page.locator('[data-issue-create-form]')).toHaveCount(0);
  await page.goto(
    `${origin}/projects/${fixture.read_only_project_id}/issues/new`,
  );
  await expect(
    page.getByRole('heading', {
      name: 'Projeto somente leitura para este acesso',
    }),
  ).toBeVisible();
  await expect(page.locator('[data-issue-create-form]')).toHaveCount(0);
  assert.equal(posts, 5);
  await editWork(page, origin, fixture, artifacts);
  assert.deepEqual(errors, []);
  await page.close();
}
