// Real browser + ephemeral TLS proxy for a Rust-owned SQLite fixture only.
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { readFileSync } from 'node:fs';
import http from 'node:http';
import https from 'node:https';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { URL } from 'node:url';
import { chromium, expect } from '@playwright/test';
import { readWork } from './work-screen.integration.mjs';
import { savedViews } from './saved-views.integration.mjs';
import { createWork } from './issue-creation-screen.integration.mjs';

const backend = new URL(process.env.PUXIRI_TEST_BACKEND ?? '');
assert.equal(backend.hostname, '127.0.0.1');
const tls = process.env.PUXIRI_TEST_TLS_DIR;
assert.ok(tls);
let dropNextDelete;
let dropped = 0;
let mutations = 0;
const proxy = https.createServer(
  {
    key: readFileSync(join(tls, 'key.pem')),
    cert: readFileSync(join(tls, 'certificate.pem')),
  },
  (request, response) => {
    const upstream = http.request(
      {
        hostname: '127.0.0.1',
        port: backend.port,
        path: request.url,
        method: request.method,
        headers: request.headers,
      },
      (reply) => {
        if (
          request.method === 'DELETE' &&
          dropNextDelete &&
          reply.statusCode === 204
        ) {
          const fault = dropNextDelete;
          dropNextDelete = undefined;
          dropped += 1;
          reply.on('end', () => {
            if (fault === 'partial-body') {
              // The API has committed. Send incomplete non-success framing so
              // the browser sees headers before connection loss, no cookie.
              response.writeHead(200, {
                'content-type': 'application/json',
                'content-length': '100',
              });
              response.flushHeaders();
              response.write('{', () => response.destroy());
            } else {
              response.destroy();
            }
          });
          reply.resume();
          return;
        }
        response.writeHead(reply.statusCode ?? 502, reply.headers);
        reply.pipe(response);
      },
    );
    upstream.on('error', () => {
      response.destroy();
    });
    request.on('error', () => upstream.destroy());
    response.on('close', () => upstream.destroy());
    if (
      request.method === 'DELETE' &&
      request.url?.startsWith('/api/v1/auth/')
    ) {
      mutations += 1;
    }
    request.pipe(upstream);
  },
);
await new Promise((resolve) => proxy.listen(0, '127.0.0.1', resolve));
const address = proxy.address();
assert.ok(address && typeof address === 'object');
const origin = `https://127.0.0.1:${address.port}`;
process.stdout.write(`${JSON.stringify({ origin })}\n`);
const input = createInterface({ input: process.stdin });
const [line] = await once(input, 'line');
input.close();
const configuration = JSON.parse(line);
const browser = await chromium.launch({ headless: true });
try {
  for (const fixture of configuration.fixtures) {
    const context = await browser.newContext({
      ignoreHTTPSErrors: true,
      timezoneId: 'America/Sao_Paulo',
      serviceWorkers: 'block',
      viewport:
        fixture.kind === 'global' || fixture.kind.endsWith('-dark')
          ? { width: 375, height: 812 }
          : { width: 1280, height: 900 },
      colorScheme:
        fixture.kind === 'global' || fixture.kind.endsWith('-dark')
          ? 'dark'
          : 'light',
    });
    const errors = [];
    const external = [];
    await context.route('**/*', (route) => {
      if (new URL(route.request().url()).origin !== origin) {
        external.push('external request');
        return route.abort();
      }
      return route.continue();
    });
    await context.addCookies([
      {
        name: '__Host-puxiri_session',
        value: fixture.token,
        url: origin,
        secure: true,
        httpOnly: true,
        sameSite: 'Lax',
      },
    ]);
    const cookies = await context.cookies(origin);
    const sessionCookie = cookies.find(
      (cookie) => cookie.name === '__Host-puxiri_session',
    );
    assert.ok(sessionCookie);
    assert.equal(sessionCookie.secure, true);
    assert.equal(sessionCookie.httpOnly, true);
    assert.equal(sessionCookie.sameSite, 'Lax');
    assert.equal(sessionCookie.path, '/');
    if (fixture.kind === 'captcha-admin') {
      const page = await context.newPage();
      const firstPeople = page.waitForResponse(`${origin}/api/v1/admin/people`);
      await page.goto(`${origin}/gestao`);
      await expect(
        page
          .getByRole('paragraph')
          .filter({ hasText: 'Limite de requisições simultâneas da API:' }),
      ).toHaveText(/^Limite de requisições simultâneas da API:\s+12$/);
      // Chromium refuses a screenshot of a page that has not painted yet, and
      // text can be in the document before that (microsoft/playwright#44327).
      await page.waitForFunction(
        () => globalThis.performance.getEntriesByType('paint').length > 0,
      );
      await page.screenshot({
        path: join(configuration.artifacts, 'gestao.png'),
        fullPage: true,
      });
      const metrics = page.locator('details').filter({
        has: page.getByText('Requisições por rota da API', { exact: true }),
      });
      await metrics
        .getByText('Requisições por rota da API', { exact: true })
        .click();
      await expect(
        metrics.getByRole('heading', {
          name: '/api/v1/auth/session',
          exact: true,
        }),
      ).toBeVisible();
      const people = page.getByRole('region', { name: 'Pessoas', exact: true });
      await expect(
        page.getByText(
          /^Requisições recusadas pelo limite simultâneo da API:\s+[\d.]+$/,
        ),
      ).toBeVisible();
      if (process.platform === 'linux') {
        await expect(
          page.getByText(
            /^Tempo de CPU acumulado pelo processo:\s+[1-9][\d,]* (ms|s|min \d+ s|h \d+ min)$/,
          ),
        ).toBeVisible();
        await expect(
          page.getByText(
            /^Memória residente do processo:\s+[1-9][\d,]* (kB|MB|GB)$/,
          ),
        ).toBeVisible();
      }
      const members = people.getByRole('article');
      await expect(members).toHaveCount(200);
      const first = await (await firstPeople).json();
      const nextPeople = page.waitForResponse(
        `${origin}/api/v1/admin/people?cursor=${first.next_cursor}`,
      );
      await people
        .getByRole('button', { name: 'Carregar mais pessoas' })
        .click();
      const next = await (await nextPeople).json();
      assert.deepEqual(
        [...first.data, ...next.data].map((member) => member.user_id),
        fixture.people_ids,
      );
      await expect(members).toHaveCount(fixture.people_ids.length);
      await expect(
        people.getByRole('button', { name: 'Carregar mais pessoas' }),
      ).toHaveCount(0);
      const audit = page.getByRole('region', { name: 'Auditoria recente' });
      const catalog = page.getByRole('region', {
        name: 'Projetos',
        exact: true,
      });
      const projects = catalog.getByRole('heading', { level: 3 });
      await expect(projects).toHaveCount(100);
      await catalog
        .getByRole('button', { name: 'Carregar mais projetos' })
        .click();
      await expect(projects).toHaveCount(fixture.catalog_keys.length);
      assert.deepEqual(
        (await projects.allTextContents()).map(
          (title) => title.split(' · ')[0],
        ),
        fixture.catalog_keys,
      );
      await expect(
        catalog.getByRole('button', { name: 'Carregar mais projetos' }),
      ).toHaveCount(0);
      const records = audit.getByRole('article');
      await expect(records).toHaveCount(50);
      await audit
        .getByRole('button', { name: 'Carregar eventos anteriores' })
        .click();
      await expect(records.nth(50)).toContainText(fixture.audit_targets[50]);
      const displayed = (await records.allTextContents()).slice(0, 51);
      assert.deepEqual(
        displayed.map(
          (text) => text.match(/alvo\s+session\s+([\da-f-]{36})/)?.[1],
        ),
        fixture.audit_targets,
      );
      await expect(
        page.getByRole('region', { name: 'Fila de trabalhos' }),
      ).toContainText(
        'Prontos para execução: 2. Em execução com reserva válida: 1. Reservas expiradas: 1.',
      );
      await expect(
        page.getByRole('region', { name: 'Fila de trabalhos' }),
      ).toContainText('Jobs aguardando execução há mais de cinco minutos: 1');
      await expect(
        page.getByRole('region', { name: 'Fila de trabalhos' }),
      ).toContainText('Falhas definitivas nas últimas 24 horas: 1.');
      await expect(
        page.getByRole('region', { name: 'Fila de trabalhos' }),
      ).toContainText('Agendados para depois: 1. Próximo disponível em');
      await expect(
        page.getByRole('region', { name: 'Fila de trabalhos' }),
      ).toContainText('(UTC)');
      const scheduledTime = page
        .getByRole('region', { name: 'Fila de trabalhos' })
        .locator('time');
      const availableAt = await scheduledTime.getAttribute('datetime');
      assert.ok(availableAt);
      await expect(scheduledTime).toHaveText(
        new Date(availableAt).toLocaleString('pt-BR', { timeZone: 'UTC' }),
      );
      await expect(
        page
          .getByRole('paragraph')
          .filter({ hasText: 'Espaço disponível no volume do banco:' }),
      ).toHaveText(
        /Espaço disponível no volume do banco:\s*[\d,]+ (kB|MB|GB|TB)$/,
      );
      await expect(
        page.getByRole('paragraph').filter({ hasText: 'Arquivo SQLite:' }),
      ).toHaveText(
        /Arquivo SQLite:\s*[\d,]+ (B|kB|MB|GB)\s*·\s*WAL:\s*[\d,]+ (B|kB|MB|GB)$/,
      );
      await expect(
        page.getByText(
          /Versão do Puxiri:\s+\d+\.\d+\.\d+\s+·\s+Serviço ativo há\s+\d+ h \d+ min/,
        ),
      ).toBeVisible();
      await expect(
        page.getByText(/Última alteração de CAPTCHA: ativação/),
      ).toContainText('Origem: CLI local.');
      await expect(
        page.getByText(
          /Região:\s+us-east-1\s+·\s+Bucket no caminho\s+·\s+Prazo por operação:\s+5 s/,
        ),
      ).toBeVisible();
      await page.getByRole('button', { name: 'Testar acesso ao S3' }).click();
      const probe = page.getByRole('status');
      await expect(probe).toContainText(
        'PUT: confirmado · HEAD: confirmado · GET: não confirmado · DELETE: não confirmado',
      );
      await expect(probe).toContainText('Limpeza pelo Puxiri não confirmada.');
      await expect(probe).toContainText(
        'Listagem de gerações: não confirmada.',
      );
      await expect(probe).toContainText(
        'Leitura sem credenciais: inconclusiva.',
      );
      await expect(probe).toContainText('Chave de teste: replica/checks/');
      const restorePath = '/api/v1/admin/replication/remote/restore';
      const exactButton = page.getByRole('button', {
        name: 'Restaurar o ponto confirmado em arquivo novo',
      });
      await expect(exactButton).toHaveCount(0);
      const point = {
        generation: '01900000-0000-7000-8000-000000000001',
        txid: '42',
      };
      await page.route(
        '**/api/v1/admin/overview',
        async (route) => {
          const response = await route.fetch();
          const overview = await response.json();
          overview.replication.generation_id = point.generation;
          overview.replication.remote.acknowledged_txid = point.txid;
          await route.fulfill({ response, json: overview });
        },
        { times: 1 },
      );
      await page.reload();
      const restored = page.waitForResponse(`${origin}${restorePath}`);
      await exactButton.click();
      const restoreResponse = await restored;
      assert.deepEqual(restoreResponse.request().postDataJSON(), point);
      assert.equal(restoreResponse.status(), 503);
      const malformed = await page.evaluate(
        async ({ path, generation }) => {
          const session = await (await fetch('/api/v1/auth/session')).json();
          const response = await fetch(path, {
            method: 'POST',
            headers: {
              'content-type': 'application/json',
              'x-csrf-token': session.csrf_token,
            },
            body: JSON.stringify({ generation, txid: '0' }),
          });
          const error = await response.json();
          return {
            status: response.status,
            headerId: response.headers.get('x-request-id'),
            errorId: error.request_id,
          };
        },
        { path: restorePath, generation: point.generation },
      );
      assert.equal(malformed.status, 422);
      assert.match(
        malformed.headerId,
        /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/,
      );
      assert.equal(malformed.errorId, malformed.headerId);
      await page.route(
        '**/api/v1/admin/replication/remote/generations',
        (route) =>
          route.fulfill({
            json: { data: [point.generation], has_more: false },
          }),
        { times: 1 },
      );
      await page
        .getByRole('button', { name: 'Consultar gerações publicadas' })
        .click();
      await page
        .getByLabel('Gerações publicadas')
        .selectOption(point.generation);
      await expect(page.getByLabel('ID da geração S3')).toHaveValue(
        point.generation,
      );
      const generationRestore = page.waitForResponse(`${origin}${restorePath}`);
      await page
        .getByRole('button', {
          name: 'Restaurar geração escolhida em arquivo novo',
        })
        .click();
      const generationResponse = await generationRestore;
      assert.deepEqual(generationResponse.request().postDataJSON(), {
        generation: point.generation,
      });
      assert.equal(generationResponse.status(), 503);
      const activate = page.getByRole('button', {
        name: 'Ativar revisão testada',
      });
      await expect(activate).toBeDisabled();
      await page
        .getByRole('checkbox', { name: 'Recuperação de senha', exact: true })
        .check();
      page.once('dialog', (dialog) => dialog.accept());
      await activate.click();
      await expect(
        page.getByText(/CAPTCHA ativo: turnstile em signup\.example\.test/),
      ).toContainText('Fluxos configurados: recuperação de senha.');
      const staleCaptcha = await context.newPage();
      await staleCaptcha.goto(`${origin}/gestao`);
      const staleDisable = staleCaptcha.getByRole('button', {
        name: 'Desativar CAPTCHA',
        exact: true,
      });
      await expect(staleDisable).toBeVisible();
      page.once('dialog', (dialog) => dialog.accept());
      await page
        .getByRole('button', { name: 'Desativar CAPTCHA', exact: true })
        .click();
      await expect(
        page.getByText('CAPTCHA desativado.', { exact: true }),
      ).toBeVisible();
      await expect(
        page.getByText(/Última alteração de CAPTCHA: desativação/),
      ).toContainText(fixture.disabled_revision);
      await expect(
        page.getByText(/Última alteração de CAPTCHA: desativação/),
      ).toContainText('Origem: painel administrativo. ID do administrador:');
      const rollback = page.getByRole('button', {
        name: 'Restaurar CAPTCHA anterior',
      });
      page.once('dialog', (dialog) => dialog.accept());
      await rollback.click();
      await expect(
        page.getByText(/Última alteração de CAPTCHA: restauração/),
      ).toContainText(fixture.disabled_revision);
      await expect(
        page.getByText(/CAPTCHA ativo: turnstile em signup\.example\.test/),
      ).toContainText('Fluxos configurados: recuperação de senha.');
      await expect(rollback).toHaveCount(0);
      // Rollback restored the same revision seen by the second tab. Only the
      // change number distinguishes its old snapshot from the current policy.
      staleCaptcha.once('dialog', (dialog) => dialog.accept());
      const conflict = staleCaptcha.waitForResponse(
        (response) =>
          new URL(response.url()).pathname === '/api/v1/admin/captcha/disable',
      );
      await staleDisable.click();
      assert.equal((await conflict).status(), 409);
      await expect(staleCaptcha.getByRole('status')).toContainText(
        'A configuração de CAPTCHA mudou.',
      );
      await expect(
        staleCaptcha.getByText(
          /CAPTCHA ativo: turnstile em signup\.example\.test/,
        ),
      ).toContainText('Fluxos configurados: recuperação de senha.');
      await staleCaptcha.close();
      page.once('dialog', (dialog) => dialog.accept());
      await page
        .getByRole('button', { name: 'Desativar CAPTCHA', exact: true })
        .click();
      await expect(
        page.getByText('CAPTCHA desativado.', { exact: true }),
      ).toBeVisible();
      await expect(
        page.getByText(
          /Rascunho de CAPTCHA: turnstile em signup\.example\.test\s+\(testado\)/,
        ),
      ).toBeVisible();
      await page
        .getByText('Configurar rascunho de CAPTCHA', { exact: true })
        .click();
      await page.getByLabel('Hostname do desafio').fill('next.example.test');
      await page.getByLabel('Chave pública do widget').fill('fixture-public');
      await page
        .getByLabel('Segredo do provedor CAPTCHA')
        .fill('fixture-private');
      await page
        .getByRole('button', { name: 'Salvar rascunho de CAPTCHA' })
        .click();
      await expect(
        page.getByText(
          /Rascunho de CAPTCHA: turnstile em next\.example\.test\s+\(aguardando teste\)/,
        ),
      ).toBeVisible();
      await expect(page.getByLabel('Segredo do provedor CAPTCHA')).toHaveValue(
        '',
      );
      await expect(activate).toHaveCount(0);
      for (const [code, status, message] of [
        ['captcha_test_rejected', 422, 'O desafio foi recusado.'],
        [
          'captcha_configuration_rejected',
          422,
          'O provedor recusou as chaves.',
        ],
        [
          'captcha_test_unavailable',
          503,
          'Não foi possível verificar o desafio agora.',
        ],
      ]) {
        await page.route(
          '**/api/v1/admin/captcha/test',
          (route) =>
            route.fulfill({ status, json: { code, message: 'fixture' } }),
          { times: 1 },
        );
        const response = page.getByLabel('Resposta de teste do widget');
        await response.fill('fixture-response');
        await page
          .getByRole('button', { name: 'Testar revisão do CAPTCHA' })
          .click();
        await expect(page.getByRole('status')).toContainText(message);
        await expect(response).toHaveValue('');
        await expect(activate).toHaveCount(0);
      }
      assert.deepEqual(external, []);
      await context.close();
      continue;
    }
    if (fixture.kind === 'domain-admin') {
      const page = await context.newPage();
      await page.goto(`${origin}/gestao`);
      const stalePage = await context.newPage();
      await stalePage.goto(`${origin}/gestao`);
      await stalePage
        .getByLabel('Novo modo de cadastro')
        .selectOption('invite_only');
      await page.getByLabel('Novo modo de cadastro').selectOption('disabled');
      await page
        .getByRole('button', { name: 'Alterar modo de cadastro' })
        .click();
      await expect(
        page.getByText('Cadastro: suspenso.', { exact: true }),
      ).toBeVisible();
      await page.reload();
      await expect(
        page.getByText('Cadastro: suspenso.', { exact: true }),
      ).toBeVisible();
      await stalePage
        .getByRole('button', { name: 'Alterar modo de cadastro' })
        .click();
      await expect(stalePage.getByRole('status')).toContainText(
        'O modo de cadastro mudou.',
      );
      await expect(
        stalePage.getByText('Cadastro: suspenso.', { exact: true }),
      ).toBeVisible();
      await stalePage.close();
      const budgetTab = await context.newPage();
      await budgetTab.goto(`${origin}/gestao`);
      for (const tab of [page, budgetTab]) {
        await tab
          .getByText('Categorias de email da instalação', { exact: true })
          .click();
        await expect(tab.getByLabel('Limite diário de tentativas')).toHaveValue(
          '100',
        );
      }
      await page.getByLabel('Limite diário de tentativas').fill('50');
      await page.getByRole('button', { name: 'Salvar limite diário' }).click();
      await expect(
        page.getByText('Limite diário salvo.', { exact: true }),
      ).toBeVisible();
      await budgetTab.getByLabel('Limite diário de tentativas').fill('75');
      await budgetTab
        .getByRole('button', { name: 'Salvar limite diário' })
        .click();
      await expect(
        budgetTab.getByText(
          'O limite diário mudou. Confira o valor atual antes de tentar novamente.',
          { exact: true },
        ),
      ).toBeVisible();
      await expect(
        budgetTab.getByLabel('Limite diário de tentativas'),
      ).toHaveValue('50');
      await budgetTab.close();
      await page
        .getByText('Categorias de email da instalação', { exact: true })
        .click();
      const sender = page.getByRole('region', { name: 'Email', exact: true });
      const provider = sender.getByRole('combobox', {
        name: 'Provedor',
        exact: true,
      });
      const key = sender.getByLabel('Chave da API');
      const address = sender.getByLabel('Endereço do remetente');
      await provider.selectOption('sendgrid');
      await expect(sender).toContainText('uma chave com permissão Mail Send');
      await address.fill('sender@example.test');
      await sender.getByLabel('Nome do remetente').fill('Puxiri');
      await key.fill('synthetic-sendgrid-test-key');
      await page.route('**/api/v1/mail/sender', (route) => route.abort(), {
        times: 1,
      });
      await sender.getByRole('button', { name: 'Salvar remetente' }).click();
      await expect(page.getByRole('status')).toContainText(
        'Não foi possível falar com o Puxiri.',
      );
      await expect(key).toHaveValue('');
      await key.fill('synthetic-sendgrid-test-key');
      await sender.getByRole('button', { name: 'Salvar remetente' }).click();
      await expect(page.getByRole('status')).toContainText(
        'O remetente de email foi substituído.',
      );
      await page.reload();
      await expect(provider).toHaveValue('sendgrid');
      await expect(address).toHaveValue('sender@example.test');
      await expect(key).toHaveValue('');
      const staleSenderTab = await context.newPage();
      await staleSenderTab.goto(`${origin}/gestao`);
      const staleSender = staleSenderTab.getByRole('region', {
        name: 'Email',
        exact: true,
      });
      const staleProvider = staleSender.getByRole('combobox', {
        name: 'Provedor',
        exact: true,
      });
      await expect(staleProvider).toHaveValue('sendgrid');
      await provider.selectOption('cloudflare');
      const account = sender.getByLabel('ID da conta Cloudflare');
      const accountId = '0123456789abcdef0123456789abcdef';
      await account.fill(accountId);
      await key.fill('synthetic-cloudflare-test-token');
      await sender.getByRole('button', { name: 'Salvar remetente' }).click();
      await expect(page.getByRole('status')).toContainText(
        'O remetente de email foi substituído.',
      );
      await page.reload();
      await expect(provider).toHaveValue('cloudflare');
      await expect(account).toHaveValue(accountId);
      await expect(key).toHaveValue('');
      const staleKey = staleSender.getByLabel('Chave da API');
      await staleKey.fill('synthetic-stale-key');
      await staleSender
        .getByRole('button', { name: 'Salvar remetente' })
        .click();
      await expect(staleSenderTab.getByRole('status')).toContainText(
        'O remetente mudou em outra sessão.',
      );
      await expect(staleProvider).toHaveValue('cloudflare');
      await expect(staleKey).toHaveValue('');
      await staleSenderTab.close();
      await page
        .getByLabel('Novo modo de cadastro')
        .selectOption('invite_only');
      await page
        .getByRole('button', { name: 'Alterar modo de cadastro' })
        .click();
      await expect(
        page.getByText('Cadastro: somente por convite.', { exact: true }),
      ).toBeVisible();
      const domain = page.getByLabel('Domínio de cadastro');
      const action = page.getByLabel('Ação no domínio');
      await domain.fill('disposable.example.test');
      await action.selectOption('deny');
      await page.getByRole('button', { name: 'Aplicar regra' }).click();
      await expect(page.getByRole('status')).toContainText(
        'cadastro bloqueado (regra: disposable.example.test)',
      );
      await page.reload();
      await domain.fill('school.disposable.example.test');
      await page.getByRole('button', { name: 'Consultar domínio' }).click();
      await expect(page.getByRole('status')).toContainText(
        'school.disposable.example.test: cadastro bloqueado',
      );
      await action.selectOption('allow');
      await page.getByRole('button', { name: 'Aplicar regra' }).click();
      await expect(page.getByRole('status')).toContainText(
        'cadastro permitido (regra: school.disposable.example.test)',
      );
      await action.selectOption('remove');
      await page.getByRole('button', { name: 'Aplicar regra' }).click();
      await expect(page.getByRole('status')).toContainText(
        'cadastro bloqueado (regra: disposable.example.test)',
      );
      assert.deepEqual(external, []);
      await context.close();
      continue;
    }
    if (fixture.kind.startsWith('create-')) {
      await createWork(context, origin, fixture, configuration.artifacts);
      assert.deepEqual(external, []);
      await context.close();
      continue;
    }
    if (fixture.kind.startsWith('work-')) {
      await savedViews(context, origin, fixture);
      await readWork(context, origin, fixture, configuration.artifacts);
      assert.deepEqual(external, []);
      await context.close();
      continue;
    }
    const page = await context.newPage();
    page.on('pageerror', (error) => errors.push(error.message));
    const documentResponse = await page.goto(`${origin}/settings/sessions`);
    assert.equal(documentResponse?.headers()['cache-control'], 'no-store');
    await expect(page.getByRole('status')).toContainText(
      'Nenhuma sessão ativa nesta página.',
    );
    await page.getByRole('button', { name: 'Próxima página' }).click();
    await expect(page.locator('[data-session-id]')).toHaveCount(2);
    await expect(
      page.getByRole('heading', { name: 'Sessão atual', exact: true }),
    ).toBeVisible();
    if (fixture.kind === 'global') {
      // Headless tabs remain visibilityState=visible. Exercise the standard
      // persisted-page event seam explicitly, not a claim of actual BFCache.
      const remainingRows = await page.evaluate(() => {
        globalThis.dispatchEvent(
          new globalThis.PageTransitionEvent('pagehide', { persisted: true }),
        );
        return document.querySelectorAll('[data-session-id]').length;
      });
      assert.equal(remainingRows, 0);
      await expect(page.locator('[data-session-id]')).toHaveCount(0);
      await page.evaluate(() =>
        globalThis.dispatchEvent(
          new globalThis.PageTransitionEvent('pageshow', { persisted: true }),
        ),
      );
      await expect(page.getByRole('status')).toContainText(
        'Nenhuma sessão ativa nesta página.',
      );
      await page.getByRole('button', { name: 'Próxima página' }).click();
      await expect(page.locator('[data-session-id]')).toHaveCount(2);
    }
    assert.equal(
      await page.evaluate(() =>
        document.cookie.includes('__Host-puxiri_session'),
      ),
      false,
    );
    assert.equal(
      await page.evaluate(
        () => globalThis.localStorage.length + globalThis.sessionStorage.length,
      ),
      0,
    );
    // Actual same-origin browser DELETE without CSRF must fail before mutation.
    assert.equal(
      await page.evaluate(
        async () =>
          (
            await fetch('/api/v1/auth/session', {
              method: 'DELETE',
              credentials: 'same-origin',
            })
          ).status,
      ),
      403,
    );
    const before = mutations;
    const target = page
      .locator(`[data-session-id="${fixture.other_id}"]`)
      .getByRole('button');
    await target.click();
    await expect(
      page.getByRole('heading', { name: 'Encerrar esta sessão?' }),
    ).toBeFocused();
    await page
      .getByRole('button', { name: 'Cancelar', exact: true })
      .press('Enter');
    await expect(target).toBeFocused();
    assert.equal(mutations, before);
    await context.setOffline(true);
    await page.getByRole('button', { name: 'Voltar ao início' }).click();
    await expect(
      page.getByRole('heading', {
        name: 'Não foi possível carregar as sessões',
      }),
    ).toBeVisible();
    await expect(page.locator('[data-session-id]')).toHaveCount(0);
    await context.setOffline(false);
    await page
      .getByRole('button', { name: 'Consultar novamente', exact: true })
      .click();
    await expect(page.getByRole('status')).toContainText(
      'Nenhuma sessão ativa nesta página.',
    );
    await page.getByRole('button', { name: 'Próxima página' }).click();
    await expect(page.locator('[data-session-id]')).toHaveCount(2);
    assert.equal(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= globalThis.innerWidth,
      ),
      true,
    );
    await page.screenshot({
      path: join(configuration.artifacts, `sessions-${fixture.kind}.png`),
      fullPage: true,
    });
    await target.click();
    await page
      .getByRole('button', { name: 'Confirmar encerramento', exact: true })
      .click();
    await expect(
      page.getByRole('status').filter({ hasText: 'A sessão foi encerrada.' }),
    ).toBeVisible();
    assert.equal(mutations, before + 1);
    await page.getByRole('button', { name: 'Próxima página' }).click();
    await expect(page.locator('[data-session-id]')).toHaveCount(1);
    if (fixture.kind === 'lifecycle') {
      await page.evaluate(() =>
        globalThis.dispatchEvent(
          new globalThis.PageTransitionEvent('pagehide', { persisted: true }),
        ),
      );
      await expect(page.locator('[data-session-id]')).toHaveCount(0);
      const secondTab = await context.newPage();
      // Any same-origin page works; / would redirect a signed-in tab.
      await secondTab.goto(`${origin}/projects`);
      const result = await secondTab.evaluate(async () => {
        const response = await fetch('/api/v1/auth/session', {
          credentials: 'same-origin',
          cache: 'no-store',
        });
        const current = await response.json();
        return (
          await fetch('/api/v1/auth/session', {
            method: 'DELETE',
            credentials: 'same-origin',
            headers: { 'x-csrf-token': current.csrf_token },
          })
        ).status;
      });
      assert.equal(result, 204);
      await secondTab.close();
      await page.bringToFront();
      await page.evaluate(() =>
        globalThis.dispatchEvent(
          new globalThis.PageTransitionEvent('pageshow', { persisted: true }),
        ),
      );
      await expect(
        page.getByRole('heading', { name: 'Sua sessão não está ativa' }),
      ).toBeVisible();
      await expect(page.locator('[data-session-id]')).toHaveCount(0);
      assert.equal(mutations, before + 2);
      assert.deepEqual(errors, []);
      assert.deepEqual(external, []);
      await context.close();
      continue;
    }
    if (fixture.kind === 'current') {
      await page.getByRole('button', { name: 'Encerrar sessão atual' }).click();
      await expect(
        page.getByRole('heading', { name: 'Encerrar a sessão atual?' }),
      ).toBeVisible();
    } else {
      await page
        .getByRole('button', { name: 'Encerrar todas as sessões', exact: true })
        .click();
      await expect(
        page.getByRole('heading', { name: 'Encerrar todas as sessões?' }),
      ).toBeVisible();
    }
    if (fixture.kind === 'uncertain') {
      dropNextDelete = 'partial-body';
    } else if (fixture.kind === 'native-retry') {
      dropNextDelete = 'before-headers';
    }
    await page
      .getByRole('button', {
        name:
          fixture.kind === 'current'
            ? 'Confirmar encerramento'
            : 'Confirmar encerramento de todas',
        exact: true,
      })
      .click();
    if (fixture.kind === 'uncertain') {
      await expect(
        page.getByRole('heading', { name: 'Encerramento não confirmado' }),
      ).toBeVisible();
      await page
        .getByRole('button', { name: 'Consultar sessões', exact: true })
        .click();
      await expect(
        page.getByRole('heading', { name: 'Sua sessão não está ativa' }),
      ).toBeVisible();
    } else if (fixture.kind === 'native-retry') {
      await expect(
        page.getByRole('heading', {
          name: /Sua sessão não está ativa|Encerramento não confirmado/,
        }),
      ).toBeVisible();
      if (
        await page
          .getByRole('button', { name: 'Consultar sessões', exact: true })
          .isVisible()
      ) {
        await page
          .getByRole('button', { name: 'Consultar sessões', exact: true })
          .click();
      }
      await expect(
        page.getByRole('heading', { name: 'Sua sessão não está ativa' }),
      ).toBeVisible();
    } else {
      await expect(
        page.getByRole('heading', { name: 'Encerramento concluído' }),
      ).toBeVisible();
      assert.equal(
        (await context.cookies(origin)).some(
          (cookie) => cookie.name === '__Host-puxiri_session',
        ),
        false,
      );
    }
    await expect(page.locator('[data-session-id]')).toHaveCount(0);
    if (fixture.kind === 'native-retry') {
      assert.ok(mutations >= before + 2 && mutations <= before + 3);
    } else {
      assert.equal(mutations, before + 2);
    }
    assert.deepEqual(errors, []);
    assert.deepEqual(external, []);
    await context.close();
  }
  assert.equal(dropped, 2);
} finally {
  await browser.close();
  proxy.closeAllConnections();
  await new Promise((resolve) => proxy.close(resolve));
}
