<script lang="ts">
  import { onMount } from 'svelte';
  import { getProjectPage, type AccessibleProject } from './projects';
  import { getCurrentSession, SessionRequestError } from './sessions.ts';

  type View =
    | { type: 'checking' }
    | { type: 'editing' }
    | { type: 'submitting' }
    | { type: 'issued'; delivery: string; inviteUrl: string; token: string }
    | { type: 'rejected'; message: string }
    | { type: 'unauthenticated' };

  type GrantView =
    | { type: 'hidden' }
    | { type: 'editing'; configured: boolean; notice: string | undefined }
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
  let projectError = $state('');
  let nextKey = 0;
  function addProject() {
    projects.push({ key: nextKey++, project_id: '', role: 'viewer' });
    if (available.length === 0) void loadProjects();
  }
  async function loadProjects() {
    if (loadingProjects) return;
    loadingProjects = true;
    projectError = '';
    try {
      const page = await getProjectPage(cursor, false, controller.signal);
      available = [...available, ...page.data];
      cursor = page.has_more ? page.next_cursor : undefined;
    } catch {
      projectError =
        'Não foi possível carregar os projetos. Você também pode informar o ID.';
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
  const statuses = {
    pending: 'Pendente',
    accepted: 'Aceito',
    expired: 'Expirado',
    canceled: 'Cancelado',
  };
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
  let waitingError = $state('');
  async function readWaiting(before?: string) {
    if (loadingWaiting) return;
    loadingWaiting = true;
    waitingError = '';
    try {
      const response = await fetch(
        `/api/v1/invitations/waiting${before ? `?before=${encodeURIComponent(before)}` : ''}`,
        { cache: 'no-store', signal: controller.signal },
      );
      if (!response.ok) {
        waiting = null;
        waitingError =
          response.status === 403
            ? 'Somente owners e administradores da organização podem consultar os cadastros.'
            : 'Não foi possível consultar os cadastros.';
        return;
      }
      waiting = await response.json();
    } catch {
      waiting = null;
      waitingError = 'Não foi possível consultar os cadastros.';
    } finally {
      loadingWaiting = false;
    }
  }
  let historyError = $state('');
  let confirmId = $state<string | null>(null);
  async function cancelInvite(id: string) {
    if (!csrf || readingHistory) return;
    readingHistory = true;
    confirmId = null;
    historyError = '';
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
      historyError =
        'Não foi possível confirmar o cancelamento. Consulte o histórico novamente.';
    } finally {
      readingHistory = false;
    }
  }
  async function readHistory(before?: string) {
    if (readingHistory) return;
    readingHistory = true;
    historyError = '';
    try {
      const response = await fetch(
        `/api/v1/invitations${before ? `?before=${encodeURIComponent(before)}` : ''}`,
        { cache: 'no-store', signal: controller.signal },
      );
      if (!response.ok) {
        history = null;
        historyError =
          response.status === 403
            ? 'Somente administradores da organização podem consultar este histórico.'
            : 'Não foi possível consultar os convites.';
        return;
      }
      history = await response.json();
    } catch {
      history = null;
      historyError = 'Não foi possível consultar os convites.';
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
        message: 'Não foi possível confirmar a sessão.',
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
          notice: 'Não foi possível ler o acesso do MCP.',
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
          notice: 'O acesso do MCP não foi gravado.',
        };
        return;
      }
      grantView = {
        type: 'editing',
        configured: true,
        notice: 'O acesso do MCP foi gravado nesta instalação.',
      };
    } catch {
      if (!controller.signal.aborted) {
        grantView = {
          type: 'editing',
          configured,
          notice: 'Não foi possível falar com o Puxiri.',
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
          notice: 'O acesso do MCP não foi revogado.',
        };
        return;
      }
      grantView = {
        type: 'editing',
        configured: false,
        notice: 'O acesso do MCP foi revogado.',
      };
    } catch {
      if (!controller.signal.aborted) {
        grantView = {
          type: 'editing',
          configured: true,
          notice: 'Não foi possível falar com o Puxiri.',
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
          message: 'O convite não foi emitido.',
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
          message: 'A resposta do convite veio incompleta.',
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
          message: 'Não foi possível falar com o Puxiri.',
        };
      }
    }
  }
</script>

<main>
  <h1>Convites</h1>
  <p class="intro">
    Quem entra pelo Muira sem convite vê apenas o aviso de que precisa ser
    convidado. O email sai por um único provedor, quando ele está configurado.
  </p>
  {#if view.type === 'checking' || view.type === 'submitting'}
    <p role="status">Preparando o convite…</p>
  {:else if view.type === 'unauthenticated'}
    <p role="status">Entre na instalação antes de convidar.</p>
    <p><a href="/">Ir para a entrada</a></p>
  {:else if view.type === 'rejected'}
    <p role="status">{view.message}</p>
    <button type="button" onclick={() => (view = { type: 'editing' })}>
      Voltar
    </button>
  {:else if view.type === 'issued'}
    <p role="status">
      {#if view.delivery === 'queued'}
        O provedor aceitou o email na fila. Isso ainda não é entrega.
      {:else if view.delivery === 'unconfigured'}
        Nenhum provedor está configurado. Copie o convite.
      {:else}
        O email não foi confirmado. Copie o convite.
      {/if}
    </p>
    <p>
      Endereço: <a href={view.inviteUrl}>{view.inviteUrl}</a>
    </p>
    <p>Token de uso único: <code>{view.token}</code></p>
  {:else}
    <section aria-label="Cadastros aguardando aprovação">
      <h2>Cadastros aguardando aprovação</h2>
      <button
        type="button"
        disabled={loadingWaiting}
        onclick={() => void readWaiting()}>Consultar cadastros</button
      >
      {#if waitingError}<p role="alert">{waitingError}</p>{/if}
      {#if waiting}
        {#if !waiting.items.length}<p>Nenhum cadastro nesta página.</p>{:else}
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
                  }}>Usar no convite</button
                >
              </li>{/each}
          </ul>
        {/if}
        {#if waiting.next}<button
            type="button"
            disabled={loadingWaiting}
            onclick={() => void readWaiting(waiting?.next ?? undefined)}
            >Próximos cadastros</button
          >{/if}
      {/if}
    </section>
    <form onsubmit={(event) => void submit(event)}>
      <label>
        Email
        <input bind:value={email} type="email" autocomplete="off" required />
      </label>
      <label>
        Papel
        <select
          aria-label="Papel"
          value={role}
          onchange={(e) => changeRole(e.currentTarget.value)}
        >
          <option value="member">Membro</option>
          <option value="guest">Convidado</option>
        </select>
      </label>
      <fieldset>
        <legend>Projetos do convite</legend>
        {#each projects as assignment, index (assignment.key)}
          <label
            >Projeto {index + 1}<input
              list="invitation-project-options"
              bind:value={assignment.project_id}
              required
              autocomplete="off"
              placeholder="Selecione um projeto ou informe o ID"
            /></label
          >
          <label
            >Papel no projeto {index + 1}<select
              aria-label={`Papel no projeto ${index + 1}`}
              bind:value={assignment.role}
              ><option value="viewer">Leitor</option><option value="member"
                >Membro</option
              >{#if role !== 'guest'}<option value="manager">Gerente</option
                >{/if}</select
            ></label
          >
          <button
            type="button"
            disabled={role === 'guest' && projects.length === 1}
            onclick={() =>
              (projects = projects.filter((p) => p.key !== assignment.key))}
            >Remover projeto {index + 1}</button
          >
        {/each}
        <datalist id="invitation-project-options"
          >{#each available as p (p.id)}<option value={p.id}
              >{p.project_key} · {p.name}</option
            >{/each}</datalist
        >
        <button type="button" onclick={addProject}>Adicionar projeto</button>
        {#if projectError}<p role="status">{projectError}</p>{/if}
        {#if cursor || projectError}<button
            type="button"
            disabled={loadingProjects}
            onclick={loadProjects}>Carregar projetos</button
          >{/if}
      </fieldset>
      <button type="submit">Emitir convite</button>
    </form>
  {/if}

  <section aria-labelledby="mcp-grant-title">
    <h2 id="mcp-grant-title">Acesso do MCP</h2>
    <p>
      O Muira só identifica a pessoa. Sem este consentimento, o token não abre
      projeto, item nem ferramenta.
    </p>
    {#if grantView.type === 'saving'}
      <p role="status">Gravando o acesso…</p>
    {:else if grantView.type === 'editing'}
      {#if grantView.notice !== undefined}
        <p role="status">{grantView.notice}</p>
      {/if}
      <p>
        {grantView.configured
          ? 'Já existe um consentimento. Substituí-lo vale na hora.'
          : 'Nenhum consentimento está ativo.'}
      </p>
      <form onsubmit={(event) => void saveGrant(event)}>
        <label>
          Alcance
          <select bind:value={grantScope}>
            <option value="read">Leitura</option>
            <option value="write">Leitura e escrita</option>
          </select>
        </label>
        <label>
          <input bind:checked={allProjects} type="checkbox" />
          Projetos atuais e futuros
        </label>
        {#if !allProjects}
          <label>
            Projeto
            <input bind:value={grantProjectId} autocomplete="off" required />
          </label>
        {/if}
        <button type="submit">Gravar acesso</button>
        {#if grantView.configured}
          <button type="button" onclick={() => void revokeGrant()}>
            Revogar acesso
          </button>
        {/if}
      </form>
    {/if}
  </section>
  {#if csrf && view.type !== 'unauthenticated'}
    <section aria-label="Histórico de convites">
      <h2>Histórico de convites</h2>
      <button disabled={readingHistory} onclick={() => readHistory()}
        >Consultar convites recentes</button
      >
      {#if historyError}<p role="alert">{historyError}</p>{/if}
      {#if history}
        {#if history.items.length === 0}<p>Nenhum convite.</p>{/if}
        <ul>
          {#each history.items as invite (invite.id)}<li>
              {invite.email ?? 'Endereço removido'} · {statuses[invite.status]} ·
              Vencimento: {new Date(invite.expires_at).toLocaleDateString(
                'pt-BR',
              )}
              {#if invite.status === 'pending' || invite.status === 'expired'}
                {#if confirmId === invite.id}
                  <button
                    disabled={readingHistory}
                    onclick={() => cancelInvite(invite.id)}
                    >Confirmar cancelamento</button
                  >
                  <button
                    disabled={readingHistory}
                    onclick={() => (confirmId = null)}>Manter convite</button
                  >
                {:else}
                  <button
                    disabled={readingHistory}
                    onclick={() => (confirmId = invite.id)}
                    >Cancelar convite</button
                  >
                {/if}
              {/if}
            </li>{/each}
        </ul>
        {#if history.next}<button
            disabled={readingHistory}
            onclick={() => readHistory(history?.next ?? undefined)}
            >Convites anteriores</button
          >{/if}
      {/if}
    </section>
  {/if}
</main>

<style>
  form {
    display: grid;
    gap: 16px;
    max-width: 32rem;
  }
  label {
    display: grid;
    gap: 8px;
  }
  input,
  select,
  button {
    min-height: 44px;
  }
  code {
    overflow-wrap: anywhere;
  }
</style>
