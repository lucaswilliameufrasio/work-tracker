<script lang="ts">
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import PersonAvatar from './PersonAvatar.svelte';
  import { onMount } from 'svelte';
  import {
    CommentRequestError,
    createComment,
    editComment,
    listComments,
    removeComment,
    type IssueComment,
    type IssueCommentEvent,
  } from './comments';

  interface Props {
    projectId: string;
    issueNumber: string;
  }

  let { projectId, issueNumber }: Props = $props();

  type View =
    | { type: 'loading' }
    | {
        type: 'ready';
        comments: IssueComment[];
        events: IssueCommentEvent[];
        draft: string;
        editingId: string | undefined;
        notice: string | undefined;
      }
    | { type: 'saving'; draft: string }
    | { type: 'unavailable' }
    | { type: 'error' };

  let view = $state<View>({ type: 'loading' });
  const eventLabels: Record<IssueCommentEvent['event_kind'], string> = $derived(
    {
      'comment.created': m.comment_created({}, { locale: $locale }),
      'comment.edited': m.comment_edited({}, { locale: $locale }),
      'comment.removed': m.comment_deleted({}, { locale: $locale }),
    },
  );

  function currentDraft(): string {
    if (view.type === 'ready' || view.type === 'saving') {
      return view.draft;
    }
    return '';
  }

  async function load(): Promise<View> {
    const draft = currentDraft();
    try {
      const page = await listComments(
        projectId,
        issueNumber,
        AbortSignal.timeout(8000),
      );
      return {
        type: 'ready',
        comments: page.comments,
        events: page.events,
        draft,
        editingId: undefined,
        notice: undefined,
      };
    } catch (error) {
      if (error instanceof CommentRequestError && error.status === 404) {
        return { type: 'unavailable' };
      }
      return { type: 'error' };
    }
  }

  async function submit(event: globalThis.SubmitEvent): Promise<void> {
    event.preventDefault();
    if (view.type !== 'ready') {
      return;
    }
    const draft = view.draft;
    view = { type: 'saving', draft };
    try {
      await createComment(
        projectId,
        issueNumber,
        draft,
        AbortSignal.timeout(8000),
      );
      const loaded = await load();
      if (loaded.type === 'ready') {
        view = {
          type: 'ready',
          comments: loaded.comments,
          events: loaded.events,
          draft: '',
          editingId: undefined,
          notice: m.comment_posted({}, { locale: $locale }),
        };
        return;
      }
      view = loaded;
    } catch (error) {
      if (error instanceof CommentRequestError && error.status === 403) {
        const loaded = await load();
        if (loaded.type === 'ready') {
          view = {
            type: 'ready',
            comments: loaded.comments,
            events: loaded.events,
            draft,
            editingId: undefined,
            notice: m.you_can_read_but_cannot_post_comments(
              {},
              { locale: $locale },
            ),
          };
          return;
        }
        view = loaded;
        return;
      }
      view = { type: 'error' };
    }
  }

  async function saveEdit(comment: IssueComment, body: string): Promise<void> {
    try {
      await editComment(
        projectId,
        issueNumber,
        comment.id,
        body,
        comment.version,
        AbortSignal.timeout(8000),
      );
      view = await load();
    } catch (error) {
      if (error instanceof CommentRequestError && error.status === 409) {
        const loaded = await load();
        if (loaded.type === 'ready') {
          view = {
            type: 'ready',
            comments: loaded.comments,
            events: loaded.events,
            draft: loaded.draft,
            editingId: undefined,
            notice: m.the_comment_changed_review_the_text_before(
              {},
              { locale: $locale },
            ),
          };
          return;
        }
        view = loaded;
        return;
      }
      view = { type: 'error' };
    }
  }

  async function remove(comment: IssueComment): Promise<void> {
    try {
      await removeComment(
        projectId,
        issueNumber,
        comment.id,
        AbortSignal.timeout(8000),
      );
      view = await load();
    } catch {
      view = { type: 'error' };
    }
  }

  onMount(() => {
    void load().then((loaded) => {
      view = loaded;
    });
  });
</script>

<section class="comments" aria-labelledby="comments-title">
  <h3 id="comments-title">{m.comments({}, { locale: $locale })}</h3>
  {#if view.type === 'loading'}<p class="note" role="status">
      {m.loading_comments({}, { locale: $locale })}
    </p>{/if}
  {#if view.type === 'unavailable'}<p class="note" role="status">
      {m.comments_are_unavailable_for_this_issue({}, { locale: $locale })}
    </p>{/if}
  {#if view.type === 'error'}<p class="note error" role="alert">
      {m.could_not_load_or_save_comments({}, { locale: $locale })}
    </p>{/if}
  {#if view.type === 'saving'}<p class="note" role="status">
      {m.saving_comment({}, { locale: $locale })}
    </p>{/if}
  {#if view.type === 'ready'}
    {#if view.notice !== undefined}<p class="note" role="status">
        {view.notice}
      </p>{/if}
    {#if view.comments.length === 0}<p class="note" role="status">
        {m.no_comments({}, { locale: $locale })}
      </p>{/if}
    <ul class="thread">
      {#each view.comments as comment (comment.id)}
        <li>
          <div class="byline">
            <PersonAvatar
              userId={comment.author_user_id}
              name={comment.author_display_name}
            /><strong>{comment.author_display_name}</strong>
            {#if comment.can_delete}<button
                type="button"
                class="text-button"
                onclick={() => void remove(comment)}
                >{m.delete({}, { locale: $locale })}</button
              >{/if}
          </div>
          <pre>{comment.body}</pre>
          {#if comment.can_edit}
            <details class="edit">
              <summary>{m.edit({}, { locale: $locale })}</summary>
              <form
                onsubmit={(event) => {
                  event.preventDefault();
                  const form = event.currentTarget;
                  if (!(form instanceof globalThis.HTMLFormElement)) {
                    return;
                  }
                  const data = new globalThis.FormData(form);
                  const body = data.get('body');
                  if (typeof body === 'string') {
                    void saveEdit(comment, body);
                  }
                }}
              >
                <label>
                  <span class="visually-hidden"
                    >{m.edit_comment({}, { locale: $locale })}</span
                  >
                  <textarea name="body">{comment.body}</textarea>
                </label>
                <button type="submit"
                  >{m.save_comment({}, { locale: $locale })}</button
                >
              </form>
            </details>
          {/if}
        </li>
      {/each}
    </ul>
    {#if view.events.length > 0}
      <ul
        class="events"
        aria-label={m.comment_history({}, { locale: $locale })}
      >
        {#each view.events as event (event.id)}
          <li>{eventLabels[event.event_kind]}</li>
        {/each}
      </ul>
    {/if}
    <form class="composer" onsubmit={(event) => void submit(event)}>
      <label>
        <span class="visually-hidden"
          >{m.new_comment({}, { locale: $locale })}</span
        >
        <textarea
          bind:value={view.draft}
          placeholder={m.leave_a_comment({}, { locale: $locale })}></textarea>
      </label>
      <button type="submit">{m.post_comment({}, { locale: $locale })}</button>
    </form>
  {/if}
</section>

<style>
  .comments {
    max-width: var(--reading-width);
  }

  h3 {
    font-size: 0.875rem;
    font-weight: 600;
  }

  .note {
    margin: 6px 0;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .note.error {
    color: var(--danger);
  }

  .thread,
  .events {
    margin: 8px 0;
    padding: 0;
    list-style: none;
  }

  .thread > li {
    padding: 10px 12px;
    margin-bottom: 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
    background: var(--surface);
  }

  .byline {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 0.8125rem;
  }

  .byline :global(.avatar) {
    inline-size: 20px;
    block-size: 20px;
    margin: 0;
    font-size: 0.625rem;
  }

  .byline strong {
    flex: 1;
    font-weight: 500;
  }

  pre {
    margin: 6px 0 0;
    font-family: inherit;
    font-size: 0.9375rem;
    line-height: 1.6;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .text-button,
  .edit > summary {
    min-height: 0;
    padding: 2px 6px;
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    color: var(--muted);
    font-size: 0.75rem;
    font-weight: 500;
    cursor: pointer;
  }

  .text-button:hover,
  .edit > summary:hover {
    background: var(--surface-hover);
    color: var(--text);
  }

  .edit {
    margin-top: 4px;
  }

  .edit > summary {
    display: inline-block;
    list-style: none;
  }

  .edit > summary::-webkit-details-marker {
    display: none;
  }

  .events li {
    padding: 2px 0;
    color: var(--muted);
    font-size: 0.75rem;
  }

  form {
    display: grid;
    justify-items: end;
    gap: 8px;
    margin-top: 6px;
  }

  label {
    display: block;
    width: 100%;
  }

  textarea {
    width: 100%;
    min-height: 4.5rem;
    resize: vertical;
    line-height: 1.5;
  }

  .composer {
    padding: 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
    background: var(--surface);
  }

  .composer textarea {
    min-height: 3.5rem;
    padding: 4px 6px;
    border: 0;
    background: transparent;
  }

  .composer textarea:focus-visible {
    outline: none;
  }

  .composer:focus-within {
    border-color: var(--control-border);
  }

  .composer button,
  .edit button {
    min-height: 28px;
    padding: 2px 12px;
    font-size: 0.8125rem;
  }

  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
