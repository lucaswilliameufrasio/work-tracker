<script lang="ts">
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import { onDestroy, untrack } from 'svelte';
  import { loadFields, type Field } from './custom-fields';
  let { project, filter }: { project: string; filter?: string } = $props();
  const initial = untrack(() => filter ?? '');
  const split = initial.indexOf(':');
  let expanded = $state(initial !== '');
  let id = $state(split < 0 ? '' : initial.slice(0, split));
  let value = $state(split < 0 ? '' : initial.slice(split + 1));
  let fields = $state<Field[] | null>(null);
  let busy = $state(false),
    error = $state(false);
  let selected = $derived(fields?.find((f) => f.id === id));
  const controller = new AbortController();
  onDestroy(() => controller.abort());
  async function load() {
    if (busy || fields !== null) return;
    busy = true;
    error = false;
    try {
      fields = (await loadFields(project, controller.signal)).fields;
    } catch {
      error = true;
    } finally {
      busy = false;
    }
  }
</script>

<input
  type="hidden"
  name={id ? 'custom_field' : undefined}
  value={`${id}:${value}`}
/>
<details
  bind:open={expanded}
  ontoggle={(e) => {
    if (e.currentTarget.open) void load();
  }}
>
  <summary>{m.filter_by_custom_field({}, { locale: $locale })}</summary>
  {#if fields}
    <label for="filter-custom-field"
      >{m.project_field({}, { locale: $locale })}</label
    >
    <select
      id="filter-custom-field"
      bind:value={id}
      onchange={() => (value = '')}
    >
      <option value="">{m.no_field_filter({}, { locale: $locale })}</option>
      {#each fields as field (field.id)}<option value={field.id}
          >{field.name}{field.archived
            ? m.archived_2({}, { locale: $locale })
            : ''}</option
        >{/each}
    </select>
    {#if selected}
      <label for="filter-custom-value"
        >{m.field_value({}, { locale: $locale })}</label
      >
      {#if selected.kind === 'boolean'}
        <select id="filter-custom-value" required bind:value
          ><option value="">{m.select_a_value({}, { locale: $locale })}</option
          ><option value="true">{m.yes({}, { locale: $locale })}</option><option
            value="false">{m.no({}, { locale: $locale })}</option
          ></select
        >
      {:else if selected.kind === 'single_choice' || selected.kind === 'multiple_choice'}
        <select id="filter-custom-value" required bind:value
          ><option value="">{m.select_a_value({}, { locale: $locale })}</option
          >{#each selected.options as option (option.id)}<option
              value={option.id}
              >{option.name}{option.archived
                ? m.archived_3({}, { locale: $locale })
                : ''}</option
            >{/each}</select
        >
      {:else}
        <input
          id="filter-custom-value"
          type={selected.kind === 'date' ? 'date' : 'text'}
          maxlength="2000"
          required={selected.kind !== 'text'}
          pattern={selected.kind === 'integer'
            ? '-?(0|[1-9][0-9]*)'
            : undefined}
          bind:value
        />
      {/if}
    {/if}
  {:else if error}<button type="button" onclick={load}
      >{m.retry_loading_fields({}, { locale: $locale })}</button
    >{/if}
</details>
