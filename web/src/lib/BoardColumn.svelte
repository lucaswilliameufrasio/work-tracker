<script lang="ts">
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import type { BoardPage } from './board';
  import type { BoardCard } from './board';
  import type { ProjectStatus } from './project-catalogs';
  type MoveIssue = (issue: BoardCard, targetStatusId: string) => void;
  let {
    status,
    page,
    labelId,
    canMove = false,
    moveStatuses = [],
    moveBusy = false,
    onMove = () => undefined,
  }: {
    status: ProjectStatus;
    page: BoardPage;
    labelId?: string;
    canMove?: boolean;
    moveStatuses?: ProjectStatus[];
    moveBusy?: boolean;
    onMove?: MoveIssue;
  } = $props();
  const dayFormat = $derived(
    new Intl.DateTimeFormat($locale, {
      day: 'numeric',
      month: 'short',
      timeZone: 'UTC',
    }),
  );
  const day = (value: string) => dayFormat.format(new Date(`${value}T00:00Z`));
  const priorityName = $derived({
    none: m.no_priority({}, { locale: $locale }),
    low: m.low({}, { locale: $locale }),
    medium: m.medium({}, { locale: $locale }),
    high: m.high({}, { locale: $locale }),
    urgent: m.urgent({}, { locale: $locale }),
  });
</script>

<section class="column" data-board-column={status.id}>
  <header class="column-head">
    <h2>
      <span
        class="status-pin"
        data-category={status.category}
        aria-hidden="true"
      ></span>{status.name}
    </h2>
    <p class="count">
      <span>{BigInt(page.total_count).toLocaleString($locale)}</span>
      <span class="visually-hidden"
        >{page.total_count === '1'
          ? m.issue_outside_the_trash({}, { locale: $locale })
          : m.issues_outside_the_trash({}, { locale: $locale })}</span
      >
    </p>
  </header>
  {#if page.data.length === 0}<p class="empty">
      {m.no_cards_on_this_page({}, { locale: $locale })}
    </p>{/if}
  <ul aria-label={m.cards_in({ name: status.name }, { locale: $locale })}>
    {#each page.data as issue (issue.id)}
      <li data-board-card={issue.id}>
        <a href={`/projects/${issue.project_id}/issues/${issue.issue_number}`}
          ><span class="key">{issue.issue_key}</span><strong
            >{issue.title}</strong
          ></a
        >
        {#if issue.priority !== 'none' || issue.due_date !== undefined || issue.is_overdue || issue.labels || (issue.custom_fields ?? []).length > 0}<div
            class="meta"
          >
            {#if issue.priority !== 'none'}<span
                class="chip priority"
                data-priority={issue.priority}
                title={`${m.priority({}, { locale: $locale })}: ${priorityName[issue.priority]}`}
                ><svg viewBox="0 0 12 12" aria-hidden="true"
                  >{#if issue.priority === 'urgent'}<rect
                      x="1"
                      y="1"
                      width="10"
                      height="10"
                      rx="2.5"
                    /><path class="mark" d="M6 3.4v3.2M6 8.4v.2" />{:else}<rect
                      class:on={true}
                      x="1"
                      y="7"
                      width="2.4"
                      height="4"
                      rx=".6"
                    /><rect
                      class:on={issue.priority !== 'low'}
                      x="4.8"
                      y="4.5"
                      width="2.4"
                      height="6.5"
                      rx=".6"
                    /><rect
                      class:on={issue.priority === 'high'}
                      x="8.6"
                      y="2"
                      width="2.4"
                      height="9"
                      rx=".6"
                    />{/if}</svg
                ><span>{priorityName[issue.priority]}</span></span
              >{/if}
            {#if issue.due_date !== undefined || issue.is_overdue}<span
                class="chip due"
                class:overdue={issue.is_overdue}
                title={issue.due_date === undefined
                  ? undefined
                  : m.due({ due_date: issue.due_date }, { locale: $locale })}
                ><svg viewBox="0 0 12 12" aria-hidden="true"
                  ><rect x="1.5" y="2.5" width="9" height="8" rx="1.5" /><path
                    d="M1.5 5h9M4 1.5v2M8 1.5v2"
                  /></svg
                >{issue.due_date === undefined
                  ? ''
                  : day(issue.due_date)}{issue.is_overdue
                  ? m.overdue({}, { locale: $locale })
                  : ''}</span
              >{/if}
            {#if issue.labels}
              <ul aria-label="Labels" class="badges">
                {#each issue.labels as [name, color] (name)}
                  <li class="badge" data-color={color}>{name}</li>
                {/each}
                {#if issue.additional_labels}<li class="chip">
                    +{issue.additional_labels.toLocaleString($locale)}
                  </li>{/if}
              </ul>
            {/if}
            {#each issue.custom_fields ?? [] as [field, value] (field)}<span
                class="chip field">{field}: {value}</span
              >{/each}
          </div>{/if}
        {#if canMove && moveStatuses.length > 0}<details class="move-control">
            <summary
              title={m.move_card({}, { locale: $locale })}
              aria-label={`${m.move_card({}, { locale: $locale })} ${issue.issue_key}`}
              ><svg viewBox="0 0 16 16" aria-hidden="true"
                ><circle cx="3.5" cy="8" r="1.2" /><circle
                  cx="8"
                  cy="8"
                  r="1.2"
                /><circle cx="12.5" cy="8" r="1.2" /></svg
              ><span class="visually-hidden"
                >{m.move_card({}, { locale: $locale })}</span
              ></summary
            >
            <form
              onsubmit={(event) => {
                event.preventDefault();
                const targetSelect = event.currentTarget.querySelector(
                  'select[name="target_status_id"]',
                );
                const targetStatusId =
                  targetSelect !== null &&
                  'value' in targetSelect &&
                  typeof targetSelect.value === 'string'
                    ? targetSelect.value
                    : undefined;
                if (targetStatusId !== undefined) {
                  onMove(issue, targetStatusId);
                }
              }}
            >
              <label for={`move-status-${issue.id}`}
                >{m.destination_column({}, { locale: $locale })}</label
              >
              <select
                id={`move-status-${issue.id}`}
                name="target_status_id"
                disabled={moveBusy}
              >
                {#each moveStatuses as destination (destination.id)}<option
                    value={destination.id}
                    selected={destination.id === status.id}
                    >{destination.name}</option
                  >{/each}
              </select>
              <button type="submit" disabled={moveBusy}
                >{m.move_to_top({}, { locale: $locale })}</button
              >
            </form>
          </details>{/if}
      </li>
    {/each}
  </ul>
  {#if page.has_more}<a
      class="continue"
      href={`/projects/${status.project_id}/board/${status.id}?cursor=${page.next_cursor}${labelId ? `&label_id=${labelId}` : ''}`}
      >{m.continue_in_this_column({}, { locale: $locale })}</a
    >{/if}
</section>

<style>
  .badges {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .badges li {
    margin: 0;
    padding: 1px 6px;
    border-radius: 4px;
    font-size: 0.75rem;
  }
  .badge {
    color: #141920;
    --tint: #dce1e6;
    background: var(--tint);
  }
  .badge[data-color='blue'] {
    --tint: #c5dfff;
  }
  .badge[data-color='green'] {
    --tint: #c2ebce;
  }
  .badge[data-color='yellow'] {
    --tint: #fff0a6;
  }
  .badge[data-color='orange'] {
    --tint: #ffdab2;
  }
  .badge[data-color='red'] {
    --tint: #ffc9c7;
  }
  .badge[data-color='purple'] {
    --tint: #e0ceff;
  }
  .badge[data-color='pink'] {
    --tint: #ffd0e7;
  }
  @media (prefers-color-scheme: dark) {
    .badge {
      color: var(--tint);
      background: color-mix(in srgb, var(--tint) 20%, #12171a);
    }
  }
  .column {
    position: relative;
    min-width: 0;
  }

  .column-head {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 32px;
    padding: 0 4px 6px;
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

  h2 {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    margin: 0;
    font-size: 0.8125rem;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .count {
    margin: 0;
    color: var(--muted);
    font-size: 0.8125rem;
    font-variant-numeric: tabular-nums;
  }

  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .empty {
    margin: 0;
    padding: 8px 4px;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  ul {
    list-style: none;
    padding: 0;
    margin: 0;
  }

  ul[aria-label]:not(.badges) {
    display: grid;
    gap: 6px;
  }

  li[data-board-card] {
    position: relative;
    margin: 0;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface-raised);
    transition: border-color 120ms ease;
  }

  li[data-board-card]:hover,
  li[data-board-card]:focus-within {
    border-color: var(--control-border);
  }

  a {
    display: grid;
    gap: 4px;
    padding: 10px 12px 10px;
    color: var(--text);
    text-decoration: none;
    overflow-wrap: anywhere;
  }

  li[data-board-card]:has(.meta) > a {
    padding-bottom: 6px;
  }

  a:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 2px;
    border-radius: 8px;
  }

  .key {
    padding-inline-end: 28px;
    color: var(--muted);
    font-size: 0.75rem;
    font-variant-numeric: tabular-nums;
  }

  strong {
    font-size: 0.875rem;
    font-weight: 500;
    line-height: 1.4;
  }

  .meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
    padding: 0 12px 10px;
  }

  .chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-height: 22px;
    padding: 1px 7px;
    border: 1px solid var(--border);
    border-radius: 6px;
    color: var(--muted);
    font-size: 0.75rem;
    line-height: 1.2;
  }

  .priority svg {
    width: 12px;
    height: 12px;
    flex: none;
  }

  .priority rect {
    fill: color-mix(in srgb, var(--muted) 35%, transparent);
  }

  .priority rect.on {
    fill: var(--muted);
  }

  .priority[data-priority='urgent'] rect {
    fill: var(--danger);
  }

  .priority[data-priority='urgent'] .mark {
    stroke: var(--surface-raised);
    stroke-width: 1.6;
    stroke-linecap: round;
  }

  .priority[data-priority='urgent'] {
    color: var(--text);
  }

  .due svg {
    width: 12px;
    height: 12px;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.1;
  }

  .due.overdue {
    border-color: color-mix(in srgb, var(--danger) 45%, transparent);
    color: var(--danger);
  }

  .badges {
    display: contents;
  }

  .badges li {
    margin: 0;
  }

  .badge {
    display: inline-flex;
    align-items: center;
    min-height: 22px;
    padding: 1px 7px;
    border-radius: 6px;
    font-size: 0.75rem;
    color: #141920;
    --tint: #dce1e6;
    background: var(--tint);
  }
  .badge[data-color='blue'] {
    --tint: #c5dfff;
  }
  .badge[data-color='green'] {
    --tint: #c2ebce;
  }
  .badge[data-color='yellow'] {
    --tint: #fff0a6;
  }
  .badge[data-color='orange'] {
    --tint: #ffdab2;
  }
  .badge[data-color='red'] {
    --tint: #ffc9c7;
  }
  .badge[data-color='purple'] {
    --tint: #e0ceff;
  }
  .badge[data-color='pink'] {
    --tint: #ffd0e7;
  }
  @media (prefers-color-scheme: dark) {
    .badge {
      color: var(--tint);
      background: color-mix(in srgb, var(--tint) 16%, transparent);
    }
  }

  .continue {
    display: flex;
    min-height: var(--target);
    padding: 8px 4px;
    color: var(--primary);
    font-size: 0.8125rem;
    font-weight: 500;
  }

  /* The move menu sits in the card's corner; its form opens below the card
     content. */
  .move-control {
    position: absolute;
    inset-block-start: 6px;
    inset-inline-end: 6px;
  }

  .move-control[open] {
    position: static;
    padding: 0 12px 10px;
  }

  .move-control summary {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border-radius: 6px;
    color: var(--muted);
    list-style: none;
    cursor: pointer;
  }

  .move-control summary::-webkit-details-marker {
    display: none;
  }

  .move-control[open] summary {
    position: absolute;
    inset-block-start: 6px;
    inset-inline-end: 6px;
    background: var(--surface-hover);
  }

  .move-control summary:hover {
    background: var(--surface-hover);
    color: var(--text);
  }

  .move-control svg {
    width: 16px;
    height: 16px;
    fill: currentColor;
  }

  .move-control form {
    display: grid;
    gap: 6px;
    padding-top: 8px;
    border-top: 1px solid var(--border);
  }

  .move-control label {
    color: var(--muted);
    font-size: 0.75rem;
  }

  .move-control select,
  .move-control button {
    min-height: 30px;
    font-size: 0.8125rem;
  }

  .move-control button {
    justify-self: start;
  }

  .move-control summary:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 2px;
  }

  /* With a mouse, the move menu appears on the card being pointed at or
     focused; touch keeps it visible. */
  @media (hover: hover) and (pointer: fine) {
    [data-board-card]:not(:hover, :focus-within)
      .move-control:not([open])
      > summary {
      opacity: 0;
    }
  }
</style>
