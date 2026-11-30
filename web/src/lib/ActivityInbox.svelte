<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import { putFields } from './custom-fields';
  import ActivityEmailPreferences from './ActivityEmailPreferences.svelte';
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
  onMount(() => {
    void run(() => load());
    const timer = globalThis.setInterval(() => {
      if (!expanded && document.visibilityState === 'visible')
        void run(() => load());
    }, 30_000);
    return () => globalThis.clearInterval(timer);
  });
</script>

<details
  bind:open={expanded}
  ontoggle={(e) => {
    if (e.currentTarget.open) void run(() => load());
  }}
>
  <summary
    >Notificações{page?.unread
      ? ` (${page.unread >= 100 ? '99+' : page.unread})`
      : ''}</summary
  >
  <ActivityEmailPreferences />
  {#if error}<p role="alert">
      Não foi possível consultar as notificações.
    </p>{/if}
  <button disabled={busy} onclick={() => run(() => load())}
    >Atualizar notificações</button
  >
  {#if page}
    {#if page.unread > 0}<button
        disabled={busy}
        onclick={() => run(() => mark())}>Marcar todas como lidas</button
      >{/if}
    {#if !page.items.length}<p>Nenhuma notificação.</p>{/if}
    <ul>
      {#each page.items as item (item.id)}<li>
          <button disabled={busy} onclick={() => run(() => mark(item))}
            >{item.read ? 'Lida' : 'Não lida'} · {item.kind === 'assignment'
              ? 'Atribuição'
              : 'Comentário'} · {item.issue_key} · {item.title}</button
          >
        </li>{/each}
    </ul>
    {#if page.next}<button
        disabled={busy}
        onclick={() => run(() => load(page?.next ?? undefined))}
        >Notificações anteriores</button
      >{/if}
  {/if}
</details>
