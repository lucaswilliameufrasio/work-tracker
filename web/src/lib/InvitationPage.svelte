<script lang="ts">
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
</script>

<main>
  {#if globalThis.location.search === '?aguardando=1'}
    <h1>{m.signup_pending_approval({}, { locale: $locale })}</h1>
    <p>
      {m.muira_verified_your_email_address_once_an({}, { locale: $locale })}
    </p>
  {:else}
    <h1>{m.invitation_required({}, { locale: $locale })}</h1>
    <p class="intro">
      {m.you_signed_in_with_muira_but_this({}, { locale: $locale })}
    </p>
  {/if}
  <p>
    <a href="/">{m.back({}, { locale: $locale })}</a>
  </p>
</main>
