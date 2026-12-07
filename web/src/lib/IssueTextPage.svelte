<script lang="ts">
  import { flushSync, onMount, tick } from 'svelte';
  import IssueTextForm from './IssueTextForm.svelte';
  import { onSessionEnded } from './session-lifecycle';
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import {
    editorRoute,
    IssueTextScreen,
    type EditorState,
  } from './issue-text-screen';
  const route = editorRoute(
    globalThis.location.pathname,
    globalThis.location.search,
  );
  let view = $state<EditorState>({ type: 'idle' });
  let heading: HTMLElement | undefined;
  const screen = new IssueTextScreen(route, (state) => {
    view = state;
  });
  async function action(
    kind: 'save' | 'retry' | 'review' | 'check' | 'storage',
  ): Promise<void> {
    if (kind === 'save') {
      await screen.save();
    } else if (kind === 'retry') {
      await screen.retry();
    } else if (kind === 'review') {
      await screen.review();
    } else if (kind === 'storage') {
      await screen.retryStorage();
    } else {
      await screen.start();
    }
    await tick();
    heading?.focus();
  }
  async function choose(source: 'draft' | 'current'): Promise<void> {
    screen.choose(source);
    await tick();
    heading?.focus();
  }
  onMount(() => {
    const unsubscribeSessionEnded = onSessionEnded(() =>
      flushSync(() => screen.sessionEnded()),
    );
    const conceal = () => flushSync(() => screen.suspend());
    const restore = () => {
      if (document.visibilityState === 'visible') {
        void screen.start();
      }
    };
    const visibility = () => {
      if (document.visibilityState === 'hidden') {
        conceal();
      } else {
        restore();
      }
    };
    const pageShow = (event: globalThis.PageTransitionEvent) => {
      if (event.persisted) {
        restore();
      }
    };
    globalThis.addEventListener('blur', conceal);
    globalThis.addEventListener('pagehide', conceal);
    globalThis.addEventListener('focus', restore);
    globalThis.addEventListener('pageshow', pageShow);
    document.addEventListener('visibilitychange', visibility);
    if (document.visibilityState === 'visible') {
      void screen.start();
    } else {
      screen.suspend();
    }
    return () => {
      globalThis.removeEventListener('blur', conceal);
      globalThis.removeEventListener('pagehide', conceal);
      globalThis.removeEventListener('focus', restore);
      globalThis.removeEventListener('pageshow', pageShow);
      document.removeEventListener('visibilitychange', visibility);
      unsubscribeSessionEnded();
      screen.dispose();
    };
  });
</script>

<main class="editor has-page-header">
  <header class="page-header">
    <h1 tabindex="-1" bind:this={heading}>
      {m.edit_issue_text({}, { locale: $locale })}
    </h1>
    <nav aria-label={m.issue_editing_navigation({}, { locale: $locale })}>
      <a href="/projects">{m.my_projects({}, { locale: $locale })}</a
      >{#if route !== undefined}<a
          href={`/projects/${route.project}/issues/${route.number}`}
          >{m.back_to_the_issue({}, { locale: $locale })}</a
        >{/if}
    </nav>
  </header>
  <p class="intro">
    {m.only_the_title_and_description_can_be({}, { locale: $locale })}
  </p>
  {#if view.type === 'idle' || view.type === 'loading'}
    <p role="status">
      {m.checking_your_session_access_and_issue_version(
        {},
        { locale: $locale },
      )}
    </p>
  {:else if view.type === 'suspended'}
    <p role="status">
      {m.data_is_hidden_until_access_is_checked_3({}, { locale: $locale })}
    </p>
    <button onclick={() => void action('check')}
      >{m.check_access_again({}, { locale: $locale })}</button
    >
  {:else if view.type === 'signed-out'}
    <h2>{m.session_ended_or_expired({}, { locale: $locale })}</h2>
    <p role="status">
      {m.the_draft_was_removed_from_this_page({}, { locale: $locale })}
    </p>
  {:else if view.type === 'unavailable' || view.type === 'read-only'}
    <h2>
      {m.editing_is_unavailable_with_your_current_access(
        {},
        { locale: $locale },
      )}
    </h2>
    <p role="status">
      {m.no_private_drafts_remain_on_this_page({}, { locale: $locale })}
    </p>
    <button onclick={() => void action('check')}
      >{m.check_access_again({}, { locale: $locale })}</button
    >
  {:else if view.type === 'read-error'}
    <p role="status">
      {m.could_not_verify_access_the_draft_will({}, { locale: $locale })}
    </p>
    <button onclick={() => void action('check')}
      >{m.check_again_2({}, { locale: $locale })}</button
    >
  {:else if view.type === 'storage-unavailable'}
    <h2>{m.local_draft_unavailable({}, { locale: $locale })}</h2>
    <p role="status">
      {m.the_browser_blocked_reading_saving_or_clearing(
        {},
        { locale: $locale },
      )}
    </p>
    <button onclick={() => void action('storage')}
      >{m.try_again({}, { locale: $locale })}</button
    >
  {:else if view.type === 'editing'}
    <section data-private-editor>
      <p class="hint">
        {m.base_version_the_draft_is_kept_in(
          { version: view.version },
          { locale: $locale },
        )}
      </p>
      <IssueTextForm
        draft={view.draft}
        version={view.version}
        change={(draft) => screen.change(draft)}
        save={() => action('save')}
      />
    </section>
  {:else if view.type === 'saving'}
    <p role="status">
      {m.saving_your_changes_an_interruption_may_not({}, { locale: $locale })}
    </p>
  {:else if view.type === 'uncertain'}
    <section data-private-editor>
      <h2>{m.outcome_not_confirmed({}, { locale: $locale })}</h2>
      <p role="status">
        {m.your_changes_may_have_been_saved_to({}, { locale: $locale })}
      </p>
      <p class="hint">
        {m.the_request_and_its_key_are_kept({}, { locale: $locale })}
      </p>
      <button onclick={() => void action('retry')}
        >{m.resend_the_same_edit({}, { locale: $locale })}</button
      >
    </section>
  {:else if view.type === 'conflict'}
    <section data-private-editor>
      <h2>{m.the_issue_has_changed({}, { locale: $locale })}</h2>
      <p role="status">
        {m.this_request_did_not_change_the_issue(
          { version: view.version },
          { locale: $locale },
        )}
      </p>
      <h3>{m.your_draft({}, { locale: $locale })}</h3>
      <pre
        data-edit-draft>{`${view.draft.title}\n${view.draft.description}`}</pre>
      <button onclick={() => void action('review')}
        >{m.load_the_current_version_for_review(
          {},
          { locale: $locale },
        )}</button
      >
    </section>
  {:else if view.type === 'review'}
    <section data-private-editor>
      <h2>
        {m.review_versions_before_editing({}, { locale: $locale })}
      </h2>
      <h3>{m.your_draft({}, { locale: $locale })}</h3>
      <pre
        data-edit-draft>{`${view.draft.title}\n${view.draft.description}`}</pre>
      <h3>
        {m.current_version(
          { version: view.current.version },
          { locale: $locale },
        )}
      </h3>
      <pre
        data-edit-current>{`${view.current.title}\n${view.current.description ?? ''}`}</pre>
      <p class="hint">
        {m.choosing_a_version_does_not_submit_anything({}, { locale: $locale })}
      </p>
      <div class="choices">
        <button onclick={() => void choose('draft')}
          >{m.use_my_draft_on_version(
            { version: view.current.version },
            { locale: $locale },
          )}</button
        ><button onclick={() => void choose('current')}
          >{m.discard_draft_and_use_the_current_version(
            {},
            { locale: $locale },
          )}</button
        >
      </div>
    </section>
  {:else if view.type === 'saved'}
    <section data-private-editor>
      <h2>{m.edit_confirmed({}, { locale: $locale })}</h2>
      <p role="status">
        {view.receipt.changed
          ? m.text_saved({}, { locale: $locale })
          : m.no_changes_needed({}, { locale: $locale })}
        · {view.receipt.issue_key} ·
        {m.version_3(
          { result_version: view.receipt.result_version },
          { locale: $locale },
        )}
      </p>
      <a
        href={`/projects/${view.receipt.project_id}/issues/${view.receipt.issue_number}`}
        >{m.open_the_updated_issue({}, { locale: $locale })}</a
      >{#if route !== undefined}<a
          href={`/projects/${route.project}/issues/${route.number}/edit`}
          >{m.edit_again({}, { locale: $locale })}</a
        >{/if}
    </section>
  {/if}
</main>

<style>
  .editor {
    max-width: 52rem;
    width: 100%;
    min-width: 0;
    text-align: left;
  }
  section {
    margin-top: 1.5rem;
  }
  .choices {
    display: flex;
    flex-wrap: wrap;
    gap: 0.75rem 1.25rem;
  }
  section a {
    color: var(--primary);
    display: inline-flex;
    align-items: center;
    min-height: var(--target);
    margin-right: 1rem;
  }
  a:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 2px;
  }
  button {
    min-height: var(--target);
  }
  h1:focus {
    outline: none;
  }
  pre {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 20rem;
    overflow: auto;
    padding: 1rem;
    border: 1px solid var(--border);
    border-radius: 0.5rem;
    background: var(--surface);
    color: var(--text);
  }
</style>
