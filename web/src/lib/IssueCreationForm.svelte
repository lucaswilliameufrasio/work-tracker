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
  import {
    loadCreationDraft,
    saveCreationDraft,
  } from './issue-creation-drafts';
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
      const draftType = restored?.issue_type_id;
      if (
        selectedType === '' &&
        draftType !== undefined &&
        types.some((type) => type.id === draftType)
      ) {
        selectedType = draftType;
      }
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
    variant = 'page',
    actor,
  }: {
    project: string;
    submit: (input: IssueCreationInput) => Promise<void>;
    variant?: 'page' | 'dialog';
    actor?: string;
  } = $props();
  // svelte-ignore state_referenced_locally (The form is mounted for one actor and project.)
  const restored =
    actor === undefined ? undefined : loadCreationDraft(actor, project);
  let title = $state(restored?.title ?? '');
  let description = $state(restored?.description ?? '');
  $effect(() => {
    if (actor !== undefined) {
      saveCreationDraft(actor, project, {
        title,
        description,
        ...(selectedType === '' ? {} : { issue_type_id: selectedType }),
      });
    }
  });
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

<form
  onsubmit={(event) => void send(event)}
  data-issue-create-form
  class:dialog={variant === 'dialog'}
>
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
    placeholder={variant === 'dialog'
      ? m.issue_title_placeholder({}, { locale: $locale })
      : undefined}
  />
  <label for="issue-description"
    >{m.description({}, { locale: $locale })}
    <span class="hint">{m.optional({}, { locale: $locale })}</span></label
  >
  <textarea
    id="issue-description"
    name="description"
    bind:value={description}
    rows={variant === 'dialog' ? 4 : 8}
    aria-describedby="creation-limits creation-error"
    autocomplete="off"
    placeholder={variant === 'dialog'
      ? m.description_placeholder({}, { locale: $locale })
      : undefined}></textarea>
  <p id="creation-limits" class="hint">
    {m.the_title_can_contain_up_to_characters({}, { locale: $locale })}
  </p>
  <p id="creation-error" role="alert">{error}</p>
  <div class="fields"><FieldInputs {fields} bind:values /></div>
  <div class="properties">
    <label for="issue-type">{m.issue_type({}, { locale: $locale })}</label>
    <select id="issue-type" bind:value={selectedType}>
      <option value="">{m.project_default({}, { locale: $locale })}</option>
      {#each types as type (type.id)}
        <option value={type.id}>{type.name}</option>
      {/each}
    </select>
    {#if typeCursor}<button
        type="button"
        disabled={moreBusy}
        onclick={moreTypes}>{m.load_more_types({}, { locale: $locale })}</button
      >{/if}
  </div>
  <div class="actions">
    <button class="action-primary" type="submit"
      >{m.create_issue({}, { locale: $locale })}</button
    >
  </div>
</form>

<style>
  form {
    display: grid;
    gap: 0.75rem;
  }
  label {
    font-weight: 500;
  }
  /* Base field style comes from style.css; only the width is local. */
  input,
  textarea {
    width: 100%;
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
  [role='alert']:empty {
    display: none;
  }
  .properties {
    display: grid;
    gap: 0.75rem;
  }
  .fields {
    display: contents;
  }
  .dialog .fields:not(:empty) {
    display: grid;
    gap: 0.5rem;
    padding: 0 20px 8px;
  }

  /* Dialog: the title and description are the figure. Labels stay for
     assistive technology; the properties become one row of compact
     controls above a footer that holds the primary action. */
  .dialog {
    gap: 0;
  }
  .dialog > label {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .dialog #issue-title,
  .dialog #issue-description {
    padding: 0 20px;
    border: 0;
    background: transparent;
    box-shadow: none;
  }
  .dialog #issue-title {
    min-height: 0;
    padding-block: 4px 8px;
    font-size: 1.125rem;
    font-weight: 600;
  }
  .dialog #issue-description {
    padding-block: 4px 12px;
    font-size: 0.9375rem;
    line-height: 1.55;
    resize: none;
  }
  .dialog #issue-title:focus-visible,
  .dialog #issue-description:focus-visible {
    outline: none;
  }
  /* The limits stay in the fields' description for assistive technology;
     the server's message says the same when a limit is crossed. */
  .dialog #creation-limits {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .dialog [role='alert'] {
    padding: 0 20px 8px;
    color: var(--danger);
    font-size: 0.8125rem;
  }
  .dialog .properties {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 4px 20px 14px;
  }
  .dialog .properties label {
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 400;
  }
  .dialog .properties select,
  .dialog .properties button {
    width: auto;
    min-height: 28px;
    padding-block: 2px;
    border-color: var(--border);
    border-radius: 6px;
    background-color: transparent;
    font-size: 0.8125rem;
  }
  .dialog .properties select:hover {
    background-color: var(--surface-hover);
  }
  @media (max-width: 640px) {
    .dialog {
      display: flex;
      flex-direction: column;
    }
    .dialog #issue-description {
      flex: 1;
    }
    .dialog .actions {
      position: sticky;
      inset-block-end: 0;
      background: var(--surface-raised);
    }
    .dialog .actions button {
      flex: 1;
    }
  }
  .dialog .actions {
    display: flex;
    justify-content: flex-end;
    padding: 12px 20px;
    border-top: 1px solid var(--border);
  }
  .dialog .actions button {
    justify-self: auto;
    min-height: 32px;
  }
</style>
