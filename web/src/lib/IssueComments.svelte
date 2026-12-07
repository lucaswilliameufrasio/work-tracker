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

<section aria-labelledby="comments-title">
  <h3 id="comments-title">{m.comments({}, { locale: $locale })}</h3>
  <p class="hint">
    {m.comments_are_stored_as_markdown_and_shown({}, { locale: $locale })}
  </p>
  {#if view.type === 'loading'}<p role="status">
      {m.loading_comments({}, { locale: $locale })}
    </p>{/if}
  {#if view.type === 'unavailable'}<p role="status">
      {m.comments_are_unavailable_for_this_issue({}, { locale: $locale })}
    </p>{/if}
  {#if view.type === 'error'}<p role="alert">
      {m.could_not_load_or_save_comments({}, { locale: $locale })}
    </p>{/if}
  {#if view.type === 'saving'}<p role="status">
      {m.saving_comment({}, { locale: $locale })}
    </p>{/if}
  {#if view.type === 'ready'}
    {#if view.notice !== undefined}<p role="status">{view.notice}</p>{/if}
    {#if view.comments.length === 0}<p role="status">
        {m.no_comments({}, { locale: $locale })}
      </p>{/if}
    <ul>
      {#each view.comments as comment (comment.id)}
        <li>
          <strong
            ><PersonAvatar
              userId={comment.author_user_id}
              name={comment.author_display_name}
            />{comment.author_display_name}</strong
          >
          <pre>{comment.body}</pre>
          {#if comment.can_edit}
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
                {m.edit_comment({}, { locale: $locale })}
                <textarea name="body">{comment.body}</textarea>
              </label>
              <button type="submit"
                >{m.save_comment({}, { locale: $locale })}</button
              >
            </form>
          {/if}
          {#if comment.can_delete}
            <button type="button" onclick={() => void remove(comment)}
              >{m.delete({}, { locale: $locale })}</button
            >
          {/if}
        </li>
      {/each}
    </ul>
    {#if view.events.length > 0}
      <ul aria-label={m.comment_history({}, { locale: $locale })}>
        {#each view.events as event (event.id)}
          <li>{eventLabels[event.event_kind]}</li>
        {/each}
      </ul>
    {/if}
    <form onsubmit={(event) => void submit(event)}>
      <label>
        {m.new_comment({}, { locale: $locale })}
        <textarea bind:value={view.draft}></textarea>
      </label>
      <button type="submit">{m.post_comment({}, { locale: $locale })}</button>
    </form>
  {/if}
</section>

<style>
  form {
    display: grid;
    justify-items: start;
    gap: 8px;
    max-width: var(--reading-width);
  }

  label {
    display: grid;
    gap: 6px;
    width: 100%;
    font-weight: 500;
  }

  textarea {
    width: 100%;
    min-height: 5.5rem;
    resize: vertical;
    line-height: 1.5;
  }
</style>
