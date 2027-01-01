import { getProjectPage } from './projects.ts';

const names = new Map<string, string>();

/**
 * The name of a project the actor can open, for page headers. Reads at most
 * a few pages of the actor's own project list and remembers what it saw, so
 * moving between a project's board, list and issues costs one lookup.
 */
export async function projectName(
  projectId: string,
  signal: AbortSignal,
  maxPages = 5,
): Promise<string | undefined> {
  const known = names.get(projectId);
  if (known !== undefined) {
    return known;
  }
  let cursor: string | undefined;
  for (let page = 0; page < maxPages; page += 1) {
    const result = await getProjectPage(cursor, true, signal);
    for (const project of result.data) {
      names.set(project.id, project.name);
    }
    const found = names.get(projectId);
    if (found !== undefined || result.next_cursor === undefined) {
      return found;
    }
    cursor = result.next_cursor;
  }
  return undefined;
}
