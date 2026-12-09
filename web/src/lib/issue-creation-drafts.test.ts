import { beforeEach, expect, it } from 'vitest';
import {
  clearCreationDrafts,
  loadCreationDraft,
  loadPendingCreation,
  savePendingCreation,
  removeCreationDraft,
  saveCreationDraft,
} from './issue-creation-drafts';
import { notifySessionEnded } from './session-lifecycle';

const actor = '01a25917-60cb-77a2-baaf-87ce72778ffc';
const other = '01a25917-60cb-77a2-baaf-87ce72778ffd';
const project = '01a25917-654f-779d-8392-de06aaabdcd9';
const type = '01a25917-654f-779d-8392-de06aaabdcda';

class MemoryStorage {
  private values = new Map<string, string>();
  get length(): number {
    return this.values.size;
  }
  key(index: number): string | null {
    return [...this.values.keys()][index] ?? null;
  }
  getItem(key: string): string | null {
    return this.values.get(key) ?? null;
  }
  setItem(key: string, value: string): void {
    this.values.set(key, value);
  }
  removeItem(key: string): void {
    this.values.delete(key);
  }
}

beforeEach(() => {
  Object.defineProperty(globalThis, 'sessionStorage', {
    value: new MemoryStorage(),
    configurable: true,
  });
});

it('keeps a draft per actor and project and restores it', () => {
  saveCreationDraft(actor, project, {
    title: 'Revisar convite',
    description: 'Texto',
    issue_type_id: type,
  });
  expect(loadCreationDraft(actor, project)).toEqual({
    title: 'Revisar convite',
    description: 'Texto',
    issue_type_id: type,
  });
});

it('drops an empty draft, another actor’s drafts and drafts after the session ends', () => {
  saveCreationDraft(actor, project, { title: 'a', description: '' });
  saveCreationDraft(actor, project, { title: '', description: '' });
  expect(loadCreationDraft(actor, project)).toBeUndefined();
  saveCreationDraft(other, project, { title: 'b', description: '' });
  expect(loadCreationDraft(actor, project)).toBeUndefined();
  expect(loadCreationDraft(other, project)).toBeUndefined();
  saveCreationDraft(actor, project, { title: 'c', description: '' });
  notifySessionEnded();
  expect(loadCreationDraft(actor, project)).toBeUndefined();
});

it('removes a confirmed draft, ignores corrupt records and survives missing storage', () => {
  saveCreationDraft(actor, project, { title: 'd', description: '' });
  removeCreationDraft(actor, project);
  expect(loadCreationDraft(actor, project)).toBeUndefined();
  globalThis.sessionStorage.setItem(
    `puxiri:issue-creation-draft:v1:${actor}:${project}`,
    '{"title":1}',
  );
  expect(loadCreationDraft(actor, project)).toBeUndefined();
  clearCreationDrafts();
  Object.defineProperty(globalThis, 'sessionStorage', {
    get() {
      throw new Error('blocked');
    },
    configurable: true,
  });
  expect(() =>
    saveCreationDraft(actor, project, { title: 'e', description: '' }),
  ).not.toThrow();
  expect(loadCreationDraft(actor, project)).toBeUndefined();
});

it('keeps a pending request beside its draft and ignores edits until it is settled', () => {
  const key = '01a25917-654f-779d-8392-de06aaabdcdb';
  savePendingCreation(actor, project, {
    key,
    input: { title: 'Enviada', description: 'Texto' },
  });
  saveCreationDraft(actor, project, { title: 'Editada', description: '' });
  expect(loadCreationDraft(actor, project)).toEqual({
    title: 'Enviada',
    description: 'Texto',
  });
  expect(loadPendingCreation(actor, project)).toEqual({
    key,
    input: { title: 'Enviada', description: 'Texto' },
  });
  removeCreationDraft(actor, project);
  expect(loadPendingCreation(actor, project)).toBeUndefined();
});
