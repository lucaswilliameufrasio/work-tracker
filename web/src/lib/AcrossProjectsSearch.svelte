<script lang="ts">
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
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

<section aria-label={m.cross_project_search({}, { locale: $locale })}>
  <form
    onsubmit={(e) => {
      e.preventDefault();
      void search(false);
    }}
  >
    <label for="across-projects"
      >{m.search_for_issues_in_my_projects({}, { locale: $locale })}</label
    >
    <input
      id="across-projects"
      type="search"
      required
      maxlength="256"
      bind:value={draft}
    />
    <button disabled={busy}
      >{m.search_across_projects({}, { locale: $locale })}</button
    >
  </form>
  {#if busy}<p role="status">
      {m.searching_issues({}, { locale: $locale })}
    </p>{/if}
  {#if error}<p role="alert">
      {m.could_not_search_the_projects_try_again({}, { locale: $locale })}
    </p>{/if}
  {#if total !== null}
    <p role="status">
      {m.issues_found({}, { locale: $locale })}
      {total.toLocaleString($locale)}
    </p>
    <ul>
      {#each items as issue (issue.id)}<li>
          <a href={`/projects/${issue.project_id}/issues/${issue.issue_number}`}
            >{issue.issue_key} · {issue.title}</a
          >
        </li>{/each}
    </ul>
    {#if cursor}<button disabled={busy} onclick={() => search(true)}
        >{m.more_cross_project_results({}, { locale: $locale })}</button
      >{/if}
  {/if}
</section>

<style>
  form {
    display: grid;
    max-width: 36rem;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 6px 8px;
  }

  label {
    grid-column: 1 / -1;
    color: var(--muted);
    font-size: 0.75rem;
    font-weight: 500;
  }

  @media (max-width: 480px) {
    form {
      grid-template-columns: minmax(0, 1fr);
    }

    button {
      justify-self: start;
    }
  }
</style>
