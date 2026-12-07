<script lang="ts">
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import { onDestroy } from 'svelte';
  import { putFields, PutRequestError } from './custom-fields';
  let { admin = false }: { admin?: boolean } = $props();
  const names = $derived({
    assignment: m.assignments({}, { locale: $locale }),
    comment: m.comments({}, { locale: $locale }),
    automation: m.automations({}, { locale: $locale }),
  });
  type Category = {
    category: keyof typeof names;
    allowed: boolean;
    subscribed: boolean;
  };
  const endpoint = $derived(`/api/v1/${admin ? 'admin' : 'me'}/activity-email`);
  const controller = new AbortController();
  let delivery = $state<{
    unattempted: number;
    retries: number;
    unknown: number;
    blocked_addresses: number;
  } | null>(null);
  onDestroy(() => controller.abort());
  let budget = $state<{
    local_day: string;
    timezone: string;
    daily_limit: number;
    attempts: number;
  } | null>(null);
  let categories = $state<Category[] | null>(null),
    busy = $state(false),
    message = $state('');
  let newLimit = $state<number | undefined>(undefined);
  async function update(
    change?:
      | { category: string; enabled: boolean }
      | { daily_limit: number; expected_daily_limit: number },
  ) {
    if (busy) return;
    busy = true;
    message = '';
    try {
      let conflict = false;
      if (change) {
        try {
          await putFields(endpoint, change, controller.signal);
        } catch (error) {
          if (
            !('daily_limit' in change) ||
            !(error instanceof PutRequestError) ||
            error.status !== 409
          )
            throw error;
          conflict = true;
        }
      }
      const res = await fetch(endpoint, {
        signal: controller.signal,
        cache: 'no-store',
      });
      if (!res.ok) throw new Error();
      const data = await res.json();
      categories = data.categories;
      delivery = data.delivery ?? null;
      budget = data.budget ?? null;
      newLimit = budget?.daily_limit;
      if (conflict) {
        message = m.the_daily_limit_changed_check_the_current(
          {},
          { locale: $locale },
        );
      } else if (change)
        message =
          'daily_limit' in change
            ? m.daily_limit_saved({}, { locale: $locale })
            : m.preference_saved({}, { locale: $locale });
    } catch {
      categories = null;
      delivery = null;
      budget = null;
      message = m.could_not_verify_the_preferences_check_the(
        {},
        { locale: $locale },
      );
    } finally {
      busy = false;
    }
  }
</script>

<details
  ontoggle={(e) => {
    if (e.currentTarget.open) void update();
  }}
>
  <summary
    >{admin
      ? m.installation_email_categories({}, { locale: $locale })
      : m.my_email_preferences({}, { locale: $locale })}</summary
  >
  <p>
    {admin
      ? m.allow_activity_emails_by_category({}, { locale: $locale })
      : m.you_can_turn_off_emails_that_the({}, { locale: $locale })}
    {m.in_app_notifications_stay_on({}, { locale: $locale })}
  </p>
  {#if categories}
    {#if admin && delivery}
      {#if budget}
        <form
          onsubmit={(event) => {
            event.preventDefault();
            if (budget && newLimit !== undefined)
              void update({
                daily_limit: newLimit,
                expected_daily_limit: budget.daily_limit,
              });
          }}
        >
          <label
            >{m.daily_attempt_limit({}, { locale: $locale })}<input
              type="number"
              min="0"
              max="1000000"
              step="1"
              required
              bind:value={newLimit}
            /></label
          >
          <button
            type="submit"
            disabled={busy || newLimit === budget.daily_limit}
            >{m.save_daily_limit({}, { locale: $locale })}</button
          >
        </form>
        <p>
          {m.activity_email_budget_on_attempts_used_daily(
            {
              local_day: budget.local_day,
              timezone: budget.timezone,
              value: budget.attempts.toLocaleString($locale),
              value4: budget.daily_limit.toLocaleString($locale),
            },
            { locale: $locale },
          )}
        </p>
      {/if}
      <p>
        {m.not_attempted({}, { locale: $locale })}
        {delivery.unattempted.toLocaleString($locale)}.
        {m.waiting_to_retry_with_the_original_sender({}, { locale: $locale })}
        {delivery.retries.toLocaleString($locale)}.
        {m.awaiting_provider_confirmation_including_sends_in_progress(
          {},
          { locale: $locale },
        )}
        {delivery.unknown.toLocaleString($locale)}.
        {m.addresses_blocked_after_a_complaint_or_hard({}, { locale: $locale })}
        {delivery.blocked_addresses.toLocaleString($locale)}.
      </p>
      <button type="button" disabled={busy} onclick={() => update()}
        >{m.refresh_counts({}, { locale: $locale })}</button
      >
    {/if}
    {#each categories as item (item.category)}
      <label
        ><input
          type="checkbox"
          checked={admin ? item.allowed : item.subscribed}
          disabled={busy || (!admin && !item.allowed)}
          onchange={(e) =>
            update({
              category: item.category,
              enabled: e.currentTarget.checked,
            })}
        />{names[item.category]}</label
      >
    {/each}
  {/if}
  {#if message}<p role="status">{message}</p>{/if}
  {#if !categories && !busy}<button onclick={() => update()}
      >{m.load_preferences({}, { locale: $locale })}</button
    >{/if}
</details>
