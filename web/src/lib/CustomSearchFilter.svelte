<script lang="ts">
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
  <summary>Filtrar por campo customizado</summary>
  {#if fields}
    <label for="filter-custom-field">Campo do projeto</label>
    <select
      id="filter-custom-field"
      bind:value={id}
      onchange={() => (value = '')}
    >
      <option value="">Sem filtro de campo</option>
      {#each fields as field (field.id)}<option value={field.id}
          >{field.name}{field.archived ? ' (arquivado)' : ''}</option
        >{/each}
    </select>
    {#if selected}
      <label for="filter-custom-value">Valor do campo</label>
      {#if selected.kind === 'boolean'}
        <select id="filter-custom-value" required bind:value
          ><option value="">Escolha</option><option value="true">Sim</option
          ><option value="false">Não</option></select
        >
      {:else if selected.kind === 'single_choice' || selected.kind === 'multiple_choice'}
        <select id="filter-custom-value" required bind:value
          ><option value="">Escolha</option
          >{#each selected.options as option (option.id)}<option
              value={option.id}
              >{option.name}{option.archived ? ' (arquivada)' : ''}</option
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
      >Tentar carregar campos novamente</button
    >{/if}
</details>
