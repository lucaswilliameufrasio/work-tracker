<script lang="ts">
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import { onDestroy } from 'svelte';
  import { loadFields, putFields } from './custom-fields';
  import { getStatusPage, type ProjectStatus } from './project-catalogs';
  let { project }: { project: string } = $props();
  type Settings = {
    name: string;
    category: ProjectStatus['category'];
    position: number;
    board_visible: boolean;
    archived: boolean;
  };
  type Impact = Settings & {
    revision: string;
    active: number;
    trashed: number;
  };
  const blank = (): Settings => ({
    name: '',
    category: 'active',
    position: 0,
    board_visible: true,
    archived: false,
  });
  let settings = $state(blank());
  let impact = $state<Impact | null>(null);
  let selected = $state<ProjectStatus | null>(null);
  let target = $state('');
  let statuses = $state<ProjectStatus[]>([]);
  let cursor = $state<string | undefined>();
  let busy = $state(false),
    loaded = $state(false),
    manager = $state(false),
    notice = $state('');
  const controller = new AbortController();
  onDestroy(() => controller.abort());
  const base = $derived(`/api/v1/projects/${project}/statuses`);
  const needsTarget = $derived(
    settings.archived && impact !== null && impact.active + impact.trashed > 0,
  );
  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true;
    notice = '';
    try {
      await action();
    } catch {
      notice = m.could_not_confirm_the_operation_review_the(
        {},
        { locale: $locale },
      );
    } finally {
      busy = false;
    }
  }
  async function page(after?: string) {
    const result = await getStatusPage(
      project,
      { include_archived: true, page_size: 100, cursor: after },
      controller.signal,
    );
    statuses = after ? [...statuses, ...result.data] : result.data;
    cursor = result.next_cursor;
  }
  async function load() {
    manager = (await loadFields(project, controller.signal)).manage;
    await page();
    loaded = true;
  }
  function reset() {
    selected = null;
    impact = null;
    target = '';
    settings = blank();
  }
  async function edit(status: ProjectStatus) {
    const res = await fetch(`${base}/${status.id}/impact`, {
      signal: controller.signal,
      cache: 'no-store',
    });
    if (!res.ok) throw new Error();
    const data: Impact = await res.json();
    selected = status;
    impact = data;
    target = '';
    settings = {
      name: data.name,
      category: data.category,
      position: data.position,
      board_visible: data.board_visible,
      archived: data.archived,
    };
  }
  async function save() {
    await putFields(
      `${base}/${selected?.id ?? globalThis.crypto.randomUUID()}`,
      {
        ...settings,
        ...(impact ? { revision: impact.revision } : {}),
        ...(needsTarget && impact
          ? {
              migration: {
                target,
                active: impact.active,
                trashed: impact.trashed,
              },
            }
          : {}),
      },
      controller.signal,
    );
    reset();
    await page();
    notice = m.status_saved({}, { locale: $locale });
  }
</script>

<details
  ontoggle={(e) => {
    if (e.currentTarget.open && !loaded) void run(load);
  }}
>
  <summary>{m.project_statuses({}, { locale: $locale })}</summary>
  {#if notice}<p role="status">{notice}</p>{/if}
  {#if loaded}
    <ul>
      {#each statuses as status (status.id)}<li>
          {status.name}{status.archived_at
            ? m.archived_2({}, { locale: $locale })
            : ''}
          {#if manager}<button
              disabled={busy}
              onclick={() => run(() => edit(status))}
              >{m.edit_status({}, { locale: $locale })} {status.name}</button
            >{/if}
        </li>{/each}
    </ul>
    {#if cursor}<button disabled={busy} onclick={() => run(() => page(cursor))}
        >{m.load_more_statuses({}, { locale: $locale })}</button
      >{/if}
    {#if manager}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void run(save);
        }}
      >
        <fieldset disabled={busy}>
          <legend
            >{selected
              ? m.edit_status({}, { locale: $locale })
              : m.new_status({}, { locale: $locale })}</legend
          >
          <label
            >{m.status_name({}, { locale: $locale })}
            <input required maxlength="80" bind:value={settings.name} /></label
          >
          <label for="status-category"
            >{m.category({}, { locale: $locale })}</label
          >
          <select
            id="status-category"
            bind:value={settings.category}
            disabled={selected?.system_key === 'todo' ||
              !!(impact && impact.active + impact.trashed > 0)}
          >
            <option value="backlog">{m.backlog({}, { locale: $locale })}</option
            ><option value="active"
              >{m.in_progress({}, { locale: $locale })}</option
            ><option value="done">{m.done({}, { locale: $locale })}</option
            ><option value="canceled"
              >{m.canceled_2({}, { locale: $locale })}</option
            >
          </select>
          <label
            >{m.order({}, { locale: $locale })}
            <input
              type="number"
              required
              min="0"
              step="1"
              bind:value={settings.position}
            /></label
          >
          <label
            ><input
              type="checkbox"
              bind:checked={settings.board_visible}
            />{m.show_on_board({}, { locale: $locale })}</label
          >
          {#if selected && impact}
            <p>
              {m.issues_outside_the_trash_2({}, { locale: $locale })}
              {impact.active.toLocaleString($locale)}.
              {m.in_the_trash({}, { locale: $locale })}
              {impact.trashed.toLocaleString($locale)}.
            </p>
            {#if selected.system_key !== 'todo'}<label
                ><input
                  type="checkbox"
                  bind:checked={settings.archived}
                />{m.archive_status({}, { locale: $locale })}</label
              >{/if}
            {#if needsTarget}
              <label for="migration-target"
                >{m.move_all_these_issues_to({}, { locale: $locale })}</label
              >
              <select id="migration-target" required bind:value={target}
                ><option value=""
                  >{m.select_a_destination({}, { locale: $locale })}</option
                >
                {#each statuses.filter((s) => !s.archived_at && s.id !== selected?.id) as status (status.id)}<option
                    value={status.id}>{status.name}</option
                  >{/each}
              </select>
              <p>
                {m.issues_in_the_trash_remain_excluded_the(
                  {},
                  { locale: $locale },
                )}
              </p>
            {/if}
          {/if}
          <button
            >{needsTarget
              ? m.confirm_migration_and_archive({}, { locale: $locale })
              : selected
                ? m.save_status({}, { locale: $locale })
                : m.create_status({}, { locale: $locale })}</button
          >
          {#if selected}<button type="button" onclick={reset}
              >{m.cancel_editing({}, { locale: $locale })}</button
            >{/if}
        </fieldset>
      </form>
    {/if}
  {/if}
  {#if !loaded && notice}<button onclick={() => run(load)}
      >{m.reload_statuses({}, { locale: $locale })}</button
    >{/if}
</details>
