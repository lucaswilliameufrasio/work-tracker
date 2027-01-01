<script lang="ts">
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import { onDestroy } from 'svelte';
  import { getIssueTypePage, type ProjectIssueType } from './project-catalogs';
  import { loadFields, putFields } from './custom-fields';
  let { project }: { project: string } = $props();
  let items = $state<ProjectIssueType[]>([]);
  let cursor = $state<string | undefined>();
  let loaded = $state(false);
  let manage = $state(false);
  let busy = $state(false);
  let message = $state('');
  let selected = $state<ProjectIssueType | null>(null);
  let name = $state('');
  let archived = $state(false);
  const controller = new AbortController();
  onDestroy(() => controller.abort());
  async function page(after?: string) {
    const result = await getIssueTypePage(
      project,
      { page_size: 100, cursor: after, include_archived: true },
      controller.signal,
    );
    items = after ? [...items, ...result.data] : result.data;
    cursor = result.next_cursor;
  }
  async function load() {
    manage = (await loadFields(project, controller.signal)).manage;
    await page();
    loaded = true;
  }
  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true;
    message = '';
    try {
      await action();
    } catch {
      message = m.could_not_confirm_the_operation_refresh_types(
        {},
        { locale: $locale },
      );
    } finally {
      busy = false;
    }
  }
  function edit(item: ProjectIssueType | null) {
    selected = item;
    name = item?.name ?? '';
    archived = !!item?.archived_at;
  }
  async function save() {
    await putFields(
      `/api/v1/projects/${project}/issue-types/${selected?.id ?? globalThis.crypto.randomUUID()}`,
      {
        name,
        archived,
        previous: selected
          ? { name: selected.name, archived_at: selected.archived_at ?? null }
          : null,
      },
      controller.signal,
    );
    edit(null);
    await page();
    message = m.type_saved({}, { locale: $locale });
  }
</script>

<details
  ontoggle={(e) => {
    if (e.currentTarget.open && !loaded) void run(load);
  }}
>
  <summary>{m.issue_types({}, { locale: $locale })}</summary>
  {#if message}<p role="status">{message}</p>{/if}
  {#if loaded}
    <ul>
      {#each items as item (item.id)}<li>
          {item.name}{item.archived_at
            ? m.archived_2({}, { locale: $locale })
            : ''}
          {#if manage}<button disabled={busy} onclick={() => edit(item)}
              >{m.edit_type({}, { locale: $locale })} {item.name}</button
            >{/if}
        </li>{/each}
    </ul>
    {#if cursor}<button disabled={busy} onclick={() => run(() => page(cursor))}
        >{m.more_issue_types({}, { locale: $locale })}</button
      >{/if}
    {#if manage}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void run(save);
        }}
      >
        <label
          >{m.type_name({}, { locale: $locale })}
          <input required maxlength="80" bind:value={name} /></label
        >
        {#if selected && selected.system_key !== 'task'}<label
            ><input type="checkbox" bind:checked={archived} />{m.archive_type(
              {},
              { locale: $locale },
            )}</label
          >{/if}
        <button disabled={busy}
          >{selected
            ? m.save_type({}, { locale: $locale })
            : m.create_type({}, { locale: $locale })}</button
        >
        {#if selected}<button type="button" onclick={() => edit(null)}
            >{m.cancel({}, { locale: $locale })}</button
          >{/if}
      </form>
    {/if}
  {/if}
  {#if message}<button disabled={busy} onclick={() => run(load)}
      >{m.refresh_types({}, { locale: $locale })}</button
    >{/if}
</details>
