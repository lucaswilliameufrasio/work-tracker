import { describe, expect, it } from 'vitest';
import {
  createSequence,
  filterCommands,
  projectFromPath,
  type Command,
} from './commands';

const commands: Command[] = [
  { id: 'items', group: 'nav', label: 'Meus itens', href: '/itens' },
  {
    id: 'sessions',
    group: 'nav',
    label: 'Minhas sessões',
    href: '/settings/sessions',
    keywords: 'login dispositivos',
  },
  { id: 'p1', group: 'projects', label: 'OFL · Oficina', href: '/projects/1' },
];

describe('filterCommands', () => {
  it('returns everything for an empty query', () => {
    expect(filterCommands(commands, '  ')).toEqual(commands);
  });

  it('ignores case and accents and needs every word', () => {
    expect(filterCommands(commands, 'SESSOES').map((c) => c.id)).toEqual([
      'sessions',
    ]);
    expect(filterCommands(commands, 'minhas itens').map((c) => c.id)).toEqual(
      [],
    );
  });

  it('matches keywords', () => {
    expect(filterCommands(commands, 'dispositivos').map((c) => c.id)).toEqual([
      'sessions',
    ]);
  });
});

describe('projectFromPath', () => {
  const id = '01a24b12-13db-73a0-9e9b-b954fa5b34de';

  it('finds the project in board, list and issue paths', () => {
    expect(projectFromPath(`/projects/${id}/board`)).toBe(id);
    expect(projectFromPath(`/projects/${id}/issues/7`)).toBe(id);
    expect(projectFromPath(`/projects/${id}`)).toBe(id);
  });

  it('ignores paths outside a project', () => {
    expect(projectFromPath('/projects')).toBeUndefined();
    expect(projectFromPath('/projects/new')).toBeUndefined();
    expect(projectFromPath('/itens')).toBeUndefined();
  });
});

describe('createSequence', () => {
  it('resolves a two-key chord within the window', () => {
    let time = 0;
    const press = createSequence(
      { 'g p': '/projects', c: 'create' },
      1000,
      () => time,
    );
    expect(press('g')).toBeUndefined();
    time = 500;
    expect(press('P')).toBe('/projects');
  });

  it('drops a first key that waited too long', () => {
    let time = 0;
    const press = createSequence({ 'g p': '/projects' }, 1000, () => time);
    press('g');
    time = 1500;
    expect(press('p')).toBeUndefined();
  });

  it('resolves single keys directly', () => {
    const press = createSequence({ 'g p': '/projects', c: 'create' });
    expect(press('c')).toBe('create');
    expect(press('x')).toBeUndefined();
  });
});
