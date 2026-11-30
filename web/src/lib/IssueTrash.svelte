<script lang="ts">
  import { onDestroy } from 'svelte';
  import {
    loadFields,
    putFields,
    type Catalog,
    type Values,
  } from './custom-fields';
  import FieldInputs from './FieldInputs.svelte';
  let {
    project,
    issue,
    version,
    trashed = false,
  }: {
    project: string;
    issue?: string;
    version?: string;
    trashed?: boolean;
  } = $props();
  type Item = { issue_number: string; title: string; trashed_at: string };
  let items = $state<Item[]>([]);
  let catalog = $state<Catalog | null>(null);
  let values = $state<Values>({});
  let openIssue = $state(false);
  let confirmPurge = $state(false);
  let loaded = $state(false);
  let busy = $state(false);
  let notice = $state('');
  const controller = new AbortController();
  onDestroy(() => controller.abort());
  const base = $derived(`/api/v1/projects/${project}`);
  async function read(path: string) {
    const res = await fetch(path, {
      signal: controller.signal,
      cache: 'no-store',
    });
    if (!res.ok) throw new Error();
    return res.json();
  }
  async function load() {
    if (busy) return;
    busy = true;
    notice = '';
    try {
      if (!issue) {
        items = (await read(`${base}/trash`)).issues;
      } else {
        catalog = await loadFields(project, controller.signal);
        if (trashed) {
          const data = await read(`${base}/issues/${issue}/fields`);
          values = data.values;
          openIssue = data.open;
        }
      }
      loaded = true;
    } catch {
      notice = 'Não foi possível carregar a lixeira.';
    } finally {
      busy = false;
    }
  }
  async function change(action: 'restore' | 'trash' | 'purge') {
    if (busy) return;
    busy = true;
    notice = '';
    try {
      const fields = Object.fromEntries(
        Object.entries(values).filter(([id]) =>
          catalog?.fields.some((f) => !f.archived && f.id === id),
        ),
      );
      await putFields(
        `${base}/issues/${issue}/trash`,
        {
          action,
          expected_version: version,
          ...(action === 'restore' ? { custom_fields: fields } : {}),
        },
        controller.signal,
      );
      globalThis.location.assign(
        `/projects/${project}/issues${action === 'purge' ? '' : `/${issue}`}`,
      );
    } catch {
      notice =
        'Não foi possível confirmar a alteração. Recarregue a issue e verifique os campos obrigatórios.';
    } finally {
      busy = false;
    }
  }
</script>

<details
  ontoggle={(e) => {
    if (e.currentTarget.open && !loaded) void load();
  }}
>
  <summary>Lixeira do projeto</summary>
  {#if notice}<p role="alert">{notice}</p>{/if}
  {#if busy}<p role="status">Carregando…</p>{/if}
  {#if loaded && !issue}
    {#if !items.length}<p>A lixeira está vazia.</p>{/if}
    <ul>
      {#each items as item (item.issue_number)}<li>
          <a href={`/projects/${project}/issues/${item.issue_number}`}
            >#{item.issue_number} · {item.title}</a
          >
        </li>{/each}
    </ul>
  {:else if loaded && issue && catalog?.edit}
    {#if trashed}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void change('restore');
        }}
      >
        <FieldInputs
          fields={catalog.fields.filter((f) => f.required)}
          bind:values
          strict={openIssue}
        />
        <button disabled={busy}>Restaurar issue</button>
      </form>
      {#if catalog.manage}
        {#if confirmPurge}
          <p>Excluir permanentemente esta issue e seus comentários?</p>
          <button disabled={busy} onclick={() => change('purge')}
            >Confirmar exclusão permanente</button
          >
          <button disabled={busy} onclick={() => (confirmPurge = false)}
            >Cancelar</button
          >
        {:else}<button onclick={() => (confirmPurge = true)}
            >Excluir permanentemente</button
          >{/if}
      {/if}
    {:else}<button disabled={busy} onclick={() => change('trash')}
        >Enviar para a lixeira</button
      >{/if}
  {/if}
  {#if !issue || !loaded}<button disabled={busy} onclick={load}
      >Atualizar lixeira</button
    >{/if}
</details>
