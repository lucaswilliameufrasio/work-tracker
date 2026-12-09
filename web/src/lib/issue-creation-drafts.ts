import { uuid } from './issue-transport.ts';
import {
  serializeIssueCreationInput,
  type IssueCreationInput,
} from './issue-creation.ts';
import { onSessionEnded } from './session-lifecycle.ts';

/**
 * Drafts of new issues, kept in this tab's session storage so that switching
 * windows, closing the dialog or reloading does not lose what was typed.
 * One draft per actor and project; a draft of another actor is dropped when
 * read, and every draft is dropped when the session ends (sign-out, expiry or
 * revocation). Storage is a convenience: when it is unavailable the form
 * still works, without a draft.
 *
 * A submitted request whose outcome is unknown is kept beside the draft with
 * its idempotency key, so that after a reload the screen offers the same
 * request again instead of a fresh one that could create a duplicate.
 */
const PREFIX = 'puxiri:issue-creation-draft:v1:';
const MAX_RECORD_BYTES = 512 * 1024;

export type IssueCreationDraft = {
  title: string;
  description: string;
  issue_type_id?: string;
};

export type PendingCreation = { key: string; input: IssueCreationInput };

type StoredDraft = IssueCreationDraft & { pending?: PendingCreation };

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

function readStored(actor: string, project: string): StoredDraft | undefined {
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
    let pending: PendingCreation | undefined;
    if ('pending' in value && value.pending !== undefined) {
      const item = value.pending;
      if (
        typeof item !== 'object' ||
        item === null ||
        !('key' in item) ||
        !('input' in item)
      ) {
        throw new Error('Invalid pending creation');
      }
      pending = {
        key: uuid(item.key),
        input: JSON.parse(serializeIssueCreationInput(item.input)),
      };
    }
    return {
      title: value.title,
      description: value.description,
      ...(type === undefined ? {} : { issue_type_id: type }),
      ...(pending === undefined ? {} : { pending }),
    };
  } catch {
    removeCreationDraft(actor, project);
    return undefined;
  }
}

function writeStored(actor: string, project: string, value: StoredDraft): void {
  const store = source();
  if (store === undefined) {
    return;
  }
  try {
    const encoded = JSON.stringify(value);
    if (new TextEncoder().encode(encoded).byteLength > MAX_RECORD_BYTES) {
      return;
    }
    store.setItem(keyFor(actor, project), encoded);
  } catch {
    return;
  }
}

export function loadCreationDraft(
  actor: string,
  project: string,
): IssueCreationDraft | undefined {
  const stored = readStored(actor, project);
  if (stored === undefined) {
    return undefined;
  }
  return {
    title: stored.title,
    description: stored.description,
    ...(stored.issue_type_id === undefined
      ? {}
      : { issue_type_id: stored.issue_type_id }),
  };
}

/** The unconfirmed request kept for this actor and project, if any. */
export function loadPendingCreation(
  actor: string,
  project: string,
): PendingCreation | undefined {
  return readStored(actor, project)?.pending;
}

/**
 * Keep a submitted request until its outcome is known. The draft keeps the
 * text that was sent, so the form never offers it as a new request.
 */
export function savePendingCreation(
  actor: string,
  project: string,
  pending: PendingCreation,
): void {
  writeStored(actor, project, {
    title: pending.input.title,
    description: pending.input.description ?? '',
    ...(pending.input.issue_type_id === undefined
      ? {}
      : { issue_type_id: pending.input.issue_type_id }),
    pending,
  });
}

export function saveCreationDraft(
  actor: string,
  project: string,
  draft: IssueCreationDraft,
): void {
  // An unconfirmed request is never replaced by edits.
  if (readStored(actor, project)?.pending !== undefined) {
    return;
  }
  if (draft.title === '' && draft.description === '') {
    removeCreationDraft(actor, project);
    return;
  }
  writeStored(actor, project, draft);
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
