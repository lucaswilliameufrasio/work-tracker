<script lang="ts">
  import { flushSync, onMount, tick } from 'svelte';
  import IssueCreationForm from './IssueCreationForm.svelte';
  import {
    creationProject,
    IssueCreationScreen,
    type CreationState,
  } from './issue-creation-screen';
  import type { IssueCreationInput } from './issue-creation';
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';

  const project = creationProject(
    globalThis.location.pathname,
    globalThis.location.search,
  );
  let view = $state<CreationState>({ type: 'idle' });
  let heading: HTMLElement | undefined;
  const screen = new IssueCreationScreen(project, (state) => {
    view = state;
  });

  async function submit(input: IssueCreationInput): Promise<void> {
    await screen.submit(input);
    await tick();
    heading?.focus();
  }
  async function retry(): Promise<void> {
    await screen.retry();
    await tick();
    heading?.focus();
  }
  async function check(): Promise<void> {
    await screen.start();
    await tick();
    heading?.focus();
  }

  onMount(() => {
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
      screen.dispose();
    };
  });
</script>

<main class="creation has-page-header form-page">
  <header class="page-header">
    <h1 tabindex="-1" bind:this={heading}>
      {m.create_issue({}, { locale: $locale })}
    </h1>
    <nav aria-label={m.issue_creation_navigation({}, { locale: $locale })}>
      <a href="/projects">{m.my_projects({}, { locale: $locale })}</a>
      {#if project !== undefined}<a href={`/projects/${project}/issues`}
          >{m.back_to_the_issue_list({}, { locale: $locale })}</a
        >{/if}
    </nav>
  </header>
  <p class="intro">
    {m.issue_creation_is_under_development_your_member({}, { locale: $locale })}
  </p>
  {#if view.type === 'idle' || view.type === 'checking'}
    <p role="status">
      {m.checking_your_session_and_access({}, { locale: $locale })}
    </p>
  {:else if view.type === 'suspended'}
    <p role="status">
      {m.data_is_hidden_until_access_is_checked_2({}, { locale: $locale })}
    </p>
    <button onclick={() => void check()}
      >{m.check_access_again({}, { locale: $locale })}</button
    >
  {:else if view.type === 'signed-out'}
    <h2>{m.session_ended_or_expired({}, { locale: $locale })}</h2>
    <p role="status">
      {m.no_private_data_is_shown_sign_in({}, { locale: $locale })}
    </p>
  {:else if view.type === 'unavailable'}
    <h2>{m.content_unavailable({}, { locale: $locale })}</h2>
    <p role="status">
      {m.this_page_is_unavailable_with_your_current({}, { locale: $locale })}
    </p>
    <button onclick={() => void check()}
      >{m.check_access_again({}, { locale: $locale })}</button
    >
  {:else if view.type === 'read-only'}
    <h2>
      {m.you_have_read_only_access_to_this({}, { locale: $locale })}
    </h2>
    <p role="status">
      {m.you_can_view_the_project_but_you({}, { locale: $locale })}
    </p>
    <button onclick={() => void check()}
      >{m.check_access_again({}, { locale: $locale })}</button
    >
  {:else if view.type === 'read-error'}
    <p role="status">
      {m.could_not_verify_access_no_requests_were({}, { locale: $locale })}
    </p>
    <button onclick={() => void check()}
      >{m.check_again_2({}, { locale: $locale })}</button
    >
  {:else if view.type === 'editing'}
    <section
      data-private-creation
      aria-label={m.new_issue({}, { locale: $locale })}
    >
      <p class="hint">
        {m.the_draft_exists_only_on_this_page({}, { locale: $locale })}
      </p>
      {#if project}<IssueCreationForm
          {project}
          {submit}
          actor={screen.actorId}
        />{/if}
    </section>
  {:else if view.type === 'submitting'}
    <p role="status">
      {m.submitting_a_request_do_not_create_another({}, { locale: $locale })}
    </p>
  {:else if view.type === 'uncertain'}
    <section data-private-creation>
      <h2>{m.outcome_not_confirmed({}, { locale: $locale })}</h2>
      <p role="status">
        {m.the_issue_may_have_been_created_or({}, { locale: $locale })}
      </p>
      <p class="hint">
        {m.do_not_reload_or_leave_this_page({}, { locale: $locale })}
      </p>
      <button onclick={() => void retry()}
        >{m.resend_the_same_request({}, { locale: $locale })}</button
      >
      <button onclick={() => screen.discard()}
        >{m.discard_unconfirmed_request({}, { locale: $locale })}</button
      >
    </section>
  {:else if view.type === 'confirmed'}
    <section data-private-creation>
      <h2>{m.issue_created_2({}, { locale: $locale })}</h2>
      <p role="status">{view.receipt.issue_key}</p>
      <a
        href={`/projects/${view.receipt.project_id}/issues/${view.receipt.issue_number}`}
        >{m.open_the_new_issue({}, { locale: $locale })}</a
      >
      {#if project !== undefined}<a href={`/projects/${project}/issues/new`}
          >{m.create_another_issue({}, { locale: $locale })}</a
        >{/if}
    </section>
  {/if}
</main>

<style>
  .creation {
    width: 100%;
    min-width: 0;
    text-align: left;
  }
  section {
    margin-top: 1.5rem;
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
</style>
