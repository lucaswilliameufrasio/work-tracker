<script lang="ts">
  import { onDestroy } from 'svelte';
  import { SvelteURLSearchParams } from 'svelte/reactivity';
  let {
    project,
    priorities,
  }: { project: string; priorities: Record<string, string> } = $props();
  const categories: Record<string, string> = {
    backlog: 'Pendente',
    active: 'Em andamento',
    done: 'Concluído',
    canceled: 'Cancelado',
  };
  type Summary = {
    total: number;
    priority: Record<string, number>;
    status_category: Record<string, number>;
  };
  let summary = $state<Summary | null>(null);
  let busy = $state(false),
    error = $state(false);
  const controller = new AbortController();
  onDestroy(() => controller.abort());
  async function load() {
    if (busy) return;
    busy = true;
    error = false;
    try {
      const params = new SvelteURLSearchParams(globalThis.location.search);
      params.delete('cursor');
      params.set('facets', 'true');
      params.set('page_size', '1');
      const response = await fetch(
        `/api/v1/projects/${project}/issues/search?${params}`,
        { signal: controller.signal, cache: 'no-store' },
      );
      if (!response.ok) throw new Error();
      summary = (await response.json()).facets;
    } catch {
      summary = null;
      error = true;
    } finally {
      busy = false;
    }
  }
</script>

<details
  ontoggle={(e) => {
    if (e.currentTarget.open && !summary) void load();
  }}
>
  <summary>Contagens dos resultados</summary>
  {#if busy}<p role="status">Contando issues…</p>{/if}
  {#if error}<p role="alert">Não foi possível consultar as contagens.</p>
    <button onclick={load}>Tentar novamente</button>{/if}
  {#if summary}
    <p>Total de issues: {summary.total}</p>
    {#if summary.total > 0}
      <h3>Por prioridade</h3>
      <ul>
        {#each Object.entries(summary.priority) as [key, count] (key)}<li>
            {priorities[key]}: {count}
          </li>{/each}
      </ul>
      <h3>Por categoria de status</h3>
      <ul>
        {#each Object.entries(summary.status_category) as [key, count] (key)}<li
          >
            {categories[key]}: {count}
          </li>{/each}
      </ul>
    {/if}
  {/if}
</details>
