<script lang="ts">
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import { onDestroy } from 'svelte';
  import { getCurrentSession } from './sessions';

  let {
    project,
    issue,
    filter,
  }: { project: string; issue?: string; filter?: string } = $props();
  type Label = { id: string; name: string; color: string; archived: boolean };
  const palette = $derived({
    gray: m.gray({}, { locale: $locale }),
    blue: m.blue({}, { locale: $locale }),
    green: m.green({}, { locale: $locale }),
    yellow: m.yellow({}, { locale: $locale }),
    orange: m.orange({}, { locale: $locale }),
    red: m.red({}, { locale: $locale }),
    purple: m.purple({}, { locale: $locale }),
    pink: m.pink({}, { locale: $locale }),
  });
  let labels = $state<Label[]>([]);
  let applied = $state<string[]>([]);
  let manage = $state(false);
  let assign = $state(false);
  let busy = $state(false);
  let loaded = $state(false);
  let notice = $state('');
  let name = $state('');
  let color = $state('blue');
  let editing = $state('');
  const controller = new AbortController();
  onDestroy(() => controller.abort());
  const base = $derived(`/api/v1/projects/${project}`);

  async function read(path: string) {
    const response = await fetch(path, {
      signal: controller.signal,
      cache: 'no-store',
    });
    if (!response.ok) throw new Error();
    return response.json();
  }
  async function refresh() {
    const catalog = await read(`${base}/labels`);
    labels = catalog.labels;
    manage = catalog.manage;
    assign = catalog.assign;
    if (issue) applied = (await read(`${base}/issues/${issue}/labels`)).labels;
    loaded = true;
  }
  async function load() {
    if (busy) return;
    busy = true;
    notice = '';
    try {
      await refresh();
    } catch {
      notice = m.could_not_load_the_labels({}, { locale: $locale });
    } finally {
      busy = false;
    }
  }
  async function save(path: string, payload: object) {
    if (busy) return;
    busy = true;
    notice = '';
    try {
      const session = await getCurrentSession(controller.signal);
      const response = await fetch(path, {
        method: 'PUT',
        headers: {
          'content-type': 'application/json',
          'x-csrf-token': session.csrf_token,
        },
        body: JSON.stringify(payload),
        signal: controller.signal,
      });
      if (!response.ok) throw new Error();
      await refresh();
      editing = '';
      name = '';
      notice = m.change_saved({}, { locale: $locale });
    } catch {
      notice = m.could_not_confirm_the_change_refresh_labels(
        {},
        { locale: $locale },
      );
    } finally {
      busy = false;
    }
  }
</script>

<details
  ontoggle={(event) => {
    if (event.currentTarget.open && !loaded) void load();
  }}
>
  <summary>{m.project_labels({}, { locale: $locale })}</summary>
  {#if busy}<p role="status">{m.loading({}, { locale: $locale })}</p>{/if}
  {#if notice}<p role="status">{notice}</p>
    <button disabled={busy} onclick={load}
      >{m.refresh_labels({}, { locale: $locale })}</button
    >{/if}
  {#if loaded}
    {#if !issue && filter}<a href={`/projects/${project}/board`}
        >{m.clear_label_filter({}, { locale: $locale })}</a
      >{/if}
    {#if !labels.length}<p>
        {m.no_labels_configured({}, { locale: $locale })}
      </p>{/if}
    <ul>
      {#each labels as label (label.id)}
        {#if !label.archived || applied.includes(label.id) || manage || filter === label.id}
          <li>
            <span
              >{label.name}{label.archived
                ? m.archived_3({}, { locale: $locale })
                : ''}</span
            >
            {#if !issue}
              <a href={`/projects/${project}/board?label_id=${label.id}`}
                >{m.filter_board_by({}, { locale: $locale })} {label.name}</a
              >
            {:else if assign && (!label.archived || applied.includes(label.id))}
              <button
                disabled={busy}
                aria-pressed={applied.includes(label.id)}
                onclick={() =>
                  save(`${base}/issues/${issue}/labels/${label.id}`, {
                    applied: !applied.includes(label.id),
                  })}
              >
                {applied.includes(label.id)
                  ? m.remove({}, { locale: $locale })
                  : m.apply({}, { locale: $locale })}
                {label.name}
              </button>
            {:else if applied.includes(label.id)}
              {m.applied({}, { locale: $locale })}{/if}
            {#if manage && !issue}
              <button
                disabled={busy}
                onclick={() => {
                  editing = label.id;
                  name = label.name;
                  color = label.color;
                }}>{m.edit({}, { locale: $locale })} {label.name}</button
              >
              <button
                disabled={busy}
                onclick={() =>
                  save(`${base}/labels/${label.id}`, {
                    name: label.name,
                    color: label.color,
                    archived: !label.archived,
                  })}
                >{label.archived
                  ? m.reactivate({}, { locale: $locale })
                  : m.archive({}, { locale: $locale })}
                {label.name}</button
              >
            {/if}
          </li>
        {/if}
      {/each}
    </ul>
    {#if manage && !issue}
      <form
        onsubmit={(event) => {
          event.preventDefault();
          void save(
            `${base}/labels/${editing || globalThis.crypto.randomUUID()}`,
            {
              name,
              color,
              archived: labels.find((l) => l.id === editing)?.archived ?? false,
            },
          );
        }}
      >
        <label
          >{m.label_name({}, { locale: $locale })}
          <input bind:value={name} required maxlength="64" /></label
        >
        <label
          >{m.color({}, { locale: $locale })}
          <select bind:value={color}
            >{#each Object.entries(palette) as [value, label] (value)}<option
                {value}>{label}</option
              >{/each}</select
          ></label
        >
        <button disabled={busy}
          >{editing
            ? m.save_label({}, { locale: $locale })
            : m.create_label({}, { locale: $locale })}</button
        >
        {#if editing}<button
            type="button"
            onclick={() => {
              editing = '';
              name = '';
            }}>{m.cancel({}, { locale: $locale })}</button
          >{/if}
      </form>
    {/if}
  {/if}
</details>
