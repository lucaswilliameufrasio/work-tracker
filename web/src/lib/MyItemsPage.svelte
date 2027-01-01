<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { listAssignedIssues } from './my-items.ts';
  import { IssueRequestError } from './issue-transport.ts';
  import type { IssueSummary } from './issues.ts';
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';

  let { setupRequired }: { setupRequired: boolean } = $props();

  type View =
    | { type: 'loading' }
    | {
        type: 'ready' | 'loading-more' | 'more-failed';
        items: IssueSummary[];
        nextCursor?: string;
        // Today in the organization timezone, from the latest page.
        today: string;
      }
    | { type: 'signed-out' }
    | { type: 'unavailable' };

  type Announcement =
    | { type: 'none' }
    | { type: 'loading-more' }
    | { type: 'loaded'; count: number };

  let view = $state<View>({ type: 'loading' });
  let announcement = $state<Announcement>({ type: 'none' });
  let list = $state<globalThis.HTMLUListElement>();
  let todayList = $state<globalThis.HTMLUListElement>();
  // Every loaded page, split by the organization's day; API order is kept.
  const groups = $derived.by(() => {
    if (!('items' in view)) {
      return { dueToday: [], others: [] };
    }
    const today = view.today;
    return {
      dueToday: view.items.filter((issue) => issue.due_date === today),
      others: view.items.filter((issue) => issue.due_date !== today),
    };
  });
  const dueToday = $derived(groups.dueToday);
  const others = $derived(groups.others);
  // The same names the project's issue list shows next to each issue.
  const priorities = $derived({
    low: m.low({}, { locale: $locale }),
    medium: m.medium({}, { locale: $locale }),
    high: m.high({}, { locale: $locale }),
    urgent: m.urgent({}, { locale: $locale }),
  });
  const controller = new AbortController();

  onMount(() => {
    if (!setupRequired) {
      void load();
    }
    return () => controller.abort();
  });

  async function load(): Promise<void> {
    view = { type: 'loading' };
    try {
      const page = await listAssignedIssues(controller.signal);
      if (!controller.signal.aborted) {
        view = {
          type: 'ready',
          items: page.data,
          today: page.today,
          ...(page.next_cursor === undefined
            ? {}
            : { nextCursor: page.next_cursor }),
        };
      }
    } catch (error) {
      if (!controller.signal.aborted) {
        view =
          error instanceof IssueRequestError && error.status === 401
            ? { type: 'signed-out' }
            : { type: 'unavailable' };
      }
    }
  }

  async function loadMore(): Promise<void> {
    // A click or Enter while a page is in flight must not send another request.
    if (
      (view.type !== 'ready' && view.type !== 'more-failed') ||
      view.nextCursor === undefined
    ) {
      return;
    }
    const previousItems = view.items;
    const cursor = view.nextCursor;
    const previousToday = view.today;
    view = {
      type: 'loading-more',
      items: previousItems,
      nextCursor: cursor,
      today: previousToday,
    };
    announcement = { type: 'loading-more' };
    try {
      const page = await listAssignedIssues(controller.signal, cursor);
      if (controller.signal.aborted) {
        return;
      }
      const shownIds = new Set(previousItems.map((issue) => issue.id));
      const added = page.data.filter(
        (issue, index) =>
          !shownIds.has(issue.id) &&
          page.data.findIndex((other) => other.id === issue.id) === index,
      );
      view = {
        type: 'ready',
        items: [...previousItems, ...added],
        today: page.today,
        ...(page.next_cursor === undefined
          ? {}
          : { nextCursor: page.next_cursor }),
      };
      announcement = { type: 'loaded', count: added.length };
      if (page.next_cursor === undefined) {
        // The button is about to disappear; keep keyboard focus in the list.
        // The first new item can land in either group, so find it by id.
        await tick();
        const firstId = added[0]?.id;
        const firstNew =
          firstId === undefined
            ? undefined
            : [
                ...(todayList?.querySelectorAll('a') ?? []),
                ...(list?.querySelectorAll('a') ?? []),
              ].find((link) => link.dataset.issueId === firstId);
        (firstNew ?? list ?? todayList)?.focus();
      }
    } catch (error) {
      if (controller.signal.aborted) {
        return;
      }
      announcement = { type: 'none' };
      view =
        error instanceof IssueRequestError && error.status === 401
          ? { type: 'signed-out' }
          : {
              type: 'more-failed',
              items: previousItems,
              nextCursor: cursor,
              today: previousToday,
            };
    }
  }
</script>

{#snippet item(issue: IssueSummary)}
  <li>
    <a
      href={`/projects/${issue.project_id}/issues/${issue.issue_number}`}
      data-issue-id={issue.id}
    >
      {issue.issue_key}
    </a>
    <span class="title">{issue.title}</span>
    {#if issue.priority !== 'none'}
      <span class="chip" data-priority={issue.priority}
        >{priorities[issue.priority]}</span
      >
    {/if}
    {#if issue.due_date !== undefined || issue.is_overdue}
      {@const dueDate =
        issue.due_date === undefined
          ? undefined
          : new Date(issue.due_date).toLocaleDateString($locale, {
              timeZone: 'UTC',
            })}
      <span class:overdue={issue.is_overdue}
        >{dueDate === undefined
          ? ''
          : m.due_3({ dueDate }, { locale: $locale })}{issue.is_overdue
          ? m.overdue({}, { locale: $locale })
          : ''}</span
      >
    {/if}
  </li>
{/snippet}

<main class="has-page-header">
  <header class="page-header">
    <h1>{m.my_items({}, { locale: $locale })}</h1>
  </header>
  <p class="intro">
    {m.issues_currently_assigned_to_you_in_projects({}, { locale: $locale })}
  </p>
  {#if setupRequired}
    <p role="status">
      {m.set_up_before_viewing_items({}, { locale: $locale })}
    </p>
    <a class="action-primary" href="/"
      >{m.set_up_this_installation({}, { locale: $locale })}</a
    >
  {:else if view.type === 'loading'}
    <p role="status">{m.loading_items({}, { locale: $locale })}</p>
  {:else if view.type === 'signed-out'}
    <p role="status">{m.sign_in_to_view_your_items({}, { locale: $locale })}</p>
    <a class="action-primary" href="/"
      >{m.go_to_sign_in({}, { locale: $locale })}</a
    >
  {:else if view.type === 'unavailable'}
    <p role="status">
      {m.could_not_load_your_items({}, { locale: $locale })}
    </p>
    <button type="button" onclick={() => void load()}
      >{m.try_again_2({}, { locale: $locale })}</button
    >
  {:else if view.items.length === 0}
    <p role="status">
      {m.nothing_open_for_you({}, { locale: $locale })}
    </p>
  {:else}
    {#if dueToday.length > 0}
      <section class="due-today" aria-labelledby="due-today-heading">
        <h2 id="due-today-heading">
          {m.due_today_heading({ count: dueToday.length }, { locale: $locale })}
        </h2>
        <ul bind:this={todayList} tabindex="-1">
          {#each dueToday as issue (issue.id)}
            {@render item(issue)}
          {/each}
        </ul>
      </section>
    {/if}
    {#if others.length > 0}
      <ul bind:this={list} tabindex="-1">
        {#each others as issue (issue.id)}
          {@render item(issue)}
        {/each}
      </ul>
    {/if}
    {#if view.type === 'more-failed'}
      <p role="alert">
        {m.could_not_load_more_items({}, { locale: $locale })}
      </p>
    {/if}
    {#if view.nextCursor !== undefined}
      <!-- A block wrapper so the page column centres it like the list. -->
      <div class="load-more-row">
        <button
          type="button"
          class="load-more"
          aria-disabled={view.type === 'loading-more' ? 'true' : undefined}
          onclick={() => void loadMore()}
          >{view.type === 'loading-more'
            ? m.loading_more_items({}, { locale: $locale })
            : view.type === 'more-failed'
              ? m.try_again_2({}, { locale: $locale })
              : m.load_more_items({}, { locale: $locale })}</button
        >
      </div>
    {/if}
    <p class="visually-hidden" role="status">
      {announcement.type === 'loading-more'
        ? m.loading_more_items({}, { locale: $locale })
        : announcement.type === 'loaded'
          ? m.more_items_loaded(
              { count: announcement.count },
              { locale: $locale },
            )
          : ''}
    </p>
  {/if}
</main>

<style>
  ul {
    list-style: none;
    padding: 0;
    display: grid;
    gap: 12px;
  }
  li {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    align-items: center;
    min-height: var(--target);
  }
  li a {
    color: var(--primary);
  }
  /* A title with no spaces (a URL, say) wraps inside the row instead of
     widening the page; a normal title still breaks only between words. */
  .title {
    overflow-wrap: anywhere;
    min-width: 0;
  }
  /* A thin rule and extra space close the group, so the normal list below
     does not read as part of it. */
  .due-today {
    border-block-end: 1px solid var(--border);
    padding-block-end: 16px;
    margin-block-end: 16px;
  }
  .due-today h2 {
    margin-block: 0;
    font-size: 1.125rem;
  }
  .overdue {
    color: var(--danger);
  }
  /* Same priority mark as the project's issue list (WorkPage). */
  .chip {
    display: inline-flex;
    align-items: center;
    min-height: 22px;
    padding: 0 8px;
    border: 1px solid var(--border);
    border-radius: 999px;
    color: var(--muted);
    font-size: 0.75rem;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }
  .chip[data-priority='urgent'] {
    border-color: color-mix(in srgb, var(--danger) 45%, var(--border));
    color: var(--danger);
  }
  .chip[data-priority='high'] {
    color: var(--text);
  }
  .load-more-row {
    margin-block: 4px 16px;
  }
  .load-more[aria-disabled='true'],
  .load-more[aria-disabled='true']:hover {
    border-color: var(--border);
    background: var(--surface-raised);
    opacity: 0.6;
    cursor: not-allowed;
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
