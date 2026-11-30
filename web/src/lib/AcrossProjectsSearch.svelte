<script lang="ts">
  import { onDestroy } from 'svelte';
  import { SvelteURLSearchParams } from 'svelte/reactivity';
  import {
    parseIssueSummary,
    validateIssueSearchCursor,
    type IssueSummary,
  } from './issues';
  let draft = $state(''),
    query = $state(''),
    cursor = $state<string | undefined>();
  let items = $state<IssueSummary[]>([]);
  let total = $state<number | null>(null),
    busy = $state(false),
    error = $state(false);
  const controller = new AbortController();
  onDestroy(() => controller.abort());
  async function search(more: boolean) {
    if (busy) return;
    if (!more) {
      query = draft.trim();
      items = [];
      cursor = undefined;
      total = null;
    }
    if (!query) return;
    busy = true;
    error = false;
    try {
      const params = new SvelteURLSearchParams({
        q: query,
        page_size: '20',
        facets: String(!more),
      });
      if (more && cursor) params.set('cursor', cursor);
      const res = await fetch(`/api/v1/issues/search?${params}`, {
        signal: controller.signal,
        cache: 'no-store',
      });
      if (!res.ok) throw new Error();
      const page = await res.json();
      const rows = page.data.map((row: { project_id: string }) =>
        parseIssueSummary(row, row.project_id),
      );
      const next = page.has_more
        ? validateIssueSearchCursor(page.next_cursor)
        : undefined;
      if (!more) total = page.facets.total;
      items = [...items, ...rows];
      cursor = next;
    } catch {
      items = [];
      cursor = undefined;
      total = null;
      error = true;
    } finally {
      busy = false;
    }
  }
</script>

<section aria-label="Busca entre projetos">
  <form
    onsubmit={(e) => {
      e.preventDefault();
      void search(false);
    }}
  >
    <label for="across-projects">Buscar issues nos meus projetos</label>
    <input
      id="across-projects"
      type="search"
      required
      maxlength="256"
      bind:value={draft}
    />
    <button disabled={busy}>Buscar entre projetos</button>
  </form>
  {#if busy}<p role="status">Buscando issues…</p>{/if}
  {#if error}<p role="alert">
      Não foi possível consultar os projetos. Tente novamente.
    </p>{/if}
  {#if total !== null}
    <p role="status">Issues encontradas: {total}</p>
    <ul>
      {#each items as issue (issue.id)}<li>
          <a href={`/projects/${issue.project_id}/issues/${issue.issue_number}`}
            >{issue.issue_key} · {issue.title}</a
          >
        </li>{/each}
    </ul>
    {#if cursor}<button disabled={busy} onclick={() => search(true)}
        >Mais resultados entre projetos</button
      >{/if}
  {/if}
</section>
