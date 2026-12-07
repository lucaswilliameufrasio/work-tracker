<script lang="ts">
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import { untrack } from 'svelte';
  import { serializeIssueTextInput } from './issue-text';
  import type { TextDraft } from './issue-text-screen';
  let {
    draft,
    version,
    change,
    save,
  }: {
    draft: TextDraft;
    version: string;
    change: (draft: TextDraft) => void;
    save: () => Promise<void>;
  } = $props();
  let title = $state(untrack(() => draft.title));
  let description = $state(untrack(() => draft.description));
  let error = $state('');
  async function submit(event: globalThis.SubmitEvent): Promise<void> {
    event.preventDefault();
    try {
      serializeIssueTextInput({
        title,
        ...(description === '' ? {} : { description }),
        expected_version: version,
      });
      change({ title, description });
      error = '';
      await save();
    } catch {
      error = m.check_the_title_to_characters_and_description(
        {},
        { locale: $locale },
      );
    }
  }
</script>

<form onsubmit={(event) => void submit(event)} data-issue-text-form>
  <label for="edit-title"
    >{m.title({}, { locale: $locale })}
    <span class="hint">{m.required_2({}, { locale: $locale })}</span></label
  >
  <input
    id="edit-title"
    name="title"
    bind:value={title}
    oninput={(event) =>
      change({ title: event.currentTarget.value, description })}
    required
    autocomplete="off"
    aria-describedby="edit-limits edit-error"
  />
  <label for="edit-description"
    >{m.description({}, { locale: $locale })}
    <span class="hint">{m.optional({}, { locale: $locale })}</span></label
  >
  <textarea
    id="edit-description"
    name="description"
    bind:value={description}
    oninput={(event) =>
      change({ title, description: event.currentTarget.value })}
    rows="8"
    autocomplete="off"
    aria-describedby="edit-limits edit-error"></textarea>
  <p id="edit-limits" class="hint">
    {m.the_title_can_contain_up_to_characters_2({}, { locale: $locale })}
  </p>
  <p id="edit-error" role="alert">{error}</p>
  <button class="action-primary" type="submit"
    >{m.save_text({}, { locale: $locale })}</button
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
