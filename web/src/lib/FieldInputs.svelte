<script lang="ts">
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import type { Field, Values } from './custom-fields';
  let {
    fields,
    values = $bindable(),
    strict = true,
  }: { fields: Field[]; values: Values; strict?: boolean } = $props();
  function selected(value: Values[string], id: string) {
    return Array.isArray(value) ? value.includes(id) : value === id;
  }
</script>

{#each fields.filter((f) => !f.archived) as field (field.id)}
  {@const value = values[field.id]}
  <label
    >{field.name}{field.required && strict
      ? m.required({}, { locale: $locale })
      : ''}
    {#if field.kind === 'text'}
      <textarea
        maxlength="2000"
        required={strict && field.required}
        value={typeof value === 'string' ? value : ''}
        oninput={(e) => (values[field.id] = e.currentTarget.value || null)}
      ></textarea>
    {:else if field.kind === 'date' || field.kind === 'integer'}
      <input
        type={field.kind === 'date' ? 'date' : 'text'}
        pattern={field.kind === 'integer' ? '-?(0|[1-9][0-9]*)' : undefined}
        required={strict && field.required}
        value={typeof value === 'string' ? value : ''}
        oninput={(e) => (values[field.id] = e.currentTarget.value || null)}
      />
    {:else if field.kind === 'boolean'}
      <select
        required={strict && field.required}
        value={typeof value === 'boolean' ? String(value) : ''}
        onchange={(e) =>
          (values[field.id] =
            e.currentTarget.value === ''
              ? null
              : e.currentTarget.value === 'true')}
      >
        <option value="">{m.not_set({}, { locale: $locale })}</option><option
          value="true">{m.yes({}, { locale: $locale })}</option
        ><option value="false">{m.no({}, { locale: $locale })}</option>
      </select>
    {:else if field.kind === 'single_choice'}
      <select
        required={strict && field.required}
        value={typeof value === 'string' ? value : ''}
        onchange={(e) => (values[field.id] = e.currentTarget.value || null)}
      >
        <option value="">{m.not_set({}, { locale: $locale })}</option>
        {#each field.options.filter((o) => !o.archived || selected(value, o.id)) as option (option.id)}<option
            value={option.id}
            >{option.name}{option.archived
              ? m.archived_3({}, { locale: $locale })
              : ''}</option
          >{/each}
      </select>
    {:else}
      <select
        multiple
        required={strict && field.required}
        onchange={(e) =>
          (values[field.id] = Array.from(
            e.currentTarget.selectedOptions,
            (o) => o.value,
          ))}
      >
        {#each field.options.filter((o) => !o.archived || selected(value, o.id)) as option (option.id)}<option
            value={option.id}
            selected={selected(value, option.id)}
            >{option.name}{option.archived
              ? m.archived_3({}, { locale: $locale })
              : ''}</option
          >{/each}
      </select>
    {/if}
  </label>
{/each}
