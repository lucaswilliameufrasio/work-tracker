<script lang="ts">
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import { onDestroy } from 'svelte';
  import {
    loadFields,
    putFields,
    type Catalog,
    type Values,
  } from './custom-fields';
  import FieldInputs from './FieldInputs.svelte';
  let {
    project,
    issue,
    version,
    trashed = false,
  }: {
    project: string;
    issue?: string;
    version?: string;
    trashed?: boolean;
  } = $props();
  type Item = { issue_number: string; title: string; trashed_at: string };
  let items = $state<Item[]>([]);
  let catalog = $state<Catalog | null>(null);
  let values = $state<Values>({});
  let openIssue = $state(false);
  let confirmPurge = $state(false);
  let loaded = $state(false);
  let busy = $state(false);
  let notice = $state('');
  const controller = new AbortController();
  onDestroy(() => controller.abort());
  const base = $derived(`/api/v1/projects/${project}`);
  async function read(path: string) {
    const res = await fetch(path, {
      signal: controller.signal,
      cache: 'no-store',
    });
    if (!res.ok) throw new Error();
    return res.json();
  }
  async function load() {
    if (busy) return;
    busy = true;
    notice = '';
    try {
      if (!issue) {
        items = (await read(`${base}/trash`)).issues;
      } else {
        catalog = await loadFields(project, controller.signal);
        if (trashed) {
          const data = await read(`${base}/issues/${issue}/fields`);
          values = data.values;
          openIssue = data.open;
        }
      }
      loaded = true;
    } catch {
      notice = m.could_not_load_the_trash({}, { locale: $locale });
    } finally {
      busy = false;
    }
  }
  async function change(action: 'restore' | 'trash' | 'purge') {
    if (busy) return;
    busy = true;
    notice = '';
    try {
      const fields = Object.fromEntries(
        Object.entries(values).filter(([id]) =>
          catalog?.fields.some((f) => !f.archived && f.id === id),
        ),
      );
      await putFields(
        `${base}/issues/${issue}/trash`,
        {
          action,
          expected_version: version,
          ...(action === 'restore' ? { custom_fields: fields } : {}),
        },
        controller.signal,
      );
      globalThis.location.assign(
        `/projects/${project}/issues${action === 'purge' ? '' : `/${issue}`}`,
      );
    } catch {
      notice = m.could_not_confirm_the_change_reload_the(
        {},
        { locale: $locale },
      );
    } finally {
      busy = false;
    }
  }
</script>

<details
  ontoggle={(e) => {
    if (e.currentTarget.open && !loaded) void load();
  }}
>
  <summary>{m.project_trash({}, { locale: $locale })}</summary>
  {#if notice}<p role="alert">{notice}</p>{/if}
  {#if busy}<p role="status">{m.loading({}, { locale: $locale })}</p>{/if}
  {#if loaded && !issue}
    {#if !items.length}<p>
        {m.the_trash_is_empty({}, { locale: $locale })}
      </p>{/if}
    <ul>
      {#each items as item (item.issue_number)}<li>
          <a href={`/projects/${project}/issues/${item.issue_number}`}
            >#{item.issue_number} · {item.title}</a
          >
        </li>{/each}
    </ul>
  {:else if loaded && issue && catalog?.edit}
    {#if trashed}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void change('restore');
        }}
      >
        <FieldInputs
          fields={catalog.fields.filter((f) => f.required)}
          bind:values
          strict={openIssue}
        />
        <button disabled={busy}
          >{m.restore_issue({}, { locale: $locale })}</button
        >
      </form>
      {#if catalog.manage}
        {#if confirmPurge}
          <p>
            {m.permanently_delete_this_issue_and_its_comments(
              {},
              { locale: $locale },
            )}
          </p>
          <button disabled={busy} onclick={() => change('purge')}
            >{m.confirm_permanent_deletion({}, { locale: $locale })}</button
          >
          <button disabled={busy} onclick={() => (confirmPurge = false)}
            >{m.cancel({}, { locale: $locale })}</button
          >
        {:else}<button onclick={() => (confirmPurge = true)}
            >{m.delete_permanently({}, { locale: $locale })}</button
          >{/if}
      {/if}
    {:else}<button disabled={busy} onclick={() => change('trash')}
        >{m.move_to_trash({}, { locale: $locale })}</button
      >{/if}
  {/if}
  {#if !issue || !loaded}<button disabled={busy} onclick={load}
      >{m.refresh_trash({}, { locale: $locale })}</button
    >{/if}
</details>
