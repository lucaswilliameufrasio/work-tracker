<script lang="ts">
  import { formatBytes, formatMilliseconds } from './quantity';
  import PersonAvatar from './PersonAvatar.svelte';
  import ActivityEmailPreferences from './ActivityEmailPreferences.svelte';
  import { onMount } from 'svelte';
  import { SvelteMap } from 'svelte/reactivity';
  import { locale, type Locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import { getCurrentSession, SessionRequestError } from './sessions.ts';

  type Message = (language: Locale) => string;
  type CaptchaFlow = 'signup' | 'recovery' | 'login';

  const connectionFailure: Message = (language) =>
    m.could_not_reach_puxiri({}, { locale: language });
  const operationFailure: Message = (language) =>
    m.the_operation_could_not_be_completed({}, { locale: language });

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
          action: 'activate' | 'disable' | 'rollback';
          changedAt: string;
          revision: string;
          changeNumber: number;
          rollbackAvailable: boolean;
          origin: 'cli' | 'panel' | 'unknown';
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
          flows: CaptchaFlow[];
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
    notice: Message | undefined;
  };

  type View =
    | { type: 'checking' }
    | { type: 'unauthenticated' }
    | { type: 'forbidden' }
    | { type: 'failed'; message: Message }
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
          message: (language) =>
            m.could_not_open_administration({}, { locale: language }),
        };
        return view;
      }
      const panel = parsePanel(overview, people, catalog, audit);
      if (panel === undefined) {
        view = {
          type: 'failed',
          message: (language) =>
            m.the_administration_response_was_incomplete(
              {},
              { locale: language },
            ),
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
        message: (language) =>
          m.could_not_confirm_the_session({}, { locale: language }),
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
      if (
        change.action !== 'activate' &&
        change.action !== 'disable' &&
        change.action !== 'rollback'
      )
        return undefined;
      lastCaptchaChange = {
        changeNumber: change.change_number,
        rollbackAvailable: change.rollback_available,
        origin: change.change_origin,
        actorId: change.actor_user_id,
        action: change.action,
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
      const flows: CaptchaFlow[] = [];
      if (active.protect_signup) {
        flows.push('signup');
      }
      if (active.protect_recovery) {
        flows.push('recovery');
      }
      if (active.protect_login) {
        flows.push('login');
      }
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
        notice: (language) =>
          m.could_not_load_the_next_page({}, { locale: language }),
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
        notice: (language) =>
          m.could_not_list_generations_published_to_s3(
            {},
            { locale: language },
          ),
      },
    };
  }

  async function mutate(
    action: Action,
    path: string,
    body: Record<string, unknown>,
    success: Message,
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
                notice: (language) =>
                  action === 'captcha'
                    ? m.the_captcha_configuration_changed_check_the_current(
                        {},
                        { locale: language },
                      )
                    : m.the_registration_mode_changed_check_the_current(
                        {},
                        { locale: language },
                      ),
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
        notice = (language) => {
          let result = ['put', 'head', 'get', 'delete']
            .map(
              (op) =>
                `${op.toUpperCase()}: ${payload[op] === true ? m.confirmed({}, { locale: language }) : m.not_confirmed({}, { locale: language })}`,
            )
            .join(' · ');
          if (payload.anonymous_read === 'readable') {
            result += m.the_test_object_could_be_read_without(
              {},
              { locale: language },
            );
          } else if (payload.anonymous_read === 'denied') {
            result += m.reading_the_test_object_without_credentials_was(
              {},
              { locale: language },
            );
          } else if (payload.anonymous_read === 'inconclusive') {
            result += m.read_without_credentials_inconclusive(
              {},
              { locale: language },
            );
          }
          if (typeof payload.list_generations === 'boolean') {
            result += payload.list_generations
              ? m.listing_generations_confirmed({}, { locale: language })
              : m.listing_generations_not_confirmed({}, { locale: language });
          }
          if (payload.delete !== true) {
            result += m.cleanup_by_puxiri_was_not_confirmed(
              {},
              { locale: language },
            );
          }
          if (typeof payload.probe_key === 'string') {
            result += m.test_object_key(
              { probe_key: payload.probe_key },
              { locale: language },
            );
          }
          return result;
        };
      }
      if (
        action === 'domain' &&
        record(payload) &&
        typeof payload.domain === 'string' &&
        (payload.decision === 'allow' || payload.decision === 'deny')
      ) {
        const { domain } = payload;
        notice = (language) => {
          const reason =
            typeof payload.matched === 'string'
              ? `${payload.source === 'imported' ? m.imported_list({}, { locale: language }) : m.rule({}, { locale: language })}: ${payload.matched}`
              : m.no_matching_rule({}, { locale: language });
          return payload.decision === 'allow'
            ? m.registration_allowed({ domain, reason }, { locale: language })
            : m.registration_blocked({ domain, reason }, { locale: language });
        };
      }
      if (
        (action === 'restore' || action === 'remote-restore') &&
        record(payload) &&
        typeof payload.file_name === 'string'
      ) {
        const { file_name } = payload;
        notice = (language) =>
          m.the_copy_was_saved_as_the_live({ file_name }, { locale: language });
      }
      if (
        action === 'capture' &&
        record(payload) &&
        typeof payload.txid === 'string'
      ) {
        const { txid } = payload;
        notice = (language) => {
          let result: string = m.capture_saved_at_point(
            { txid },
            { locale: language },
          );
          if (payload.generation_started === true) {
            result += m.a_new_generation_started_with_a_fresh(
              {},
              { locale: language },
            );
          }
          if (record(payload.remote) && payload.remote.status === 'synced') {
            result += m.uploaded_to_s3({}, { locale: language });
          } else if (
            record(payload.remote) &&
            payload.remote.status === 'failed'
          ) {
            result += m.the_s3_upload_failed_the_local_copy(
              {},
              { locale: language },
            );
          }
          return result;
        };
      }
      const loaded = await load();
      if (loaded.type === 'ready') {
        view = { type: 'ready', panel: { ...loaded.panel, notice } };
      }
    } catch {
      if (!controller.signal.aborted) {
        view = {
          type: 'ready',
          panel: { ...panel, notice: connectionFailure },
        };
      }
    }
  }

  function intervalLabel(seconds: number, language: typeof $locale): string {
    if (seconds % 3600 === 0) {
      return `${(seconds / 3600).toLocaleString(language)} h`;
    }
    if (seconds % 60 === 0) {
      return `${(seconds / 60).toLocaleString(language)} min`;
    }
    return `${seconds.toLocaleString(language)} s`;
  }

  async function failureMessage(
    response: globalThis.Response,
  ): Promise<Message> {
    try {
      const payload: unknown = await response.json();
      if (record(payload) && typeof payload.message === 'string') {
        switch (payload.code) {
          case 'captcha_test_rejected':
            return (language) =>
              m.the_challenge_was_rejected_get_a_fresh(
                {},
                { locale: language },
              );
          case 'captcha_configuration_rejected':
            return (language) =>
              m.the_provider_rejected_the_keys_check_the(
                {},
                { locale: language },
              );
          case 'captcha_test_unavailable':
            return (language) =>
              m.could_not_verify_the_challenge_right_now(
                {},
                { locale: language },
              );
        }
        const message = payload.message;
        return () => message;
      }
    } catch {
      return operationFailure;
    }
    return operationFailure;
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
              notice: (language) =>
                m.the_sender_changed_in_another_session_check(
                  {},
                  { locale: language },
                ),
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
            notice: (language) =>
              m.the_email_sender_was_replaced_the_key({}, { locale: language }),
          },
        };
      }
    } catch {
      if (!controller.signal.aborted) {
        view = {
          type: 'ready',
          panel: { ...panel, notice: connectionFailure },
        };
      }
    }
  }

  function roleLabel(role: string, language: Locale): string {
    if (role === 'owner') {
      return m.owner({}, { locale: language });
    }
    if (role === 'admin') {
      return m.organization_administrator({}, { locale: language });
    }
    if (role === 'guest') {
      return m.guest({}, { locale: language });
    }
    return m.member({}, { locale: language });
  }

  function stateLabel(state: string, language: Locale): string {
    if (state === 'banned') {
      return m.banned({}, { locale: language });
    }
    if (state === 'disabled') {
      return m.disabled({}, { locale: language });
    }
    return m.active({}, { locale: language });
  }
</script>

<main class="management has-page-header">
  <header class="page-header">
    <h1>{m.administration({}, { locale: $locale })}</h1>
    {#if view.type === 'ready' || view.type === 'working'}
      <nav aria-label={m.administration({}, { locale: $locale })}>
        <a href="#overview-title">{m.installation({}, { locale: $locale })}</a>
        <a href="#jobs-title">{m.job_queue({}, { locale: $locale })}</a>
        <a href="#people-title">{m.people({}, { locale: $locale })}</a>
        <a href="#projects-title">{m.projects({}, { locale: $locale })}</a>
        <a href="#mail-title">Email</a>
        <a href="#access-title"
          >{m.admin_access_title({}, { locale: $locale })}</a
        >
        <a href="#replication-title"
          >{m.admin_replication_title({}, { locale: $locale })}</a
        >
        <a href="#audit-title"
          >{m.recent_audit_activity({}, { locale: $locale })}</a
        >
      </nav>
    {/if}
  </header>
  <p class="intro">
    {m.manage_this_installation_organization_owners_without_installation(
      {},
      { locale: $locale },
    )}
  </p>

  {#if view.type === 'checking'}
    <p role="status">{m.opening_administration({}, { locale: $locale })}</p>
  {:else if view.type === 'unauthenticated'}
    <p role="status">
      {m.sign_in_to_manage_this_installation({}, { locale: $locale })}
    </p>
    <p><a href="/">{m.go_to_sign_in({}, { locale: $locale })}</a></p>
  {:else if view.type === 'forbidden'}
    <p role="status">
      {m.this_account_is_not_an_installation_administrator(
        {},
        { locale: $locale },
      )}
    </p>
  {:else if view.type === 'failed'}
    <p role="status">{view.message($locale)}</p>
  {:else}
    {@const panel = view.panel}
    {@const busy = view.type === 'working'}
    {@const unavailable = m.unavailable({}, { locale: $locale })}
    {@const bytes = (value: number | undefined) =>
      value === undefined ? unavailable : formatBytes(value, $locale)}
    {@const exactBytes = (value: number | undefined) =>
      value === undefined
        ? undefined
        : `${value.toLocaleString($locale)} bytes`}
    {#if panel.notice !== undefined}
      <p class="notice" role="status">{panel.notice($locale)}</p>
    {/if}

    <section aria-labelledby="overview-title">
      <h2 id="overview-title">{m.installation({}, { locale: $locale })}</h2>
      <div class="system-readout">
        {#snippet metric(label: string, value: string, exact?: string)}
          <p class="metric">
            <span class="metric-label">{label}</span>
            <span class="metric-value" title={exact}>{value}</span>
          </p>
        {/snippet}
        {@render metric(
          m.available_space_on_the_database_volume({}, { locale: $locale }),
          bytes(panel.databaseAvailableBytes),
          exactBytes(panel.databaseAvailableBytes),
        )}
        {@render metric(
          m.sqlite_file({}, { locale: $locale }),
          `${bytes(panel.databaseBytes)} · WAL: ${bytes(panel.walBytes)}`,
        )}
        {#if panel.version && panel.uptimeSeconds !== undefined}
          {#if panel.processRssBytes !== undefined}
            {@render metric(
              m.process_resident_memory({}, { locale: $locale }),
              bytes(panel.processRssBytes),
              exactBytes(panel.processRssBytes),
            )}
          {/if}
          {#if panel.processCpuMilliseconds !== undefined}
            {@render metric(
              m.total_process_cpu_time({}, { locale: $locale }),
              formatMilliseconds(panel.processCpuMilliseconds, $locale),
            )}
          {/if}
          {#if panel.apiConcurrencyLimit !== undefined}
            {@render metric(
              m.concurrent_api_request_limit({}, { locale: $locale }),
              panel.apiConcurrencyLimit.toLocaleString($locale),
            )}
          {/if}
          {#if panel.apiConcurrencyRejections !== undefined}
            {@render metric(
              m.requests_rejected_by_the_api_concurrency_limit(
                {},
                { locale: $locale },
              ),
              panel.apiConcurrencyRejections.toLocaleString($locale),
            )}
          {/if}
          {#if panel.sqliteBusyWriteStarts !== undefined}
            {@render metric(
              m.writes_that_could_not_start_because_sqlite(
                {},
                { locale: $locale },
              ),
              panel.sqliteBusyWriteStarts.toLocaleString($locale),
            )}
          {/if}
          {@render metric(
            m.puxiri_version({}, { locale: $locale }),
            `${panel.version} · ${m.uptime({}, { locale: $locale })} ${Math.floor(
              panel.uptimeSeconds / 3600,
            ).toLocaleString($locale)} h ${(
              Math.floor(panel.uptimeSeconds / 60) % 60
            ).toLocaleString($locale)} min`,
          )}
        {/if}
      </div>
      <div class="admin-group" role="group" aria-labelledby="access-title">
        <h3 id="access-title">
          {m.admin_access_title({}, { locale: $locale })}
        </h3>
        <div class="admin-status">
          <p>
            {m.registration_3({}, { locale: $locale })}
            {panel.registrationMode === 'open'
              ? m.open_with_approval_2({}, { locale: $locale })
              : panel.registrationMode === 'invite_only'
                ? m.invite_only_2({}, { locale: $locale })
                : m.suspended({}, { locale: $locale })}.
          </p>
          <p>
            {m.disposable_domain_list({}, { locale: $locale })}
            {#if panel.disposableVersion === undefined}{m.no_list_imported(
                {},
                { locale: $locale },
              )}{:else}
              {@const count = panel.disposableCount.toLocaleString($locale)}
              {m.version(
                {
                  disposableVersion: panel.disposableVersion,
                  count,
                  value: panel.disposableCount === 1 ? 'domain' : 'domains',
                },
                { locale: $locale },
              )}{/if}.
          </p>
          <p>
            {m.sign_in({}, { locale: $locale })}
            {#if panel.loginSource === 'muira'}
              Muira
            {:else if panel.loginSource === 'puxiri'}
              Puxiri
            {:else}
              {m.not_selected_yet({}, { locale: $locale })}
            {/if}
          </p>
          <p>
            Email:
            {panel.mailConfigured
              ? m.one_sender_configured({}, { locale: $locale })
              : m.no_sender({}, { locale: $locale })}
          </p>
        </div>
        {#if panel.activeCaptcha}
          {@const { provider, hostname, flows, revision } = panel.activeCaptcha}
          {@const flowLabels = {
            signup: m.registration({}, { locale: $locale }),
            recovery: m.password_recovery({}, { locale: $locale }),
            login: m.suspicious_sign_in({}, { locale: $locale }),
          }}
          <p>
            {m.active_captcha_on({ provider, hostname }, { locale: $locale })}
            {m.configured_flows({}, { locale: $locale })}
            {flows.map((flow) => flowLabels[flow]).join(', ')}.
            {m.active_revision({}, { locale: $locale })}
            <code>{revision}</code>.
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
                    m.disable_captcha_for_all_protected_flows(
                      {},
                      { locale: $locale },
                    ),
                  )
                ) {
                  void mutate(
                    'captcha',
                    '/api/v1/admin/captcha/disable',
                    {
                      revision: panel.activeCaptcha.revision,
                      expected_change: panel.lastCaptchaChange.changeNumber,
                    },
                    (language) =>
                      m.captcha_was_disabled_for_all_flows(
                        {},
                        { locale: language },
                      ),
                  );
                }
              }}>{m.disable_captcha({}, { locale: $locale })}</button
            >
          {/if}
        {:else}
          <p>{m.captcha_is_disabled({}, { locale: $locale })}</p>
        {/if}
        {#if panel.captchaDraft}
          {@const { provider, hostname, tested, revision } = panel.captchaDraft}
          <p>
            {m.captcha_draft_on({ provider, hostname }, { locale: $locale })}
            ({tested
              ? m.tested({}, { locale: $locale })
              : m.awaiting_testing({}, { locale: $locale })}).
            {m.revision({}, { locale: $locale })}
            <code>{revision}</code>.
          </p>
          {#if panel.captchaDraft.tested}
            <fieldset disabled={busy}>
              <legend
                >{m.flows_to_enable_with_this_revision(
                  {},
                  { locale: $locale },
                )}</legend
              >
              <label
                ><input
                  type="checkbox"
                  bind:checked={signupFlow}
                />{m.registration_2({}, { locale: $locale })}</label
              >
              <label
                ><input
                  type="checkbox"
                  bind:checked={recoveryFlow}
                />{m.password_recovery_2({}, { locale: $locale })}</label
              >
              <label
                ><input
                  type="checkbox"
                  bind:checked={loginFlow}
                />{m.suspicious_sign_in_2({}, { locale: $locale })}</label
              >
              <button
                type="button"
                disabled={!(signupFlow || recoveryFlow || loginFlow)}
                onclick={() => {
                  if (
                    panel.captchaDraft &&
                    globalThis.confirm(
                      m.replace_the_active_configuration_with_the_selected(
                        {},
                        { locale: $locale },
                      ),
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
                      (language) =>
                        m.captcha_revision_activated({}, { locale: language }),
                    );
                  }
                }}>{m.activate_tested_revision({}, { locale: $locale })}</button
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
                    (language) =>
                      m.draft_tested_activate_it_separately(
                        {},
                        { locale: language },
                      ),
                  );
                testResponse = '';
              }}
            >
              <label
                >{m.widget_test_response({}, { locale: $locale })}<input
                  type="password"
                  required
                  autocomplete="off"
                  bind:value={testResponse}
                /></label
              >
              <p>
                {m.use_a_fresh_response_obtained_on(
                  { hostname },
                  { locale: $locale },
                )}
                {#if provider === 'turnstile'}
                  {m.for_turnstile_use_the_action({}, { locale: $locale })}
                  <code>config_test</code>.{/if}
              </p>
              <button type="submit" disabled={busy || !testResponse}
                >{m.test_captcha_revision({}, { locale: $locale })}</button
              >
            </form>
          {/if}
        {:else}
          <p>
            {m.no_captcha_draft_is_configured({}, { locale: $locale })}
          </p>
        {/if}
        <details>
          <summary
            >{m.configure_a_captcha_draft({}, { locale: $locale })}</summary
          >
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
                (language) =>
                  m.draft_saved_test_the_new_revision_before(
                    {},
                    { locale: language },
                  ),
              );
              captchaSecret = '';
            }}
          >
            <label
              >{m.challenge_provider({}, { locale: $locale })}<select
                bind:value={captchaProvider}
                ><option value="turnstile">Turnstile</option><option
                  value="hcaptcha">hCaptcha</option
                ><option value="recaptcha_v2">reCAPTCHA v2</option></select
              ></label
            >
            <label
              >{m.challenge_hostname({}, { locale: $locale })}<input
                required
                bind:value={captchaHost}
              /></label
            >
            <label
              >{m.widget_site_key({}, { locale: $locale })}<input
                required
                maxlength="256"
                bind:value={captchaSiteKey}
              /></label
            >
            <label
              >{m.captcha_provider_secret({}, { locale: $locale })}<input
                required
                type="password"
                autocomplete="new-password"
                maxlength="4096"
                bind:value={captchaSecret}
              /></label
            >
            <button type="submit" disabled={busy}
              >{m.save_captcha_draft({}, { locale: $locale })}</button
            >
          </form>
        </details>
        {#if panel.lastCaptchaChange}
          {@const change = panel.lastCaptchaChange}
          {@const actionLabel = {
            activate: m.activation({}, { locale: $locale }),
            disable: m.deactivation({}, { locale: $locale }),
            rollback: m.rollback({}, { locale: $locale }),
          }[change.action]}
          {@const originLabel = {
            cli: m.local_cli({}, { locale: $locale }),
            panel: m.admin_panel({}, { locale: $locale }),
            unknown: m.not_recorded({}, { locale: $locale }),
          }[change.origin]}
          <p>
            {m.last_captcha_change_on({ actionLabel }, { locale: $locale })}
            <time datetime={change.changedAt}
              >{new Date(change.changedAt).toLocaleString($locale)}</time
            >. {m.change_no({}, { locale: $locale })}
            {change.changeNumber}. {m.revision({}, { locale: $locale })}
            <code>{change.revision}</code>. {m.source({}, { locale: $locale })}
            {originLabel}.
            {#if change.actorId}{m.administrator_id({}, { locale: $locale })}
              <code>{change.actorId}</code>.{/if}
          </p>
          {#if panel.lastCaptchaChange.rollbackAvailable}
            <button
              type="button"
              disabled={busy}
              onclick={() => {
                if (
                  panel.lastCaptchaChange &&
                  globalThis.confirm(
                    m.restore_the_provider_and_flows_from_the(
                      {},
                      { locale: $locale },
                    ),
                  )
                ) {
                  void mutate(
                    'captcha',
                    '/api/v1/admin/captcha/rollback',
                    {
                      revision: panel.lastCaptchaChange.revision,
                      expected_change: panel.lastCaptchaChange.changeNumber,
                    },
                    (language) =>
                      m.the_previous_captcha_configuration_was_restored(
                        {},
                        { locale: language },
                      ),
                  );
                }
              }}
              >{m.restore_previous_captcha_configuration(
                {},
                { locale: $locale },
              )}</button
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
              (language) =>
                m.registration_mode_updated({}, { locale: language }),
            );
            nextMode = '';
          }}
        >
          <label
            >{m.new_registration_mode({}, { locale: $locale })}<select
              required
              bind:value={nextMode}
            >
              <option value="" disabled
                >{m.choose_a_mode({}, { locale: $locale })}</option
              >
              <option value="invite_only"
                >{m.invite_only({}, { locale: $locale })}</option
              >
              <option
                value="open"
                disabled={panel.loginSource === 'puxiri' &&
                  !panel.mailConfigured}
                >{m.open_with_approval({}, { locale: $locale })}</option
              >
              <option value="disabled"
                >{m.suspend_registration_and_invitations(
                  {},
                  { locale: $locale },
                )}</option
              >
            </select></label
          >
          <button
            type="submit"
            disabled={busy || !nextMode || nextMode === panel.registrationMode}
            >{m.change_registration_mode({}, { locale: $locale })}</button
          >
        </form>
        <form
          onsubmit={(event) => {
            event.preventDefault();
            void mutate(
              'domain',
              '/api/v1/admin/registration/domain',
              { domain, action: domainAction },
              (language) => m.policy_checked({}, { locale: language }),
            );
          }}
        >
          <label
            >{m.registration_domain({}, { locale: $locale })}<input
              required
              maxlength="254"
              bind:value={domain}
              placeholder={m.example_org({}, { locale: $locale })}
            /></label
          >
          <label
            >{m.domain_action({}, { locale: $locale })}<select
              bind:value={domainAction}
              ><option value="check"
                >{m.check_effective_rule({}, { locale: $locale })}</option
              ><option value="deny"
                >{m.block_new_accounts({}, { locale: $locale })}</option
              ><option value="allow"
                >{m.allow_new_accounts({}, { locale: $locale })}</option
              ><option value="remove"
                >{m.remove_explicit_rule({}, { locale: $locale })}</option
              ></select
            ></label
          >
          <button disabled={busy} type="submit"
            >{domainAction === 'check'
              ? m.check_domain({}, { locale: $locale })
              : m.apply_rule({}, { locale: $locale })}</button
          >
        </form>
      </div>
      <div class="admin-group" role="group" aria-labelledby="replication-title">
        <h3 id="replication-title">
          {m.admin_replication_title({}, { locale: $locale })}
        </h3>
        <p>
          {m.replication({}, { locale: $locale })}
          {#if panel.replication.generationUnavailable}
            {m.local_generation_unavailable_check_the_replication_directory(
              {},
              { locale: $locale },
            )}
          {:else if panel.replication.snapshot}
            {m.snapshot_available({}, { locale: $locale })}{panel.replication
              .txid === undefined
              ? ''
              : m.point({ txid: panel.replication.txid }, { locale: $locale })}
          {:else}
            {m.no_snapshot_yet({}, { locale: $locale })}
          {/if}
        </p>
        <p>
          {m.automatic_capture({}, { locale: $locale })}
          {#if panel.replication.captureIntervalSeconds === undefined}
            {m.off_use_the_button_below_to_capture({}, { locale: $locale })}
          {:else}
            {@const interval = intervalLabel(
              panel.replication.captureIntervalSeconds,
              $locale,
            )}
            {m.every({ interval }, { locale: $locale })}
          {/if}
        </p>
        {#if panel.replication.localCaptureFailed}
          <p>
            {m.the_last_local_capture_failed_check_the({}, { locale: $locale })}
          </p>
        {/if}
        <p>
          {m.generations_a_new_one_every({}, { locale: $locale })}
          {panel.replication.generationHours.toLocaleString($locale)} h{#if panel.replication.generationStartedAt !== undefined}{@const startedAt =
              new Date(panel.replication.generationStartedAt).toLocaleString(
                $locale,
              )}{m.current_since({ startedAt }, { locale: $locale })}{/if}.
          {m.only_the_current_generation_is_kept_here(
            {},
            { locale: $locale },
          )}{#if panel.replication.remote === undefined}.{:else}
            {@const retained = panel.replication.retainedGenerations}
            {@const count = retained.toLocaleString($locale)}
            {m.s3_retention_keeps_published_visible_starting_with(
              { count, value: retained === 1 ? 'generation' : 'generations' },
              { locale: $locale },
            )}{/if}
        </p>
        <p>
          {m.available_space_on_the_local_replica_volume(
            {},
            { locale: $locale },
          )}
          {panel.replication.availableBytes === undefined
            ? unavailable
            : formatBytes(panel.replication.availableBytes, $locale)}.
        </p>
        {#if panel.replication.remote === undefined}
          <p>S3: {m.not_configured({}, { locale: $locale })}</p>
          {#if panel.replication.sameFilesystem}
            <p class="hint">
              {m.the_replica_is_on_the_same_filesystem({}, { locale: $locale })}
              <code>PUXIRI_REPLICATION_DIR</code>
              {m.to_another_disk_or_configure({}, { locale: $locale })}
              <code>PUXIRI_REPLICATION_S3_BUCKET</code>.
            </p>
          {/if}
        {:else}
          <p>
            S3: <code>{panel.replication.remote.location}</code>
            {panel.replication.remote.acknowledgedTxid === undefined
              ? m.no_uploads_confirmed({}, { locale: $locale })
              : m.confirmed_through_point(
                  {
                    acknowledgedTxid: panel.replication.remote.acknowledgedTxid,
                  },
                  { locale: $locale },
                )}
            {#if panel.replication.remote.acknowledgedAgeSeconds !== undefined}
              {@const minutes = Math.floor(
                panel.replication.remote.acknowledgedAgeSeconds / 60,
              ).toLocaleString($locale)}
              {m.last_confirmed_min_ago({ minutes }, { locale: $locale })}
            {/if}
            {#if panel.replication.remote.uploadFailed}
              {m.the_last_upload_failed({}, { locale: $locale })}
            {/if}
            {#if panel.replication.remote.retentionFailed}
              {m.retention_failed_it_will_be_retried_after(
                {},
                { locale: $locale },
              )}
            {/if}
          </p>
          {#if panel.replication.generationId && panel.replication.remote.acknowledgedTxid}
            <p>
              {m.confirmed_restore_point_for_the_cli({}, { locale: $locale })}
              <code
                >--generation {panel.replication.generationId} --txid {panel
                  .replication.remote.acknowledgedTxid}</code
              >
            </p>
          {/if}
          <p>
            Endpoint: <code
              >{panel.replication.remote.endpoint ??
                m.aws_default({}, { locale: $locale })}</code
            >
            · {m.region({}, { locale: $locale })}
            {panel.replication.remote.region} · {panel.replication.remote
              .pathStyle
              ? m.path_style_bucket_addressing({}, { locale: $locale })
              : m.virtual_hosted_style_bucket_addressing(
                  {},
                  { locale: $locale },
                )} ·
            {m.timeout_per_operation({}, { locale: $locale })}
            {panel.replication.remote.timeoutSeconds.toLocaleString($locale)} s.
          </p>
          <p class="hint">
            {m.in_versioned_buckets_removing_a_generation_does(
              {},
              { locale: $locale },
            )}
          </p>
        {/if}
        <p class="hint">
          {#if panel.replication.remote === undefined}
            {m.the_capture_is_stored_only_on_this({}, { locale: $locale })}
          {:else}
            {m.each_capture_is_also_uploaded_to_s3({}, { locale: $locale })}
          {/if}
          {m.replication_is_not_guaranteed_to_survive_a(
            {},
            { locale: $locale },
          )}
        </p>
        <button
          type="button"
          disabled={busy}
          onclick={() =>
            void mutate(
              'capture',
              '/api/v1/admin/replication/capture',
              {},
              (language) => m.capture_saved({}, { locale: language }),
            )}
        >
          {m.capture_now({}, { locale: $locale })}
        </button>
        <button
          type="button"
          disabled={busy}
          onclick={() =>
            void mutate(
              'restore',
              '/api/v1/admin/replication/restore',
              {},
              (language) => m.copy_saved({}, { locale: language }),
            )}
        >
          {m.restore_to_a_new_file({}, { locale: $locale })}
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
                (language) =>
                  m.could_not_interpret_the_test_result(
                    {},
                    { locale: language },
                  ),
              )}>{m.test_s3_access({}, { locale: $locale })}</button
          >
          <button
            type="button"
            disabled={busy}
            onclick={() =>
              void mutate(
                'remote-restore',
                '/api/v1/admin/replication/remote/restore',
                {},
                (language) => m.copy_from_s3_saved({}, { locale: language }),
              )}
          >
            {m.restore_from_s3_to_a_new_file({}, { locale: $locale })}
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
                  (language) =>
                    m.copy_of_the_confirmed_restore_point_saved(
                      {},
                      { locale: language },
                    ),
                )}
              >{m.restore_the_confirmed_point_to_a_new(
                {},
                { locale: $locale },
              )}</button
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
                (language) =>
                  m.copy_of_the_selected_generation_saved(
                    {},
                    { locale: language },
                  ),
              );
            }}
          >
            <button
              type="button"
              disabled={busy}
              onclick={() => void loadRemoteGenerations()}
              >{m.list_published_generations({}, { locale: $locale })}</button
            >
            {#if generationPage}
              {#if generationPage.ids.length === 0}
                <p>
                  {m.no_published_generations_on_this_page(
                    {},
                    { locale: $locale },
                  )}
                </p>
              {:else}
                <label
                  >{m.published_generations({}, { locale: $locale })}
                  <select
                    disabled={busy}
                    value={restoreGeneration}
                    onchange={(event) => {
                      restoreGeneration = event.currentTarget.value;
                      restoreTxid = '';
                    }}
                  >
                    <option value=""
                      >{m.choose_a_generation({}, { locale: $locale })}</option
                    >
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
                  >{m.list_earlier_generations({}, { locale: $locale })}</button
                >
              {/if}
            {/if}
            <p class="hint">
              {m.leave_the_txid_blank_to_restore_the({}, { locale: $locale })}
            </p>
            <label
              >{m.s3_generation_id({}, { locale: $locale })}
              <input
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
              >{m.optional_txid({}, { locale: $locale })}
              <input
                name="txid"
                bind:value={restoreTxid}
                inputmode="numeric"
                pattern={'[1-9][0-9]{0,19}'}
                disabled={busy}
              /></label
            >
            <button disabled={busy}
              >{m.restore_the_selected_generation_to_a_new(
                {},
                { locale: $locale },
              )}</button
            >
          </form>
        {/if}
      </div>
    </section>

    <section aria-labelledby="people-title">
      <h2 id="people-title">{m.people({}, { locale: $locale })}</h2>
      {#if panel.people.length === 0}
        <p>
          {m.no_people_in_this_installation({}, { locale: $locale })}
        </p>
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
            {roleLabel(person.organizationRole, $locale)} · {stateLabel(
              person.state,
              $locale,
            )}
            {#if person.installationAdmin}
              {m.installation_administrator({}, { locale: $locale })}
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
                  (language) =>
                    m.the_account_is_active_again_previous_sessions(
                      {},
                      { locale: language },
                    ),
                )}
            >
              {m.reactivate({}, { locale: $locale })}
            </button>
          {:else if person.state === 'active'}
            <label>
              {m.ban_reason({}, { locale: $locale })}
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
                  (language) =>
                    m.the_account_was_banned_membership_invitations_remain(
                      {},
                      { locale: language },
                    ),
                )}
            >
              {m.ban({}, { locale: $locale })}
            </button>
          {/if}
        </article>
      {/each}
      {#if panel.peopleCursor}
        <button
          type="button"
          disabled={busy}
          onclick={() => void loadMore('people')}
          >{m.load_more_people({}, { locale: $locale })}</button
        >
      {/if}
    </section>

    <section aria-labelledby="projects-title">
      <h2 id="projects-title">{m.projects({}, { locale: $locale })}</h2>
      <p class="hint">
        {m.only_metadata_is_shown_here_item_content({}, { locale: $locale })}
      </p>
      {#if panel.projects.length === 0}
        <p>{m.no_projects({}, { locale: $locale })}</p>
      {/if}
      {#each panel.projects as project (project.id)}
        {@const members = project.membershipCount.toLocaleString($locale)}
        {@const items = project.issueCount.toLocaleString($locale)}
        <article class="record">
          <h3>{project.projectKey} · {project.name}</h3>
          <p>
            {m.message(
              {
                members,
                value:
                  project.membershipCount === 1
                    ? 'participant'
                    : 'participants',
              },
              { locale: $locale },
            )}
            · {m.message_2(
              { items, value: project.issueCount === 1 ? 'item' : 'items' },
              { locale: $locale },
            )}
            {#if project.archivedAt !== undefined}
              {m.archived({}, { locale: $locale })}
            {/if}
          </p>
        </article>
      {/each}
      {#if panel.projectCursor}
        <button
          type="button"
          disabled={busy}
          onclick={() => void loadMore('catalog')}
          >{m.load_more_projects({}, { locale: $locale })}</button
        >
      {/if}
    </section>

    {#if panel.apiRoutes.length > 0}
      <details>
        <summary>{m.requests_by_api_route({}, { locale: $locale })}</summary>
        <p>
          {m.totals_since_the_process_started_latency_is(
            {},
            { locale: $locale },
          )}
        </p>
        {#each panel.apiRoutes as route (route.path)}
          {@const requests = route.requests.toLocaleString($locale)}
          {@const clientErrors = route.clientErrors.toLocaleString($locale)}
          {@const serverErrors = route.serverErrors.toLocaleString($locale)}
          <article class="record">
            <h3><code>{route.path}</code></h3>
            <p>
              {m.message_3(
                {
                  requests,
                  value: route.requests === 1 ? 'request' : 'requests',
                },
                { locale: $locale },
              )} ·
              {m.xx(
                {
                  clientErrors,
                  value: route.clientErrors === 1 ? 'response' : 'responses',
                },
                { locale: $locale },
              )} ·
              {m.xx_2(
                {
                  serverErrors,
                  value: route.serverErrors === 1 ? 'response' : 'responses',
                },
                { locale: $locale },
              )}
            </p>
            <p>
              {m.latency({}, { locale: $locale })} ≤10 ms: {route.latency[0].toLocaleString(
                $locale,
              )} · &gt;10–50 ms: {route.latency[1].toLocaleString($locale)} · &gt;50–250
              ms: {route.latency[2].toLocaleString($locale)} · &gt;250–1000 ms:
              {route.latency[3].toLocaleString($locale)} · &gt;1 s: {route.latency[4].toLocaleString(
                $locale,
              )}.
            </p>
          </article>
        {/each}
      </details>
    {/if}

    <section aria-labelledby="jobs-title">
      <h2 id="jobs-title">{m.job_queue({}, { locale: $locale })}</h2>
      {#if panel.failedJobsLast24h !== undefined}
        <p>
          {m.permanent_failures_in_the_last_hours({}, { locale: $locale })}
          {panel.failedJobsLast24h.toLocaleString($locale)}.
        </p>
      {/if}
      {#if panel.scheduledJobs !== undefined}
        <p>
          {m.scheduled_for_later({}, { locale: $locale })}
          {panel.scheduledJobs.toLocaleString(
            $locale,
          )}.{#if panel.nextJobAvailableAt}
            &nbsp;{m.next_available_at({}, { locale: $locale })}
            <time datetime={panel.nextJobAvailableAt}
              >{new Date(panel.nextJobAvailableAt).toLocaleString($locale, {
                timeZone: panel.organizationTimezone,
              })}</time
            >
            ({panel.organizationTimezone}).{/if}
        </p>
      {/if}
      {#if panel.readyJobs !== undefined && panel.runningJobs !== undefined && panel.expiredJobLeases !== undefined}
        <p>
          {m.ready_to_run({}, { locale: $locale })}
          {panel.readyJobs.toLocaleString($locale)}.
          {m.running_with_a_valid_lease({}, { locale: $locale })}
          {panel.runningJobs.toLocaleString($locale)}.
          {m.expired_leases({}, { locale: $locale })}
          {panel.expiredJobLeases.toLocaleString($locale)}.
        </p>
      {/if}
      <p>
        {m.jobs_waiting_to_run_for_more_than({}, { locale: $locale })}
        {panel.overdueJobs.toLocaleString($locale)}
      </p>
    </section>

    <section aria-labelledby="mail-title">
      <h2 id="mail-title">Email</h2>
      <p>
        {m.each_installation_has_one_sender_with_no({}, { locale: $locale })}
      </p>
      <p>
        <a href="/convites">{m.open_invitations({}, { locale: $locale })}</a>
      </p>
      {#if panel.previousSenderRetries !== undefined && panel.previousSenderRetries > 0}
        {@const retries = panel.previousSenderRetries.toLocaleString($locale)}
        <p>
          {m.activity_emails_waiting_to_be_retried_with(
            { retries },
            { locale: $locale },
          )}
        </p>
      {/if}
      <p>
        {m.invitation_delivery({}, { locale: $locale })}
        {(panel.invitationDelivery.pending ?? 0).toLocaleString($locale)}
        {m.pending({}, { locale: $locale })},
        {(panel.invitationDelivery.queued ?? 0).toLocaleString($locale)}
        {m.accepted_by_the_provider({}, { locale: $locale })},
        {(panel.invitationDelivery.rejected ?? 0).toLocaleString($locale)}
        {m.rejected({}, { locale: $locale })},
        {(panel.invitationDelivery.unknown ?? 0).toLocaleString($locale)}
        {m.unconfirmed({}, { locale: $locale })},
        {(panel.invitationDelivery.unconfigured ?? 0).toLocaleString($locale)}
        {m.without_a_sender_and({}, { locale: $locale })}
        {(panel.invitationDelivery.canceled ?? 0).toLocaleString($locale)}
        {m.canceled({}, { locale: $locale })}.
      </p>
      <ActivityEmailPreferences admin />
      <form onsubmit={(event) => void saveMail(event)}>
        <label>
          {m.provider({}, { locale: $locale })}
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
            {m.use_a_domain_enabled_for_email_sending({}, { locale: $locale })}
          </p>
          <label
            >{m.cloudflare_account_id({}, { locale: $locale })}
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
            {m.use_a_verified_sendgrid_sender_and_a({}, { locale: $locale })}
          </p>
        {/if}
        <label>
          {m.api_key({}, { locale: $locale })}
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
            {m.published_template({}, { locale: $locale })}
            <input
              bind:value={template}
              autocomplete="off"
              required
              disabled={busy}
            />
          </label>
          <label>
            {m.sabia_origin({}, { locale: $locale })}
            <input
              bind:value={origin}
              autocomplete="off"
              required
              disabled={busy}
            />
          </label>
        {:else}
          <label>
            {m.sender_address({}, { locale: $locale })}
            <input
              bind:value={fromAddress}
              type="email"
              autocomplete="off"
              required
              disabled={busy}
            />
          </label>
          <label>
            {m.sender_name({}, { locale: $locale })}
            <input
              bind:value={fromName}
              autocomplete="off"
              required
              disabled={busy}
            />
          </label>
        {/if}
        <button type="submit" disabled={busy}
          >{m.save_sender({}, { locale: $locale })}</button
        >
      </form>
    </section>

    <section aria-labelledby="audit-title">
      <h2 id="audit-title">
        {m.recent_audit_activity({}, { locale: $locale })}
      </h2>
      {#if panel.audit.length === 0}
        <p>{m.no_events_yet({}, { locale: $locale })}</p>
      {/if}
      {#each panel.audit as row (row.id)}
        <article class="record">
          <h3>{row.eventKind}</h3>
          <p class="record-meta">
            {row.result} ·
            <time datetime={row.occurredAt}
              >{new Date(row.occurredAt).toLocaleString($locale)}</time
            >
          </p>
          <p>
            {m.target({}, { locale: $locale })}
            {row.targetKind}
            {row.targetId}
            {#if row.actorUserId !== undefined}
              · {m.actor({}, { locale: $locale })} {row.actorUserId}
            {/if}
          </p>
          {#if row.reason !== undefined}
            <p>{m.reason({}, { locale: $locale })} {row.reason}</p>
          {/if}
        </article>
      {/each}
      {#if panel.auditCursor}
        <button
          type="button"
          disabled={busy}
          onclick={() => void loadMore('audit')}
          >{m.load_earlier_events({}, { locale: $locale })}</button
        >
      {/if}
    </section>
  {/if}
</main>
