<script lang="ts">
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import { onDestroy } from 'svelte';
  import { SvelteURLSearchParams } from 'svelte/reactivity';
  let {
    project,
    priorities,
  }: { project: string; priorities: Record<string, string> } = $props();
  const categories: Record<string, string> = $derived({
    backlog: m.backlog({}, { locale: $locale }),
    active: m.in_progress({}, { locale: $locale }),
    done: m.done({}, { locale: $locale }),
    canceled: m.canceled_2({}, { locale: $locale }),
  });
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
  <summary>{m.result_counts({}, { locale: $locale })}</summary>
  {#if busy}<p role="status">
      {m.counting_issues({}, { locale: $locale })}
    </p>{/if}
  {#if error}<p role="alert">
      {m.could_not_load_the_counts({}, { locale: $locale })}
    </p>
    <button onclick={load}>{m.try_again({}, { locale: $locale })}</button>{/if}
  {#if summary}
    <p>
      {m.total_issues({}, { locale: $locale })}
      {summary.total.toLocaleString($locale)}
    </p>
    {#if summary.total > 0}
      <h3>{m.by_priority({}, { locale: $locale })}</h3>
      <ul>
        {#each Object.entries(summary.priority) as [key, count] (key)}<li>
            {priorities[key]}: {count.toLocaleString($locale)}
          </li>{/each}
      </ul>
      <h3>{m.by_status_category({}, { locale: $locale })}</h3>
      <ul>
        {#each Object.entries(summary.status_category) as [key, count] (key)}<li
          >
            {categories[key]}: {count.toLocaleString($locale)}
          </li>{/each}
      </ul>
    {/if}
  {/if}
</details>
