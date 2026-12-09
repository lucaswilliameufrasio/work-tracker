<script lang="ts">
  import { flushSync, onMount, tick } from 'svelte';
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import {
    SessionScreen,
    type SessionScreenState,
    type TerminationTarget,
  } from './session-screen';

  let view = $state<SessionScreenState>({ type: 'idle' });
  let container: HTMLElement | undefined;
  const screen = new SessionScreen((state) => {
    view = state;
  });
  const dates = $derived(
    new Intl.DateTimeFormat($locale, {
      dateStyle: 'medium',
      timeStyle: 'short',
      timeZone: 'UTC',
    }),
  );

  function date(value: string): string {
    return `${dates.format(new Date(value))} UTC`;
  }

  async function focusHeading(): Promise<void> {
    await tick();
    container?.querySelector<HTMLElement>('[data-view-heading]')?.focus();
  }

  async function choose(id?: string): Promise<void> {
    if (id === undefined) {
      screen.chooseAll();
    } else {
      screen.choose(id);
    }
    await focusHeading();
  }

  async function cancel(target: TerminationTarget): Promise<void> {
    const id = target.type === 'all' ? 'end-all' : `end-${target.session.id}`;
    screen.cancel();
    await tick();
    container?.querySelector<HTMLElement>(`#${id}`)?.focus();
  }

  async function perform(action: () => Promise<void>): Promise<void> {
    await action();
    await focusHeading();
  }

  onMount(() => {
    const conceal = () => flushSync(() => screen.suspend());
    const restore = () => {
      if (document.visibilityState === 'visible') {
        void screen.resume();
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
    globalThis.addEventListener('pagehide', conceal);
    globalThis.addEventListener('blur', conceal);
    globalThis.addEventListener('focus', restore);
    globalThis.addEventListener('pageshow', pageShow);
    document.addEventListener('visibilitychange', visibility);
    if (document.visibilityState === 'visible') {
      void screen.start();
    } else {
      screen.suspend();
    }
    return () => {
      globalThis.removeEventListener('pagehide', conceal);
      globalThis.removeEventListener('blur', conceal);
      globalThis.removeEventListener('focus', restore);
      globalThis.removeEventListener('pageshow', pageShow);
      document.removeEventListener('visibilitychange', visibility);
      screen.dispose();
    };
  });
</script>

<main class="sessions has-page-header" bind:this={container}>
  <header class="page-header">
    <h1>{m.my_sessions({}, { locale: $locale })}</h1>
  </header>
  <p class="intro">
    {m.review_your_active_sessions_and_end_any({}, { locale: $locale })}
  </p>

  {#if view.type === 'idle' || view.type === 'loading'}
    <p role="status">{m.loading_sessions({}, { locale: $locale })}</p>
  {:else if view.type === 'suspended'}
    <h2 tabindex="-1" data-view-heading>
      {m.sessions_hidden_until_access_is_checked_again({}, { locale: $locale })}
    </h2>
    <p role="status">
      {m.your_sessions_will_be_checked_again_when({}, { locale: $locale })}
    </p>
    <button onclick={() => void perform(() => screen.refresh())}
      >{m.check_sessions({}, { locale: $locale })}</button
    >
  {:else if view.type === 'ready'}
    {#if view.notice}<p role="status" class="success">{view.notice}</p>{/if}
    <h2 tabindex="-1" data-view-heading>
      {m.active_sessions_on_this_page({}, { locale: $locale })}
    </h2>
    <p class="hint">
      {m.this_list_does_not_track_devices_ip({}, { locale: $locale })}
    </p>
    {#if view.page.data.length === 0}
      <p role="status">
        {m.no_active_sessions_on_this_page({}, { locale: $locale })}
      </p>
    {:else}
      <ul
        class="session-list"
        aria-label={m.active_sessions({}, { locale: $locale })}
      >
        {#each view.page.data as session (session.id)}
          <li data-session-id={session.id}>
            <div>
              <h3>
                {session.is_current
                  ? m.current_session({}, { locale: $locale })
                  : m.other_session({}, { locale: $locale })}
              </h3>
              <p class="reference">
                {m.reference(
                  { value: session.id.slice(-8) },
                  { locale: $locale },
                )}
              </p>
              <dl>
                <div>
                  <dt>{m.started({}, { locale: $locale })}</dt>
                  <dd>
                    <time datetime={session.created_at}
                      >{date(session.created_at)}</time
                    >
                  </dd>
                </div>
                <div>
                  <dt>{m.last_activity({}, { locale: $locale })}</dt>
                  <dd>
                    <time datetime={session.last_activity_at}
                      >{date(session.last_activity_at)}</time
                    >
                  </dd>
                </div>
                <div>
                  <dt>{m.expires_2({}, { locale: $locale })}</dt>
                  <dd>
                    <time datetime={session.expires_at}
                      >{date(session.expires_at)}</time
                    >
                  </dd>
                </div>
              </dl>
            </div>
            <button
              class="secondary"
              id={`end-${session.id}`}
              onclick={() => void choose(session.id)}
              aria-label={session.is_current
                ? m.end_current_session({}, { locale: $locale })
                : m.end_session(
                    { value: session.id.slice(-8) },
                    { locale: $locale },
                  )}>{m.end_session_2({}, { locale: $locale })}</button
            >
          </li>
        {/each}
      </ul>
    {/if}
    <nav
      class="page-actions"
      aria-label={m.session_pagination({}, { locale: $locale })}
    >
      <button
        class="secondary"
        onclick={() => void perform(() => screen.refresh())}
        >{m.back_to_first_page({}, { locale: $locale })}</button
      >
      {#if view.page.has_more}<button
          onclick={() => void perform(() => screen.next())}
          >{m.next_page({}, { locale: $locale })}</button
        >{/if}
    </nav>
    <section class="global-action" aria-labelledby="end-all-title">
      <h2 id="end-all-title">
        {m.end_all_sessions({}, { locale: $locale })}
      </h2>
      <p>
        {m.ends_all_your_sessions_including_the_one({}, { locale: $locale })}
      </p>
      <button class="secondary" id="end-all" onclick={() => void choose()}
        >{m.end_all_sessions_2({}, { locale: $locale })}</button
      >
    </section>
  {:else if view.type === 'confirm'}
    {@const target = view.target}
    <section class="confirmation" aria-labelledby="confirmation-title">
      <h2 id="confirmation-title" tabindex="-1" data-view-heading>
        {target.type === 'all'
          ? m.end_all_sessions_3({}, { locale: $locale })
          : target.session.is_current
            ? m.end_the_current_session({}, { locale: $locale })
            : m.end_this_session({}, { locale: $locale })}
      </h2>
      {#if target.type === 'all'}
        <p>
          {m.all_your_sessions_will_end_you_will({}, { locale: $locale })}
        </p>
      {:else}
        {@const reference = target.session.id.slice(-8)}
        {@const started = date(target.session.created_at)}
        <p>
          {m.reference_started_on({ reference, started }, { locale: $locale })}
        </p>
        <p>
          {target.session.is_current
            ? m.confirming_will_sign_you_out_of_this({}, { locale: $locale })
            : m.your_other_sessions_will_remain_active({}, { locale: $locale })}
        </p>
      {/if}
      <div class="page-actions">
        <button class="secondary" onclick={() => void cancel(target)}
          >{m.cancel({}, { locale: $locale })}</button
        >
        <button
          class="danger"
          onclick={() => void perform(() => screen.submit())}
          >{target.type === 'all'
            ? m.confirm_ending_all_sessions({}, { locale: $locale })
            : m.confirm_ending_this_session({}, { locale: $locale })}</button
        >
      </div>
    </section>
  {:else if view.type === 'submitting'}
    <p role="status">
      {m.ending_sessions_wait_for_confirmation({}, { locale: $locale })}
    </p>
  {:else if view.type === 'signed-out'}
    <h2 tabindex="-1" data-view-heading>
      {view.reason === 'completed'
        ? m.session_ended({}, { locale: $locale })
        : m.your_session_is_inactive({}, { locale: $locale })}
    </h2>
    <p role="status">
      {view.reason === 'completed'
        ? m.this_session_has_ended_your_private_session({}, { locale: $locale })
        : m.an_active_session_is_required_to_view({}, { locale: $locale })}
    </p>
    <a href="/">{m.back_to_the_installation({}, { locale: $locale })}</a>
  {:else if view.type === 'unavailable'}
    <h2 tabindex="-1" data-view-heading>
      {m.session_management_is_not_enabled({}, { locale: $locale })}
    </h2>
    <p role="status">
      {m.this_feature_is_not_enabled_on_this({}, { locale: $locale })}
    </p>
    <button
      class="secondary"
      onclick={() => void perform(() => screen.refresh())}
      >{m.check_again_2({}, { locale: $locale })}</button
    >
  {:else if view.type === 'mutation-uncertain'}
    <h2 tabindex="-1" data-view-heading>
      {m.session_termination_not_confirmed({}, { locale: $locale })}
    </h2>
    <p role="alert">
      {m.could_not_confirm_the_outcome_check_your({}, { locale: $locale })}
    </p>
    <button onclick={() => void perform(() => screen.refresh())}
      >{m.check_sessions({}, { locale: $locale })}</button
    >
  {:else}
    {#if view.notice}<p role="status" class="success">{view.notice}</p>{/if}
    <h2 tabindex="-1" data-view-heading>
      {m.could_not_load_sessions({}, { locale: $locale })}
    </h2>
    <p role="alert">
      {m.check_your_connection_and_try_loading_your({}, { locale: $locale })}
    </p>
    <button onclick={() => void perform(() => screen.refresh())}
      >{m.check_again_2({}, { locale: $locale })}</button
    >
  {/if}
</main>

<style>
  h2:focus {
    outline: 2px solid var(--border);
    outline-offset: 6px;
  }
  h3 {
    margin: 0;
    font-size: 1rem;
    font-weight: 600;
  }
  .session-list {
    list-style: none;
    padding: 0;
    margin: 24px 0;
  }
  li {
    display: flex;
    justify-content: space-between;
    align-items: start;
    gap: 20px;
    padding: 24px 0;
    border-top: 1px solid var(--border);
  }
  li:last-child {
    border-bottom: 1px solid var(--border);
  }
  .reference {
    color: var(--muted);
    font-size: 0.8125rem;
    margin: 8px 0 16px;
  }
  dl {
    margin: 0;
    font-size: 0.875rem;
    line-height: 1.7;
  }
  dl div {
    display: grid;
    grid-template-columns: 120px 1fr;
    gap: 12px;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .page-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    align-items: center;
  }
  .secondary {
    color: var(--text);
    background: var(--surface);
    border: 1px solid var(--border);
  }
  .danger {
    color: var(--on-danger);
    background: var(--danger);
  }
  /* Ending every session is destructive: a tinted block, not a bigger title. */
  .global-action {
    margin-top: 32px;
    padding: 14px 16px 16px;
    border: 1px solid color-mix(in srgb, var(--danger) 45%, var(--border));
    border-radius: var(--radius-panel);
  }
  .global-action h2,
  .confirmation h2 {
    font-size: 1rem;
  }
  .global-action h2 {
    margin-top: 0;
  }
  .global-action button {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 45%, var(--border));
  }
  .success {
    color: var(--primary);
  }
  a {
    color: var(--primary);
    display: inline-flex;
    align-items: center;
    min-height: var(--target);
  }
  a:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 2px;
  }
  @media (max-width: 540px) {
    li {
      flex-direction: column;
    }
    dl div {
      grid-template-columns: 104px 1fr;
      gap: 8px;
    }
  }
</style>
