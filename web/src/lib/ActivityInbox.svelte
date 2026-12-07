<script lang="ts">
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import { onMount, onDestroy } from 'svelte';
  import { putFields } from './custom-fields';
  import ActivityEmailPreferences from './ActivityEmailPreferences.svelte';
  import WorkspaceIcon from './WorkspaceIcon.svelte';
  import { onSessionEnded } from './session-lifecycle';
  type Notice = {
    id: string;
    project_id: string;
    issue_key: string;
    issue_number: string;
    title: string;
    read: boolean;
    kind: 'assignment' | 'comment';
  };
  type Page = { items: Notice[]; next: string | null; unread: number };
  let page = $state<Page | null>(null);
  let busy = $state(false),
    error = $state(false);
  let expanded = $state(false);
  let root = $state<HTMLElement>();
  let trigger = $state<HTMLElement>();
  const controller = new AbortController();
  onDestroy(() => controller.abort());
  async function load(before?: string) {
    const response = await fetch(
      `/api/v1/me/notifications${before ? `?before=${encodeURIComponent(before)}` : ''}`,
      { signal: controller.signal, cache: 'no-store' },
    );
    if (!response.ok) throw new Error();
    const next: Page = await response.json();
    if (before && page) next.items = [...page.items, ...next.items];
    page = next;
  }
  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true;
    error = false;
    try {
      await action();
    } catch {
      page = null;
      error = true;
    } finally {
      busy = false;
    }
  }
  async function mark(item?: Notice) {
    await putFields(
      '/api/v1/me/notifications/read',
      item ? { scope: 'one', id: item.id } : { scope: 'all' },
      controller.signal,
    );
    if (item) {
      globalThis.location.assign(
        `/projects/${item.project_id}/issues/${item.issue_number}`,
      );
    } else {
      await load();
    }
  }
  function close(returnFocus: boolean) {
    expanded = false;
    if (returnFocus) trigger?.focus();
  }
  // The inbox lives in the sidebar, outside the work page: it hides private
  // titles the same way when the page is hidden or the session ends.
  function conceal() {
    expanded = false;
    page = null;
  }
  onMount(() => {
    void run(() => load());
    const timer = globalThis.setInterval(() => {
      if (!expanded && document.visibilityState === 'visible')
        void run(() => load());
    }, 30_000);
    const outside = (event: globalThis.PointerEvent) => {
      if (expanded && root && !event.composedPath().includes(root))
        close(false);
    };
    const visibility = () => {
      if (document.visibilityState === 'hidden') conceal();
      else void run(() => load());
    };
    const pageShow = (event: globalThis.PageTransitionEvent) => {
      if (event.persisted) void run(() => load());
    };
    const escape = (event: globalThis.KeyboardEvent) => {
      if (event.key === 'Escape' && expanded) {
        event.preventDefault();
        close(root?.contains(document.activeElement) ?? false);
      }
    };
    const unsubscribeSession = onSessionEnded(conceal);
    document.addEventListener('keydown', escape);
    document.addEventListener('pointerdown', outside);
    document.addEventListener('visibilitychange', visibility);
    globalThis.addEventListener('pagehide', conceal);
    globalThis.addEventListener('pageshow', pageShow);
    return () => {
      globalThis.clearInterval(timer);
      document.removeEventListener('pointerdown', outside);
      document.removeEventListener('keydown', escape);
      document.removeEventListener('visibilitychange', visibility);
      globalThis.removeEventListener('pagehide', conceal);
      globalThis.removeEventListener('pageshow', pageShow);
      unsubscribeSession();
    };
  });
</script>

<details
  class="inbox"
  bind:this={root}
  bind:open={expanded}
  ontoggle={(e) => {
    if (e.currentTarget.open) void run(() => load());
  }}
>
  <summary bind:this={trigger}
    ><WorkspaceIcon name="inbox" /><span class="label"
      >{m.notifications({}, { locale: $locale })}</span
    >{#if page?.unread}<span class="count"
        ><span class="visually-hidden"> (</span>{page.unread >= 100
          ? '99+'
          : page.unread}<span class="visually-hidden">)</span></span
      >{/if}</summary
  >
  <div class="panel">
    <div class="panel-head">
      <strong>{m.notifications({}, { locale: $locale })}</strong>
      <span class="panel-actions">
        {#if page && page.unread > 0}<button
            disabled={busy}
            onclick={() => run(() => mark())}
            >{m.mark_all_as_read({}, { locale: $locale })}</button
          >{/if}
        <button disabled={busy} onclick={() => run(() => load())}
          >{m.refresh_notifications({}, { locale: $locale })}</button
        >
      </span>
    </div>
    {#if error}<p role="alert">
        {m.could_not_load_notifications({}, { locale: $locale })}
      </p>{/if}
    {#if page}
      {#if !page.items.length}<p class="empty">
          {m.no_notifications({}, { locale: $locale })}
        </p>{/if}
      <ul>
        {#each page.items as item (item.id)}<li>
            <button
              class:unread={!item.read}
              disabled={busy}
              onclick={() => run(() => mark(item))}
              >{item.read
                ? m.read({}, { locale: $locale })
                : m.unread({}, { locale: $locale })} · {item.kind ===
              'assignment'
                ? m.assignment({}, { locale: $locale })
                : m.comment({}, { locale: $locale })} · {item.issue_key} · {item.title}</button
            >
          </li>{/each}
      </ul>
      {#if page.next}<button
          disabled={busy}
          onclick={() => run(() => load(page?.next ?? undefined))}
          >{m.older_notifications({}, { locale: $locale })}</button
        >{/if}
    {/if}
    <div class="panel-foot"><ActivityEmailPreferences /></div>
  </div>
</details>

<style>
  .inbox {
    position: relative;
  }

  summary {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    min-height: 30px;
    padding: 4px 8px;
    border-radius: var(--radius-control);
    color: var(--text);
    font-weight: 450;
    list-style: none;
  }

  summary::-webkit-details-marker {
    display: none;
  }

  summary :global(svg) {
    flex: none;
    color: var(--muted);
  }

  summary:hover,
  .inbox[open] > summary {
    color: var(--text);
    background: var(--surface-hover);
  }

  .label {
    flex: 1;
  }

  .count {
    min-width: 20px;
    padding: 0 6px;
    border-radius: 999px;
    color: var(--on-primary);
    background: var(--primary);
    font-size: 0.75rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    line-height: 18px;
    text-align: center;
  }

  /* Overlay: the one place that uses a shadow, to lift it off the work. */
  .panel {
    position: fixed;
    z-index: 20;
    top: 64px;
    left: calc(var(--rail-width) + 2px);
    display: grid;
    gap: 10px;
    align-content: start;
    width: min(400px, calc(100vw - 24px));
    max-height: calc(100svh - 68px);
    overflow: auto;
    padding: 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
    background: var(--surface-raised);
    box-shadow: 0 12px 32px rgb(0 0 0 / 0.16);
  }

  .panel-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .panel-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .panel-actions button {
    min-height: 28px;
    padding: 2px 10px;
    font-size: 0.8125rem;
  }

  .empty {
    margin: 4px 0;
    color: var(--muted);
  }

  .panel-foot {
    padding-top: 10px;
    border-top: 1px solid var(--border);
  }

  li button.unread {
    font-weight: 600;
  }

  ul {
    display: grid;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li button {
    justify-content: flex-start;
    width: 100%;
    border-color: transparent;
    text-align: start;
  }

  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  @media (max-width: 740px) {
    summary {
      min-height: var(--target);
    }

    .label {
      flex: none;
    }

    .panel {
      top: 56px;
      left: 12px;
      right: 12px;
      width: auto;
    }
  }
</style>
