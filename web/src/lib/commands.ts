// Command palette model: filtering and keyboard sequences, kept free of the
// DOM so it can be tested directly.

export type Command = {
  id: string;
  group: string;
  label: string;
  href: string;
  keywords?: string;
  shortcut?: string;
};

function normalize(value: string): string {
  return value
    .normalize('NFD')
    .replace(/\p{Diacritic}/gu, '')
    .toLowerCase()
    .trim();
}

/** Commands whose label or keywords contain every word of the query. */
export function filterCommands(commands: Command[], query: string): Command[] {
  const words = normalize(query).split(/\s+/).filter(Boolean);
  if (words.length === 0) {
    return commands;
  }
  return commands.filter((command) => {
    const text = normalize(`${command.label} ${command.keywords ?? ''}`);
    return words.every((word) => text.includes(word));
  });
}

/** The project a path belongs to, for project-scoped commands. */
export function projectFromPath(pathname: string): string | undefined {
  const match =
    /^\/projects\/([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})(\/|$)/i.exec(
      pathname,
    );
  return match?.[1];
}

/** Whether a key press belongs to a text field and must not run a shortcut. */
export function isTyping(target: EventTarget | null): boolean {
  if (!(target instanceof globalThis.HTMLElement)) {
    return false;
  }
  if (target.isContentEditable) {
    return true;
  }
  const tag = target.tagName;
  if (tag === 'TEXTAREA' || tag === 'SELECT') {
    return true;
  }
  if (tag !== 'INPUT') {
    return false;
  }
  const type = (target as globalThis.HTMLInputElement).type;
  return !['checkbox', 'radio', 'button', 'submit', 'reset'].includes(type);
}

/**
 * Two-key sequences such as "g p". Returns the bound value once the second
 * key arrives within the window, and forgets a pending first key after it.
 */
export function createSequence(
  bindings: Record<string, string>,
  windowMs = 1200,
  now: () => number = () => Date.now(),
) {
  let pending: { key: string; at: number } | undefined;
  return (key: string): string | undefined => {
    const lower = key.toLowerCase();
    if (pending !== undefined && now() - pending.at <= windowMs) {
      const bound = bindings[`${pending.key} ${lower}`];
      pending = undefined;
      if (bound !== undefined) {
        return bound;
      }
    }
    if (Object.keys(bindings).some((chord) => chord.startsWith(`${lower} `))) {
      pending = { key: lower, at: now() };
      return undefined;
    }
    pending = undefined;
    return bindings[lower];
  };
}
