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
      {BigInt(page.total_count).toLocaleString($locale)}
      {page.total_count === '1'
        ? m.issue_outside_the_trash({}, { locale: $locale })
        : m.issues_outside_the_trash({}, { locale: $locale })}
    </p>
  </header>
  {#if page.data.length === 0}<p class="empty">
      {m.no_cards_on_this_page({}, { locale: $locale })}
    </p>{/if}
  <ul aria-label={m.cards_in({ name: status.name }, { locale: $locale })}>
    {#each page.data as issue (issue.id)}
      <li data-board-card={issue.id}>
        <a href={`/projects/${issue.project_id}/issues/${issue.issue_number}`}
          ><span>{issue.issue_key}</span><strong>{issue.title}</strong></a
        >
        {#if issue.labels}
          <ul aria-label="Labels" class="badges">
            {#each issue.labels as [name, color] (name)}
              <li class="badge" data-color={color}>{name}</li>
            {/each}
            {#if issue.additional_labels}<li>
                +{issue.additional_labels.toLocaleString($locale)}
              </li>{/if}
          </ul>
        {/if}
        {#each issue.custom_fields ?? [] as [field, value] (field)}<p
            class="hint"
          >
            {field}: {value}
          </p>{/each}
        {#if issue.due_date !== undefined || issue.is_overdue}<p class="hint">
            {issue.due_date === undefined
              ? ''
              : m.due(
                  { due_date: issue.due_date },
                  { locale: $locale },
                )}{issue.is_overdue ? m.overdue({}, { locale: $locale }) : ''}
          </p>{/if}
        {#if canMove && moveStatuses.length > 0}<details class="move-control">
            <summary>{m.move_card({}, { locale: $locale })}</summary>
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
    min-width: 0;
    padding: 4px;
    border-radius: var(--radius-panel);
    background: var(--surface-soft);
  }

  .column-head {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 2px 8px;
    padding: 6px 6px 4px;
  }

  .status-pin {
    display: inline-block;
    width: 12px;
    height: 12px;
    flex: none;
    align-self: center;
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
    margin: 0;
    font-size: 0.8125rem;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .count {
    margin: 0;
    color: var(--muted);
    font-size: 0.75rem;
    font-variant-numeric: tabular-nums;
  }

  .empty {
    margin: 4px;
    padding: 14px 10px;
    border: 1px dashed var(--border);
    border-radius: var(--radius-control);
    color: var(--muted);
    font-size: 0.8125rem;
  }

  ul {
    list-style: none;
    padding: 0;
    margin: 0;
  }

  li[data-board-card] {
    margin: 4px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--surface-raised);
    transition: border-color 120ms ease;
  }

  li[data-board-card]:hover,
  li[data-board-card]:focus-within {
    border-color: var(--control-border);
  }

  a {
    display: grid;
    gap: 3px;
    min-height: var(--target);
    padding: 9px 10px 6px;
    color: var(--text);
    text-decoration: none;
    overflow-wrap: anywhere;
  }

  a:hover strong {
    text-decoration: underline;
    text-decoration-color: var(--control-border);
  }

  a:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 2px;
  }

  a span {
    color: var(--muted);
    font-size: 0.75rem;
    font-variant-numeric: tabular-nums;
  }

  strong {
    font-size: 0.8125rem;
    font-weight: 500;
    line-height: 1.45;
  }

  .badges {
    padding: 0 10px 6px;
  }

  .continue {
    display: flex;
    min-height: var(--target);
    padding: 8px 10px;
    color: var(--primary);
    font-size: 0.8125rem;
    font-weight: 500;
  }

  .hint {
    margin: 0;
    padding: 0 10px 6px;
    color: var(--muted);
    font-size: 0.75rem;
  }

  .move-control {
    padding: 0 10px 4px;
  }

  .move-control summary {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 28px;
    color: var(--muted);
    font-size: 0.75rem;
    cursor: pointer;
  }

  .move-control summary::before {
    content: '';
    width: 5px;
    height: 5px;
    border-block-end: 1px solid currentColor;
    border-inline-end: 1px solid currentColor;
    transform: rotate(-45deg);
  }

  .move-control[open] summary::before {
    transform: rotate(45deg);
  }

  .move-control summary:hover {
    color: var(--text);
  }

  .move-control form {
    display: grid;
    gap: 6px;
    padding-bottom: 6px;
  }

  .move-control label {
    color: var(--muted);
    font-size: 0.75rem;
  }

  .move-control summary:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 2px;
  }

  /* With a mouse, the move control appears on the card being pointed at or
     focused, so a full column does not repeat it on every card. */
  @media (hover: hover) and (pointer: fine) {
    [data-board-card]:not(:hover, :focus-within)
      .move-control:not([open])
      > summary {
      opacity: 0;
    }
  }
</style>
