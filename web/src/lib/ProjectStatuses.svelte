<script lang="ts">
  import { onDestroy } from 'svelte';
  import { loadFields, putFields } from './custom-fields';
  import { getStatusPage, type ProjectStatus } from './project-catalogs';
  let { project }: { project: string } = $props();
  type Settings = {
    name: string;
    category: ProjectStatus['category'];
    position: number;
    board_visible: boolean;
    archived: boolean;
  };
  type Impact = Settings & {
    revision: string;
    active: number;
    trashed: number;
  };
  const blank = (): Settings => ({
    name: '',
    category: 'active',
    position: 0,
    board_visible: true,
    archived: false,
  });
  let settings = $state(blank());
  let impact = $state<Impact | null>(null);
  let selected = $state<ProjectStatus | null>(null);
  let target = $state('');
  let statuses = $state<ProjectStatus[]>([]);
  let cursor = $state<string | undefined>();
  let busy = $state(false),
    loaded = $state(false),
    manager = $state(false),
    notice = $state('');
  const controller = new AbortController();
  onDestroy(() => controller.abort());
  const base = $derived(`/api/v1/projects/${project}/statuses`);
  const needsTarget = $derived(
    settings.archived && impact !== null && impact.active + impact.trashed > 0,
  );
  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true;
    notice = '';
    try {
      await action();
    } catch {
      notice =
        'Não foi possível confirmar a operação. Confira o status e o impacto antes de tentar novamente.';
    } finally {
      busy = false;
    }
  }
  async function page(after?: string) {
    const result = await getStatusPage(
      project,
      { include_archived: true, page_size: 100, cursor: after },
      controller.signal,
    );
    statuses = after ? [...statuses, ...result.data] : result.data;
    cursor = result.next_cursor;
  }
  async function load() {
    manager = (await loadFields(project, controller.signal)).manage;
    await page();
    loaded = true;
  }
  function reset() {
    selected = null;
    impact = null;
    target = '';
    settings = blank();
  }
  async function edit(status: ProjectStatus) {
    const res = await fetch(`${base}/${status.id}/impact`, {
      signal: controller.signal,
      cache: 'no-store',
    });
    if (!res.ok) throw new Error();
    const data: Impact = await res.json();
    selected = status;
    impact = data;
    target = '';
    settings = {
      name: data.name,
      category: data.category,
      position: data.position,
      board_visible: data.board_visible,
      archived: data.archived,
    };
  }
  async function save() {
    await putFields(
      `${base}/${selected?.id ?? globalThis.crypto.randomUUID()}`,
      {
        ...settings,
        ...(impact ? { revision: impact.revision } : {}),
        ...(needsTarget && impact
          ? {
              migration: {
                target,
                active: impact.active,
                trashed: impact.trashed,
              },
            }
          : {}),
      },
      controller.signal,
    );
    reset();
    await page();
    notice = 'Status salvo.';
  }
</script>

<details
  ontoggle={(e) => {
    if (e.currentTarget.open && !loaded) void run(load);
  }}
>
  <summary>Status do projeto</summary>
  {#if notice}<p role="status">{notice}</p>{/if}
  {#if loaded}
    <ul>
      {#each statuses as status (status.id)}<li>
          {status.name}{status.archived_at ? ' (arquivado)' : ''}
          {#if manager}<button
              disabled={busy}
              onclick={() => run(() => edit(status))}
              >Editar status {status.name}</button
            >{/if}
        </li>{/each}
    </ul>
    {#if cursor}<button disabled={busy} onclick={() => run(() => page(cursor))}
        >Carregar mais status</button
      >{/if}
    {#if manager}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void run(save);
        }}
      >
        <fieldset disabled={busy}>
          <legend>{selected ? 'Editar status' : 'Novo status'}</legend>
          <label
            >Nome do status <input
              required
              maxlength="80"
              bind:value={settings.name}
            /></label
          >
          <label for="status-category">Categoria</label>
          <select
            id="status-category"
            bind:value={settings.category}
            disabled={selected?.system_key === 'todo' ||
              !!(impact && impact.active + impact.trashed > 0)}
          >
            <option value="backlog">Pendente</option><option value="active"
              >Em andamento</option
            ><option value="done">Concluído</option><option value="canceled"
              >Cancelado</option
            >
          </select>
          <label
            >Ordem <input
              type="number"
              required
              min="0"
              step="1"
              bind:value={settings.position}
            /></label
          >
          <label
            ><input
              type="checkbox"
              bind:checked={settings.board_visible}
            />Mostrar no quadro</label
          >
          {#if selected && impact}
            <p>
              Issues fora da lixeira: {impact.active}. Na lixeira: {impact.trashed}.
            </p>
            {#if selected.system_key !== 'todo'}<label
                ><input
                  type="checkbox"
                  bind:checked={settings.archived}
                />Arquivar status</label
              >{/if}
            {#if needsTarget}
              <label for="migration-target">Mover todas essas issues para</label
              >
              <select id="migration-target" required bind:value={target}
                ><option value="">Escolha o destino</option>
                {#each statuses.filter((s) => !s.archived_at && s.id !== selected?.id) as status (status.id)}<option
                    value={status.id}>{status.name}</option
                  >{/each}
              </select>
              <p>
                As issues na lixeira continuam excluídas. A migração registra
                histórico sem enviar emails de atividade.
              </p>
            {/if}
          {/if}
          <button
            >{needsTarget
              ? 'Confirmar migração e arquivar'
              : selected
                ? 'Salvar status'
                : 'Criar status'}</button
          >
          {#if selected}<button type="button" onclick={reset}
              >Cancelar edição</button
            >{/if}
        </fieldset>
      </form>
    {/if}
  {/if}
  {#if !loaded && notice}<button onclick={() => run(load)}
      >Recarregar status</button
    >{/if}
</details>
