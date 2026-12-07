<script lang="ts">
  import { onMount } from 'svelte';
  import { createProject, EntryRequestError } from './entry.ts';
  import { getCurrentSession, SessionRequestError } from './sessions.ts';
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';

  type View =
    | { type: 'checking' }
    | { type: 'editing' }
    | { type: 'submitting' }
    | { type: 'rejected'; message: () => string }
    | { type: 'unauthenticated' };

  let view = $state<View>({ type: 'checking' });
  let projectKey = $state('');
  let name = $state('');
  let description = $state('');
  let csrf = $state<string | undefined>(undefined);
  const controller = new AbortController();

  onMount(() => {
    void load();
    return () => controller.abort();
  });

  async function load(): Promise<void> {
    try {
      const session = await getCurrentSession(controller.signal);
      csrf = session.csrf_token;
      view = { type: 'editing' };
    } catch (error) {
      if (controller.signal.aborted) {
        return;
      }
      if (error instanceof SessionRequestError && error.status === 401) {
        view = { type: 'unauthenticated' };
        return;
      }
      view = {
        type: 'rejected',
        message: () =>
          m.could_not_confirm_your_session({}, { locale: $locale }),
      };
    }
  }

  async function submit(): Promise<void> {
    if (csrf === undefined) {
      view = { type: 'unauthenticated' };
      return;
    }
    view = { type: 'submitting' };
    const input: { project_key: string; name: string; description?: string } = {
      project_key: projectKey.trim(),
      name: name.trim(),
    };
    const trimmed = description.trim();
    if (trimmed !== '') {
      input.description = trimmed;
    }
    try {
      const project = await createProject(input, csrf, controller.signal);
      globalThis.location.assign(`/projects/${project.id}/board`);
    } catch (error) {
      if (controller.signal.aborted) {
        return;
      }
      if (error instanceof EntryRequestError && error.status === 403) {
        view = {
          type: 'rejected',
          message: () =>
            m.your_account_cannot_create_projects({}, { locale: $locale }),
        };
        return;
      }
      if (error instanceof EntryRequestError && error.status === 409) {
        view = {
          type: 'rejected',
          message: () =>
            m.this_project_key_is_already_in_use({}, { locale: $locale }),
        };
        return;
      }
      if (error instanceof EntryRequestError && error.status === 422) {
        view = {
          type: 'rejected',
          message: () =>
            m.enter_a_key_with_to_uppercase_letters({}, { locale: $locale }),
        };
        return;
      }
      view = {
        type: 'rejected',
        message: () => m.could_not_create_the_project({}, { locale: $locale }),
      };
    }
  }
</script>

<main class="has-page-header">
  <header class="page-header">
    <h1>{m.create_project({}, { locale: $locale })}</h1>
  </header>
  <p class="intro">
    {m.you_become_the_manager_of_the_first({}, { locale: $locale })}
  </p>
  {#if view.type === 'checking'}
    <p role="status">
      {m.confirming_your_session({}, { locale: $locale })}
    </p>
  {:else if view.type === 'unauthenticated'}
    <p role="alert">
      {m.sign_in_before_creating_a_project({}, { locale: $locale })}
    </p>
    <p><a href="/">{m.sign_in_2({}, { locale: $locale })}</a></p>
  {:else}
    {#if view.type === 'rejected'}
      <p role="alert">{view.message()}</p>
    {/if}
    <form
      onsubmit={(event) => {
        event.preventDefault();
        void submit();
      }}
    >
      <label>
        {m.key({}, { locale: $locale })}
        <input
          name="project_key"
          required
          minlength="2"
          maxlength="6"
          autocapitalize="characters"
          bind:value={projectKey}
        />
      </label>
      <label>
        {m.name({}, { locale: $locale })}
        <input name="name" required bind:value={name} />
      </label>
      <label>
        {m.description({}, { locale: $locale })}
        <input name="description" bind:value={description} />
      </label>
      <button
        class="action-primary"
        type="submit"
        disabled={view.type === 'submitting'}
      >
        {m.create_project({}, { locale: $locale })}
      </button>
    </form>
  {/if}
</main>

<style>
  label {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 14px;
    font-weight: 600;
    margin-top: 16px;
  }
  input {
    font: inherit;
    min-height: var(--target);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 8px 12px;
    background: var(--surface);
    color: var(--text);
  }
  input:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 2px;
  }
</style>
