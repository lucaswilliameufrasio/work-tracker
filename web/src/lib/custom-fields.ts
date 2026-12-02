import { getCurrentSession } from './sessions.ts';
export type CustomValue = string | boolean | string[] | null;
export type Values = Record<string, CustomValue>;
export type FieldKind =
  'text' | 'integer' | 'date' | 'boolean' | 'single_choice' | 'multiple_choice';
export const kinds: Record<FieldKind, string> = {
  text: 'Texto',
  integer: 'Inteiro',
  date: 'Data',
  boolean: 'Sim ou não',
  single_choice: 'Opção única',
  multiple_choice: 'Múltipla escolha',
};
export type Choice = { id: string; name: string; archived: boolean };
export type Field = {
  id: string;
  name: string;
  kind: FieldKind;
  options: Choice[];
  required: boolean;
  visible_on_card: boolean;
  archived: boolean;
  version: string;
};
export type Catalog = { fields: Field[]; manage: boolean; edit: boolean };
export async function loadFields(
  project: string,
  signal: AbortSignal,
): Promise<Catalog> {
  const response = await fetch(`/api/v1/projects/${project}/fields`, {
    cache: 'no-store',
    signal,
  });
  if (!response.ok) throw new Error();
  return response.json();
}
export class PutRequestError extends Error {
  constructor(readonly status: number) {
    super(`Request failed (${status})`);
  }
}
export async function putFields(
  path: string,
  body: object,
  signal: AbortSignal,
): Promise<void> {
  const session = await getCurrentSession(signal);
  const response = await fetch(path, {
    method: 'PUT',
    headers: {
      'content-type': 'application/json',
      'x-csrf-token': session.csrf_token,
    },
    body: JSON.stringify(body),
    signal,
  });
  if (!response.ok) throw new PutRequestError(response.status);
}
