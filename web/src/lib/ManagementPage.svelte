<script lang="ts">
  import PersonAvatar from './PersonAvatar.svelte';
  import ActivityEmailPreferences from './ActivityEmailPreferences.svelte';
  import { onMount } from 'svelte';
  import { SvelteMap } from 'svelte/reactivity';
  import { getCurrentSession, SessionRequestError } from './sessions.ts';

  type Replication = {
    snapshot: boolean;
    txid: string | undefined;
    sameFilesystem: boolean;
    availableBytes: number | undefined;
    generationUnavailable: boolean;
    localCaptureFailed: boolean;
    remote: Remote | undefined;
    generationStartedAt: string | undefined;
    generationId: string | undefined;
    captureIntervalSeconds: number | undefined;
    generationHours: number;
    retainedGenerations: number;
  };

  type Remote = {
    endpoint: string | undefined;
    region: string;
    pathStyle: boolean;
    timeoutSeconds: number;
    location: string;
    acknowledgedTxid: string | undefined;
    acknowledgedAgeSeconds: number | undefined;
    uploadFailed: boolean;
    retentionFailed: boolean;
  };

  type Action =
    | 'audit'
    | 'catalog'
    | 'people'
    | 'capture'
    | 'restore'
    | 'remote-restore'
    | 'remote-generations'
    | 'remote-check'
    | 'mail'
    | 'ban'
    | 'unban'
    | 'domain'
    | 'captcha'
    | 'registration';

  type Person = {
    userId: string;
    displayName: string;
    organizationRole: string;
    state: string;
    installationAdmin: boolean;
    primaryEmail: string | undefined;
  };

  type Project = {
    id: string;
    projectKey: string;
    name: string;
    archivedAt: string | undefined;
    membershipCount: number;
    issueCount: number;
  };

  type AuditRow = {
    id: string;
    eventKind: string;
    result: string;
    actorUserId: string | undefined;
    targetKind: string;
    targetId: string;
    reason: string | undefined;
    occurredAt: string;
  };

  type Panel = {
    lastCaptchaChange:
      | {
          label: string;
          changedAt: string;
          revision: string;
          changeNumber: number;
          rollbackAvailable: boolean;
          origin: string;
          actorId: string | undefined;
        }
      | undefined;
    loginSource: string | undefined;
    mailConfigured: boolean;
    registrationMode: 'open' | 'disabled' | 'invite_only';
    disposableCount: number;
    disposableVersion: string | undefined;
    activeCaptcha:
      | {
          provider: string;
          hostname: string;
          revision: string;
          flows: string[];
        }
      | undefined;
    captchaDraft:
      | {
          provider: string;
          hostname: string;
          revision: string;
          tested: boolean;
        }
      | undefined;
    overdueJobs: number;
    previousSenderRetries: number | undefined;
    readyJobs: number | undefined;
    scheduledJobs: number | undefined;
    nextJobAvailableAt: string | undefined;
    organizationTimezone: string;
    runningJobs: number | undefined;
    expiredJobLeases: number | undefined;
    failedJobsLast24h: number | undefined;
    version: string | undefined;
    uptimeSeconds: number | undefined;
    processRssBytes: number | undefined;
    sqliteBusyWriteStarts: number | undefined;
    apiConcurrencyRejections: number | undefined;
    apiConcurrencyLimit: number | undefined;
    apiRoutes: {
      path: string;
      requests: number;
      clientErrors: number;
      serverErrors: number;
      latency: number[];
    }[];
    processCpuMilliseconds: number | undefined;
    databaseBytes: number | undefined;
    databaseAvailableBytes: number | undefined;
    walBytes: number | undefined;
    invitationDelivery: Record<string, number>;
    replication: Replication;
    people: Person[];
    peopleCursor: string | undefined;
    projects: Project[];
    projectCursor: string | undefined;
    audit: AuditRow[];
    auditCursor: string | undefined;
    notice: string | undefined;
  };

  type View =
    | { type: 'checking' }
    | { type: 'unauthenticated' }
    | { type: 'forbidden' }
    | { type: 'failed'; message: string }
    | { type: 'ready'; panel: Panel }
    | {
        type: 'working';
        panel: Panel;
        action: Action;
      };

  let view = $state<View>({ type: 'checking' });
  let csrf = $state<string | undefined>(undefined);
  let provider = $state('sabia');
  let domain = $state('');
  let domainAction = $state('check');
  let nextMode = $state('');
  let captchaProvider = $state('turnstile');
  let captchaHost = $state('');
  let captchaSiteKey = $state('');
  let captchaSecret = $state('');
  let testResponse = $state('');
  let signupFlow = $state(false);
  let recoveryFlow = $state(false);
  let loginFlow = $state(false);
  let apiKey = $state('');
  let fromAddress = $state('');
  let fromName = $state('');
  let cloudflareAccountId = $state('');
  let senderRevision = $state<number | undefined>(undefined);
  let template = $state('');
  let origin = $state('');
  let banReason = $state('');
  let restoreGeneration = $state('');
  let restoreTxid = $state('');
  let generationPage = $state<
    { ids: string[]; nextCursor: string | undefined } | undefined
  >(undefined);
  const controller = new AbortController();

  onMount(() => {
    void load();
    return () => {
      controller.abort();
    };
  });

  function record(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
  }

  function parseApiRoutes(value: unknown): Panel['apiRoutes'] {
    if (!record(value)) {
      return [];
    }
    const routes: Panel['apiRoutes'] = [];
    for (const [path, counts] of Object.entries(value)) {
      if (
        record(counts) &&
        typeof counts.requests === 'number' &&
        typeof counts.client_errors === 'number' &&
        typeof counts.server_errors === 'number' &&
        Array.isArray(counts.latency_buckets) &&
        counts.latency_buckets.length === 5 &&
        counts.latency_buckets.every(
          (bucket: unknown) => typeof bucket === 'number',
        )
      ) {
        routes.push({
          path,
          requests: counts.requests,
          clientErrors: counts.client_errors,
          serverErrors: counts.server_errors,
          latency: counts.latency_buckets,
        });
      }
    }
    return routes;
  }

  function text(value: unknown): string | undefined {
    if (typeof value !== 'string' || value.length === 0) {
      return undefined;
    }
    return value;
  }

  async function load(): Promise<View> {
    try {
      const session = await getCurrentSession(controller.signal);
      csrf = session.csrf_token;
      const [overview, people, catalog, audit, mail] = await Promise.all([
        getJson('/api/v1/admin/overview'),
        getJson('/api/v1/admin/people'),
        getJson('/api/v1/admin/catalog'),
        getJson('/api/v1/admin/audit'),
        getJson('/api/v1/mail/sender'),
      ]);
      if (controller.signal.aborted) {
        return view;
      }
      if (
        overview === 'unauthenticated' ||
        people === 'unauthenticated' ||
        catalog === 'unauthenticated' ||
        audit === 'unauthenticated' ||
        mail === 'unauthenticated'
      ) {
        view = { type: 'unauthenticated' };
        return view;
      }
      if (
        overview === 'forbidden' ||
        people === 'forbidden' ||
        catalog === 'forbidden' ||
        audit === 'forbidden'
      ) {
        view = { type: 'forbidden' };
        return view;
      }
      if (
        overview === 'failed' ||
        people === 'failed' ||
        catalog === 'failed' ||
        audit === 'failed' ||
        mail === 'failed' ||
        !record(overview) ||
        !record(people) ||
        !record(catalog) ||
        !record(audit) ||
        !record(mail)
      ) {
        view = {
          type: 'failed',
          message: 'Não foi possível abrir a gestão.',
        };
        return view;
      }
      const panel = parsePanel(overview, people, catalog, audit);
      if (panel === undefined) {
        view = {
          type: 'failed',
          message: 'A resposta da gestão veio incompleta.',
        };
        return view;
      }
      applyMail(mail);
      view = { type: 'ready', panel };
      return view;
    } catch (error) {
      if (controller.signal.aborted) {
        return view;
      }
      if (error instanceof SessionRequestError && error.status === 401) {
        view = { type: 'unauthenticated' };
        return view;
      }
      view = {
        type: 'failed',
        message: 'Não foi possível confirmar a sessão.',
      };
      return view;
    }
  }

  function parsePanel(
    overview: Record<string, unknown>,
    people: Record<string, unknown>,
    catalog: Record<string, unknown>,
    audit: Record<string, unknown>,
  ): Panel | undefined {
    if (
      typeof overview.mail_configured !== 'boolean' ||
      (overview.registration_mode !== 'open' &&
        overview.registration_mode !== 'invite_only' &&
        overview.registration_mode !== 'disabled') ||
      typeof overview.disposable_domain_count !== 'number' ||
      (overview.disposable_list_version !== undefined &&
        typeof overview.disposable_list_version !== 'string') ||
      !record(overview.replication) ||
      typeof overview.replication.snapshot !== 'boolean' ||
      typeof overview.replication.same_filesystem !== 'boolean' ||
      typeof overview.replication.generation_hours !== 'number' ||
      typeof overview.replication.retained_generations !== 'number' ||
      (overview.replication.capture_interval_seconds !== undefined &&
        typeof overview.replication.capture_interval_seconds !== 'number') ||
      (overview.replication.remote !== undefined &&
        (!record(overview.replication.remote) ||
          typeof overview.replication.remote.location !== 'string' ||
          typeof overview.replication.remote.region !== 'string' ||
          typeof overview.replication.remote.timeout_seconds !== 'number' ||
          typeof overview.replication.remote.path_style !== 'boolean' ||
          (overview.replication.remote.endpoint !== undefined &&
            typeof overview.replication.remote.endpoint !== 'string'))) ||
      !Array.isArray(people.data) ||
      typeof people.has_more !== 'boolean' ||
      !Array.isArray(catalog.data) ||
      typeof catalog.has_more !== 'boolean' ||
      !Array.isArray(audit.data) ||
      typeof audit.has_more !== 'boolean'
    ) {
      return undefined;
    }
    const parsedPeople: Person[] = [];
    for (const item of people.data) {
      const person = parsePerson(item);
      if (person === undefined) {
        return undefined;
      }
      parsedPeople.push(person);
    }
    const projects: Project[] = [];
    for (const item of catalog.data) {
      const project = parseProject(item);
      if (project === undefined) {
        return undefined;
      }
      projects.push(project);
    }
    const rows: AuditRow[] = [];
    for (const item of audit.data) {
      const row = parseAudit(item);
      if (row === undefined) {
        return undefined;
      }
      rows.push(row);
    }
    const loginSource = text(overview.login_source);
    let lastCaptchaChange: Panel['lastCaptchaChange'];
    const change = overview.last_captcha_change;
    if (change !== undefined) {
      if (
        !record(change) ||
        typeof change.revision !== 'string' ||
        (change.change_origin !== 'cli' &&
          change.change_origin !== 'panel' &&
          change.change_origin !== 'unknown') ||
        (change.actor_user_id !== undefined &&
          typeof change.actor_user_id !== 'string') ||
        typeof change.rollback_available !== 'boolean' ||
        typeof change.change_number !== 'number' ||
        !Number.isSafeInteger(change.change_number) ||
        change.change_number < 1 ||
        typeof change.changed_at !== 'string' ||
        !Number.isFinite(Date.parse(change.changed_at))
      )
        return undefined;
      const labels = {
        activate: 'ativação',
        disable: 'desativação',
        rollback: 'restauração',
      };
      if (
        change.action !== 'activate' &&
        change.action !== 'disable' &&
        change.action !== 'rollback'
      )
        return undefined;
      lastCaptchaChange = {
        changeNumber: change.change_number,
        rollbackAvailable: change.rollback_available,
        origin: {
          cli: 'CLI local',
          panel: 'painel administrativo',
          unknown: 'não registrada',
        }[change.change_origin],
        actorId: change.actor_user_id,
        label: labels[change.action],
        changedAt: change.changed_at,
        revision: change.revision,
      };
    }
    let captchaDraft: Panel['captchaDraft'];
    let activeCaptcha: Panel['activeCaptcha'];
    const active = overview.active_captcha;
    if (active !== undefined) {
      if (
        !record(active) ||
        typeof active.provider !== 'string' ||
        typeof active.hostname !== 'string' ||
        typeof active.revision !== 'string' ||
        typeof active.protect_recovery !== 'boolean' ||
        typeof active.protect_login !== 'boolean' ||
        typeof active.protect_signup !== 'boolean'
      )
        return undefined;
      const flows: string[] = [];
      if (active.protect_signup) flows.push('cadastro');
      if (active.protect_recovery) flows.push('recuperação de senha');
      if (active.protect_login) flows.push('login suspeito');
      activeCaptcha = {
        provider: active.provider,
        hostname: active.hostname,
        revision: active.revision,
        flows,
      };
    }
    const draft = overview.captcha_draft;
    if (draft !== undefined) {
      if (
        !record(draft) ||
        typeof draft.provider !== 'string' ||
        typeof draft.hostname !== 'string' ||
        typeof draft.revision !== 'string' ||
        typeof draft.tested !== 'boolean'
      )
        return undefined;
      captchaDraft = {
        provider: draft.provider,
        hostname: draft.hostname,
        revision: draft.revision,
        tested: draft.tested,
      };
    }
    if (
      loginSource !== undefined &&
      loginSource !== 'puxiri' &&
      loginSource !== 'muira'
    ) {
      return undefined;
    }
    return {
      loginSource,
      lastCaptchaChange,
      captchaDraft,
      activeCaptcha,
      mailConfigured: overview.mail_configured,
      registrationMode: overview.registration_mode,
      disposableCount: overview.disposable_domain_count,
      disposableVersion: overview.disposable_list_version,
      overdueJobs:
        typeof overview.overdue_jobs === 'number' ? overview.overdue_jobs : 0,
      version: text(overview.version),
      previousSenderRetries:
        typeof overview.previous_sender_retries === 'number'
          ? overview.previous_sender_retries
          : undefined,
      nextJobAvailableAt: text(overview.next_job_available_at),
      organizationTimezone: text(overview.organization_timezone) || 'UTC',
      scheduledJobs:
        typeof overview.scheduled_jobs === 'number'
          ? overview.scheduled_jobs
          : undefined,
      readyJobs:
        typeof overview.ready_jobs === 'number'
          ? overview.ready_jobs
          : undefined,
      runningJobs:
        typeof overview.running_jobs === 'number'
          ? overview.running_jobs
          : undefined,
      failedJobsLast24h:
        typeof overview.failed_jobs_last_24h === 'number'
          ? overview.failed_jobs_last_24h
          : undefined,
      expiredJobLeases:
        typeof overview.expired_job_leases === 'number'
          ? overview.expired_job_leases
          : undefined,
      databaseAvailableBytes:
        typeof overview.database_available_bytes === 'number'
          ? overview.database_available_bytes
          : undefined,
      databaseBytes:
        typeof overview.database_bytes === 'number'
          ? overview.database_bytes
          : undefined,
      walBytes:
        typeof overview.wal_bytes === 'number' ? overview.wal_bytes : undefined,
      processCpuMilliseconds:
        typeof overview.process_cpu_milliseconds === 'number'
          ? overview.process_cpu_milliseconds
          : undefined,
      apiRoutes: parseApiRoutes(overview.api_route_counts),
      apiConcurrencyLimit:
        typeof overview.api_concurrency_limit === 'number'
          ? overview.api_concurrency_limit
          : undefined,
      apiConcurrencyRejections:
        typeof overview.api_concurrency_rejections === 'number'
          ? overview.api_concurrency_rejections
          : undefined,
      sqliteBusyWriteStarts:
        typeof overview.sqlite_busy_write_starts === 'number'
          ? overview.sqlite_busy_write_starts
          : undefined,
      processRssBytes:
        typeof overview.process_rss_bytes === 'number'
          ? overview.process_rss_bytes
          : undefined,
      uptimeSeconds:
        typeof overview.uptime_seconds === 'number'
          ? overview.uptime_seconds
          : undefined,
      invitationDelivery: Object.fromEntries(
        Object.entries(
          record(overview.invitation_delivery)
            ? overview.invitation_delivery
            : {},
        ).filter(
          (entry): entry is [string, number] => typeof entry[1] === 'number',
        ),
      ),
      replication: {
        snapshot: overview.replication.snapshot,
        txid: text(overview.replication.txid),
        sameFilesystem: overview.replication.same_filesystem,
        availableBytes:
          typeof overview.replication.available_bytes === 'number'
            ? overview.replication.available_bytes
            : undefined,
        localCaptureFailed: overview.replication.local_capture_failed === true,
        generationUnavailable:
          overview.replication.generation_unavailable === true,
        generationStartedAt: text(overview.replication.generation_started_at),
        generationId: text(overview.replication.generation_id),
        captureIntervalSeconds:
          typeof overview.replication.capture_interval_seconds === 'number'
            ? overview.replication.capture_interval_seconds
            : undefined,
        generationHours: overview.replication.generation_hours,
        retainedGenerations: overview.replication.retained_generations,
        remote: record(overview.replication.remote)
          ? {
              location: String(overview.replication.remote.location),
              endpoint: text(overview.replication.remote.endpoint),
              region: String(overview.replication.remote.region),
              pathStyle: overview.replication.remote.path_style === true,
              timeoutSeconds: Number(
                overview.replication.remote.timeout_seconds,
              ),
              uploadFailed: overview.replication.remote.upload_failed === true,
              retentionFailed:
                overview.replication.remote.retention_failed === true,
              acknowledgedAgeSeconds:
                typeof overview.replication.remote.acknowledged_age_seconds ===
                'number'
                  ? overview.replication.remote.acknowledged_age_seconds
                  : undefined,
              acknowledgedTxid: text(
                overview.replication.remote.acknowledged_txid,
              ),
            }
          : undefined,
      },
      people: parsedPeople,
      peopleCursor: text(people.next_cursor),
      projects,
      projectCursor: text(catalog.next_cursor),
      audit: rows,
      auditCursor: text(audit.next_cursor),
      notice: undefined,
    };
  }

  function parsePerson(value: unknown): Person | undefined {
    if (
      !record(value) ||
      typeof value.user_id !== 'string' ||
      typeof value.display_name !== 'string' ||
      typeof value.organization_role !== 'string' ||
      typeof value.state !== 'string' ||
      typeof value.installation_admin !== 'boolean'
    ) {
      return undefined;
    }
    return {
      userId: value.user_id,
      displayName: value.display_name,
      organizationRole: value.organization_role,
      state: value.state,
      installationAdmin: value.installation_admin,
      primaryEmail: text(value.primary_email),
    };
  }

  function parseProject(value: unknown): Project | undefined {
    if (
      !record(value) ||
      typeof value.id !== 'string' ||
      typeof value.project_key !== 'string' ||
      typeof value.name !== 'string' ||
      typeof value.membership_count !== 'number' ||
      typeof value.issue_count !== 'number'
    ) {
      return undefined;
    }
    return {
      id: value.id,
      projectKey: value.project_key,
      name: value.name,
      archivedAt: text(value.archived_at),
      membershipCount: value.membership_count,
      issueCount: value.issue_count,
    };
  }

  function parseAudit(value: unknown): AuditRow | undefined {
    if (
      !record(value) ||
      typeof value.id !== 'string' ||
      typeof value.event_kind !== 'string' ||
      typeof value.result !== 'string' ||
      typeof value.target_kind !== 'string' ||
      typeof value.target_id !== 'string' ||
      typeof value.occurred_at !== 'string'
    ) {
      return undefined;
    }
    return {
      id: value.id,
      eventKind: value.event_kind,
      result: value.result,
      actorUserId: text(value.actor_user_id),
      targetKind: value.target_kind,
      targetId: value.target_id,
      reason: text(value.reason),
      occurredAt: value.occurred_at,
    };
  }

  function applyMail(mail: Record<string, unknown>): void {
    senderRevision =
      typeof mail.revision === 'number' ? mail.revision : undefined;
    if (mail.configured !== true) {
      return;
    }
    const selected = text(mail.provider);
    if (
      selected === 'sabia' ||
      selected === 'resend' ||
      selected === 'millionsend' ||
      selected === 'sendgrid' ||
      selected === 'cloudflare'
    ) {
      provider = selected;
    }
    const address = text(mail.from_address);
    cloudflareAccountId = text(mail.cloudflare_account_id) ?? '';
    if (address !== undefined) {
      fromAddress = address;
    }
    const name = text(mail.from_name);
    if (name !== undefined) {
      fromName = name;
    }
    const selectedTemplate = text(mail.template);
    if (selectedTemplate !== undefined) {
      template = selectedTemplate;
    }
    const selectedOrigin = text(mail.origin);
    if (selectedOrigin !== undefined) {
      origin = selectedOrigin;
    }
  }

  async function getJson(
    path: string,
  ): Promise<
    Record<string, unknown> | 'unauthenticated' | 'forbidden' | 'failed'
  > {
    try {
      const response = await fetch(path, {
        credentials: 'same-origin',
        cache: 'no-store',
        signal: controller.signal,
      });
      if (response.status === 401) {
        return 'unauthenticated';
      }
      if (response.status === 403) {
        return 'forbidden';
      }
      if (!response.ok) {
        return 'failed';
      }
      const payload: unknown = await response.json();
      if (!record(payload)) {
        return 'failed';
      }
      return payload;
    } catch {
      if (controller.signal.aborted) {
        return 'failed';
      }
      return 'failed';
    }
  }

  function panelOf(current: View): Panel | undefined {
    if (current.type === 'ready' || current.type === 'working') {
      return current.panel;
    }
    return undefined;
  }

  async function loadMore(section: 'catalog' | 'audit' | 'people') {
    if (view.type !== 'ready') return;
    const panel = view.panel;
    const cursor = {
      audit: panel.auditCursor,
      catalog: panel.projectCursor,
      people: panel.peopleCursor,
    }[section];
    if (!cursor) return;
    view = { type: 'working', panel, action: section };
    const page = await getJson(
      `/api/v1/admin/${section}?cursor=${encodeURIComponent(cursor)}`,
    );
    if (page === 'unauthenticated' || page === 'forbidden') {
      view = { type: page };
      return;
    }
    if (section === 'people' && page !== 'failed' && Array.isArray(page.data)) {
      const people = page.data.map(parsePerson);
      if (people.every((person): person is Person => person !== undefined)) {
        const merged = new SvelteMap(
          panel.people.map((person) => [person.userId, person]),
        );
        for (const person of people) merged.set(person.userId, person);
        view = {
          type: 'ready',
          panel: {
            ...panel,
            people: [...merged.values()],
            peopleCursor: text(page.next_cursor),
          },
        };
        return;
      }
    }
    if (
      section === 'catalog' &&
      page !== 'failed' &&
      Array.isArray(page.data)
    ) {
      const projects = page.data.map(parseProject);
      if (
        projects.every((project): project is Project => project !== undefined)
      ) {
        view = {
          type: 'ready',
          panel: {
            ...panel,
            projects: [...panel.projects, ...projects],
            projectCursor: text(page.next_cursor),
          },
        };
        return;
      }
    }
    if (section === 'audit' && page !== 'failed' && Array.isArray(page.data)) {
      const rows = page.data.map(parseAudit);
      if (rows.every((row): row is AuditRow => row !== undefined)) {
        view = {
          type: 'ready',
          panel: {
            ...panel,
            audit: [...panel.audit, ...rows],
            auditCursor: text(page.next_cursor),
          },
        };
        return;
      }
    }
    view = {
      type: 'ready',
      panel: {
        ...panel,
        notice: 'Não foi possível carregar a próxima página.',
      },
    };
  }

  async function loadRemoteGenerations(cursor?: string) {
    if (view.type !== 'ready') {
      return;
    }
    const panel = view.panel;
    view = { type: 'working', panel, action: 'remote-generations' };
    const path = '/api/v1/admin/replication/remote/generations';
    const page = await getJson(
      cursor === undefined
        ? path
        : `${path}?cursor=${encodeURIComponent(cursor)}`,
    );
    if (page === 'unauthenticated' || page === 'forbidden') {
      view = { type: page };
      return;
    }
    if (
      page !== 'failed' &&
      Array.isArray(page.data) &&
      page.data.every((id): id is string => typeof id === 'string')
    ) {
      generationPage = { ids: page.data, nextCursor: text(page.next_cursor) };
      view = { type: 'ready', panel };
      return;
    }
    view = {
      type: 'ready',
      panel: {
        ...panel,
        notice: 'Não foi possível consultar as gerações publicadas no S3.',
      },
    };
  }

  async function mutate(
    action: Action,
    path: string,
    body: Record<string, unknown>,
    success: string,
  ): Promise<void> {
    const panel = panelOf(view);
    if (panel === undefined || csrf === undefined || view.type === 'working') {
      return;
    }
    view = { type: 'working', panel, action };
    try {
      const response = await fetch(path, {
        method: 'POST',
        credentials: 'same-origin',
        cache: 'no-store',
        headers: {
          'content-type': 'application/json',
          'x-csrf-token': csrf,
        },
        body: JSON.stringify(body),
        signal: controller.signal,
      });
      if (response.status === 401) {
        view = { type: 'unauthenticated' };
        return;
      }
      if (!response.ok) {
        if (
          (action === 'registration' || action === 'captcha') &&
          response.status === 409
        ) {
          const current = await load();
          if (current.type === 'ready') {
            view = {
              type: 'ready',
              panel: {
                ...current.panel,
                notice:
                  action === 'captcha'
                    ? 'A configuração de CAPTCHA mudou. Confira a revisão atual.'
                    : 'O modo de cadastro mudou. Confira o modo atual antes de tentar novamente.',
              },
            };
          }
          return;
        }
        view = {
          type: 'ready',
          panel: { ...panel, notice: await failureMessage(response) },
        };
        return;
      }
      const payload: unknown = await response.json();
      let notice = success;
      if (action === 'remote-check' && record(payload)) {
        notice = ['put', 'head', 'get', 'delete']
          .map(
            (op) =>
              `${op.toUpperCase()}: ${payload[op] === true ? 'confirmado' : 'não confirmado'}`,
          )
          .join(' · ');
        if (payload.anonymous_read === 'readable') {
          notice += ' O objeto de teste pôde ser lido sem credenciais.';
        } else if (payload.anonymous_read === 'denied') {
          notice +=
            ' A leitura sem credenciais do objeto de teste foi recusada.';
        } else if (payload.anonymous_read === 'inconclusive') {
          notice += ' Leitura sem credenciais: inconclusiva.';
        }
        if (typeof payload.list_generations === 'boolean') {
          notice += payload.list_generations
            ? ' Listagem de gerações: confirmada.'
            : ' Listagem de gerações: não confirmada.';
        }
        if (payload.delete !== true)
          notice += ' Limpeza pelo Puxiri não confirmada.';
        if (typeof payload.probe_key === 'string')
          notice += ` Chave de teste: ${payload.probe_key}`;
      }
      if (
        action === 'domain' &&
        record(payload) &&
        typeof payload.domain === 'string' &&
        (payload.decision === 'allow' || payload.decision === 'deny')
      ) {
        const reason =
          typeof payload.matched === 'string'
            ? `${payload.source === 'imported' ? 'lista importada' : 'regra'}: ${payload.matched}`
            : 'nenhuma regra correspondente';
        notice = `${payload.domain}: cadastro ${payload.decision === 'allow' ? 'permitido' : 'bloqueado'} (${reason}).`;
      }
      if (
        (action === 'restore' || action === 'remote-restore') &&
        record(payload) &&
        typeof payload.file_name === 'string'
      ) {
        notice = `A cópia foi gravada como ${payload.file_name}. O banco em uso não foi trocado.`;
      }
      if (
        action === 'capture' &&
        record(payload) &&
        typeof payload.txid === 'string'
      ) {
        notice = `Captura gravada no ponto ${payload.txid}.`;
        if (payload.generation_started === true) {
          notice += ' Uma nova geração começou com um snapshot novo.';
        }
        if (record(payload.remote) && payload.remote.status === 'synced') {
          notice += ' Enviada ao S3.';
        } else if (
          record(payload.remote) &&
          payload.remote.status === 'failed'
        ) {
          notice +=
            ' O envio ao S3 falhou; a cópia local foi mantida e a próxima captura tenta de novo.';
        }
      }
      const loaded = await load();
      if (loaded.type === 'ready') {
        view = { type: 'ready', panel: { ...loaded.panel, notice } };
      }
    } catch {
      if (!controller.signal.aborted) {
        view = {
          type: 'ready',
          panel: { ...panel, notice: 'Não foi possível falar com o Puxiri.' },
        };
      }
    }
  }

  function intervalLabel(seconds: number): string {
    if (seconds % 3600 === 0) {
      return `${seconds / 3600} h`;
    }
    if (seconds % 60 === 0) {
      return `${seconds / 60} min`;
    }
    return `${seconds} s`;
  }

  async function failureMessage(
    response: globalThis.Response,
  ): Promise<string> {
    try {
      const payload: unknown = await response.json();
      if (record(payload) && typeof payload.message === 'string') {
        switch (payload.code) {
          case 'captcha_test_rejected':
            return 'O desafio foi recusado. Obtenha uma resposta nova no domínio configurado.';
          case 'captcha_configuration_rejected':
            return 'O provedor recusou as chaves. Confira a chave pública e o segredo antes de salvar um novo rascunho.';
          case 'captcha_test_unavailable':
            return 'Não foi possível verificar o desafio agora. Para tentar novamente, obtenha uma resposta nova.';
        }
        return payload.message;
      }
    } catch {
      return 'A operação não foi concluída.';
    }
    return 'A operação não foi concluída.';
  }

  async function saveMail(event: globalThis.SubmitEvent): Promise<void> {
    event.preventDefault();
    const panel = panelOf(view);
    if (panel === undefined || csrf === undefined || view.type === 'working') {
      return;
    }
    const body: Record<string, string | number> = { provider, api_key: apiKey };
    if (senderRevision !== undefined) {
      body.expected_revision = senderRevision;
    }
    apiKey = '';
    if (provider === 'sabia') {
      body.template = template;
      body.origin = origin;
    } else {
      body.from_address = fromAddress;
      body.from_name = fromName;
      if (provider === 'cloudflare') {
        body.cloudflare_account_id = cloudflareAccountId.trim();
      }
    }
    view = { type: 'working', panel, action: 'mail' };
    try {
      const response = await fetch('/api/v1/mail/sender', {
        method: 'PUT',
        credentials: 'same-origin',
        cache: 'no-store',
        headers: {
          'content-type': 'application/json',
          'x-csrf-token': csrf,
        },
        body: JSON.stringify(body),
        signal: controller.signal,
      });
      if (response.status === 401) {
        view = { type: 'unauthenticated' };
        return;
      }
      if (response.status === 409) {
        const loaded = await load();
        if (loaded.type === 'ready') {
          view = {
            type: 'ready',
            panel: {
              ...loaded.panel,
              notice:
                'O remetente mudou em outra sessão. Confira os dados atuais antes de tentar novamente.',
            },
          };
        }
        return;
      }
      if (!response.ok) {
        view = {
          type: 'ready',
          panel: { ...panel, notice: await failureMessage(response) },
        };
        return;
      }
      const loaded = await load();
      if (loaded.type === 'ready') {
        view = {
          type: 'ready',
          panel: {
            ...loaded.panel,
            notice:
              'O remetente de email foi substituído. A chave não fica visível.',
          },
        };
      }
    } catch {
      if (!controller.signal.aborted) {
        view = {
          type: 'ready',
          panel: { ...panel, notice: 'Não foi possível falar com o Puxiri.' },
        };
      }
    }
  }

  function roleLabel(role: string): string {
    if (role === 'owner') {
      return 'dono';
    }
    if (role === 'admin') {
      return 'administrador da organização';
    }
    if (role === 'guest') {
      return 'convidado';
    }
    return 'membro';
  }

  function stateLabel(state: string): string {
    if (state === 'banned') {
      return 'banido';
    }
    if (state === 'disabled') {
      return 'desativado';
    }
    return 'ativo';
  }
</script>

<main class="management">
  <h1>Gestão</h1>
  <p class="intro">
    Administração da instalação. Quem é só dono da organização não configura
    email, pessoas nem a recuperação. O conteúdo dos itens não aparece aqui.
  </p>

  {#if view.type === 'checking'}
    <p role="status">Abrindo a gestão…</p>
  {:else if view.type === 'unauthenticated'}
    <p role="status">Entre na instalação antes de administrar.</p>
    <p><a href="/">Ir para a entrada</a></p>
  {:else if view.type === 'forbidden'}
    <p role="status">
      Esta conta não é administradora da instalação. Ser dono da organização não
      abre esta tela.
    </p>
  {:else if view.type === 'failed'}
    <p role="status">{view.message}</p>
  {:else}
    {@const panel = view.panel}
    {@const busy = view.type === 'working'}
    {#if panel.notice !== undefined}
      <p class="notice" role="status">{panel.notice}</p>
    {/if}

    <section aria-labelledby="overview-title">
      <h2 id="overview-title">Instalação</h2>
      <p>
        Espaço disponível no volume do banco: {panel.databaseAvailableBytes ===
        undefined
          ? 'indisponível'
          : `${panel.databaseAvailableBytes.toLocaleString('pt-BR')} bytes`}.
      </p>
      <p>
        Arquivo SQLite: {panel.databaseBytes?.toLocaleString('pt-BR') ??
          'indisponível'}{panel.databaseBytes === undefined ? '' : ' bytes'} · WAL:
        {panel.walBytes?.toLocaleString('pt-BR') ??
          'indisponível'}{panel.walBytes === undefined ? '' : ' bytes'}.
      </p>
      {#if panel.version && panel.uptimeSeconds !== undefined}
        {#if panel.apiConcurrencyLimit !== undefined}
          <p>
            Limite de requisições simultâneas da API: {panel.apiConcurrencyLimit}.
          </p>
        {/if}
        {#if panel.apiConcurrencyRejections !== undefined}
          <p>
            Requisições recusadas pelo limite simultâneo da API: {panel.apiConcurrencyRejections}.
          </p>
        {/if}
        {#if panel.sqliteBusyWriteStarts !== undefined}
          <p>
            Escritas que não puderam iniciar por SQLite ocupado: {panel.sqliteBusyWriteStarts}.
          </p>
        {/if}
        {#if panel.processRssBytes !== undefined}
          <p>Memória residente do processo: {panel.processRssBytes} bytes.</p>
        {/if}
        {#if panel.processCpuMilliseconds !== undefined}
          <p>
            Tempo de CPU acumulado pelo processo: {panel.processCpuMilliseconds} ms.
          </p>
        {/if}
        <p>
          Versão do Puxiri: {panel.version} · Serviço ativo há {Math.floor(
            panel.uptimeSeconds / 3600,
          )} h {Math.floor(panel.uptimeSeconds / 60) % 60} min.
        </p>
      {/if}
      {#if panel.activeCaptcha}
        <p>
          CAPTCHA ativo: {panel.activeCaptcha.provider} em {panel.activeCaptcha
            .hostname}. Fluxos configurados: {panel.activeCaptcha.flows.join(
            ', ',
          )}. Revisão ativa: <code>{panel.activeCaptcha.revision}</code>.
        </p>
        {#if panel.lastCaptchaChange}
          <button
            type="button"
            disabled={busy}
            onclick={() => {
              if (
                panel.activeCaptcha &&
                panel.lastCaptchaChange &&
                globalThis.confirm(
                  'Desativar o CAPTCHA em todos os fluxos protegidos?',
                )
              ) {
                void mutate(
                  'captcha',
                  '/api/v1/admin/captcha/disable',
                  {
                    revision: panel.activeCaptcha.revision,
                    expected_change: panel.lastCaptchaChange.changeNumber,
                  },
                  'CAPTCHA desativado em todos os fluxos.',
                );
              }
            }}>Desativar CAPTCHA</button
          >
        {/if}
      {:else}
        <p>CAPTCHA desativado.</p>
      {/if}
      {#if panel.captchaDraft}
        <p>
          Rascunho de CAPTCHA: {panel.captchaDraft.provider} em {panel
            .captchaDraft.hostname} ({panel.captchaDraft.tested
            ? 'testado'
            : 'aguardando teste'}). Revisão:
          <code>{panel.captchaDraft.revision}</code>.
        </p>
        {#if panel.captchaDraft.tested}
          <fieldset disabled={busy}>
            <legend>Fluxos para ativar com esta revisão</legend>
            <label
              ><input
                type="checkbox"
                bind:checked={signupFlow}
              />Cadastro</label
            >
            <label
              ><input type="checkbox" bind:checked={recoveryFlow} />Recuperação
              de senha</label
            >
            <label
              ><input type="checkbox" bind:checked={loginFlow} />Login suspeito</label
            >
            <button
              type="button"
              disabled={!(signupFlow || recoveryFlow || loginFlow)}
              onclick={() => {
                if (
                  panel.captchaDraft &&
                  globalThis.confirm(
                    'Substituir a configuração ativa pelos fluxos selecionados?',
                  )
                ) {
                  void mutate(
                    'captcha',
                    '/api/v1/admin/captcha/activate',
                    {
                      revision: panel.captchaDraft.revision,
                      expected_change:
                        panel.lastCaptchaChange?.changeNumber ?? 0,
                      flows: {
                        signup: signupFlow,
                        recovery: recoveryFlow,
                        login: loginFlow,
                      },
                    },
                    'Revisão de CAPTCHA ativada.',
                  );
                }
              }}>Ativar revisão testada</button
            >
          </fieldset>
        {:else}
          <form
            onsubmit={(event) => {
              event.preventDefault();
              if (panel.captchaDraft)
                void mutate(
                  'captcha',
                  '/api/v1/admin/captcha/test',
                  {
                    revision: panel.captchaDraft.revision,
                    response: testResponse,
                  },
                  'Rascunho testado. A ativação continua separada.',
                );
              testResponse = '';
            }}
          >
            <label
              >Resposta de teste do widget<input
                type="password"
                required
                autocomplete="off"
                bind:value={testResponse}
              /></label
            >
            <p>
              Use uma resposta nova obtida em {panel.captchaDraft
                .hostname}.{#if panel.captchaDraft.provider === 'turnstile'}
                No Turnstile, use a ação <code>config_test</code>.{/if}
            </p>
            <button type="submit" disabled={busy || !testResponse}
              >Testar revisão do CAPTCHA</button
            >
          </form>
        {/if}
      {:else}
        <p>Nenhum rascunho de CAPTCHA configurado.</p>
      {/if}
      <details>
        <summary>Configurar rascunho de CAPTCHA</summary>
        <form
          onsubmit={(event) => {
            event.preventDefault();
            void mutate(
              'captcha',
              '/api/v1/admin/captcha/draft',
              {
                provider: captchaProvider,
                hostname: captchaHost,
                sitekey: captchaSiteKey,
                secret: captchaSecret,
                expected_revision: panel.captchaDraft?.revision,
              },
              'Rascunho salvo. Teste a nova revisão antes de ativá-la.',
            );
            captchaSecret = '';
          }}
        >
          <label
            >Provedor do desafio<select bind:value={captchaProvider}
              ><option value="turnstile">Turnstile</option><option
                value="hcaptcha">hCaptcha</option
              ><option value="recaptcha_v2">reCAPTCHA v2</option></select
            ></label
          >
          <label
            >Hostname do desafio<input
              required
              bind:value={captchaHost}
            /></label
          >
          <label
            >Chave pública do widget<input
              required
              maxlength="256"
              bind:value={captchaSiteKey}
            /></label
          >
          <label
            >Segredo do provedor CAPTCHA<input
              required
              type="password"
              autocomplete="new-password"
              maxlength="4096"
              bind:value={captchaSecret}
            /></label
          >
          <button type="submit" disabled={busy}
            >Salvar rascunho de CAPTCHA</button
          >
        </form>
      </details>
      {#if panel.lastCaptchaChange}
        <p>
          Última alteração de CAPTCHA: {panel.lastCaptchaChange.label} em
          <time datetime={panel.lastCaptchaChange.changedAt}
            >{new Date(panel.lastCaptchaChange.changedAt).toLocaleString(
              'pt-BR',
            )}</time
          >. Alteração nº {panel.lastCaptchaChange.changeNumber}. Revisão:
          <code>{panel.lastCaptchaChange.revision}</code>. Origem: {panel
            .lastCaptchaChange.origin}.
          {#if panel.lastCaptchaChange.actorId}ID do administrador: <code
              >{panel.lastCaptchaChange.actorId}</code
            >.{/if}
        </p>
        {#if panel.lastCaptchaChange.rollbackAvailable}
          <button
            type="button"
            disabled={busy}
            onclick={() => {
              if (
                panel.lastCaptchaChange &&
                globalThis.confirm(
                  'Restaurar o provedor e os fluxos da configuração anterior?',
                )
              ) {
                void mutate(
                  'captcha',
                  '/api/v1/admin/captcha/rollback',
                  {
                    revision: panel.lastCaptchaChange.revision,
                    expected_change: panel.lastCaptchaChange.changeNumber,
                  },
                  'Configuração anterior de CAPTCHA restaurada.',
                );
              }
            }}>Restaurar CAPTCHA anterior</button
          >
        {/if}
      {/if}
      <form
        onsubmit={(event) => {
          event.preventDefault();
          void mutate(
            'registration',
            '/api/v1/admin/registration/mode',
            { mode: nextMode, expected_mode: panel.registrationMode },
            'Modo de cadastro atualizado.',
          );
          nextMode = '';
        }}
      >
        <label
          >Novo modo de cadastro<select required bind:value={nextMode}>
            <option value="" disabled>Escolha um modo</option>
            <option value="invite_only">Somente por convite</option>
            <option
              value="open"
              disabled={panel.loginSource === 'puxiri' && !panel.mailConfigured}
              >Aberto, com aprovação</option
            >
            <option value="disabled">Suspender cadastros e convites</option>
          </select></label
        >
        <button
          type="submit"
          disabled={busy || !nextMode || nextMode === panel.registrationMode}
          >Alterar modo de cadastro</button
        >
      </form>
      <form
        onsubmit={(event) => {
          event.preventDefault();
          void mutate(
            'domain',
            '/api/v1/admin/registration/domain',
            { domain, action: domainAction },
            'Política consultada.',
          );
        }}
      >
        <label
          >Domínio de cadastro<input
            required
            maxlength="254"
            bind:value={domain}
            placeholder="exemplo.org"
          /></label
        >
        <label
          >Ação no domínio<select bind:value={domainAction}
            ><option value="check">Consultar regra efetiva</option><option
              value="deny">Bloquear novas contas</option
            ><option value="allow">Permitir novas contas</option><option
              value="remove">Remover regra explícita</option
            ></select
          ></label
        >
        <button disabled={busy} type="submit"
          >{domainAction === 'check'
            ? 'Consultar domínio'
            : 'Aplicar regra'}</button
        >
      </form>
      <p>
        Cadastro: {panel.registrationMode === 'open'
          ? 'aberto, com aprovação'
          : panel.registrationMode === 'invite_only'
            ? 'somente por convite'
            : 'suspenso'}.
      </p>
      <p>
        Lista de domínios temporários: {panel.disposableVersion === undefined
          ? 'nenhuma lista importada'
          : `versão ${panel.disposableVersion}, ${panel.disposableCount} domínios`}.
      </p>
      <p>
        Entrada:
        {#if panel.loginSource === 'muira'}
          Muira
        {:else if panel.loginSource === 'puxiri'}
          Puxiri
        {:else}
          ainda não escolhida
        {/if}
      </p>
      <p>
        Email:
        {panel.mailConfigured ? 'um remetente configurado' : 'nenhum remetente'}
      </p>
      <p>
        Replicação:
        {#if panel.replication.generationUnavailable}
          geração local indisponível; confira o diretório de replicação antes de
          restaurar
        {:else if panel.replication.snapshot}
          snapshot presente{panel.replication.txid === undefined
            ? ''
            : `, ponto ${panel.replication.txid}`}
        {:else}
          ainda sem snapshot
        {/if}
      </p>
      <p>
        Captura automática:
        {panel.replication.captureIntervalSeconds === undefined
          ? 'desligada; capture pelo botão abaixo'
          : `a cada ${intervalLabel(panel.replication.captureIntervalSeconds)}`}
      </p>
      {#if panel.replication.localCaptureFailed}
        <p>
          A última captura local falhou. Confira o espaço livre e os logs do
          Puxiri.
        </p>
      {/if}
      <p>
        Gerações: nova a cada {panel.replication.generationHours} h{panel
          .replication.generationStartedAt === undefined
          ? ''
          : `, atual desde ${new Date(panel.replication.generationStartedAt).toLocaleString('pt-BR')}`}.
        Aqui fica só a atual{panel.replication.remote === undefined
          ? '.'
          : `; no S3, a retenção mantém visíveis as ${panel.replication.retainedGenerations} gerações publicadas mais recentes.`}
      </p>
      <p>
        Espaço disponível no volume da réplica local: {panel.replication
          .availableBytes === undefined
          ? 'indisponível'
          : `${panel.replication.availableBytes} bytes`}.
      </p>
      {#if panel.replication.remote === undefined}
        <p>S3: não configurado</p>
        {#if panel.replication.sameFilesystem}
          <p class="hint">
            A réplica está no mesmo sistema de arquivos do banco. Ela não
            sobrevive à perda desse disco. Aponte
            <code>PUXIRI_REPLICATION_DIR</code> para outro disco ou configure
            <code>PUXIRI_REPLICATION_S3_BUCKET</code>.
          </p>
        {/if}
      {:else}
        <p>
          S3: <code>{panel.replication.remote.location}</code>
          {panel.replication.remote.acknowledgedTxid === undefined
            ? '· nenhum envio confirmado'
            : `· confirmado até o ponto ${panel.replication.remote.acknowledgedTxid}`}
          {#if panel.replication.remote.acknowledgedAgeSeconds !== undefined}
            · última confirmação há {Math.floor(
              panel.replication.remote.acknowledgedAgeSeconds / 60,
            )} min
          {/if}
          {#if panel.replication.remote.uploadFailed}
            · o último envio falhou
          {/if}
          {#if panel.replication.remote.retentionFailed}
            · a retenção falhou; a próxima captura com envio confirmado tentará
            novamente
          {/if}
        </p>
        {#if panel.replication.generationId && panel.replication.remote.acknowledgedTxid}
          <p>
            Ponto confirmado para restauração pelo CLI:
            <code
              >--generation {panel.replication.generationId} --txid {panel
                .replication.remote.acknowledgedTxid}</code
            >
          </p>
        {/if}
        <p>
          Endpoint: <code
            >{panel.replication.remote.endpoint ?? 'padrão da AWS'}</code
          >
          · Região: {panel.replication.remote.region} · Bucket no {panel
            .replication.remote.pathStyle
            ? 'caminho'
            : 'host'} · Prazo por operação: {panel.replication.remote
            .timeoutSeconds} s.
        </p>
        <p class="hint">
          Em buckets com versionamento, remover uma geração não libera o espaço
          das versões anteriores. A expiração dessas versões depende da política
          do bucket.
        </p>
      {/if}
      <p class="hint">
        {#if panel.replication.remote === undefined}
          A captura fica só neste servidor.
        {:else}
          Cada captura também é enviada ao S3. Só um RustFS local foi testado;
          AWS S3, R2 e outros provedores ainda não foram homologados.
        {/if}
        A replicação não promete resistir a queda de energia. A restauração grava
        um arquivo novo. Pare o Puxiri antes de substituir o banco em uso por essa
        cópia.
      </p>
      <button
        type="button"
        disabled={busy}
        onclick={() =>
          void mutate(
            'capture',
            '/api/v1/admin/replication/capture',
            {},
            'Captura gravada.',
          )}
      >
        Capturar agora
      </button>
      <button
        type="button"
        disabled={busy}
        onclick={() =>
          void mutate(
            'restore',
            '/api/v1/admin/replication/restore',
            {},
            'Cópia gravada.',
          )}
      >
        Restaurar em arquivo novo
      </button>
      {#if panel.replication.remote !== undefined}
        {@const generation = panel.replication.generationId}
        {@const txid = panel.replication.remote.acknowledgedTxid}
        <button
          type="button"
          disabled={busy}
          onclick={() =>
            void mutate(
              'remote-check',
              '/api/v1/admin/replication/remote/check',
              {},
              'Não foi possível interpretar o resultado do teste.',
            )}>Testar acesso ao S3</button
        >
        <button
          type="button"
          disabled={busy}
          onclick={() =>
            void mutate(
              'remote-restore',
              '/api/v1/admin/replication/remote/restore',
              {},
              'Cópia do S3 gravada.',
            )}
        >
          Restaurar do S3 em arquivo novo
        </button>
        {#if generation && txid}
          <button
            type="button"
            disabled={busy}
            onclick={() =>
              void mutate(
                'remote-restore',
                '/api/v1/admin/replication/remote/restore',
                { generation, txid },
                'Cópia do ponto confirmado gravada.',
              )}>Restaurar o ponto confirmado em arquivo novo</button
          >
        {/if}
        <form
          onsubmit={(event) => {
            event.preventDefault();
            const fields = new globalThis.FormData(event.currentTarget);
            const generation = String(fields.get('generation')).trim();
            const txid = String(fields.get('txid')).trim();
            const point: Record<string, string> = { generation };
            if (txid) {
              point.txid = txid;
            }
            void mutate(
              'remote-restore',
              '/api/v1/admin/replication/remote/restore',
              point,
              'Cópia da geração escolhida gravada.',
            );
          }}
        >
          <button
            type="button"
            disabled={busy}
            onclick={() => void loadRemoteGenerations()}
            >Consultar gerações publicadas</button
          >
          {#if generationPage}
            {#if generationPage.ids.length === 0}
              <p>Nenhuma geração publicada nesta página.</p>
            {:else}
              <label
                >Gerações publicadas
                <select
                  disabled={busy}
                  value={restoreGeneration}
                  onchange={(event) => {
                    restoreGeneration = event.currentTarget.value;
                    restoreTxid = '';
                  }}
                >
                  <option value="">Escolha uma geração</option>
                  {#each generationPage.ids as id (id)}
                    <option value={id}>{id}</option>
                  {/each}
                </select>
              </label>
            {/if}
            {#if generationPage.nextCursor}
              <button
                type="button"
                disabled={busy}
                onclick={() =>
                  void loadRemoteGenerations(generationPage?.nextCursor)}
                >Consultar gerações anteriores</button
              >
            {/if}
          {/if}
          <p class="hint">
            Deixe o TXID em branco para restaurar o último ponto da geração
            escolhida.
          </p>
          <label
            >ID da geração S3 <input
              name="generation"
              bind:value={restoreGeneration}
              oninput={() => {
                restoreTxid = '';
              }}
              required
              minlength="36"
              maxlength="36"
              disabled={busy}
            /></label
          >
          <label
            >TXID opcional <input
              name="txid"
              bind:value={restoreTxid}
              inputmode="numeric"
              pattern={'[1-9][0-9]{0,19}'}
              disabled={busy}
            /></label
          >
          <button disabled={busy}
            >Restaurar geração escolhida em arquivo novo</button
          >
        </form>
      {/if}
    </section>

    <section aria-labelledby="people-title">
      <h2 id="people-title">Pessoas</h2>
      {#if panel.people.length === 0}
        <p>Nenhuma pessoa nesta instalação.</p>
      {/if}
      {#each panel.people as person (person.userId)}
        <article class="person">
          <h3>
            <PersonAvatar
              userId={person.userId}
              name={person.displayName}
            />{person.displayName}
          </h3>
          <p>
            {roleLabel(person.organizationRole)} · {stateLabel(person.state)}
            {#if person.installationAdmin}
              · administrador da instalação
            {/if}
          </p>
          {#if person.primaryEmail !== undefined}
            <p>{person.primaryEmail}</p>
          {/if}
          {#if person.state === 'banned'}
            <button
              type="button"
              disabled={busy}
              onclick={() =>
                void mutate(
                  'unban',
                  `/api/v1/admin/people/${person.userId}/unban`,
                  {},
                  'A conta voltou a ficar ativa. As sessões antigas não voltam.',
                )}
            >
              Reativar
            </button>
          {:else if person.state === 'active'}
            <label>
              Motivo do banimento
              <input bind:value={banReason} autocomplete="off" />
            </label>
            <button
              type="button"
              disabled={busy || banReason.trim().length === 0}
              onclick={() =>
                void mutate(
                  'ban',
                  `/api/v1/admin/people/${person.userId}/ban`,
                  { reason: banReason },
                  'A conta foi banida. Os convites de participação permanecem.',
                )}
            >
              Banir
            </button>
          {/if}
        </article>
      {/each}
      {#if panel.peopleCursor}
        <button
          type="button"
          disabled={busy}
          onclick={() => void loadMore('people')}>Carregar mais pessoas</button
        >
      {/if}
    </section>

    <section aria-labelledby="projects-title">
      <h2 id="projects-title">Projetos</h2>
      <p class="hint">Só metadados. O texto dos itens fica no projeto.</p>
      {#if panel.projects.length === 0}
        <p>Nenhum projeto.</p>
      {/if}
      {#each panel.projects as project (project.id)}
        <article class="record">
          <h3>{project.projectKey} · {project.name}</h3>
          <p>
            {project.membershipCount} participantes · {project.issueCount} itens
            {#if project.archivedAt !== undefined}
              · arquivado
            {/if}
          </p>
        </article>
      {/each}
      {#if panel.projectCursor}
        <button
          type="button"
          disabled={busy}
          onclick={() => void loadMore('catalog')}
          >Carregar mais projetos</button
        >
      {/if}
    </section>

    {#if panel.apiRoutes.length > 0}
      <details>
        <summary>Requisições por rota da API</summary>
        <p>
          Totais desde o início do processo. A latência termina quando a
          resposta está pronta, antes de transmitir o corpo.
        </p>
        {#each panel.apiRoutes as route (route.path)}
          <article class="record">
            <h3><code>{route.path}</code></h3>
            <p>
              {route.requests} requisições · {route.clientErrors} respostas 4xx ·
              {route.serverErrors} respostas 5xx
            </p>
            <p>
              Latência: ≤10 ms: {route.latency[0]} · &gt;10–50 ms: {route
                .latency[1]} · &gt;50–250 ms: {route.latency[2]} · &gt;250–1000 ms:
              {route.latency[3]} · &gt;1 s: {route.latency[4]}.
            </p>
          </article>
        {/each}
      </details>
    {/if}

    <section aria-labelledby="jobs-title">
      <h2 id="jobs-title">Fila de trabalhos</h2>
      {#if panel.failedJobsLast24h !== undefined}
        <p>
          Falhas definitivas nas últimas 24 horas: {panel.failedJobsLast24h}.
        </p>
      {/if}
      {#if panel.scheduledJobs !== undefined}
        <p>
          Agendados para depois: {panel.scheduledJobs}.{#if panel.nextJobAvailableAt}
            &nbsp;Próximo disponível em
            <time datetime={panel.nextJobAvailableAt}
              >{new Date(panel.nextJobAvailableAt).toLocaleString('pt-BR', {
                timeZone: panel.organizationTimezone,
              })}</time
            >
            ({panel.organizationTimezone}).{/if}
        </p>
      {/if}
      {#if panel.readyJobs !== undefined && panel.runningJobs !== undefined && panel.expiredJobLeases !== undefined}
        <p>
          Prontos para execução: {panel.readyJobs}. Em execução com reserva
          válida: {panel.runningJobs}. Reservas expiradas: {panel.expiredJobLeases}.
        </p>
      {/if}
      <p>
        Jobs aguardando execução há mais de cinco minutos: {panel.overdueJobs}
      </p>
    </section>

    <section aria-labelledby="mail-title">
      <h2 id="mail-title">Email</h2>
      <p>
        Um remetente por instalação, sem troca automática. Sabiá, Resend,
        MillionSend, SendGrid e Cloudflare são integrações separadas. A
        aceitação na fila não é entrega.
      </p>
      <p><a href="/convites">Abrir convites</a></p>
      {#if panel.previousSenderRetries !== undefined && panel.previousSenderRetries > 0}
        <p>
          Emails de atividade aguardando nova tentativa com um remetente
          anterior: {panel.previousSenderRetries}. Mantenha as credenciais
          anteriores válidas até essas tentativas terminarem.
        </p>
      {/if}
      <p>
        Envios de convites: {panel.invitationDelivery.pending ?? 0} pendentes,
        {panel.invitationDelivery.queued ?? 0} aceitos pelo provedor,
        {panel.invitationDelivery.rejected ?? 0} rejeitados,
        {panel.invitationDelivery.unknown ?? 0} sem confirmação,
        {panel.invitationDelivery.unconfigured ?? 0} sem remetente e
        {panel.invitationDelivery.canceled ?? 0} cancelados.
      </p>
      <ActivityEmailPreferences admin />
      <form onsubmit={(event) => void saveMail(event)}>
        <label>
          Provedor
          <select bind:value={provider} disabled={busy}>
            <option value="sabia">Sabiá</option>
            <option value="resend">Resend</option>
            <option value="millionsend">MillionSend</option>
            <option value="sendgrid">SendGrid</option>
            <option value="cloudflare">Cloudflare Email Sending</option>
          </select>
        </label>
        {#if provider === 'cloudflare'}
          <p class="hint">
            Use um domínio habilitado para Email Sending e um token com
            permissão de envio na conta Cloudflare.
          </p>
          <label
            >ID da conta Cloudflare
            <input
              bind:value={cloudflareAccountId}
              pattern={'[a-f0-9]{32}'}
              maxlength="32"
              required
              disabled={busy}
            />
          </label>
        {/if}
        {#if provider === 'sendgrid'}
          <p class="hint">
            Use um remetente verificado no SendGrid e uma chave com permissão
            Mail Send. O recibo confirma que o provedor aceitou o envio; não
            confirma a entrega.
          </p>
        {/if}
        <label>
          Chave da API
          <input
            bind:value={apiKey}
            type="password"
            autocomplete="off"
            required
            disabled={busy}
          />
        </label>
        {#if provider === 'sabia'}
          <label>
            Modelo publicado
            <input
              bind:value={template}
              autocomplete="off"
              required
              disabled={busy}
            />
          </label>
          <label>
            Origem do Sabiá
            <input
              bind:value={origin}
              autocomplete="off"
              required
              disabled={busy}
            />
          </label>
        {:else}
          <label>
            Endereço do remetente
            <input
              bind:value={fromAddress}
              type="email"
              autocomplete="off"
              required
              disabled={busy}
            />
          </label>
          <label>
            Nome do remetente
            <input
              bind:value={fromName}
              autocomplete="off"
              required
              disabled={busy}
            />
          </label>
        {/if}
        <button type="submit" disabled={busy}>Salvar remetente</button>
      </form>
    </section>

    <section aria-labelledby="audit-title">
      <h2 id="audit-title">Auditoria recente</h2>
      {#if panel.audit.length === 0}
        <p>Nenhum evento ainda.</p>
      {/if}
      {#each panel.audit as row (row.id)}
        <article class="record">
          <h3>{row.eventKind}</h3>
          <p>
            {row.result} · {row.occurredAt}
          </p>
          <p>
            alvo {row.targetKind}
            {row.targetId}
            {#if row.actorUserId !== undefined}
              · ator {row.actorUserId}
            {/if}
          </p>
          {#if row.reason !== undefined}
            <p>Motivo: {row.reason}</p>
          {/if}
        </article>
      {/each}
      {#if panel.auditCursor}
        <button
          type="button"
          disabled={busy}
          onclick={() => void loadMore('audit')}
          >Carregar eventos anteriores</button
        >
      {/if}
    </section>
  {/if}
</main>
