<script lang="ts">
  import { onDestroy } from 'svelte';
  import { getCurrentSession } from './sessions';

  let {
    project,
    issue,
    filter,
  }: { project: string; issue?: string; filter?: string } = $props();
  type Label = { id: string; name: string; color: string; archived: boolean };
  const palette = [
    'gray',
    'blue',
    'green',
    'yellow',
    'orange',
    'red',
    'purple',
    'pink',
  ];
  let labels = $state<Label[]>([]);
  let applied = $state<string[]>([]);
  let manage = $state(false);
  let assign = $state(false);
  let busy = $state(false);
  let loaded = $state(false);
  let notice = $state('');
  let name = $state('');
  let color = $state('blue');
  let editing = $state('');
  const controller = new AbortController();
  onDestroy(() => controller.abort());
  const base = $derived(`/api/v1/projects/${project}`);

  async function read(path: string) {
    const response = await fetch(path, {
      signal: controller.signal,
      cache: 'no-store',
    });
    if (!response.ok) throw new Error();
    return response.json();
  }
  async function refresh() {
    const catalog = await read(`${base}/labels`);
    labels = catalog.labels;
    manage = catalog.manage;
    assign = catalog.assign;
    if (issue) applied = (await read(`${base}/issues/${issue}/labels`)).labels;
    loaded = true;
  }
  async function load() {
    if (busy) return;
    busy = true;
    notice = '';
    try {
      await refresh();
    } catch {
      notice = 'Não foi possível carregar as labels.';
    } finally {
      busy = false;
    }
  }
  async function save(path: string, payload: object) {
    if (busy) return;
    busy = true;
    notice = '';
    try {
      const session = await getCurrentSession(controller.signal);
      const response = await fetch(path, {
        method: 'PUT',
        headers: {
          'content-type': 'application/json',
          'x-csrf-token': session.csrf_token,
        },
        body: JSON.stringify(payload),
        signal: controller.signal,
      });
      if (!response.ok) throw new Error();
      await refresh();
      editing = '';
      name = '';
      notice = 'Alteração salva.';
    } catch {
      notice =
        'Não foi possível confirmar a alteração. Atualize as labels antes de tentar novamente.';
    } finally {
      busy = false;
    }
  }
</script>

<details
  ontoggle={(event) => {
    if (event.currentTarget.open && !loaded) void load();
  }}
>
  <summary>Labels do projeto</summary>
  {#if busy}<p role="status">Carregando…</p>{/if}
  {#if notice}<p role="status">{notice}</p>
    <button disabled={busy} onclick={load}>Atualizar labels</button>{/if}
  {#if loaded}
    {#if !issue && filter}<a href={`/projects/${project}/board`}
        >Limpar filtro de label</a
      >{/if}
    {#if !labels.length}<p>Nenhuma label cadastrada.</p>{/if}
    <ul>
      {#each labels as label (label.id)}
        {#if !label.archived || applied.includes(label.id) || manage || filter === label.id}
          <li>
            <span>{label.name}{label.archived ? ' (arquivada)' : ''}</span>
            {#if !issue}
              <a href={`/projects/${project}/board?label_id=${label.id}`}
                >Filtrar quadro por {label.name}</a
              >
            {:else if assign && (!label.archived || applied.includes(label.id))}
              <button
                disabled={busy}
                aria-pressed={applied.includes(label.id)}
                onclick={() =>
                  save(`${base}/issues/${issue}/labels/${label.id}`, {
                    applied: !applied.includes(label.id),
                  })}
              >
                {applied.includes(label.id) ? 'Remover' : 'Aplicar'}
                {label.name}
              </button>
            {:else if applied.includes(label.id)}
              · aplicada{/if}
            {#if manage && !issue}
              <button
                disabled={busy}
                onclick={() => {
                  editing = label.id;
                  name = label.name;
                  color = label.color;
                }}>Editar {label.name}</button
              >
              <button
                disabled={busy}
                onclick={() =>
                  save(`${base}/labels/${label.id}`, {
                    name: label.name,
                    color: label.color,
                    archived: !label.archived,
                  })}
                >{label.archived ? 'Reativar' : 'Arquivar'} {label.name}</button
              >
            {/if}
          </li>
        {/if}
      {/each}
    </ul>
    {#if manage && !issue}
      <form
        onsubmit={(event) => {
          event.preventDefault();
          void save(
            `${base}/labels/${editing || globalThis.crypto.randomUUID()}`,
            {
              name,
              color,
              archived: labels.find((l) => l.id === editing)?.archived ?? false,
            },
          );
        }}
      >
        <label
          >Nome da label <input
            bind:value={name}
            required
            maxlength="64"
          /></label
        >
        <label
          >Cor <select bind:value={color}
            >{#each palette as option (option)}<option value={option}
                >{option}</option
              >{/each}</select
          ></label
        >
        <button disabled={busy}
          >{editing ? 'Salvar label' : 'Criar label'}</button
        >
        {#if editing}<button
            type="button"
            onclick={() => {
              editing = '';
              name = '';
            }}>Cancelar</button
          >{/if}
      </form>
    {/if}
  {/if}
</details>
