<script lang="ts">
  import { onDestroy } from 'svelte';
  import { getIssueTypePage, type ProjectIssueType } from './project-catalogs';
  import { loadFields, putFields } from './custom-fields';
  let { project }: { project: string } = $props();
  let items = $state<ProjectIssueType[]>([]);
  let cursor = $state<string | undefined>();
  let loaded = $state(false);
  let manage = $state(false);
  let busy = $state(false);
  let message = $state('');
  let selected = $state<ProjectIssueType | null>(null);
  let name = $state('');
  let archived = $state(false);
  const controller = new AbortController();
  onDestroy(() => controller.abort());
  async function page(after?: string) {
    const result = await getIssueTypePage(
      project,
      { page_size: 100, cursor: after, include_archived: true },
      controller.signal,
    );
    items = after ? [...items, ...result.data] : result.data;
    cursor = result.next_cursor;
  }
  async function load() {
    manage = (await loadFields(project, controller.signal)).manage;
    await page();
    loaded = true;
  }
  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true;
    message = '';
    try {
      await action();
    } catch {
      message =
        'Não foi possível confirmar a operação. Atualize os tipos antes de tentar novamente.';
    } finally {
      busy = false;
    }
  }
  function edit(item: ProjectIssueType | null) {
    selected = item;
    name = item?.name ?? '';
    archived = !!item?.archived_at;
  }
  async function save() {
    await putFields(
      `/api/v1/projects/${project}/issue-types/${selected?.id ?? globalThis.crypto.randomUUID()}`,
      {
        name,
        archived,
        previous: selected
          ? { name: selected.name, archived_at: selected.archived_at ?? null }
          : null,
      },
      controller.signal,
    );
    edit(null);
    await page();
    message = 'Tipo salvo.';
  }
</script>

<details
  ontoggle={(e) => {
    if (e.currentTarget.open && !loaded) void run(load);
  }}
>
  <summary>Tipos de issue</summary>
  {#if message}<p role="status">{message}</p>{/if}
  {#if loaded}
    <ul>
      {#each items as item (item.id)}<li>
          {item.name}{item.archived_at ? ' (arquivado)' : ''}
          {#if manage}<button disabled={busy} onclick={() => edit(item)}
              >Editar tipo {item.name}</button
            >{/if}
        </li>{/each}
    </ul>
    {#if cursor}<button disabled={busy} onclick={() => run(() => page(cursor))}
        >Mais tipos de issue</button
      >{/if}
    {#if manage}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void run(save);
        }}
      >
        <label
          >Nome do tipo <input
            required
            maxlength="80"
            bind:value={name}
          /></label
        >
        {#if selected && selected.system_key !== 'task'}<label
            ><input type="checkbox" bind:checked={archived} />Arquivar tipo</label
          >{/if}
        <button disabled={busy}
          >{selected ? 'Salvar tipo' : 'Criar tipo'}</button
        >
        {#if selected}<button type="button" onclick={() => edit(null)}
            >Cancelar</button
          >{/if}
      </form>
    {/if}
  {/if}
  {#if message}<button disabled={busy} onclick={() => run(load)}
      >Atualizar tipos</button
    >{/if}
</details>
