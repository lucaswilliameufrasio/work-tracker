import assert from 'node:assert/strict';
import { expect } from '@playwright/test';

export async function savedViews(context, origin, fixture) {
  const page = await context.newPage();
  const path = `${origin}/projects/${fixture.project_id}/issues`;
  const name = `Prazos ${fixture.kind}`;
  await page.goto(`${path}?due_date=overdue`);
  await page.getByText('Vistas salvas', { exact: true }).click();
  await page.getByLabel('Nome da vista').fill(name);
  await page.getByRole('button', { name: 'Salvar filtros atuais' }).click();
  await expect(page.getByRole('button', { name, exact: true })).toBeVisible();
  await page.goto(path);
  await page.getByText('Vistas salvas', { exact: true }).click();
  await page.getByRole('button', { name, exact: true }).click();
  await expect(page.getByLabel('Critério de prazo')).toHaveValue('overdue');
  assert.equal(new URL(page.url()).searchParams.get('due_date'), 'overdue');
  await page.getByText('Vistas salvas', { exact: true }).click();
  await expect(
    page.getByRole('button', { name: `Abrir vista preferida: ${name}` }),
  ).toBeVisible();
  await page.goto(`${origin}/projects`);
  await page
    .locator(`[data-project-id="${fixture.project_id}"] a`)
    .first()
    .click();
  await expect(page.getByLabel('Critério de prazo')).toHaveValue('overdue');
  await page.getByText('Vistas salvas', { exact: true }).click();
  await page.getByRole('button', { name: `Remover ${name}` }).click();
  await expect(
    page.getByText('Vista removida.', { exact: true }),
  ).toBeVisible();
  await page.goto(`${path}/3`);
  await page.getByText('Lixeira do projeto', { exact: true }).click();
  await page.getByRole('button', { name: 'Enviar para a lixeira' }).click();
  await expect(
    page.getByRole('button', { name: 'Enviar para a lixeira' }),
  ).toHaveCount(0);
  await page.goto(path);
  await page.getByText('Lixeira do projeto', { exact: true }).click();
  await page.getByRole('link', { name: /^#3 · / }).click();
  await page.getByText('Lixeira do projeto', { exact: true }).click();
  await page.getByRole('button', { name: 'Restaurar issue' }).click();
  await expect(
    page.getByRole('button', { name: 'Restaurar issue' }),
  ).toHaveCount(0);
  await page.close();
}
