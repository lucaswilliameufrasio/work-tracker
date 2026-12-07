<script lang="ts">
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import { onDestroy } from 'svelte';
  import FieldInputs from './FieldInputs.svelte';
  import {
    loadFields,
    putFields,
    type Catalog,
    type Field,
    type FieldKind,
    type Choice,
    type Values,
  } from './custom-fields';
  const kinds: Record<FieldKind, string> = $derived({
    text: m.text({}, { locale: $locale }),
    integer: m.integer({}, { locale: $locale }),
    date: m.date({}, { locale: $locale }),
    boolean: m.yes_or_no({}, { locale: $locale }),
    single_choice: m.single_choice({}, { locale: $locale }),
    multiple_choice: m.multiple_choice({}, { locale: $locale }),
  });
  let { project, issue }: { project: string; issue?: string } = $props();
  let strict = $state(false);
  let catalog = $state<Catalog | null>(null);
  let values = $state<Values>({});
  let version = $state('');
  let editing = $state<Field | null>(null);
  let name = $state('');
  let kind = $state<FieldKind>('text');
  let required = $state(false);
  let visible = $state(false);
  let archived = $state(false);
  let options = $state<Choice[]>([]);
  let busy = $state(false);
  let message = $state('');
  const controller = new AbortController();
  onDestroy(() => controller.abort());
  const base = $derived(`/api/v1/projects/${project}`);
  async function refresh() {
    const next = await loadFields(project, controller.signal);
    if (issue) {
      const res = await fetch(`${base}/issues/${issue}/fields`, {
        signal: controller.signal,
        cache: 'no-store',
      });
      if (!res.ok) throw new Error();
      const payload = await res.json();
      version = payload.version;
      strict = payload.open;
      next.edit = next.edit && !payload.trashed;
      values = payload.values;
    }
    catalog = next;
  }
  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true;
    message = '';
    try {
      await action();
    } catch {
      message = m.could_not_confirm_the_change_check_the(
        {},
        { locale: $locale },
      );
    } finally {
      busy = false;
    }
  }
  function edit(f: Field | null) {
    editing = f;
    name = f?.name ?? '';
    kind = f?.kind ?? 'text';
    required = f?.required ?? false;
    visible = f?.visible_on_card ?? false;
    archived = f?.archived ?? false;
    options = f?.options.map((o) => ({ ...o })) ?? [];
  }
  async function save() {
    await putFields(
      `${base}/fields/${editing?.id ?? globalThis.crypto.randomUUID()}`,
      {
        name,
        kind,
        required,
        visible_on_card: visible,
        archived,
        options: kind.endsWith('choice') ? options : [],
        expected_version: editing?.version ?? '0',
      },
      controller.signal,
    );
    edit(null);
    await refresh();
    message = m.field_saved({}, { locale: $locale });
  }
  async function saveValues() {
    const active = Object.fromEntries(
      Object.entries(values).filter(([id]) =>
        catalog?.fields.some((f) => f.id === id && !f.archived),
      ),
    );
    await putFields(
      `${base}/issues/${issue}/fields`,
      { expected_version: version, values: active },
      controller.signal,
    );
    await refresh();
    message = m.values_saved({}, { locale: $locale });
  }
  function render(field: Field) {
    const v = values[field.id];
    if (v === null || v === undefined) {
      return m.not_set({}, { locale: $locale });
    }
    if (field.kind.endsWith('choice')) {
      const ids = Array.isArray(v) ? v : [v];
      return field.options
        .filter((o) => ids.includes(o.id))
        .map((o) => o.name)
        .join(', ');
    }
    if (typeof v === 'boolean') {
      return v ? m.yes({}, { locale: $locale }) : m.no({}, { locale: $locale });
    }
    return String(v);
  }
</script>

<details
  ontoggle={(e) => {
    if (e.currentTarget.open && !catalog) void run(refresh);
  }}
>
  <summary>{m.custom_fields({}, { locale: $locale })}</summary>
  {#if message}<p role="status">{message}</p>{/if}
  {#if busy}<p role="status">{m.loading({}, { locale: $locale })}</p>{/if}
  {#if catalog}
    {#if !catalog.fields.length}<p>
        {m.no_fields_configured({}, { locale: $locale })}
      </p>{/if}
    {#each catalog.fields as field (field.id)}
      {#if !field.archived || values[field.id] !== undefined || catalog.manage}
        <p>
          {field.name}{field.archived
            ? m.archived_2({}, { locale: $locale })
            : ''}: {issue ? render(field) : kinds[field.kind]}
          {#if catalog.manage && !issue}<button
              disabled={busy}
              onclick={() => edit(field)}
              >{m.edit({}, { locale: $locale })} {field.name}</button
            >{/if}
        </p>
      {/if}
    {/each}
    {#if issue && catalog.edit && catalog.fields.some((f) => !f.archived)}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void run(saveValues);
        }}
      >
        <FieldInputs fields={catalog.fields} bind:values {strict} />
        <button disabled={busy}>{m.save_values({}, { locale: $locale })}</button
        >
      </form>
    {:else if !issue && catalog.manage}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void run(save);
        }}
      >
        <label
          >{m.field_name({}, { locale: $locale })}
          <input required maxlength="80" bind:value={name} /></label
        >
        <label
          >{m.field_type({}, { locale: $locale })}
          <select disabled={!!editing} bind:value={kind}
            >{#each Object.entries(kinds) as [key, label] (key)}<option
                value={key}>{label}</option
              >{/each}</select
          ></label
        >
        <label
          ><input
            type="checkbox"
            bind:checked={required}
          />{m.required_for_open_issues({}, { locale: $locale })}</label
        >
        <label
          ><input type="checkbox" bind:checked={visible} />{m.show_on_card(
            {},
            { locale: $locale },
          )}</label
        >
        {#if editing}<label
            ><input type="checkbox" bind:checked={archived} />{m.archive_field(
              {},
              { locale: $locale },
            )}</label
          >{/if}
        {#if kind.endsWith('choice')}
          {#each options as option (option.id)}
            <label
              >{m.option_name({}, { locale: $locale })}
              <input required maxlength="80" bind:value={option.name} /></label
            >
            <label
              ><input
                type="checkbox"
                bind:checked={option.archived}
              />{m.archive_option({}, { locale: $locale })}</label
            >
          {/each}
          <button
            type="button"
            onclick={() =>
              options.push({
                id: globalThis.crypto.randomUUID(),
                name: '',
                archived: false,
              })}>{m.add_option({}, { locale: $locale })}</button
          >
        {/if}
        <button disabled={busy}
          >{editing
            ? m.save_field({}, { locale: $locale })
            : m.create_field({}, { locale: $locale })}</button
        >
        {#if editing}<button type="button" onclick={() => edit(null)}
            >{m.cancel_editing({}, { locale: $locale })}</button
          >{/if}
      </form>
    {/if}
  {/if}
  <button disabled={busy} onclick={() => run(refresh)}
    >{m.refresh_fields({}, { locale: $locale })}</button
  >
</details>
