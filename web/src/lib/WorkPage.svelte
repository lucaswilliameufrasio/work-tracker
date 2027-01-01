<script lang="ts">
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import { flushSync, onMount, tick } from 'svelte';
  import { SvelteURLSearchParams } from 'svelte/reactivity';
  import BoardColumn from './BoardColumn.svelte';
  import ProjectLabels from './ProjectLabels.svelte';
  import ProjectFields from './ProjectFields.svelte';
  import SavedViews from './SavedViews.svelte';
  import IssueTrash from './IssueTrash.svelte';
  import IssueTypes from './IssueTypes.svelte';
  import ProjectStatuses from './ProjectStatuses.svelte';
  import CustomSearchFilter from './CustomSearchFilter.svelte';
  import SearchFacets from './SearchFacets.svelte';
  import AcrossProjectsSearch from './AcrossProjectsSearch.svelte';
  import IssueCreationDialog from './IssueCreationDialog.svelte';
  import { projectName } from './project-name.ts';
  import type { IssueCreationReceipt } from './issue-creation.ts';
  import { IssueRequestError } from './issue-transport.ts';
  import {
    WorkScreen,
    workRoute,
    type WorkData,
    type WorkState,
  } from './issue-navigation';
  import {
    IssueMoveIdentityChanged,
    moveIssue,
    type IssueMoveInput,
    type IssueMoveTarget,
  } from './issue-move.ts';
  import type { BoardCard } from './board.ts';
  import IssueAssigneeEditor from './IssueAssigneeEditor.svelte';
  import IssueComments from './IssueComments.svelte';
  import PersonAvatar from './PersonAvatar.svelte';
  import { getProjectMember } from './project-members.ts';
  import { onSessionEnded } from './session-lifecycle.ts';
  import {
    IssuePriorityIdentityChanged,
    setIssuePriority,
    type IssuePriorityInput,
    type IssuePriorityTarget,
  } from './issue-priority.ts';
  import {
    IssueDueDateIdentityChanged,
    setIssueDueDate,
    type IssueDueDateInput,
    type IssueDueDateTarget,
  } from './issue-due-date.ts';
  import {
    validateIssueSearchAssignee,
    validateIssueSearchDueDate,
    validateIssueSearchIssueType,
    validateIssueSearchStatus,
    validateIssueSearchText,
    type IssuePriority,
  } from './issues.ts';

  const route = workRoute(
    globalThis.location.pathname,
    globalThis.location.search,
  );
  type BoardWorkData = Extract<WorkData, { type: 'board' }>;
  type MoveCommand = {
    projectId: string;
    actorId: string;
    issue: IssueMoveTarget & { issue_key: string };
    idempotencyKey: string;
    input: IssueMoveInput;
  };
  type MoveState =
    | { type: 'idle' }
    | { type: 'pending'; command: MoveCommand }
    | { type: 'uncertain'; command: MoveCommand }
    | { type: 'confirmed'; issueKey: string }
    | { type: 'conflict' }
    | { type: 'error' };
  type PriorityCommand = {
    projectId: string;
    actorId: string;
    issue: IssuePriorityTarget;
    idempotencyKey: string;
    input: IssuePriorityInput;
  };
  type PriorityState =
    | { type: 'idle' }
    | { type: 'pending'; command: PriorityCommand }
    | { type: 'uncertain'; command: PriorityCommand }
    | { type: 'confirmed'; priority: IssuePriority }
    | { type: 'conflict' }
    | { type: 'error' };
  type DueDateCommand = {
    projectId: string;
    actorId: string;
    issue: IssueDueDateTarget;
    idempotencyKey: string;
    input: IssueDueDateInput;
  };
  type DueDateState =
    | { type: 'idle' }
    | { type: 'pending'; command: DueDateCommand }
    | { type: 'uncertain'; command: DueDateCommand }
    | { type: 'confirmed'; dueDate: string | null }
    | { type: 'conflict' }
    | { type: 'error' };
  type AssigneeNotice =
    | {
        type: 'confirmed';
        issueId: string;
        assigneeUserId: string | null;
      }
    | { type: 'conflict'; issueId: string };
  let view = $state<WorkState>({ type: 'idle' });
  let moveState = $state<MoveState>({ type: 'idle' });
  let priorityState = $state<PriorityState>({ type: 'idle' });
  let dueDateState = $state<DueDateState>({ type: 'idle' });
  let assigneeNotice = $state<AssigneeNotice | undefined>(undefined);
  let searchDraft = $state(route.type === 'search' ? (route.query ?? '') : '');
  let selectedSearchPriority = $state<IssuePriority | ''>(
    route.type === 'search' ? (route.priority ?? '') : '',
  );
  const initialDeadline = route.type === 'search' ? (route.dueDate ?? '') : '';
  let deadlineMode = $state(
    initialDeadline.includes('/')
      ? 'range'
      : ['missing', 'overdue'].includes(initialDeadline)
        ? initialDeadline
        : 'exact',
  );
  let selectedSearchDueDate = $state(
    /^\d/.test(initialDeadline) ? initialDeadline.split('/')[0] : '',
  );
  let deadlineEnd = $state(initialDeadline.split('/')[1] ?? '');
  let deadlineFilter = $derived(
    deadlineMode === 'range'
      ? `${selectedSearchDueDate}/${deadlineEnd}`
      : deadlineMode === 'exact'
        ? selectedSearchDueDate
        : deadlineMode,
  );
  let selectedSearchIssueType = $state(
    route.type === 'search' ? (route.issueTypeId ?? '') : '',
  );
  let selectedSearchStatus = $state(
    route.type === 'search' ? (route.statusId ?? '') : '',
  );
  let selectedSearchAssignee = $state(
    route.type === 'search' ? (route.assigneeUserId ?? '') : '',
  );
  let selectedPriority = $state<IssuePriority>('none');
  let selectedDueDate = $state('');
  let selectedPriorityIssueId = '';
  let selectedDueDateIssueId = '';
  let moveOperation = new AbortController();
  let moveGeneration = 0;
  let priorityOperation = new AbortController();
  let priorityGeneration = 0;
  let dueDateOperation = new AbortController();
  let dueDateGeneration = 0;
  let heading: HTMLElement | undefined;
  const screen = new WorkScreen(route, (state) => {
    view = state;
  });
  let creating = $state(false);
  let created = $state<IssueCreationReceipt | undefined>(undefined);
  let createdTimer: ReturnType<typeof globalThis.setTimeout> | undefined;
  let currentProjectName = $state<string | undefined>(undefined);
  // The project name is private: it shows only beside data that is shown.
  const shownProjectName = $derived(
    view.type === 'ready' ? currentProjectName : undefined,
  );
  function openCreation(event?: globalThis.Event): void {
    if (!('projectId' in route)) {
      return;
    }
    event?.preventDefault();
    created = undefined;
    creating = true;
  }
  function issueCreated(receipt: IssueCreationReceipt): void {
    creating = false;
    created = receipt;
    globalThis.clearTimeout(createdTimer);
    createdTimer = globalThis.setTimeout(() => (created = undefined), 8000);
    void refresh();
  }
  const priorities = $derived({
    none: m.no_priority({}, { locale: $locale }),
    low: m.low({}, { locale: $locale }),
    medium: m.medium({}, { locale: $locale }),
    high: m.high({}, { locale: $locale }),
    urgent: m.urgent({}, { locale: $locale }),
  });
  const roles = $derived({
    manager: m.manager_2({}, { locale: $locale }),
    member: m.member_2({}, { locale: $locale }),
    viewer: m.viewer_2({}, { locale: $locale }),
  });
  const eventLabels = $derived({
    'issue.created': m.issue_created({}, { locale: $locale }),
    'issue.title_updated': m.title_changed({}, { locale: $locale }),
    'issue.description_updated': m.description_changed({}, { locale: $locale }),
    'issue.text_updated': m.title_and_description_changed(
      {},
      { locale: $locale },
    ),
    'issue.moved': m.issue_moved({}, { locale: $locale }),
    'issue.field_updated': m.structured_field_changed({}, { locale: $locale }),
  });
  const dateFormat = $derived(
    new Intl.DateTimeFormat($locale, {
      dateStyle: 'medium',
      timeStyle: 'short',
      timeZone: 'UTC',
    }),
  );
  const date = (value: string) => `${dateFormat.format(new Date(value))} UTC`;

  const issueEditable = $derived(
    view.type === 'ready' &&
      view.data.type === 'detail' &&
      view.data.canUpdateIssueFields &&
      view.data.issue.trashed_at === undefined,
  );

  // Names for the activity lines, read once per person from the roster.
  let people = $state<Record<string, string | null>>({});
  let peopleRequested: Record<string, true> = {};
  let peopleOperation = new AbortController();
  function personName(userId: string): string {
    const name = people[userId];
    if (name === undefined) {
      return m.someone({}, { locale: $locale });
    }
    if (name === null) {
      return m.person_without_visible_profile({}, { locale: $locale });
    }
    return name;
  }
  function forgetPeople(): void {
    peopleOperation.abort();
    peopleOperation = new AbortController();
    peopleRequested = {};
    people = {};
  }
  $effect(() => {
    if (view.type !== 'ready' || view.data.type !== 'detail') {
      return;
    }
    const projectId = view.data.issue.project_id;
    const actorId = view.data.actorId;
    const signal = peopleOperation.signal;
    const requestPerson = (userId: string | null) => {
      if (userId === null || peopleRequested[userId]) {
        return;
      }
      peopleRequested[userId] = true;
      getProjectMember(projectId, userId, actorId, signal).then(
        (member) => {
          if (!signal.aborted) {
            people[userId] = member.display_name;
          }
        },
        () => {
          if (!signal.aborted) {
            people[userId] = null;
          }
        },
      );
    };
    for (const event of view.data.history.data) {
      requestPerson(event.actor_user_id);
      if (event.change?.field === 'assignee_user_id') {
        requestPerson(event.change.before);
        requestPerson(event.change.after);
      }
    }
  });

  $effect(() => {
    if (view.type === 'ready' && view.data.type === 'detail') {
      if (selectedPriorityIssueId !== view.data.issue.id) {
        selectedPriorityIssueId = view.data.issue.id;
        selectedPriority = view.data.issue.priority;
      }
      if (selectedDueDateIssueId !== view.data.issue.id) {
        selectedDueDateIssueId = view.data.issue.id;
        selectedDueDate = view.data.issue.due_date ?? '';
        dueDateState = { type: 'idle' };
      }
    }
  });

  function projectLink(cursor?: string): string {
    const query = new SvelteURLSearchParams({
      include_archived: String(
        route.type === 'projects' && route.includeArchived,
      ),
    });
    if (cursor !== undefined) {
      query.set('cursor', cursor);
    }
    return `/projects?${query}`;
  }

  function listLink(project: string, cursor?: string): string {
    return `/projects/${project}/issues${cursor === undefined ? '' : `?cursor=${cursor}`}`;
  }

  let openingProject = $state(false);
  let openProjectError = $state('');
  async function openProject(event: globalThis.MouseEvent, id: string) {
    if (
      event.button !== 0 ||
      event.ctrlKey ||
      event.metaKey ||
      event.shiftKey ||
      event.altKey
    )
      return;
    event.preventDefault();
    if (openingProject) return;
    openingProject = true;
    openProjectError = '';
    try {
      const response = await fetch(`/api/v1/projects/${id}/views`, {
        cache: 'no-store',
      });
      if (!response.ok) throw new Error();
      const catalog: {
        preferred: string | null;
        views: { id: string; filters: Record<string, string> }[];
      } = await response.json();
      const chosen = catalog.views.find(
        (view) => view.id === catalog.preferred,
      );
      if (catalog.preferred !== null && !chosen) throw new Error();
      const query = new globalThis.URLSearchParams(chosen?.filters).toString();
      globalThis.location.assign(`${listLink(id)}${query ? `?${query}` : ''}`);
    } catch {
      openProjectError = m.could_not_open_the_project_view_try(
        {},
        { locale: $locale },
      );
    } finally {
      openingProject = false;
    }
  }

  function searchLink(
    project: string,
    query: string | undefined,
    priority: IssuePriority | undefined,
    dueDate: string | undefined,
    issueTypeId: string | undefined,
    statusId: string | undefined,
    assigneeUserId: string | undefined,
    cursor?: string,
    customField?: string,
  ): string {
    const params = new SvelteURLSearchParams();
    if (customField !== undefined) params.set('custom_field', customField);
    if (query !== undefined) {
      validateIssueSearchText(query);
      params.set('q', query);
    }
    if (priority !== undefined) {
      params.set('priority', priority);
    }
    if (dueDate !== undefined) {
      validateIssueSearchDueDate(dueDate);
      params.set('due_date', dueDate);
    }
    if (issueTypeId !== undefined) {
      validateIssueSearchIssueType(issueTypeId);
      params.set('issue_type_id', issueTypeId);
    }
    if (statusId !== undefined) {
      validateIssueSearchStatus(statusId);
      params.set('status_id', statusId);
    }
    if (assigneeUserId !== undefined) {
      validateIssueSearchAssignee(assigneeUserId);
      params.set('assignee_user_id', assigneeUserId);
    }
    if (cursor !== undefined) {
      params.set('cursor', cursor);
    }
    return `/projects/${project}/issues?${params}`;
  }

  function issueCollectionPath(): string {
    if (route.type === 'issues' || route.type === 'search') {
      return `/projects/${route.projectId}/issues`;
    }
    return '/projects';
  }

  function detailLink(
    project: string,
    number: string,
    history?: string,
  ): string {
    const query = new SvelteURLSearchParams();
    const fromSearch =
      route.type === 'search'
        ? {
            query: route.query,
            priority: route.priority,
            dueDate: route.dueDate,
            issueTypeId: route.issueTypeId,
            statusId: route.statusId,
            assigneeUserId: route.assigneeUserId,
            customField: route.customField,
            cursor: route.cursor,
          }
        : route.type === 'detail' &&
            (route.fromSearchQuery !== undefined ||
              route.fromSearchPriority !== undefined ||
              route.fromSearchDueDate !== undefined ||
              route.fromSearchIssueTypeId !== undefined ||
              route.fromSearchStatusId !== undefined ||
              route.fromSearchAssigneeUserId !== undefined ||
              route.fromCustomField !== undefined)
          ? {
              query: route.fromSearchQuery,
              priority: route.fromSearchPriority,
              dueDate: route.fromSearchDueDate,
              issueTypeId: route.fromSearchIssueTypeId,
              statusId: route.fromSearchStatusId,
              assigneeUserId: route.fromSearchAssigneeUserId,
              customField: route.fromCustomField,
              cursor: route.fromSearchCursor,
            }
          : undefined;
    const from =
      route.type === 'issues'
        ? route.cursor
        : route.type === 'detail'
          ? route.from
          : undefined;
    if (fromSearch !== undefined) {
      if (fromSearch.query !== undefined) {
        query.set('from_q', fromSearch.query);
      }
      if (fromSearch.priority !== undefined) {
        query.set('from_priority', fromSearch.priority);
      }
      if (fromSearch.dueDate !== undefined) {
        query.set('from_due_date', fromSearch.dueDate);
      }
      if (fromSearch.issueTypeId !== undefined) {
        query.set('from_issue_type_id', fromSearch.issueTypeId);
      }
      if (fromSearch.statusId !== undefined) {
        query.set('from_status_id', fromSearch.statusId);
      }
      if (fromSearch.assigneeUserId !== undefined) {
        query.set('from_assignee_user_id', fromSearch.assigneeUserId);
      }
      if (fromSearch.customField !== undefined)
        query.set('from_custom_field', fromSearch.customField);
      if (fromSearch.cursor !== undefined) {
        query.set('from_cursor', fromSearch.cursor);
      }
    } else if (from !== undefined) {
      query.set('from', from);
    }
    if (history !== undefined) {
      query.set('history_cursor', history);
    }
    return `/projects/${project}/issues/${number}${query.size === 0 ? '' : `?${query}`}`;
  }

  async function refresh(preserveAssigneeNotice = false): Promise<void> {
    if (!preserveAssigneeNotice) {
      assigneeNotice = undefined;
    }
    await screen.refresh();
    await tick();
    heading?.focus();
  }

  async function sendMove(command: MoveCommand): Promise<void> {
    if (moveState.type === 'pending') {
      return;
    }
    const generation = ++moveGeneration;
    moveState = { type: 'pending', command };
    try {
      const result = await moveIssue(
        command.projectId,
        command.issue,
        command.actorId,
        command.idempotencyKey,
        command.input,
        moveOperation.signal,
      );
      moveState = { type: 'confirmed', issueKey: result.receipt.issue_key };
      await screen.refresh();
    } catch (error) {
      if (generation !== moveGeneration) {
        return;
      }
      if (error instanceof IssueMoveIdentityChanged) {
        moveState = { type: 'idle' };
        screen.suspend();
        if (document.visibilityState === 'visible') {
          void screen.start();
        }
        return;
      }
      if (error instanceof IssueRequestError) {
        if (error.status === 401) {
          moveState = { type: 'idle' };
          return;
        }
        if (error.status === 409) {
          moveState = { type: 'conflict' };
          await screen.refresh();
          return;
        }
        if (error.status >= 500) {
          moveState = { type: 'uncertain', command };
          return;
        }
        moveState = { type: 'error' };
        if (error.status === 403 || error.status === 404) {
          await screen.refresh();
        }
        return;
      }
      moveState = { type: 'uncertain', command };
    }
  }

  function moveToColumn(
    board: BoardWorkData,
    issue: BoardCard,
    targetStatusId: string,
  ): void {
    if (
      !board.canMoveIssues ||
      moveState.type === 'pending' ||
      moveState.type === 'uncertain'
    ) {
      return;
    }
    const targetColumn = board.columns.find(
      (column) => column.status.id === targetStatusId,
    );
    if (targetColumn === undefined) {
      moveState = { type: 'error' };
      return;
    }
    const firstRemaining = targetColumn.page.data.find(
      (candidate) => candidate.id !== issue.id,
    );
    if (
      targetColumn.page.total_count !== '0' &&
      firstRemaining === undefined &&
      !(
        targetColumn.page.total_count === '1' &&
        targetColumn.page.data[0]?.id === issue.id
      )
    ) {
      moveState = { type: 'conflict' };
      void screen.refresh();
      return;
    }
    const command: MoveCommand = {
      projectId: board.projectId,
      actorId: board.actorId,
      issue: {
        id: issue.id,
        issue_number: issue.issue_number,
        issue_key: issue.issue_key,
      },
      idempotencyKey: globalThis.crypto.randomUUID(),
      input: {
        expected_version: issue.version,
        target_status_id: targetStatusId,
        ...(firstRemaining === undefined
          ? {}
          : { next_issue_id: firstRemaining.id }),
      },
    };
    void sendMove(command);
  }

  function replayMove(): void {
    if (moveState.type === 'uncertain') {
      void sendMove(moveState.command);
    }
  }

  async function sendPriority(command: PriorityCommand): Promise<void> {
    if (priorityState.type === 'pending') {
      return;
    }
    const generation = ++priorityGeneration;
    priorityState = { type: 'pending', command };
    try {
      const result = await setIssuePriority(
        command.projectId,
        command.issue,
        command.actorId,
        command.idempotencyKey,
        command.input,
        priorityOperation.signal,
      );
      if (generation !== priorityGeneration) {
        return;
      }
      selectedPriority = result.receipt.priority;
      priorityState = {
        type: 'confirmed',
        priority: result.receipt.priority,
      };
      await screen.refresh();
    } catch (error) {
      if (generation !== priorityGeneration) {
        return;
      }
      if (error instanceof IssuePriorityIdentityChanged) {
        priorityState = { type: 'idle' };
        screen.suspend();
        if (document.visibilityState === 'visible') {
          void screen.start();
        }
        return;
      }
      if (error instanceof IssueRequestError) {
        if (error.status === 401) {
          priorityState = { type: 'idle' };
          return;
        }
        if (error.status === 409) {
          priorityState = { type: 'conflict' };
          await screen.refresh();
          return;
        }
        if (error.status >= 500) {
          priorityState = { type: 'uncertain', command };
          return;
        }
        priorityState = { type: 'error' };
        if (error.status === 403 || error.status === 404) {
          await screen.refresh();
        }
        return;
      }
      priorityState = { type: 'uncertain', command };
    }
  }

  function savePriority(): void {
    if (
      view.type !== 'ready' ||
      view.data.type !== 'detail' ||
      !view.data.canUpdateIssueFields ||
      view.data.issue.trashed_at !== undefined ||
      priorityState.type === 'pending' ||
      priorityState.type === 'uncertain'
    ) {
      return;
    }
    void sendPriority({
      projectId: view.data.issue.project_id,
      actorId: view.data.actorId,
      issue: {
        id: view.data.issue.id,
        issue_number: view.data.issue.issue_number,
        issue_key: view.data.issue.issue_key,
      },
      idempotencyKey: globalThis.crypto.randomUUID(),
      input: {
        expected_version: view.data.issue.version,
        priority: selectedPriority,
      },
    });
  }

  function replayPriority(): void {
    if (priorityState.type === 'uncertain') {
      void sendPriority(priorityState.command);
    }
  }

  async function sendDueDate(command: DueDateCommand): Promise<void> {
    if (dueDateState.type === 'pending') {
      return;
    }
    const generation = ++dueDateGeneration;
    dueDateState = { type: 'pending', command };
    try {
      const result = await setIssueDueDate(
        command.projectId,
        command.issue,
        command.actorId,
        command.idempotencyKey,
        command.input,
        dueDateOperation.signal,
      );
      if (generation !== dueDateGeneration) {
        return;
      }
      selectedDueDate = result.receipt.due_date ?? '';
      dueDateState = {
        type: 'confirmed',
        dueDate: result.receipt.due_date,
      };
      await screen.refresh();
    } catch (error) {
      if (generation !== dueDateGeneration) {
        return;
      }
      if (error instanceof IssueDueDateIdentityChanged) {
        selectedDueDate = '';
        selectedDueDateIssueId = '';
        dueDateState = { type: 'idle' };
        screen.suspend();
        if (document.visibilityState === 'visible') {
          void screen.start();
        }
        return;
      }
      if (error instanceof IssueRequestError) {
        if (error.status === 401) {
          selectedDueDate = '';
          selectedDueDateIssueId = '';
          dueDateState = { type: 'idle' };
          return;
        }
        if (error.status === 409) {
          dueDateState = { type: 'conflict' };
          await screen.refresh();
          return;
        }
        if (error.status >= 500) {
          dueDateState = { type: 'uncertain', command };
          return;
        }
        dueDateState = { type: 'error' };
        if (error.status === 403 || error.status === 404) {
          await screen.refresh();
          if (view.type === 'ready' && view.data.type === 'detail') {
            selectedDueDate = view.data.issue.due_date ?? '';
          } else {
            selectedDueDate = '';
          }
        }
        return;
      }
      dueDateState = { type: 'uncertain', command };
    }
  }

  function saveDueDate(value: string | null = selectedDueDate || null): void {
    if (
      view.type !== 'ready' ||
      view.data.type !== 'detail' ||
      !view.data.canUpdateIssueFields ||
      view.data.issue.trashed_at !== undefined ||
      dueDateState.type === 'pending' ||
      dueDateState.type === 'uncertain'
    ) {
      return;
    }
    void sendDueDate({
      projectId: view.data.issue.project_id,
      actorId: view.data.actorId,
      issue: {
        id: view.data.issue.id,
        issue_number: view.data.issue.issue_number,
        issue_key: view.data.issue.issue_key,
      },
      idempotencyKey: globalThis.crypto.randomUUID(),
      input: {
        expected_version: view.data.issue.version,
        due_date: value,
      },
    });
  }

  function replayDueDate(): void {
    if (dueDateState.type === 'uncertain') {
      void sendDueDate(dueDateState.command);
    }
  }

  $effect(() => {
    if (!('projectId' in route) || view.type !== 'ready') {
      return;
    }
    const controller = new AbortController();
    projectName(route.projectId, controller.signal)
      .then((name) => (currentProjectName = name))
      .catch(() => undefined);
    return () => controller.abort();
  });

  onMount(() => {
    const claimCreation = (event: globalThis.Event) => {
      if ('projectId' in route && view.type === 'ready') {
        openCreation(event);
      }
    };
    globalThis.addEventListener('puxiri:create-issue', claimCreation);
    return () => {
      globalThis.removeEventListener('puxiri:create-issue', claimCreation);
      globalThis.clearTimeout(createdTimer);
    };
  });

  onMount(() => {
    let stream: globalThis.EventSource | undefined;
    let pending = false;
    let updating = false;
    async function updateBoard() {
      if (updating) return;
      updating = true;
      try {
        while (
          pending &&
          document.visibilityState === 'visible' &&
          screen.state.type === 'ready' &&
          moveState.type !== 'pending'
        ) {
          pending = false;
          await screen.refresh(true);
        }
      } finally {
        updating = false;
        if (
          screen.state.type === 'signed-out' ||
          screen.state.type === 'unavailable'
        )
          disconnect();
      }
    }
    function subscribe() {
      if (
        stream ||
        (route.type !== 'board' && route.type !== 'column') ||
        !globalThis.EventSource
      )
        return;
      stream = new globalThis.EventSource(
        `/api/v1/projects/${route.projectId}/board/events`,
      );
      stream.addEventListener('board', () => {
        pending = true;
        void updateBoard();
      });
    }
    function disconnect() {
      stream?.close();
      stream = undefined;
      pending = false;
    }
    const boardTimer =
      route.type === 'board' || route.type === 'column'
        ? globalThis.setInterval(() => {
            if (
              document.visibilityState === 'visible' &&
              screen.state.type === 'ready' &&
              moveState.type !== 'pending'
            ) {
              pending = true;
              void updateBoard();
            }
          }, 30_000)
        : undefined;
    const unsubscribeSession = onSessionEnded(() => {
      disconnect();
      forgetPeople();
      assigneeNotice = undefined;
      moveGeneration += 1;
      moveOperation.abort();
      moveOperation = new AbortController();
      moveState = { type: 'idle' };
      priorityGeneration += 1;
      priorityOperation.abort();
      priorityOperation = new AbortController();
      priorityState = { type: 'idle' };
      dueDateGeneration += 1;
      dueDateOperation.abort();
      dueDateOperation = new AbortController();
      dueDateState = { type: 'idle' };
      selectedDueDate = '';
      selectedDueDateIssueId = '';
      flushSync(() => screen.sessionEnded());
    });
    const conceal = () => {
      disconnect();
      assigneeNotice = undefined;
      moveOperation.abort();
      moveOperation = new AbortController();
      priorityOperation.abort();
      priorityOperation = new AbortController();
      dueDateOperation.abort();
      dueDateOperation = new AbortController();
      flushSync(() => screen.suspend());
    };
    const restore = () => {
      if (document.visibilityState === 'visible') {
        subscribe();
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
    globalThis.addEventListener('pagehide', conceal);
    globalThis.addEventListener('blur', conceal);
    globalThis.addEventListener('focus', restore);
    globalThis.addEventListener('pageshow', pageShow);
    document.addEventListener('visibilitychange', visibility);
    if (document.visibilityState === 'visible') {
      subscribe();
      void screen.start();
    } else {
      screen.suspend();
    }
    return () => {
      globalThis.clearInterval(boardTimer);
      disconnect();
      globalThis.removeEventListener('pagehide', conceal);
      globalThis.removeEventListener('blur', conceal);
      globalThis.removeEventListener('focus', restore);
      globalThis.removeEventListener('pageshow', pageShow);
      document.removeEventListener('visibilitychange', visibility);
      unsubscribeSession();
      moveGeneration += 1;
      moveOperation.abort();
      priorityGeneration += 1;
      priorityOperation.abort();
      screen.dispose();
    };
  });
</script>

<main class="work" class:detail={route.type === 'detail'}>
  <header class="work-header">
    <h1
      id="work-title"
      class:detail-context={route.type === 'detail'}
      tabindex="-1"
      bind:this={heading}
    >
      {#if 'projectId' in route && shownProjectName !== undefined}<span
          class="crumb">{shownProjectName}</span
        >{#if route.type === 'detail' && view.type === 'ready' && view.data.type === 'detail'}<span
            class="crumb-sep"
            aria-hidden="true">›</span
          ><span class="crumb-current">{view.data.issue.issue_key}</span
          >{:else if route.type === 'search'}<span
            class="crumb-sep"
            aria-hidden="true">›</span
          ><span class="crumb-current"
            >{m.issue_search({}, { locale: $locale })}</span
          >{/if}
      {:else}
        {route.type === 'board' || route.type === 'column'
          ? m.project_board({}, { locale: $locale })
          : route.type === 'projects'
            ? m.my_projects({}, { locale: $locale })
            : route.type === 'detail'
              ? m.issue_details({}, { locale: $locale })
              : route.type === 'search'
                ? m.issue_search({}, { locale: $locale })
                : m.project_issues({}, { locale: $locale })}
      {/if}
    </h1>
    {#if 'projectId' in route && route.type !== 'detail'}<nav
        class="view-tabs"
        aria-label={m.project_views({}, { locale: $locale })}
      >
        <a
          href={`/projects/${route.projectId}/board`}
          aria-current={route.type === 'board' || route.type === 'column'
            ? 'page'
            : undefined}>{m.tab_board({}, { locale: $locale })}</a
        >
        <a
          href={listLink(route.projectId)}
          aria-current={route.type === 'issues' || route.type === 'search'
            ? 'page'
            : undefined}>{m.tab_list({}, { locale: $locale })}</a
        >
      </nav>{/if}
    <nav
      class="work-links"
      aria-label={m.work_navigation({}, { locale: $locale })}
    >
      {#if route.type === 'detail'}<a
          href={route.fromSearchQuery === undefined &&
          route.fromSearchPriority === undefined &&
          route.fromSearchDueDate === undefined &&
          route.fromSearchIssueTypeId === undefined &&
          route.fromSearchStatusId === undefined &&
          route.fromSearchAssigneeUserId === undefined &&
          route.fromCustomField === undefined
            ? listLink(route.projectId, route.from)
            : searchLink(
                route.projectId,
                route.fromSearchQuery,
                route.fromSearchPriority,
                route.fromSearchDueDate,
                route.fromSearchIssueTypeId,
                route.fromSearchStatusId,
                route.fromSearchAssigneeUserId,
                route.fromSearchCursor,
                route.fromCustomField,
              )}
          >{route.fromSearchQuery === undefined &&
          route.fromSearchPriority === undefined &&
          route.fromSearchDueDate === undefined &&
          route.fromSearchIssueTypeId === undefined &&
          route.fromSearchStatusId === undefined &&
          route.fromSearchAssigneeUserId === undefined &&
          route.fromCustomField === undefined
            ? m.back_to_the_issue_list({}, { locale: $locale })
            : m.back_to_search_results({}, { locale: $locale })}</a
        ><a href={`/projects/${route.projectId}/board`}
          >{m.view_board({}, { locale: $locale })}</a
        >{/if}
      {#if view.type === 'ready'}<button
          type="button"
          class="header-refresh"
          title={m.refresh_results({}, { locale: $locale })}
          onclick={() => void refresh()}
          ><svg viewBox="0 0 16 16" aria-hidden="true"
            ><path d="M13 3v3.5H9.5" /><path
              d="M12.7 6.5A5 5 0 1 0 13 9"
            /></svg
          ><span class="visually-hidden"
            >{m.refresh_results({}, { locale: $locale })}</span
          ></button
        >{/if}
      {#if view.type === 'ready' && view.data.type === 'board'}
        {@const board = view.data}
        <details class="project-config">
          <summary title={m.configure_project({}, { locale: $locale })}
            ><svg viewBox="0 0 16 16" aria-hidden="true"
              ><path d="M2 4.5h7M12 4.5h2M2 11.5h2M7 11.5h7" /><circle
                cx="10.5"
                cy="4.5"
                r="1.5"
              /><circle cx="5.5" cy="11.5" r="1.5" /></svg
            ><span class="config-label"
              >{m.configure_project({}, { locale: $locale })}</span
            ></summary
          >
          <div class="project-config-panel">
            {#key board.projectId}<IssueTypes project={board.projectId} />{/key}
            {#key board.projectId}<ProjectStatuses
                project={board.projectId}
              />{/key}
            {#key board.projectId}<ProjectFields
                project={board.projectId}
              />{/key}
            {#key board.projectId}<ProjectLabels
                project={board.projectId}
                filter={board.labelId}
              />{/key}
          </div>
        </details>
      {/if}
      {#if route.type === 'projects'}
        <a class="action-primary" href="/projects/new"
          >{m.create_project({}, { locale: $locale })}</a
        >
      {/if}
      {#if 'projectId' in route}
        <a
          class="action-primary"
          href={`/projects/${route.projectId}/issues/new`}
          onclick={openCreation}
          aria-keyshortcuts="c">{m.create_issue({}, { locale: $locale })}</a
        >
      {/if}
    </nav>
  </header>
  {#if creating && 'projectId' in route}<IssueCreationDialog
      project={route.projectId}
      projectName={shownProjectName}
      onClose={() => (creating = false)}
      onCreated={issueCreated}
    />{/if}
  {#if created !== undefined}<div class="toast" role="status">
      <span
        >{m.issue_created_toast(
          { issueKey: created.issue_key },
          { locale: $locale },
        )}</span
      ><a
        href={`/projects/${created.project_id}/issues/${created.issue_number}`}
        >{m.open_issue({}, { locale: $locale })}</a
      ><button
        type="button"
        aria-label={m.close({}, { locale: $locale })}
        onclick={() => (created = undefined)}>×</button
      >
    </div>{/if}
  {#if view.type === 'idle' || view.type === 'loading'}
    <p role="status">
      {m.checking_access_and_loading_data({}, { locale: $locale })}
    </p>
  {:else if view.type === 'suspended'}
    <p role="status">
      {m.data_is_hidden_until_access_is_checked({}, { locale: $locale })}
    </p>
    <button onclick={() => void refresh()}
      >{m.check_again_2({}, { locale: $locale })}</button
    >
  {:else if view.type === 'signed-out'}
    <h2>{m.session_ended_or_expired({}, { locale: $locale })}</h2>
    <p role="status">
      {m.private_data_is_hidden_a_new_session({}, { locale: $locale })}
    </p>
  {:else if view.type === 'unavailable'}
    <h2>{m.content_unavailable({}, { locale: $locale })}</h2>
    <p role="status">
      {m.this_address_is_unavailable_with_your_current({}, { locale: $locale })}
    </p>
    <button onclick={() => void refresh()}
      >{m.check_access_again({}, { locale: $locale })}</button
    >
  {:else if view.type === 'read-error'}
    <h2>{m.could_not_load_data({}, { locale: $locale })}</h2>
    <p role="status">
      {m.previous_data_was_cleared_check_your_connection(
        {},
        { locale: $locale },
      )}
    </p>
    <button onclick={() => void refresh()}
      >{m.try_again({}, { locale: $locale })}</button
    >
  {:else if view.type === 'ready'}
    {@const data = view.data}
    <div data-private-work>
      <div class="board-tools">
        {#if data.type === 'issues' || data.type === 'search'}
          {#key data.projectId}<IssueTrash project={data.projectId} />{/key}
          {#key data.projectId}<SavedViews project={data.projectId} />{/key}
        {/if}
      </div>
      {#if data.type === 'projects'}
        <div class="projects-tools">
          <AcrossProjectsSearch />
          <a
            class="archive-toggle"
            href={route.type === 'projects' && route.includeArchived
              ? '/projects'
              : '/projects?include_archived=true'}
            >{route.type === 'projects' && route.includeArchived
              ? m.hide_archived_projects({}, { locale: $locale })
              : m.include_archived_projects({}, { locale: $locale })}</a
          >
        </div>
        {#if data.page.data.length === 0}<p role="status">
            {m.no_accessible_projects_on_this_page({}, { locale: $locale })}
          </p>{/if}
        <ul
          class="work-index"
          aria-label={m.accessible_projects({}, { locale: $locale })}
        >
          {#each data.page.data as project (project.id)}
            <li data-project-id={project.id}>
              <a
                href={listLink(project.id)}
                onclick={(event) => openProject(event, project.id)}
                ><span class="key">{project.project_key}</span><strong
                  >{project.name}</strong
                ></a
              >
              <p class="hint">
                {roles[project.role]}{project.archived_at === undefined
                  ? ''
                  : m.archived_read_only({}, { locale: $locale })}
              </p>
              {#if project.role !== 'viewer' && project.archived_at === undefined}<a
                  href={`/projects/${project.id}/issues/new`}
                  >{m.create_issue({}, { locale: $locale })}</a
                >{/if}
            </li>
          {/each}
        </ul>
        {#if openProjectError}<p role="alert">{openProjectError}</p>{/if}
        {#if data.page.has_more}<a
            class="next-page"
            href={projectLink(data.page.next_cursor)}
            >{m.next_page_of_projects({}, { locale: $locale })}</a
          >{/if}
      {:else if data.type === 'issues' || data.type === 'search'}
        <form class="search-form" method="get" action={issueCollectionPath()}>
          {#key `${data.projectId}/${data.type === 'search' ? (data.customField ?? '') : ''}`}<CustomSearchFilter
              project={data.projectId}
              filter={data.type === 'search' ? data.customField : undefined}
            />{/key}
          <div class="filter filter-search">
            <label for="issue-search"
              >{m.search_by_title_description_or_exact_key(
                {},
                { locale: $locale },
              )}</label
            >
            <div>
              <input
                id="issue-search"
                type="search"
                name={searchDraft === '' ? undefined : 'q'}
                maxlength="256"
                bind:value={searchDraft}
                placeholder={m.e_g_deadline_review_or_dev(
                  {},
                  { locale: $locale },
                )}
              />
              <button type="submit">{m.search({}, { locale: $locale })}</button>
            </div>
          </div>
          <div class="filter">
            <label for="issue-search-priority"
              >{m.filter_by_priority({}, { locale: $locale })}</label
            >
            <select
              id="issue-search-priority"
              name={selectedSearchPriority === '' ? undefined : 'priority'}
              bind:value={selectedSearchPriority}
            >
              <option value=""
                >{m.all_priorities({}, { locale: $locale })}</option
              >
              <option value="none"
                >{m.no_priority({}, { locale: $locale })}</option
              >
              <option value="low">{m.low({}, { locale: $locale })}</option>
              <option value="medium">{m.medium({}, { locale: $locale })}</option
              >
              <option value="high">{m.high({}, { locale: $locale })}</option>
              <option value="urgent">{m.urgent({}, { locale: $locale })}</option
              >
            </select>
          </div>
          <div class="filter">
            <label for="deadline-mode"
              >{m.due_date_criteria({}, { locale: $locale })}</label
            >
            <select id="deadline-mode" bind:value={deadlineMode}>
              <option value="exact"
                >{m.exact_date({}, { locale: $locale })}</option
              >
              <option value="range"
                >{m.date_range({}, { locale: $locale })}</option
              >
              <option value="overdue"
                >{m.overdue_only({}, { locale: $locale })}</option
              >
              <option value="missing"
                >{m.no_due_date({}, { locale: $locale })}</option
              >
            </select>
          </div>
          <input
            type="hidden"
            name={deadlineFilter ? 'due_date' : undefined}
            value={deadlineFilter}
          />
          {#if deadlineMode === 'exact' || deadlineMode === 'range'}
            <div class="filter">
              <label for="issue-search-due-date"
                >{deadlineMode === 'range'
                  ? m.start_date({}, { locale: $locale })
                  : m.filter_by_exact_due_date({}, { locale: $locale })}</label
              >
              <input
                id="issue-search-due-date"
                type="date"
                required={deadlineMode === 'range'}
                bind:value={selectedSearchDueDate}
              />
            </div>
          {/if}
          {#if deadlineMode === 'range'}
            <label
              >{m.end_date({}, { locale: $locale })}
              <input
                type="date"
                min={selectedSearchDueDate}
                required
                bind:value={deadlineEnd}
              /></label
            >
          {/if}
          <div class="filter">
            <label for="issue-search-type"
              >{m.filter_by_type({}, { locale: $locale })}</label
            >
            <select
              id="issue-search-type"
              name={selectedSearchIssueType === ''
                ? undefined
                : 'issue_type_id'}
              bind:value={selectedSearchIssueType}
            >
              <option value="">{m.all_types({}, { locale: $locale })}</option>
              {#each data.issueTypes as issueType (issueType.id)}
                <option value={issueType.id}>
                  {issueType.archived_at === undefined
                    ? issueType.name
                    : m.archived_4(
                        { name: issueType.name },
                        { locale: $locale },
                      )}
                </option>
              {/each}
            </select>
          </div>
          {#if data.issueTypesIncomplete}<p class="hint">
              {m.the_dropdown_shows_the_first_active_types(
                {},
                { locale: $locale },
              )}
            </p>{/if}
          <div class="filter">
            <label for="issue-search-status"
              >{m.filter_by_status({}, { locale: $locale })}</label
            >
            <select
              id="issue-search-status"
              name={selectedSearchStatus === '' ? undefined : 'status_id'}
              bind:value={selectedSearchStatus}
            >
              <option value="">{m.all_statuses({}, { locale: $locale })}</option
              >
              {#each data.statuses as status (status.id)}
                <option value={status.id}>
                  {status.archived_at === undefined
                    ? status.name
                    : m.archived_4({ name: status.name }, { locale: $locale })}
                </option>
              {/each}
            </select>
          </div>
          {#if data.statusesIncomplete}<p class="hint">
              {m.the_dropdown_shows_the_first_active_statuses(
                {},
                { locale: $locale },
              )}
            </p>{/if}
          <div class="filter">
            <label for="issue-search-assignee"
              >{m.filter_by_assignee({}, { locale: $locale })}</label
            >
            <select
              id="issue-search-assignee"
              name={selectedSearchAssignee === ''
                ? undefined
                : 'assignee_user_id'}
              bind:value={selectedSearchAssignee}
            >
              <option value=""
                >{m.all_assignees({}, { locale: $locale })}</option
              >
              <option value="unassigned"
                >{m.unassigned_2({}, { locale: $locale })}</option
              >
              {#each data.assignees as assignee (assignee.user_id)}
                <option value={assignee.user_id}>
                  {assignee.eligible
                    ? assignee.display_name
                    : m.ineligible(
                        { display_name: assignee.display_name },
                        { locale: $locale },
                      )}
                </option>
              {/each}
            </select>
          </div>
          {#if data.assigneesIncomplete}<p class="hint">
              {m.the_dropdown_shows_eligible_assignees_among_the(
                {},
                { locale: $locale },
              )}
            </p>{/if}
          {#if data.type === 'search'}<a href={listLink(data.projectId)}
              >{m.clear_search_and_filters({}, { locale: $locale })}</a
            >{/if}
        </form>
        {#if data.type === 'search'}{#key data}<SearchFacets
              project={data.projectId}
              {priorities}
            />{/key}{/if}
        {#if data.page.data.length === 0}
          <p role="status">
            {data.type === 'search'
              ? m.no_issues_match_these_criteria_adjust_your(
                  {},
                  { locale: $locale },
                )
              : m.no_issues_outside_the_trash_on_this({}, { locale: $locale })}
          </p>
        {/if}
        <ul
          class="work-index"
          aria-label={m.project_issues({}, { locale: $locale })}
        >
          {#each data.page.data as issue (issue.id)}
            <li data-issue-id={issue.id}>
              <a href={detailLink(issue.project_id, issue.issue_number)}
                ><span class="key">{issue.issue_key}</span><strong
                  >{issue.title}</strong
                ></a
              >
              <p class="row-meta">
                {#if issue.priority !== 'none'}<span
                    class="chip"
                    data-priority={issue.priority}
                    >{priorities[issue.priority]}</span
                  >{/if}
                {#if issue.due_date !== undefined}<span
                    class="chip"
                    class:overdue={issue.is_overdue}
                    >{m.due_date({}, { locale: $locale })}
                    {issue.due_date}{issue.is_overdue
                      ? m.overdue({}, { locale: $locale })
                      : ''}</span
                  >{/if}
              </p>
            </li>
          {/each}
        </ul>
        {#if data.page.has_more}
          {#if data.type === 'search'}<a
              class="next-page"
              href={searchLink(
                data.projectId,
                data.query,
                data.priority,
                data.dueDate,
                data.issueTypeId,
                data.statusId,
                data.assigneeUserId,
                data.page.next_cursor,
                data.customField,
              )}>{m.next_page_of_results({}, { locale: $locale })}</a
            >{:else if route.type === 'issues'}<a
              class="next-page"
              href={listLink(route.projectId, data.page.next_cursor)}
              >{m.next_page_of_issues({}, { locale: $locale })}</a
            >{/if}
        {/if}
      {:else if data.type === 'board'}
        {@const statuses = data.columns.map((column) => column.status)}
        {#if moveState.type === 'pending'}<p role="status">
            {m.saving_move({}, { locale: $locale })}
          </p>{/if}
        {#if moveState.type === 'uncertain'}<div role="alert">
            <p>
              {m.could_not_confirm_the_move_do_not({}, { locale: $locale })}
            </p>
            <button onclick={replayMove}
              >{m.retry_the_same_command_with_the_same(
                {},
                { locale: $locale },
              )}</button
            >
          </div>{/if}
        {#if moveState.type === 'conflict'}<p role="alert">
            {m.the_board_changed_the_data_has_been({}, { locale: $locale })}
          </p>{/if}
        {#if moveState.type === 'error'}<p role="alert">
            {m.the_move_was_not_applied_check_your({}, { locale: $locale })}
          </p>{/if}
        {#if moveState.type === 'confirmed'}<p role="status">
            {m.move_confirmed_for(
              { issueKey: moveState.issueKey },
              { locale: $locale },
            )}
          </p>{/if}
        {#if data.columns.length === 0}<p role="status">
            {m.no_visible_columns_on_this_board_page({}, { locale: $locale })}
          </p>{/if}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (The named board region must be keyboard-scrollable on narrow screens.) -->
        <div
          class="board-grid"
          role="region"
          aria-labelledby="work-title"
          tabindex="0"
        >
          {#each data.columns as column (column.status.id)}<BoardColumn
              status={column.status}
              page={column.page}
              labelId={data.labelId}
              canMove={data.canMoveIssues}
              moveStatuses={statuses}
              moveBusy={moveState.type === 'pending' ||
                moveState.type === 'uncertain'}
              onMove={(issue, statusId) => moveToColumn(data, issue, statusId)}
            />{/each}
        </div>
        {#if data.nextStatusCursor !== undefined && route.type === 'board'}<a
            class="next-page"
            href={`/projects/${route.projectId}/board?status_cursor=${data.nextStatusCursor}${data.labelId ? `&label_id=${data.labelId}` : ''}`}
            >{m.next_page_of_columns({}, { locale: $locale })}</a
          >{/if}
      {:else if data.type === 'column'}
        <p class="hint">
          {m.showing_one_column_the_count_includes_cards(
            {},
            { locale: $locale },
          )}
        </p>
        <BoardColumn
          status={data.status}
          page={data.page}
          labelId={data.labelId}
        />
      {:else}
        {@const issue = data.issue}
        <article class="issue-layout" data-issue-detail={issue.id}>
          <div class="issue-main">
            <header class="issue-heading">
              <p class="key" translate="no">{issue.issue_key}</p>
              <h2 class="issue-title">{issue.title}</h2>
            </header>
            {#if issue.trashed_at !== undefined}<p role="status">
                {m.in_the_trash_this_issue_remains_readable(
                  {},
                  { locale: $locale },
                )}
              </p>{/if}
            <section
              class="issue-description"
              aria-labelledby="description-title"
            >
              <h3 id="description-title" class="visually-hidden">
                {m.description({}, { locale: $locale })}
              </h3>
              <pre>{issue.description ??
                  m.no_description({}, { locale: $locale })}</pre>
            </section>
            <IssueComments
              projectId={issue.project_id}
              issueNumber={issue.issue_number}
            />
            <section class="activity" aria-labelledby="history-title">
              <h3 id="history-title">
                {m.activity({}, { locale: $locale })}
              </h3>
              {#if data.history.data.length === 0}<p role="status" class="hint">
                  {m.no_events_on_this_page({}, { locale: $locale })}
                </p>{/if}
              <ul
                class="journal"
                aria-label={m.issue_history({}, { locale: $locale })}
              >
                {#each data.history.data as event (event.id)}<li>
                    <PersonAvatar
                      userId={event.actor_user_id}
                      name={personName(event.actor_user_id)}
                    /><span class="journal-text"
                      ><strong>{personName(event.actor_user_id)}</strong>
                      <span>{eventLabels[event.event_kind]}</span>
                      {#if event.change !== undefined}<span
                          class="journal-change"
                        >
                          {#if event.change.field === 'priority'}{m.priority_2(
                              {},
                              { locale: $locale },
                            )}
                            {priorities[event.change.before]} →
                            {priorities[event.change.after]}
                          {:else if event.change.field === 'due_date'}
                            {m.due_date_2({}, { locale: $locale })}
                            {event.change.before ??
                              m.no_due_date({}, { locale: $locale })} →
                            {event.change.after ??
                              m.no_due_date({}, { locale: $locale })}
                          {:else}
                            {m.assignee_2({}, { locale: $locale })}
                            {event.change.before === null
                              ? m.unassigned_2({}, { locale: $locale })
                              : personName(event.change.before)} →
                            {event.change.after === null
                              ? m.unassigned_2({}, { locale: $locale })
                              : personName(event.change.after)}
                          {/if}
                        </span>{/if}</span
                    ><time datetime={event.occurred_at}
                      >{date(event.occurred_at)}</time
                    >
                  </li>{/each}
              </ul>
              {#if data.history.has_more}<a
                  class="next-page"
                  href={detailLink(
                    issue.project_id,
                    issue.issue_number,
                    data.history.next_cursor,
                  )}>{m.next_page_of_history({}, { locale: $locale })}</a
                >{/if}
            </section>
          </div>
          <aside
            class="issue-side"
            aria-label={m.issue_details({}, { locale: $locale })}
          >
            <div class="props">
              <div class="prop">
                <span class="prop-label">Status</span>
                <span class="prop-value"
                  ><span
                    class="status-pin"
                    data-category={data.status.category}
                    aria-hidden="true"
                  ></span>{data.status.name}</span
                >
              </div>
              <div class="prop">
                {#if issueEditable}<label
                    class="prop-label"
                    for="issue-priority"
                    >{m.priority({}, { locale: $locale })}</label
                  >
                  <select
                    id="issue-priority"
                    class="prop-control"
                    bind:value={selectedPriority}
                    onchange={() => savePriority()}
                    disabled={priorityState.type === 'pending' ||
                      priorityState.type === 'uncertain'}
                  >
                    <option value="none"
                      >{m.no_priority({}, { locale: $locale })}</option
                    >
                    <option value="low">{m.low({}, { locale: $locale })}</option
                    >
                    <option value="medium"
                      >{m.medium({}, { locale: $locale })}</option
                    >
                    <option value="high"
                      >{m.high({}, { locale: $locale })}</option
                    >
                    <option value="urgent"
                      >{m.urgent({}, { locale: $locale })}</option
                    >
                  </select>
                {:else}<span class="prop-label"
                    >{m.priority({}, { locale: $locale })}</span
                  ><span class="prop-value">{priorities[issue.priority]}</span
                  >{/if}
              </div>
              <IssueAssigneeEditor
                projectId={issue.project_id}
                actorId={data.actorId}
                {issue}
                canEdit={data.canUpdateIssueFields}
                onRefresh={async () => {
                  await refresh(true);
                }}
                onNotice={(notice) => {
                  assigneeNotice = notice;
                }}
              />
              <div class="prop">
                <span class="prop-label"
                  >{m.due_date({}, { locale: $locale })}</span
                >
                {#if issueEditable}<span class="prop-control due-control">
                    <label class="visually-hidden" for="issue-due-date"
                      >{m.due_date_calendar_date(
                        {},
                        { locale: $locale },
                      )}</label
                    >
                    <input
                      id="issue-due-date"
                      type="date"
                      bind:value={selectedDueDate}
                      onchange={() => saveDueDate()}
                      disabled={dueDateState.type === 'pending' ||
                        dueDateState.type === 'uncertain'}
                    />
                    {#if issue.due_date !== undefined}<button
                        type="button"
                        class="icon-button"
                        disabled={dueDateState.type === 'pending' ||
                          dueDateState.type === 'uncertain'}
                        onclick={() => saveDueDate(null)}
                        ><svg
                          viewBox="0 0 16 16"
                          width="14"
                          height="14"
                          aria-hidden="true"
                          ><path
                            d="M4 4l8 8M12 4l-8 8"
                            stroke="currentColor"
                            stroke-width="1.5"
                            stroke-linecap="round"
                          /></svg
                        ><span class="visually-hidden"
                          >{m.clear_due_date({}, { locale: $locale })}</span
                        ></button
                      >{/if}
                  </span>
                {:else}<span class="prop-value"
                    >{issue.due_date ??
                      m.no_due_date({}, { locale: $locale })}</span
                  >{/if}
              </div>
              {#if issue.due_date !== undefined && issue.is_overdue}<p
                  class="prop-note overdue"
                >
                  {issue.due_date}{m.overdue({}, { locale: $locale })}
                </p>{/if}
              <div class="prop">
                <span class="prop-label">{m.type({}, { locale: $locale })}</span
                >
                <span class="prop-value">{data.issueType.name}</span>
              </div>
              <div class="prop">
                <span class="prop-label"
                  >{m.updated({}, { locale: $locale })}</span
                >
                <span class="prop-value muted"
                  ><time datetime={issue.updated_at}
                    >{date(issue.updated_at)}</time
                  ></span
                >
              </div>
            </div>
            <div class="prop-feedback">
              {#if assigneeNotice?.issueId === issue.id}
                {#if assigneeNotice.type === 'confirmed'}<p role="status">
                    {assigneeNotice.assigneeUserId === null
                      ? m.assignee_removed({}, { locale: $locale })
                      : m.assignee_updated({}, { locale: $locale })}
                  </p>
                {:else}<p role="alert">
                    {m.the_issue_changed_the_data_has_been(
                      {},
                      { locale: $locale },
                    )}
                  </p>{/if}
              {/if}
              {#if priorityState.type === 'pending'}<p role="status">
                  {m.saving_priority({}, { locale: $locale })}
                </p>{/if}
              {#if priorityState.type === 'uncertain'}<div role="alert">
                  <p>
                    {m.could_not_confirm_the_change_do_not(
                      {},
                      { locale: $locale },
                    )}
                  </p>
                  <button onclick={replayPriority}
                    >{m.retry_the_same_command_with_the_same(
                      {},
                      { locale: $locale },
                    )}</button
                  >
                </div>{/if}
              {#if priorityState.type === 'conflict'}<p role="alert">
                  {m.the_issue_changed_the_data_has_been_2(
                    {},
                    { locale: $locale },
                  )}
                </p>{/if}
              {#if priorityState.type === 'error'}<p role="alert">
                  {m.the_priority_was_not_changed_check_your(
                    {},
                    { locale: $locale },
                  )}
                </p>{/if}
              {#if priorityState.type === 'confirmed'}<p role="status">
                  {m.priority_changed_to(
                    { value: priorities[priorityState.priority] },
                    { locale: $locale },
                  )}
                </p>{/if}
              {#if dueDateState.type === 'pending'}<p role="status">
                  {m.saving_due_date({}, { locale: $locale })}
                </p>{/if}
              {#if dueDateState.type === 'uncertain'}<div role="alert">
                  <p>
                    {m.could_not_confirm_the_due_date_do(
                      {},
                      { locale: $locale },
                    )}
                  </p>
                  <button onclick={replayDueDate}
                    >{m.retry_the_same_command_with_the_same(
                      {},
                      { locale: $locale },
                    )}</button
                  >
                </div>{/if}
              {#if dueDateState.type === 'conflict'}<p role="alert">
                  {m.the_issue_changed_the_data_has_been_3(
                    {},
                    { locale: $locale },
                  )}
                </p>{/if}
              {#if dueDateState.type === 'error'}<p role="alert">
                  {m.the_due_date_was_not_changed_check(
                    {},
                    { locale: $locale },
                  )}
                </p>{/if}
              {#if dueDateState.type === 'confirmed'}<p role="status">
                  {dueDateState.dueDate === null
                    ? m.due_date_cleared({}, { locale: $locale })
                    : m.due_date_set_to(
                        { dueDate: dueDateState.dueDate },
                        { locale: $locale },
                      )}
                </p>{/if}
            </div>
            <div class="issue-tools">
              {#key issue.id}<IssueTrash
                  project={issue.project_id}
                  issue={issue.issue_number}
                  version={issue.version}
                  trashed={issue.trashed_at !== undefined}
                />{/key}
              {#key issue.id}<ProjectFields
                  project={issue.project_id}
                  issue={issue.issue_number}
                />{/key}
              {#key issue.id}<ProjectLabels
                  project={issue.project_id}
                  issue={issue.issue_number}
                />{/key}
              {#if issue.trashed_at === undefined}<a
                  href={`/projects/${issue.project_id}/issues/${issue.issue_number}/edit`}
                  >{m.edit_text({}, { locale: $locale })}</a
                >{/if}
            </div>
          </aside>
        </article>
      {/if}
    </div>
  {/if}
</main>

<style>
  .work {
    max-width: none;
    margin: 0;
    padding-top: 0;
  }

  /* The issue page reads in a centred column under the full-width header. */
  .work.detail > :not(.work-header) {
    max-width: 68rem;
    margin-inline: auto;
  }

  /* Header bar: page name, view links and the one primary action. */
  .work-header {
    position: sticky;
    top: 0;
    z-index: 2;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 16px;
    min-height: var(--header-height);
    margin: 0 calc(-1 * var(--pane-gutter)) 16px;
    padding: 6px var(--pane-gutter);
    border-bottom: 1px solid var(--border);
    background: var(--surface);
  }

  .work-header h1 {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    margin: 0;
    font-size: 0.9375rem;
    letter-spacing: -0.005em;
  }

  .crumb {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .crumb-sep {
    color: var(--muted);
    font-weight: 400;
  }

  .crumb-current {
    color: var(--muted);
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }

  /* Views of one project read as tabs beside its name. */
  .view-tabs {
    display: flex;
    gap: 2px;
    padding: 2px;
    border: 1px solid var(--border);
    border-radius: 8px;
  }

  .view-tabs a {
    display: inline-flex;
    align-items: center;
    min-height: 26px;
    padding: 2px 10px;
    border-radius: 6px;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 500;
    text-decoration: none;
  }

  .view-tabs a:hover {
    color: var(--text);
  }

  .view-tabs a[aria-current='page'] {
    background: var(--surface-hover);
    color: var(--text);
  }

  h1:focus {
    outline: none;
  }

  h1:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 2px;
  }

  .work-links {
    display: flex;
    flex: 1;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px;
  }

  .work-links a {
    display: inline-flex;
    align-items: center;
    min-height: var(--target);
    padding: 4px 10px;
    border-radius: var(--radius-control);
    font-weight: 500;
    text-decoration: none;
  }

  .work-links a:not(.action-primary) {
    color: var(--muted);
  }

  .work-links a:not(.action-primary):hover {
    color: var(--text);
    background: var(--surface-hover);
  }

  /* Refresh, configuration and the primary action share the trailing edge. */
  .work-links .header-refresh {
    order: 1;
    display: grid;
    place-items: center;
    width: 30px;
    min-height: 30px;
    margin-inline-start: auto;
    padding: 0;
    border-color: transparent;
    background: transparent;
    color: var(--muted);
  }

  .work-links .header-refresh:hover {
    background: var(--surface-hover);
    color: var(--text);
  }

  .header-refresh svg {
    width: 15px;
    height: 15px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .project-config {
    order: 1;
    position: relative;
  }

  .project-config > summary {
    display: inline-flex;
    align-items: center;
    min-height: 30px;
    padding: 2px 10px;
    border-radius: var(--radius-control);
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 500;
    list-style: none;
    cursor: pointer;
  }

  .project-config > summary svg {
    width: 15px;
    height: 15px;
    margin-inline-end: 6px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
  }

  .project-config > summary::-webkit-details-marker {
    display: none;
  }

  .project-config > summary:hover,
  .project-config[open] > summary {
    background: var(--surface-hover);
    color: var(--text);
  }

  .project-config > summary:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 2px;
  }

  .project-config-panel {
    position: absolute;
    inset-inline-end: 0;
    top: calc(100% + 6px);
    z-index: 5;
    display: grid;
    gap: 2px;
    width: min(26rem, calc(100vw - 32px));
    max-height: min(70vh, 36rem);
    overflow: auto;
    padding: 6px;
    border: 1px solid var(--control-border);
    border-radius: var(--radius-panel);
    background: var(--surface-raised);
    box-shadow: 0 12px 32px rgb(0 0 0 / 30%);
  }

  .project-config-panel > :global(details > summary) {
    display: flex;
    align-items: center;
    min-height: 32px;
    padding: 4px 10px;
    border-radius: var(--radius-control);
    font-size: 0.875rem;
    cursor: pointer;
  }

  .project-config-panel > :global(details > summary:hover) {
    background: var(--surface-hover);
  }

  .project-config-panel > :global(details[open]) {
    padding-bottom: 8px;
    border-bottom: 1px solid var(--border);
  }

  .project-config-panel > :global(details > :not(summary)) {
    margin-inline: 10px;
  }

  .toast {
    position: fixed;
    inset-block-end: 20px;
    inset-inline-end: 20px;
    z-index: 30;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 8px 8px 14px;
    border: 1px solid var(--control-border);
    border-radius: var(--radius-panel);
    background: var(--surface-raised);
    box-shadow: 0 12px 32px rgb(0 0 0 / 30%);
    font-size: 0.875rem;
  }

  .toast a {
    font-weight: 500;
  }

  .toast button {
    width: 28px;
    min-height: 28px;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--muted);
    font-size: 1.1rem;
  }

  .projects-tools {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    justify-content: space-between;
    gap: 8px 16px;
  }

  .work-links .action-primary {
    order: 2;
    min-height: 30px;
    margin-inline-start: 6px;
    color: var(--on-primary);
  }

  .work-links:not(:has(.header-refresh)) .action-primary {
    margin-inline-start: auto;
  }

  a {
    color: var(--primary);
  }

  a:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 2px;
  }

  .projects-tools > :global(section) {
    flex: 1 1 24rem;
  }

  .archive-toggle {
    display: inline-flex;
    align-items: center;
    min-height: var(--target);
    padding: 4px 10px;
    border-radius: var(--radius-control);
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 500;
    text-decoration: none;
  }

  .archive-toggle:hover {
    color: var(--text);
    background: var(--surface-hover);
  }

  /* Project configuration sits in one toolbar row; an opened panel takes the
     full width below it so the board keeps its place. */
  .board-tools,
  .issue-tools {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: 6px;
  }

  .board-tools:not(:has(details)) {
    display: none;
  }

  .board-tools {
    margin-bottom: 14px;
  }

  .board-tools > :global(details),
  .issue-tools > :global(details) {
    min-width: 0;
    margin: 0;
    overflow-wrap: anywhere;
  }

  .board-tools > :global(details > summary),
  .issue-tools > :global(details > summary) {
    display: inline-flex;
    align-items: center;
    min-height: 28px;
    padding: 3px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--surface-raised);
    color: var(--text);
    font-size: 0.8125rem;
    list-style: none;
  }

  .board-tools > :global(details > summary::-webkit-details-marker),
  .issue-tools > :global(details > summary::-webkit-details-marker) {
    display: none;
  }

  .board-tools > :global(details > summary:hover),
  .issue-tools > :global(details > summary:hover) {
    background: var(--surface-hover);
  }

  .board-tools > :global(details[open]),
  .issue-tools > :global(details[open]) {
    flex-basis: 100%;
    order: 1;
    padding: 0 14px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
    background: var(--surface-soft);
  }

  .board-tools > :global(details[open] > summary),
  .issue-tools > :global(details[open] > summary) {
    margin: 10px 0 4px;
    padding: 0;
    border: 0;
    background: none;
    font-size: 0.875rem;
    font-weight: 600;
  }

  .board-grid {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: 20rem;
    justify-content: start;
    align-items: start;
    gap: 16px;
    overflow-x: auto;
    padding-bottom: 8px;
  }

  .board-grid:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 2px;
  }

  /* Rows: projects and issues. */
  .work-index,
  .journal {
    list-style: none;
    padding: 0;
    margin: 16px 0;
  }

  .work-index {
    border-top: 1px solid var(--border);
  }

  .work-index li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 16px;
    min-height: var(--target);
    padding: 6px 10px;
    border-bottom: 1px solid var(--border);
    overflow-wrap: anywhere;
  }

  .work-index li:focus-within,
  .work-index li:hover {
    background: var(--surface-soft);
  }

  .work-index li > a:first-child {
    display: grid;
    flex: 1 1 20rem;
    grid-template-columns: minmax(4.5rem, auto) 1fr;
    align-items: baseline;
    gap: 12px;
    min-height: 32px;
    align-content: center;
    color: var(--text);
    text-decoration: none;
  }

  .work-index strong {
    font-weight: 500;
    line-height: 1.45;
  }

  .work-index li > a:first-child:hover strong {
    text-decoration: underline;
    text-decoration-color: var(--control-border);
  }

  .work-index p {
    margin: 0;
    font-size: 0.8125rem;
  }

  .work-index li > a:not(:first-child) {
    font-size: 0.8125rem;
    font-weight: 500;
  }

  .key {
    color: var(--muted);
    font-size: 0.8125rem;
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
  }

  .next-page {
    display: inline-flex;
    align-items: center;
    min-height: var(--target);
    margin: 4px 20px 12px 0;
    font-weight: 500;
  }

  /* Filters: one slim bar. The search field grows; each filter is a compact
     select whose first option already names it, so labels stay for assistive
     technology only. */
  .search-form {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin: 0 0 12px;
  }

  .search-form > :global(*) {
    min-width: 0;
  }

  .search-form > p,
  .search-form > a {
    flex-basis: 100%;
  }

  .search-form > :global(details) {
    order: 1;
  }

  .search-form > :global(details > summary) {
    display: inline-flex;
    align-items: center;
    min-height: 28px;
    padding: 2px 10px;
    border: 1px dashed var(--border);
    border-radius: var(--radius-control);
    color: var(--muted);
    font-size: 0.8125rem;
    cursor: pointer;
  }

  .search-form > :global(details[open]) {
    flex-basis: 100%;
    padding: 8px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
  }

  .filter label,
  .filter-search label {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .filter-search {
    flex: 1 1 18rem;
  }

  .filter-search > div {
    display: flex;
    gap: 6px;
  }

  .search-form input,
  .search-form select {
    min-height: 30px;
    padding-block: 3px;
    font-size: 0.8125rem;
  }

  .filter-search input {
    flex: 1;
    width: 100%;
  }

  .filter:not(.filter-search) select,
  .filter:not(.filter-search) input {
    max-width: 13rem;
    border-color: var(--border);
    background-color: var(--surface);
  }

  .search-form a {
    display: inline-flex;
    align-items: center;
    width: fit-content;
    font-weight: 500;
  }

  /* Row meta: only the values that are set. */
  .row-meta {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin: 0;
  }

  .chip {
    display: inline-flex;
    align-items: center;
    min-height: 22px;
    padding: 0 8px;
    border: 1px solid var(--border);
    border-radius: 999px;
    color: var(--muted);
    font-size: 0.75rem;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }

  .chip[data-priority='urgent'],
  .chip.overdue {
    border-color: color-mix(in srgb, var(--danger) 45%, var(--border));
    color: var(--danger);
  }

  .chip[data-priority='high'] {
    color: var(--text);
  }

  /* Issue: content column and a properties panel. */
  .issue-layout {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(17rem, 21rem);
    align-items: start;
    gap: 40px;
  }

  .issue-main {
    min-width: 0;
  }

  .issue-side {
    position: sticky;
    top: calc(var(--header-height) + 16px);
    display: grid;
    gap: 4px;
    min-width: 0;
    padding-inline-start: 24px;
    border-inline-start: 1px solid var(--border);
  }

  .issue-heading {
    max-width: var(--reading-width);
    margin: 8px 0 20px;
  }

  .issue-heading .key {
    margin: 0 0 6px;
  }

  .issue-title {
    margin: 0;
    font-size: 1.625rem;
    letter-spacing: -0.02em;
    line-height: 1.25;
    overflow-wrap: anywhere;
  }

  .issue-description {
    max-width: var(--reading-width);
    margin: 0 0 20px;
  }

  .issue-description h3 {
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 500;
  }

  section {
    margin-top: 28px;
    padding-top: 18px;
    border-top: 1px solid var(--border);
  }

  /* Properties: one row per field, label on the left and the value or its
     control on the right. Controls save on change. */
  .props {
    display: grid;
    gap: 2px;
  }

  .issue-side :global(.prop) {
    display: grid;
    grid-template-columns: 6.5rem minmax(0, 1fr);
    align-items: center;
    gap: 8px;
    min-height: 34px;
  }

  .issue-side :global(.prop-label) {
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 400;
  }

  .issue-side :global(.prop-value) {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding-inline: 8px;
    font-size: 0.875rem;
    font-weight: 500;
    overflow-wrap: anywhere;
  }

  .issue-side :global(.prop-value.muted) {
    color: var(--muted);
    font-weight: 400;
  }

  .issue-side :global(.prop-value .avatar) {
    inline-size: 20px;
    block-size: 20px;
    margin: 0;
    font-size: 0.625rem;
  }

  .issue-side :global(.prop-control) {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .issue-side :global(.prop select),
  .issue-side :global(.prop input) {
    width: 100%;
    min-width: 0;
    min-height: 30px;
    padding: 3px 6px;
    border-color: transparent;
    background-color: transparent;
    font-size: 0.875rem;
    font-weight: 500;
  }

  .issue-side :global(.prop select:hover),
  .issue-side :global(.prop input:hover) {
    background-color: var(--surface-hover);
  }

  .issue-side :global(.prop select:focus-visible),
  .issue-side :global(.prop input:focus-visible) {
    border-color: var(--control-border);
  }

  .issue-side :global(.prop-note),
  .prop-feedback :global(p) {
    margin: 2px 0 4px calc(6.5rem + 8px);
    color: var(--muted);
    font-size: 0.75rem;
  }

  .prop-feedback :global(div) {
    margin: 4px 0;
  }

  .prop-feedback :global([role='alert']),
  .issue-side :global(.prop-note[role='alert']) {
    color: var(--danger);
  }

  .prop-feedback :global(button),
  .issue-side :global(.prop-note button) {
    min-height: 28px;
    padding: 2px 10px;
    font-size: 0.8125rem;
  }

  .prop-note.overdue {
    color: var(--danger);
  }

  .issue-side :global(.link-button) {
    min-height: 0;
    padding: 0;
    border: 0;
    background: none;
    color: var(--primary);
    font-size: 0.75rem;
    font-weight: 500;
  }

  .icon-button {
    display: inline-grid;
    place-items: center;
    flex: none;
    inline-size: 28px;
    block-size: 28px;
    min-height: 0;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    color: var(--muted);
  }

  .icon-button:hover:not(:disabled) {
    background: var(--surface-hover);
    color: var(--text);
  }

  .status-pin {
    display: inline-block;
    width: 12px;
    height: 12px;
    flex: none;
    border: 1.5px solid var(--muted);
    border-radius: 50%;
  }

  .status-pin[data-category='active'] {
    border-color: var(--progress);
    background: linear-gradient(90deg, var(--progress) 50%, transparent 50%);
  }

  .status-pin[data-category='done'] {
    border-color: var(--success);
    background: var(--success);
  }

  .issue-side .issue-tools {
    margin-top: 14px;
    padding-top: 14px;
    border-top: 1px solid var(--border);
  }

  .issue-side .issue-tools > a {
    display: inline-flex;
    align-items: center;
    min-height: 28px;
    padding: 2px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    color: var(--text);
    font-size: 0.8125rem;
    font-weight: 500;
    text-decoration: none;
  }

  .issue-side .issue-tools > a:hover {
    background: var(--surface-hover);
  }

  /* Panels opened from the issue tools keep their own forms readable. */
  .issue-side .issue-tools :global(form) {
    display: grid;
    gap: 6px;
  }

  .issue-side .issue-tools :global(:is(select, input)) {
    width: 100%;
    min-height: 30px;
    padding-block: 3px;
  }

  .issue-side .issue-tools :global(button) {
    min-height: 30px;
    padding: 3px 10px;
    font-size: 0.8125rem;
  }

  .issue-side .issue-tools :global(h3) {
    margin: 0 0 6px;
    color: var(--muted);
    font-size: 0.75rem;
    font-weight: 500;
  }

  h3 {
    margin: 0 0 10px;
    font-size: 0.9375rem;
  }

  pre {
    margin: 8px 0;
    font-family: inherit;
    font-size: 0.9375rem;
    line-height: 1.65;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .activity {
    max-width: var(--reading-width);
  }

  .activity h3 {
    font-size: 0.875rem;
    font-weight: 600;
  }

  .journal {
    margin: 8px 0;
  }

  .journal li {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 0;
    color: var(--muted);
    font-size: 0.8125rem;
    overflow-wrap: anywhere;
  }

  .journal li :global(.avatar) {
    inline-size: 18px;
    block-size: 18px;
    margin: 0;
    flex: none;
    font-size: 0.5625rem;
  }

  .journal-text {
    flex: 1;
    min-width: 0;
  }

  .journal-text strong {
    color: var(--text);
    font-weight: 500;
  }

  .journal-change {
    color: var(--text);
  }

  .journal time {
    flex: none;
    color: var(--muted);
    font-size: 0.75rem;
    font-variant-numeric: tabular-nums;
  }

  @media (max-width: 960px) {
    .issue-layout {
      grid-template-columns: minmax(0, 1fr);
      gap: 8px;
    }

    .issue-side {
      position: static;
      padding: 16px 0 0;
      border-inline-start: 0;
      border-top: 1px solid var(--border);
    }
  }

  @media (max-width: 740px) {
    .work-header {
      position: static;
      padding-block: 8px;
    }

    .work-header h1 {
      flex-basis: 100%;
    }

    /* One row under the name: views on the left, actions on the right. */
    .work-links {
      flex: 1 1 auto;
      flex-wrap: nowrap;
    }

    .config-label {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }

    .project-config > summary svg {
      margin-inline-end: 0;
    }

    /* On a phone the configuration opens as a sheet from the bottom edge. */
    .project-config-panel {
      position: fixed;
      inset: auto 8px 8px;
      top: auto;
      width: auto;
      max-height: 80dvh;
    }

    .issue-title {
      font-size: 1.375rem;
    }

    .board-grid {
      grid-auto-columns: min(86%, 20rem);
      scroll-snap-type: x proximity;
    }

    .board-grid > :global(section) {
      scroll-snap-align: start;
    }
  }

  @media (max-width: 480px) {
    .work-index li > a:first-child {
      grid-template-columns: 1fr;
      gap: 2px;
    }
  }
</style>
