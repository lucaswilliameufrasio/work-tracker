<script lang="ts">
  import { onMount } from 'svelte';
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import { getProjectPage, type AccessibleProject } from './projects';
  import { getCurrentSession, SessionRequestError } from './sessions.ts';

  type Message = () => string;
  type View =
    | { type: 'checking' }
    | { type: 'editing' }
    | { type: 'submitting' }
    | { type: 'issued'; delivery: string; inviteUrl: string; token: string }
    | { type: 'rejected'; message: Message }
    | { type: 'unauthenticated' };

  type GrantView =
    | { type: 'hidden' }
    | { type: 'editing'; configured: boolean; notice: Message | undefined }
    | { type: 'saving'; configured: boolean };

  let view = $state<View>({ type: 'checking' });
  let grantView = $state<GrantView>({ type: 'hidden' });
  let email = $state('');
  let role = $state('member');
  type Assignment = {
    key: number;
    project_id: string;
    role: 'viewer' | 'member' | 'manager';
  };
  let projects = $state<Assignment[]>([]);
  let available = $state<AccessibleProject[]>([]);
  let cursor = $state<string | undefined>();
  let loadingProjects = $state(false);
  let projectError = $state<Message>();
  let nextKey = 0;
  function addProject() {
    projects.push({ key: nextKey++, project_id: '', role: 'viewer' });
    if (available.length === 0) void loadProjects();
  }
  async function loadProjects() {
    if (loadingProjects) return;
    loadingProjects = true;
    projectError = undefined;
    try {
      const page = await getProjectPage(cursor, false, controller.signal);
      available = [...available, ...page.data];
      cursor = page.has_more ? page.next_cursor : undefined;
    } catch {
      projectError = () =>
        m.could_not_load_projects_you_can_also({}, { locale: $locale });
    } finally {
      loadingProjects = false;
    }
  }
  function changeRole(value: string) {
    role = value;
    if (value === 'guest') {
      if (!projects.length) addProject();
      for (const assignment of projects) {
        if (assignment.role === 'manager') assignment.role = 'member';
      }
    }
  }
  let csrf = $state<string | undefined>(undefined);
  let grantScope = $state('read');
  let allProjects = $state(false);
  let grantProjectId = $state('');
  const statuses = $derived({
    pending: m.pending_2({}, { locale: $locale }),
    accepted: m.accepted({}, { locale: $locale }),
    expired: m.expired({}, { locale: $locale }),
    canceled: m.canceled_2({}, { locale: $locale }),
  });
  type HistoryItem = {
    id: string;
    email: string | null;
    status: keyof typeof statuses;
    expires_at: string;
  };
  let history = $state<{ items: HistoryItem[]; next: string | null } | null>(
    null,
  );
  let readingHistory = $state(false);
  let waiting = $state<{
    items: { id: string; email: string; requested_at: string }[];
    next: string | null;
  } | null>(null);
  let loadingWaiting = $state(false);
  let waitingError = $state<Message>();
  async function readWaiting(before?: string) {
    if (loadingWaiting) return;
    loadingWaiting = true;
    waitingError = undefined;
    try {
      const response = await fetch(
        `/api/v1/invitations/waiting${before ? `?before=${encodeURIComponent(before)}` : ''}`,
        { cache: 'no-store', signal: controller.signal },
      );
      if (!response.ok) {
        waiting = null;
        waitingError =
          response.status === 403
            ? () =>
                m.only_organization_owners_and_administrators_can_view(
                  {},
                  { locale: $locale },
                )
            : () => m.could_not_load_signups({}, { locale: $locale });
        return;
      }
      waiting = await response.json();
    } catch {
      waiting = null;
      waitingError = () => m.could_not_load_signups({}, { locale: $locale });
    } finally {
      loadingWaiting = false;
    }
  }
  let historyError = $state<Message>();
  let confirmId = $state<string | null>(null);
  async function cancelInvite(id: string) {
    if (!csrf || readingHistory) return;
    readingHistory = true;
    confirmId = null;
    historyError = undefined;
    try {
      const res = await fetch('/api/v1/invitations/cancel', {
        method: 'POST',
        headers: { 'content-type': 'application/json', 'x-csrf-token': csrf },
        body: JSON.stringify({ id }),
        signal: controller.signal,
      });
      if (!res.ok) throw new Error();
      const invite = history?.items.find((item) => item.id === id);
      if (invite) invite.status = 'canceled';
    } catch {
      history = null;
      historyError = () =>
        m.could_not_confirm_cancellation_check_the_invitation(
          {},
          { locale: $locale },
        );
    } finally {
      readingHistory = false;
    }
  }
  async function readHistory(before?: string) {
    if (readingHistory) return;
    readingHistory = true;
    historyError = undefined;
    try {
      const response = await fetch(
        `/api/v1/invitations${before ? `?before=${encodeURIComponent(before)}` : ''}`,
        { cache: 'no-store', signal: controller.signal },
      );
      if (!response.ok) {
        history = null;
        historyError =
          response.status === 403
            ? () =>
                m.only_organization_administrators_can_view_this_history(
                  {},
                  { locale: $locale },
                )
            : () => m.could_not_load_invitations({}, { locale: $locale });
        return;
      }
      history = await response.json();
    } catch {
      history = null;
      historyError = () =>
        m.could_not_load_invitations({}, { locale: $locale });
    } finally {
      readingHistory = false;
    }
  }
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
      await loadGrant();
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

  async function loadGrant(): Promise<void> {
    try {
      const response = await fetch('/api/v1/mcp/grant', {
        credentials: 'same-origin',
        cache: 'no-store',
        signal: controller.signal,
      });
      if (!response.ok) {
        grantView = { type: 'hidden' };
        return;
      }
      const payload: unknown = await response.json();
      const configured =
        typeof payload === 'object' &&
        payload !== null &&
        'configured' in payload &&
        payload.configured === true;
      grantView = { type: 'editing', configured, notice: undefined };
    } catch {
      if (!controller.signal.aborted) {
        grantView = {
          type: 'editing',
          configured: false,
          notice: () =>
            m.could_not_load_mcp_access_settings({}, { locale: $locale }),
        };
      }
    }
  }

  async function saveGrant(event: globalThis.SubmitEvent): Promise<void> {
    event.preventDefault();
    if (csrf === undefined || grantView.type !== 'editing') {
      return;
    }
    const configured = grantView.configured;
    grantView = { type: 'saving', configured };
    try {
      const response = await fetch('/api/v1/mcp/grant', {
        method: 'PUT',
        credentials: 'same-origin',
        cache: 'no-store',
        headers: {
          'content-type': 'application/json',
          'x-csrf-token': csrf,
        },
        body: JSON.stringify({
          scope: grantScope,
          all_projects: allProjects,
          projects: allProjects ? [] : [grantProjectId],
        }),
        signal: controller.signal,
      });
      if (!response.ok) {
        grantView = {
          type: 'editing',
          configured,
          notice: () => m.mcp_access_was_not_saved({}, { locale: $locale }),
        };
        return;
      }
      grantView = {
        type: 'editing',
        configured: true,
        notice: () =>
          m.mcp_access_was_saved_on_this_installation({}, { locale: $locale }),
      };
    } catch {
      if (!controller.signal.aborted) {
        grantView = {
          type: 'editing',
          configured,
          notice: () => m.could_not_reach_puxiri({}, { locale: $locale }),
        };
      }
    }
  }

  async function revokeGrant(): Promise<void> {
    if (
      csrf === undefined ||
      grantView.type !== 'editing' ||
      !grantView.configured
    ) {
      return;
    }
    grantView = { type: 'saving', configured: true };
    try {
      const response = await fetch('/api/v1/mcp/grant', {
        method: 'DELETE',
        credentials: 'same-origin',
        cache: 'no-store',
        headers: {
          'x-csrf-token': csrf,
        },
        signal: controller.signal,
      });
      if (!response.ok) {
        grantView = {
          type: 'editing',
          configured: true,
          notice: () => m.mcp_access_was_not_revoked({}, { locale: $locale }),
        };
        return;
      }
      grantView = {
        type: 'editing',
        configured: false,
        notice: () => m.mcp_access_was_revoked({}, { locale: $locale }),
      };
    } catch {
      if (!controller.signal.aborted) {
        grantView = {
          type: 'editing',
          configured: true,
          notice: () => m.could_not_reach_puxiri({}, { locale: $locale }),
        };
      }
    }
  }

  async function submit(event: globalThis.SubmitEvent): Promise<void> {
    event.preventDefault();
    if (view.type !== 'editing' || csrf === undefined) {
      return;
    }
    view = { type: 'submitting' };
    try {
      const response = await fetch('/api/v1/invitations', {
        method: 'POST',
        credentials: 'same-origin',
        cache: 'no-store',
        headers: {
          'content-type': 'application/json',
          'x-csrf-token': csrf,
        },
        body: JSON.stringify({
          email,
          role,
          projects: projects.map(({ project_id, role }) => ({
            project_id: project_id.trim(),
            role,
          })),
        }),
        signal: controller.signal,
      });
      if (response.status === 401) {
        view = { type: 'unauthenticated' };
        return;
      }
      if (!response.ok) {
        view = {
          type: 'rejected',
          message: () =>
            m.the_invitation_was_not_issued({}, { locale: $locale }),
        };
        return;
      }
      const payload: unknown = await response.json();
      if (
        typeof payload !== 'object' ||
        payload === null ||
        !('delivery' in payload) ||
        !('invite_url' in payload) ||
        !('token' in payload) ||
        typeof payload.delivery !== 'string' ||
        typeof payload.invite_url !== 'string' ||
        typeof payload.token !== 'string'
      ) {
        view = {
          type: 'rejected',
          message: () =>
            m.the_invitation_response_was_incomplete({}, { locale: $locale }),
        };
        return;
      }
      view = {
        type: 'issued',
        delivery: payload.delivery,
        inviteUrl: payload.invite_url,
        token: payload.token,
      };
    } catch {
      if (!controller.signal.aborted) {
        view = {
          type: 'rejected',
          message: () => m.could_not_reach_puxiri({}, { locale: $locale }),
        };
      }
    }
  }
</script>

<main class="has-page-header">
  <header class="page-header">
    <h1>{m.invitations({}, { locale: $locale })}</h1>
  </header>
  <p class="intro">
    {m.people_who_sign_in_through_muira_without({}, { locale: $locale })}
  </p>
  {#if view.type === 'checking' || view.type === 'submitting'}
    <p role="status">
      {m.preparing_the_invitation({}, { locale: $locale })}
    </p>
  {:else if view.type === 'unauthenticated'}
    <p role="status">
      {m.sign_in_before_inviting_someone({}, { locale: $locale })}
    </p>
    <p><a href="/">{m.go_to_sign_in({}, { locale: $locale })}</a></p>
  {:else if view.type === 'rejected'}
    <p role="status">{view.message()}</p>
    <button type="button" onclick={() => (view = { type: 'editing' })}>
      {m.back({}, { locale: $locale })}
    </button>
  {:else if view.type === 'issued'}
    <p role="status">
      {#if view.delivery === 'queued'}
        {m.the_provider_queued_the_email_delivery_has({}, { locale: $locale })}
      {:else if view.delivery === 'unconfigured'}
        {m.no_email_provider_is_configured_copy_the({}, { locale: $locale })}
      {:else}
        {m.email_delivery_could_not_be_confirmed_copy({}, { locale: $locale })}
      {/if}
    </p>
    <p>
      {m.address({}, { locale: $locale })}
      <a href={view.inviteUrl}>{view.inviteUrl}</a>
    </p>
    <p>
      {m.one_time_token({}, { locale: $locale })} <code>{view.token}</code>
    </p>
  {:else}
    <section aria-label={m.signups_pending_approval({}, { locale: $locale })}>
      <h2>
        {m.signups_pending_approval({}, { locale: $locale })}
      </h2>
      <button
        type="button"
        disabled={loadingWaiting}
        onclick={() => void readWaiting()}
        >{m.view_signups({}, { locale: $locale })}</button
      >
      {#if waitingError}<p role="alert">{waitingError()}</p>{/if}
      {#if waiting}
        {#if !waiting.items.length}<p>
            {m.no_signups_on_this_page({}, { locale: $locale })}
          </p>{:else}
          <ul>
            {#each waiting.items as item (item.id)}<li>
                {item.email}
                <button
                  type="button"
                  disabled={view.type !== 'editing'}
                  onclick={() => {
                    email = item.email;
                    projects = [];
                    changeRole('member');
                  }}>{m.use_in_invitation({}, { locale: $locale })}</button
                >
              </li>{/each}
          </ul>
        {/if}
        {#if waiting.next}<button
            type="button"
            disabled={loadingWaiting}
            onclick={() => void readWaiting(waiting?.next ?? undefined)}
            >{m.next_signups({}, { locale: $locale })}</button
          >{/if}
      {/if}
    </section>
    <section aria-labelledby="new-invitation-title">
      <h2 id="new-invitation-title">
        {m.new_invitation({}, { locale: $locale })}
      </h2>
      <form onsubmit={(event) => void submit(event)}>
        <label>
          {m.email_2({}, { locale: $locale })}
          <input bind:value={email} type="email" autocomplete="off" required />
        </label>
        <label>
          {m.role({}, { locale: $locale })}
          <select
            aria-label={m.role({}, { locale: $locale })}
            value={role}
            onchange={(e) => changeRole(e.currentTarget.value)}
          >
            <option value="member">{m.member_2({}, { locale: $locale })}</option
            >
            <option value="guest">{m.guest_2({}, { locale: $locale })}</option>
          </select>
        </label>
        <fieldset>
          <legend>{m.invitation_projects({}, { locale: $locale })}</legend>
          {#each projects as assignment, index (assignment.key)}
            {@const position = (index + 1).toLocaleString($locale)}
            <label
              >{m.project_2({ position }, { locale: $locale })}<input
                list="invitation-project-options"
                bind:value={assignment.project_id}
                required
                autocomplete="off"
                placeholder={m.select_a_project_or_enter_its_id(
                  {},
                  { locale: $locale },
                )}
              /></label
            >
            <label
              >{m.role_in_project({ position }, { locale: $locale })}<select
                aria-label={m.role_in_project(
                  { position },
                  { locale: $locale },
                )}
                bind:value={assignment.role}
                ><option value="viewer"
                  >{m.viewer_2({}, { locale: $locale })}</option
                ><option value="member"
                  >{m.member_2({}, { locale: $locale })}</option
                >{#if role !== 'guest'}<option value="manager"
                    >{m.manager_2({}, { locale: $locale })}</option
                  >{/if}</select
              ></label
            >
            <button
              type="button"
              disabled={role === 'guest' && projects.length === 1}
              onclick={() =>
                (projects = projects.filter((p) => p.key !== assignment.key))}
              >{m.remove_project({ position }, { locale: $locale })}</button
            >
          {/each}
          <datalist id="invitation-project-options"
            >{#each available as p (p.id)}<option value={p.id}
                >{p.project_key} · {p.name}</option
              >{/each}</datalist
          >
          <button type="button" onclick={addProject}
            >{m.add_project({}, { locale: $locale })}</button
          >
          {#if projectError}<p role="status">{projectError()}</p>{/if}
          {#if cursor || projectError}<button
              type="button"
              disabled={loadingProjects}
              onclick={loadProjects}
              >{m.load_projects({}, { locale: $locale })}</button
            >{/if}
        </fieldset>
        <button class="action-primary" type="submit"
          >{m.issue_invitation({}, { locale: $locale })}</button
        >
      </form>
    </section>
  {/if}

  <section aria-labelledby="mcp-grant-title">
    <h2 id="mcp-grant-title">{m.mcp_access({}, { locale: $locale })}</h2>
    <p>
      {m.muira_only_verifies_identity_without_this_consent(
        {},
        { locale: $locale },
      )}
    </p>
    {#if grantView.type === 'saving'}
      <p role="status">{m.saving_access_settings({}, { locale: $locale })}</p>
    {:else if grantView.type === 'editing'}
      {#if grantView.notice !== undefined}
        <p role="status">{grantView.notice()}</p>
      {/if}
      <p>
        {grantView.configured
          ? m.consent_is_already_active_replacing_it_takes(
              {},
              { locale: $locale },
            )
          : m.no_consent_is_active({}, { locale: $locale })}
      </p>
      <form onsubmit={(event) => void saveGrant(event)}>
        <label>
          {m.scope({}, { locale: $locale })}
          <select bind:value={grantScope}>
            <option value="read">{m.read_2({}, { locale: $locale })}</option>
            <option value="write"
              >{m.read_and_write({}, { locale: $locale })}</option
            >
          </select>
        </label>
        <label>
          <input bind:checked={allProjects} type="checkbox" />
          {m.current_and_future_projects({}, { locale: $locale })}
        </label>
        {#if !allProjects}
          <label>
            {m.project_3({}, { locale: $locale })}
            <input bind:value={grantProjectId} autocomplete="off" required />
          </label>
        {/if}
        <button type="submit">{m.save_access({}, { locale: $locale })}</button>
        {#if grantView.configured}
          <button type="button" onclick={() => void revokeGrant()}>
            {m.revoke_access({}, { locale: $locale })}
          </button>
        {/if}
      </form>
    {/if}
  </section>
  {#if csrf && view.type !== 'unauthenticated'}
    <section aria-label={m.invitation_history({}, { locale: $locale })}>
      <h2>{m.invitation_history({}, { locale: $locale })}</h2>
      <button disabled={readingHistory} onclick={() => readHistory()}
        >{m.view_recent_invitations({}, { locale: $locale })}</button
      >
      {#if historyError}<p role="alert">{historyError()}</p>{/if}
      {#if history}
        {#if history.items.length === 0}<p>
            {m.no_invitations({}, { locale: $locale })}
          </p>{/if}
        <ul>
          {#each history.items as invite (invite.id)}<li>
              {invite.email ?? m.address_removed({}, { locale: $locale })} · {statuses[
                invite.status
              ]} ·
              {m.expires({}, { locale: $locale })}
              {new Date(invite.expires_at).toLocaleDateString($locale)}
              {#if invite.status === 'pending' || invite.status === 'expired'}
                {#if confirmId === invite.id}
                  <button
                    disabled={readingHistory}
                    onclick={() => cancelInvite(invite.id)}
                    >{m.confirm_cancellation({}, { locale: $locale })}</button
                  >
                  <button
                    disabled={readingHistory}
                    onclick={() => (confirmId = null)}
                    >{m.keep_invitation({}, { locale: $locale })}</button
                  >
                {:else}
                  <button
                    disabled={readingHistory}
                    onclick={() => (confirmId = invite.id)}
                    >{m.cancel_invitation({}, { locale: $locale })}</button
                  >
                {/if}
              {/if}
            </li>{/each}
        </ul>
        {#if history.next}<button
            disabled={readingHistory}
            onclick={() => readHistory(history?.next ?? undefined)}
            >{m.older_invitations({}, { locale: $locale })}</button
          >{/if}
      {/if}
    </section>
  {/if}
</main>

<style>
  /* Each concern is a titled block; forms keep a readable width inside. */
  main > section {
    margin-block-start: 16px;
    padding: 4px 16px 16px;
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
  }

  main > section > :global(h2) {
    margin: 0 -16px 12px;
    padding: 10px 16px;
    border-bottom: 1px solid var(--border);
    font-size: 0.9375rem;
  }

  form {
    display: grid;
    gap: 14px;
    max-width: 32rem;
  }

  form > button,
  fieldset > button {
    justify-self: start;
  }

  fieldset {
    display: grid;
    gap: 10px;
    min-width: 0;
    margin: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    padding: 10px 12px 12px;
  }

  legend {
    padding-inline: 4px;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  label {
    display: grid;
    gap: 6px;
    font-weight: 500;
  }

  label:has(> input[type='checkbox']) {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 400;
  }

  code {
    overflow-wrap: anywhere;
  }
</style>
