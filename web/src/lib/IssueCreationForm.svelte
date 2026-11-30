<script lang="ts">
  import {
    serializeIssueCreationInput,
    type IssueCreationInput,
  } from './issue-creation';
  import { onMount } from 'svelte';
  import { loadFields, type Field, type Values } from './custom-fields';
  import FieldInputs from './FieldInputs.svelte';
  import { getIssueTypePage, type ProjectIssueType } from './project-catalogs';
  let types = $state<ProjectIssueType[]>([]);
  let selectedType = $state('');
  let typeCursor = $state<string | undefined>();
  let moreBusy = $state(false);
  const typeRequest = new AbortController();
  async function moreTypes() {
    if (moreBusy) return;
    moreBusy = true;
    try {
      const page = await getIssueTypePage(
        project,
        { page_size: 100, cursor: typeCursor, include_archived: false },
        typeRequest.signal,
      );
      types = [...types, ...page.data];
      typeCursor = page.next_cursor;
    } catch {
      error = 'Não foi possível carregar os tipos de issue.';
    } finally {
      moreBusy = false;
    }
  }
  let {
    project,
    submit,
  }: { project: string; submit: (input: IssueCreationInput) => Promise<void> } =
    $props();
  let title = $state('');
  let description = $state('');
  let error = $state('');
  let fields = $state<Field[]>([]);
  let values = $state<Values>({});
  onMount(() => {
    const controller = new AbortController();
    void moreTypes();
    loadFields(project, controller.signal)
      .then((c) => (fields = c.fields))
      .catch(() => (error = 'Não foi possível carregar os campos do projeto.'));
    return () => {
      controller.abort();
      typeRequest.abort();
    };
  });

  async function send(event: globalThis.SubmitEvent): Promise<void> {
    event.preventDefault();
    const input = {
      title,
      ...(selectedType ? { issue_type_id: selectedType } : {}),
      ...(description === '' ? {} : { description }),
      ...(Object.keys(values).length ? { custom_fields: values } : {}),
    };
    try {
      serializeIssueCreationInput(input);
    } catch {
      error =
        'Confira o título (1 a 240 caracteres, sem contar espaços nas pontas) e a descrição (até 64 KiB UTF-8).';
      return;
    }
    error = '';
    try {
      await submit(input);
    } catch {
      error =
        'Não foi possível preparar o envio. Confira os campos e tente novamente.';
    }
  }
</script>

<form onsubmit={(event) => void send(event)} data-issue-create-form>
  <label for="issue-title">Título <span class="hint">(obrigatório)</span></label
  >
  <input
    id="issue-title"
    name="title"
    bind:value={title}
    required
    aria-describedby="creation-limits creation-error"
    autocomplete="off"
  />
  <label for="issue-description"
    >Descrição <span class="hint">(opcional)</span></label
  >
  <textarea
    id="issue-description"
    name="description"
    bind:value={description}
    rows="8"
    aria-describedby="creation-limits creation-error"
    autocomplete="off"></textarea>
  <p id="creation-limits" class="hint">
    Até 240 caracteres no título e 64 KiB UTF-8 na descrição. Markdown é
    guardado como texto, sem prévia. A issue começa em A fazer, sem responsável.
  </p>
  <p id="creation-error" role="alert">{error}</p>
  <FieldInputs {fields} bind:values />
  <label for="issue-type">Tipo de issue</label>
  <select id="issue-type" bind:value={selectedType}>
    <option value="">Padrão do projeto</option>
    {#each types as type (type.id)}
      <option value={type.id}>{type.name}</option>
    {/each}
  </select>
  {#if typeCursor}<button type="button" disabled={moreBusy} onclick={moreTypes}
      >Carregar mais tipos</button
    >{/if}
  <button type="submit">Criar issue</button>
</form>

<style>
  form {
    display: grid;
    gap: 0.75rem;
  }
  label {
    font-weight: 600;
  }
  input,
  textarea {
    box-sizing: border-box;
    width: 100%;
    min-height: 44px;
    padding: 0.75rem;
    border: 1px solid var(--border);
    border-radius: 0.5rem;
    background: var(--background);
    color: var(--text);
    font: inherit;
  }
  textarea {
    resize: vertical;
  }
  input:focus-visible,
  textarea:focus-visible {
    outline: 3px solid var(--primary);
    outline-offset: 3px;
  }
  button {
    justify-self: start;
    min-height: 44px;
  }
  [role='alert'] {
    margin: 0;
  }
</style>
