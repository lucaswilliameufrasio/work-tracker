<script lang="ts">
  import { onMount } from 'svelte';
  import { listAssignedIssues } from './my-items.ts';
  import { IssueRequestError } from './issue-transport.ts';
  import type { IssueSummary } from './issues.ts';
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';

  let { setupRequired }: { setupRequired: boolean } = $props();

  type View =
    | { type: 'loading' }
    | { type: 'ready'; items: IssueSummary[] }
    | { type: 'signed-out' }
    | { type: 'unavailable' };

  let view = $state<View>({ type: 'loading' });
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
        view = { type: 'ready', items: page.data };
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
</script>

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
      {m.no_items_are_assigned_to_you({}, { locale: $locale })}
    </p>
  {:else}
    <ul>
      {#each view.items as issue (issue.id)}
        <li>
          <a
            href={`/projects/${issue.project_id}/issues/${issue.issue_number}`}
          >
            {issue.issue_key}
          </a>
          <span>{issue.title}</span>
          {#if issue.due_date !== undefined}
            {@const dueDate = new Date(issue.due_date).toLocaleDateString(
              $locale,
              {
                timeZone: 'UTC',
              },
            )}
            <span>{m.due_3({ dueDate }, { locale: $locale })}</span>
          {/if}
        </li>
      {/each}
    </ul>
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
</style>
