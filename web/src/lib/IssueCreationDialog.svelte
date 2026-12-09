<script lang="ts">
  import { flushSync, onMount, tick } from 'svelte';
  import IssueCreationForm from './IssueCreationForm.svelte';
  import {
    IssueCreationScreen,
    type CreationState,
  } from './issue-creation-screen';
  import type {
    IssueCreationInput,
    IssueCreationReceipt,
  } from './issue-creation';
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';

  let {
    project,
    projectName,
    onClose,
    onCreated,
  }: {
    project: string;
    projectName?: string;
    onClose: () => void;
    onCreated: (receipt: IssueCreationReceipt) => void;
  } = $props();

  let view = $state<CreationState>({ type: 'idle' });
  let dialog: globalThis.HTMLDialogElement | undefined;
  // svelte-ignore state_referenced_locally (The dialog is mounted for one project and closed before another opens.)
  const screen = new IssueCreationScreen(project, (state) => {
    view = state;
    if (state.type === 'confirmed') {
      onCreated(state.receipt);
    }
  });

  async function focusTitle(): Promise<void> {
    await tick();
    dialog?.querySelector<HTMLElement>('#issue-title')?.focus();
  }
  async function submit(input: IssueCreationInput): Promise<void> {
    await screen.submit(input);
  }
  function close(): void {
    // While a request is in flight the dialog stays; an unconfirmed request
    // is kept in the tab and comes back when the dialog opens again.
    if (view.type === 'submitting') {
      return;
    }
    onClose();
  }

  onMount(() => {
    dialog?.showModal();
    // Private content leaves the screen when the window loses focus; the draft
    // stays in this tab and returns after access is checked again
    // (docs/issue-creation-screen-design.md).
    const conceal = () => flushSync(() => screen.suspend());
    const restore = () => {
      if (document.visibilityState === 'visible') {
        void screen.start().then(focusTitle);
      }
    };
    const visibility = () => {
      if (document.visibilityState === 'hidden') {
        conceal();
      } else {
        restore();
      }
    };
    globalThis.addEventListener('blur', conceal);
    globalThis.addEventListener('pagehide', conceal);
    globalThis.addEventListener('focus', restore);
    document.addEventListener('visibilitychange', visibility);
    void screen.start().then(focusTitle);
    return () => {
      globalThis.removeEventListener('blur', conceal);
      globalThis.removeEventListener('pagehide', conceal);
      globalThis.removeEventListener('focus', restore);
      document.removeEventListener('visibilitychange', visibility);
      screen.dispose();
    };
  });
</script>

<dialog
  bind:this={dialog}
  class="creation-dialog"
  aria-labelledby="creation-dialog-title"
  oncancel={(event) => {
    event.preventDefault();
    close();
  }}
  onclick={(event) => {
    if (event.target === dialog) {
      close();
    }
  }}
>
  <header>
    <p class="context">
      {#if projectName}<span class="project">{projectName}</span><span
          class="sep"
          aria-hidden="true">›</span
        >{/if}<span id="creation-dialog-title"
        >{m.new_issue({}, { locale: $locale })}</span
      >
    </p>
    <button
      type="button"
      class="close"
      aria-label={m.close({}, { locale: $locale })}
      disabled={view.type === 'submitting'}
      onclick={close}
      ><svg viewBox="0 0 16 16" aria-hidden="true"
        ><path d="M4 4l8 8M12 4l-8 8" /></svg
      ></button
    >
  </header>

  {#if view.type === 'editing'}
    <section data-private-creation>
      <IssueCreationForm
        {project}
        {submit}
        variant="dialog"
        actor={screen.actorId}
      />
    </section>
  {:else if view.type === 'idle' || view.type === 'checking'}
    <p class="state" role="status">
      {m.checking_your_session_and_access({}, { locale: $locale })}
    </p>
  {:else if view.type === 'submitting'}
    <p class="state" role="status">
      {m.submitting_a_request_do_not_create_another({}, { locale: $locale })}
    </p>
  {:else if view.type === 'uncertain'}
    <section class="state" data-private-creation>
      <h2>{m.outcome_not_confirmed({}, { locale: $locale })}</h2>
      <p role="status">
        {m.the_issue_may_have_been_created_or({}, { locale: $locale })}
      </p>
      <p class="hint">
        {m.do_not_reload_or_leave_this_page({}, { locale: $locale })}
      </p>
      <div class="state-actions">
        <button class="action-primary" onclick={() => void screen.retry()}
          >{m.resend_the_same_request({}, { locale: $locale })}</button
        >
        <button onclick={() => screen.discard()}
          >{m.discard_unconfirmed_request({}, { locale: $locale })}</button
        >
      </div>
    </section>
  {:else if view.type === 'read-only'}
    <section class="state">
      <h2>{m.you_have_read_only_access_to_this({}, { locale: $locale })}</h2>
      <p role="status">
        {m.you_can_view_the_project_but_you({}, { locale: $locale })}
      </p>
    </section>
  {:else if view.type === 'signed-out'}
    <section class="state">
      <h2>{m.session_ended_or_expired({}, { locale: $locale })}</h2>
      <p role="status">
        {m.no_private_data_is_shown_sign_in({}, { locale: $locale })}
      </p>
    </section>
  {:else if view.type === 'suspended'}
    <section class="state">
      <p role="status">
        {m.draft_discarded_when_window_lost_focus({}, { locale: $locale })}
      </p>
      <button onclick={() => void screen.start().then(focusTitle)}
        >{m.start_again({}, { locale: $locale })}</button
      >
    </section>
  {:else if view.type === 'unavailable' || view.type === 'read-error'}
    <section class="state">
      <p role="status">
        {view.type === 'unavailable'
          ? m.this_page_is_unavailable_with_your_current(
              {},
              { locale: $locale },
            )
          : m.could_not_verify_access_no_requests_were({}, { locale: $locale })}
      </p>
      <button onclick={() => void screen.start().then(focusTitle)}
        >{m.check_again_2({}, { locale: $locale })}</button
      >
    </section>
  {/if}
</dialog>

<style>
  .creation-dialog {
    width: min(42rem, calc(100vw - 32px));
    max-height: min(40rem, calc(100dvh - 32px));
    margin: 12vh auto auto;
    padding: 0;
    overflow: auto;
    border: 1px solid var(--control-border);
    border-radius: var(--radius-panel);
    background: var(--surface-raised);
    color: var(--text);
    box-shadow: 0 16px 48px rgb(0 0 0 / 35%);
  }
  .creation-dialog::backdrop {
    background: rgb(0 0 0 / 45%);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 12px 12px 6px 20px;
  }
  .context {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    margin: 0;
    color: var(--muted);
    font-size: 0.8125rem;
  }
  .project {
    overflow: hidden;
    padding: 2px 8px;
    border: 1px solid var(--border);
    border-radius: 6px;
    color: var(--text);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sep {
    color: var(--muted);
  }
  .close {
    display: grid;
    place-items: center;
    width: 28px;
    min-height: 28px;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--muted);
  }
  .close:hover {
    background: var(--surface-soft);
    color: var(--text);
  }
  .close svg {
    width: 14px;
    height: 14px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
  }
  .state {
    display: grid;
    gap: 10px;
    justify-items: start;
    margin: 0;
    padding: 12px 20px 20px;
  }
  .state h2 {
    margin: 0;
    font-size: 1rem;
  }
  .state p {
    margin: 0;
  }
  .state .hint {
    color: var(--muted);
    font-size: 0.8125rem;
  }
  .state-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  @media (max-width: 640px) {
    .creation-dialog[open] {
      display: flex;
      flex-direction: column;
    }
    .creation-dialog > section {
      display: flex;
      flex: 1;
      flex-direction: column;
    }
    .creation-dialog > section > :global(form) {
      flex: 1;
    }
    .creation-dialog {
      width: 100vw;
      max-width: none;
      max-height: 100dvh;
      height: 100dvh;
      margin: 0;
      border: 0;
      border-radius: 0;
    }
  }
</style>
