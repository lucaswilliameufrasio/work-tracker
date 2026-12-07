<script lang="ts">
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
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
      error = m.could_not_load_issue_types({}, { locale: $locale });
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
      .catch(
        () =>
          (error = m.could_not_load_project_fields({}, { locale: $locale })),
      );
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
      error = m.check_the_title_to_characters_excluding_leading(
        {},
        { locale: $locale },
      );
      return;
    }
    error = '';
    try {
      await submit(input);
    } catch {
      error = m.could_not_prepare_the_submission_check_the(
        {},
        { locale: $locale },
      );
    }
  }
</script>

<form onsubmit={(event) => void send(event)} data-issue-create-form>
  <label for="issue-title"
    >{m.title({}, { locale: $locale })}
    <span class="hint">{m.required_2({}, { locale: $locale })}</span></label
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
    >{m.description({}, { locale: $locale })}
    <span class="hint">{m.optional({}, { locale: $locale })}</span></label
  >
  <textarea
    id="issue-description"
    name="description"
    bind:value={description}
    rows="8"
    aria-describedby="creation-limits creation-error"
    autocomplete="off"></textarea>
  <p id="creation-limits" class="hint">
    {m.the_title_can_contain_up_to_characters({}, { locale: $locale })}
  </p>
  <p id="creation-error" role="alert">{error}</p>
  <FieldInputs {fields} bind:values />
  <label for="issue-type">{m.issue_type({}, { locale: $locale })}</label>
  <select id="issue-type" bind:value={selectedType}>
    <option value="">{m.project_default({}, { locale: $locale })}</option>
    {#each types as type (type.id)}
      <option value={type.id}>{type.name}</option>
    {/each}
  </select>
  {#if typeCursor}<button type="button" disabled={moreBusy} onclick={moreTypes}
      >{m.load_more_types({}, { locale: $locale })}</button
    >{/if}
  <button class="action-primary" type="submit"
    >{m.create_issue({}, { locale: $locale })}</button
  >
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
    min-height: var(--target);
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
    outline: 2px solid var(--primary);
    outline-offset: 2px;
  }
  button {
    justify-self: start;
    min-height: var(--target);
  }
  [role='alert'] {
    margin: 0;
  }
</style>
