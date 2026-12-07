<script lang="ts">
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import { onDestroy } from 'svelte';
  import { SvelteURLSearchParams } from 'svelte/reactivity';
  import { getCurrentSession } from './sessions';
  let { project }: { project: string } = $props();
  type View = {
    id: string;
    name: string;
    personal: boolean;
    is_default: boolean;
    version: string;
    filters: Record<string, string>;
  };
  let views = $state<View[]>([]);
  let preferred = $state<string | null>(null);
  let manage = $state(false);
  let loaded = $state(false);
  let busy = $state(false);
  let notice = $state('');
  let name = $state('');
  let shared = $state(false);
  let makeDefault = $state(false);
  let editing = $state<View | null>(null);
  let replaceFilters = $state(false);
  const controller = new AbortController();
  onDestroy(() => controller.abort());
  const base = $derived(`/api/v1/projects/${project}/views`);

  async function refresh() {
    const response = await fetch(base, {
      cache: 'no-store',
      signal: controller.signal,
    });
    if (!response.ok) throw new Error();
    const catalog = await response.json();
    views = catalog.views;
    preferred = catalog.preferred;
    manage = catalog.manage;
    loaded = true;
  }
  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true;
    notice = '';
    try {
      await action();
    } catch {
      notice = m.could_not_confirm_the_operation_refresh_views(
        {},
        { locale: $locale },
      );
    } finally {
      busy = false;
    }
  }
  async function put(path: string, body: object) {
    const session = await getCurrentSession(controller.signal);
    const response = await fetch(`${base}/${path}`, {
      method: 'PUT',
      headers: {
        'content-type': 'application/json',
        'x-csrf-token': session.csrf_token,
      },
      signal: controller.signal,
      body: JSON.stringify(body),
    });
    if (!response.ok) throw new Error();
  }
  function clear() {
    editing = null;
    name = '';
    makeDefault = false;
    shared = false;
    replaceFilters = false;
  }
  async function save() {
    const params = new SvelteURLSearchParams(globalThis.location.search);
    params.delete('cursor');
    const filters =
      editing && !replaceFilters ? editing.filters : Object.fromEntries(params);
    await put(editing?.id ?? globalThis.crypto.randomUUID(), {
      name,
      personal: !shared,
      is_default: shared && makeDefault,
      expected_version: editing?.version ?? '0',
      filters,
    });
    clear();
    await refresh();
    notice = m.view_saved({}, { locale: $locale });
  }
  async function open(view: View) {
    await put(`${view.id}/selection`, { expected_version: view.version });
    const query = new globalThis.URLSearchParams(view.filters).toString();
    globalThis.location.assign(
      `/projects/${project}/issues${query ? `?${query}` : ''}`,
    );
  }
  async function remove(view: View) {
    await put(`${view.id}/removal`, { expected_version: view.version });
    clear();
    await refresh();
    notice = m.view_removed({}, { locale: $locale });
  }
</script>

<details
  ontoggle={(event) => {
    if (event.currentTarget.open && !loaded) void run(refresh);
  }}
>
  <summary>{m.saved_views({}, { locale: $locale })}</summary>
  {#if notice}<p role="status">{notice}</p>{/if}
  {#if busy}<p role="status">{m.loading({}, { locale: $locale })}</p>{/if}
  {#if loaded}
    {@const preferredView = views.find((view) => view.id === preferred)}
    {#if preferredView}<button
        disabled={busy}
        onclick={() => run(() => open(preferredView))}
        >{m.open_preferred_view({}, { locale: $locale })}
        {preferredView.name}</button
      >{/if}
    {#if views.length === 0}<p>
        {m.no_saved_views_in_this_project({}, { locale: $locale })}
      </p>{/if}
    <ul>
      {#each views as view (view.id)}
        <li>
          <button disabled={busy} onclick={() => run(() => open(view))}
            >{view.name}</button
          >
          {view.personal
            ? m.personal({}, { locale: $locale })
            : m.project({}, { locale: $locale })}{view.id === preferred
            ? m.preferred({}, { locale: $locale })
            : ''}
          {#if manage || view.personal}
            <button
              disabled={busy}
              onclick={() => {
                editing = view;
                replaceFilters = false;
                name = view.name;
                shared = !view.personal;
                makeDefault = view.is_default;
              }}>{m.edit({}, { locale: $locale })} {view.name}</button
            >
            <button disabled={busy} onclick={() => run(() => remove(view))}
              >{m.remove({}, { locale: $locale })} {view.name}</button
            >
          {/if}
        </li>
      {/each}
    </ul>
    <form
      onsubmit={(event) => {
        event.preventDefault();
        void run(save);
      }}
    >
      <label
        >{m.view_name({}, { locale: $locale })}
        <input required maxlength="80" bind:value={name} /></label
      >
      {#if manage}<label
          ><input
            type="checkbox"
            disabled={!!editing}
            bind:checked={shared}
          />{m.share_with_the_project({}, { locale: $locale })}</label
        >{/if}
      {#if shared}<label
          ><input
            type="checkbox"
            bind:checked={makeDefault}
          />{m.default_project_view({}, { locale: $locale })}</label
        >{/if}
      {#if editing}<label
          ><input
            type="checkbox"
            bind:checked={replaceFilters}
          />{m.replace_with_current_filters({}, { locale: $locale })}</label
        >{/if}
      <button disabled={busy}
        >{editing
          ? m.save_changes({}, { locale: $locale })
          : m.save_current_filters({}, { locale: $locale })}</button
      >
      {#if editing}<button type="button" onclick={clear}
          >{m.cancel({}, { locale: $locale })}</button
        >{/if}
    </form>
  {/if}
  <button disabled={busy} onclick={() => run(refresh)}
    >{m.refresh_views({}, { locale: $locale })}</button
  >
</details>
