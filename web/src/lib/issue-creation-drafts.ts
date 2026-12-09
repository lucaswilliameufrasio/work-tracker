import { uuid } from './issue-transport.ts';
import { onSessionEnded } from './session-lifecycle.ts';

/**
 * Drafts of new issues, kept in this tab's session storage so that switching
 * windows, closing the dialog or reloading does not lose what was typed.
 * One draft per actor and project; a draft of another actor is dropped when
 * read, and every draft is dropped when the session ends (sign-out, expiry or
 * revocation). Storage is a convenience: when it is unavailable the form
 * still works, without a draft.
 */
const PREFIX = 'puxiri:issue-creation-draft:v1:';
const MAX_RECORD_BYTES = 512 * 1024;

export type IssueCreationDraft = {
  title: string;
  description: string;
  issue_type_id?: string;
};

function source(): Storage | undefined {
  try {
    const result = globalThis.sessionStorage;
    return result !== undefined && typeof result.getItem === 'function'
      ? result
      : undefined;
  } catch {
    return undefined;
  }
}

function keyFor(actor: string, project: string): string {
  return `${PREFIX}${uuid(actor)}:${uuid(project)}`;
}

function removeMatching(matches: (key: string) => boolean): void {
  const store = source();
  if (store === undefined) {
    return;
  }
  try {
    const keys: string[] = [];
    for (let index = 0; index < store.length; index += 1) {
      const key = store.key(index);
      if (key?.startsWith(PREFIX) && matches(key)) {
        keys.push(key);
      }
    }
    for (const key of keys) {
      store.removeItem(key);
    }
  } catch {
    return;
  }
}

export function loadCreationDraft(
  actor: string,
  project: string,
): IssueCreationDraft | undefined {
  const own = `${PREFIX}${uuid(actor)}:`;
  removeMatching((key) => !key.startsWith(own));
  const store = source();
  if (store === undefined) {
    return undefined;
  }
  try {
    const raw = store.getItem(keyFor(actor, project));
    if (raw === null || raw.length > MAX_RECORD_BYTES) {
      return undefined;
    }
    const value: unknown = JSON.parse(raw);
    if (
      typeof value !== 'object' ||
      value === null ||
      !('title' in value) ||
      !('description' in value) ||
      typeof value.title !== 'string' ||
      typeof value.description !== 'string'
    ) {
      return undefined;
    }
    const type =
      'issue_type_id' in value && typeof value.issue_type_id === 'string'
        ? uuid(value.issue_type_id)
        : undefined;
    return {
      title: value.title,
      description: value.description,
      ...(type === undefined ? {} : { issue_type_id: type }),
    };
  } catch {
    removeCreationDraft(actor, project);
    return undefined;
  }
}

export function saveCreationDraft(
  actor: string,
  project: string,
  draft: IssueCreationDraft,
): void {
  if (draft.title === '' && draft.description === '') {
    removeCreationDraft(actor, project);
    return;
  }
  const store = source();
  if (store === undefined) {
    return;
  }
  try {
    const encoded = JSON.stringify(draft);
    if (new TextEncoder().encode(encoded).byteLength > MAX_RECORD_BYTES) {
      return;
    }
    store.setItem(keyFor(actor, project), encoded);
  } catch {
    return;
  }
}

export function removeCreationDraft(actor: string, project: string): void {
  try {
    const key = keyFor(actor, project);
    removeMatching((candidate) => candidate === key);
  } catch {
    return;
  }
}

export function clearCreationDrafts(): void {
  removeMatching(() => true);
}

onSessionEnded(clearCreationDrafts);
