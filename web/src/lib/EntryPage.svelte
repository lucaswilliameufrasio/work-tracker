<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import SignupChallenge from './SignupChallenge.svelte';
  import {
    completePuxiriSetup,
    confirmEmail,
    requestLocalSignup,
    completeLocalSignup,
    EntryRequestError,
    entryFailureMessage,
    loginPuxiri,
    registerPuxiri,
    resetPassword,
    requestPasswordReset,
    startMuiraLogin,
    startMuiraSetup,
    startSetupAuthenticator,
    type InstallationStatus,
    type SetupAuthenticator,
  } from './entry.ts';

  let { status }: { status: InstallationStatus } = $props();

  type Provider = 'muira' | 'puxiri';
  type SubmitState =
    | { type: 'idle' }
    | { type: 'submitting' }
    | { type: 'rejected'; message: () => string };

  // Muira is optional: nothing configures it before setup, so the
  // installation's own password is the default.
  let provider = $state<Provider>('puxiri');
  // Setup is split in short steps; values stay bound across steps. With a
  // password, step 3 starts the authenticator, step 4 confirms its code and
  // creates everything at once, and step 5 shows the recovery codes.
  type SetupStep = 1 | 2 | 3 | 4 | 5;
  let setupStep = $state<SetupStep>(1);
  let heading = $state<HTMLElement>();
  let codeInput = $state<HTMLElement>();
  let restartButton = $state<HTMLElement>();
  const setupSteps = $derived([
    m.setup_step_organization({}, { locale: $locale }),
    m.setup_step_sign_in({}, { locale: $locale }),
    m.setup_step_account({}, { locale: $locale }),
    ...(provider === 'puxiri'
      ? [
          m.setup_step_authenticator({}, { locale: $locale }),
          m.setup_step_recovery_codes({}, { locale: $locale }),
        ]
      : []),
  ]);
  const lastFormStep = $derived(provider === 'puxiri' ? 4 : 3);

  function goToStep(next: SetupStep) {
    setupStep = next;
    submitState = { type: 'idle' };
    void tick().then(() => (next === 4 ? codeInput : heading)?.focus());
  }

  // The key, handle and recovery codes live only in this component's memory:
  // never in the URL, localStorage or sessionStorage. Reloading drops them,
  // and setup restarts with the same setup token.
  let authenticator = $state<SetupAuthenticator | undefined>(undefined);
  let authenticatorFor = '';
  let authenticatorCode = $state('');
  let authenticatorError = $state(false);
  let keyCopied = $state(false);
  let recoveryCodes = $state<string[]>([]);
  let codesCopied = $state(false);
  let codesSaved = $state(false);
  const groupedSecret = $derived(
    authenticator?.secret.match(/.{1,4}/g)?.join(' ') ?? '',
  );

  async function newAuthenticator(): Promise<void> {
    authenticator = await startSetupAuthenticator(
      { setup_token: setupToken, email },
      controller.signal,
    );
    authenticatorFor = `${setupToken}\n${email}`;
    authenticatorCode = '';
    keyCopied = false;
  }

  async function restartAuthenticator(): Promise<void> {
    submitState = { type: 'submitting' };
    try {
      await newAuthenticator();
      submitState = { type: 'idle' };
      void tick().then(() => codeInput?.focus());
    } catch (error) {
      if (!controller.signal.aborted) submitState = rejected(error);
    }
  }

  async function copy(text: string, done: () => void): Promise<void> {
    try {
      await globalThis.navigator.clipboard.writeText(text);
      done();
    } catch {
      // The text stays visible and selectable.
    }
  }

  // Warn before leaving while the recovery codes are the only copy.
  $effect(() => {
    if (setupStep !== 5 || codesSaved) return;
    const warn = (event: { preventDefault(): void }) => event.preventDefault();
    globalThis.addEventListener('beforeunload', warn);
    return () => globalThis.removeEventListener('beforeunload', warn);
  });
  let submitState = $state<SubmitState>({ type: 'idle' });
  let failure = $state<string | undefined>(undefined);
  let setupToken = $state('');
  let mode = $state<
    | 'login'
    | 'register'
    | 'reset'
    | 'request'
    | 'verify'
    | 'signupRequest'
    | 'signup'
  >('login');
  let verificationToken = $state('');
  let registering = $derived(mode === 'register');
  let resetting = $derived(mode === 'reset');
  let notice = $state('');
  let invitationToken = $state('');
  let organizationName = $state('');
  let timezone = $state('America/Sao_Paulo');
  let displayName = $state('');
  let email = $state('');
  let password = $state('');
  let totp = $state('');
  let issuer = $state('');
  let clientId = $state('');
  let clientSecret = $state('');
  const controller = new AbortController();
  let captchaToken = $state('');
  let captchaAttempt = $state(0);
  let loginChallengeRequired = $state(false);
  let challenge = $derived(
    mode === 'signupRequest'
      ? status.signup_captcha
      : mode === 'request'
        ? status.recovery_captcha
        : mode === 'login' && loginChallengeRequired
          ? status.login_captcha
          : undefined,
  );

  function changeMode(next: typeof mode) {
    captchaToken = '';
    mode = next;
    verificationToken = '';
    password = '';
    totp = '';
    invitationToken = '';
    notice = '';
    submitState = { type: 'idle' };
  }

  onMount(() => {
    failure = entryFailureMessage(globalThis.location.search);
    return () => controller.abort();
  });

  function rejected(error: unknown): SubmitState {
    if (error instanceof EntryRequestError) {
      if (mode === 'login' && error.code === 'captcha_rejected')
        return {
          type: 'rejected',
          message: status.login_captcha
            ? () =>
                m.complete_the_challenge_before_trying_to_sign(
                  {},
                  { locale: $locale },
                )
            : () =>
                m.reload_the_page_to_check_the_sign({}, { locale: $locale }),
        };
      if (
        mode === 'request' &&
        (error.code === 'captcha_changed' || error.code === 'captcha_rejected')
      )
        return {
          type: 'rejected',
          message: () =>
            m.reload_the_page_and_complete_verification_to(
              {},
              { locale: $locale },
            ),
        };
      if (mode === 'signupRequest' && error.code === 'captcha_changed') {
        return {
          type: 'rejected',
          message: () =>
            m.signup_settings_changed_reload_the_page_before(
              {},
              { locale: $locale },
            ),
        };
      }
      if (mode === 'signupRequest' && error.code === 'captcha_rejected') {
        return {
          type: 'rejected',
          message: () =>
            m.signup_verification_was_rejected_reload_the_page(
              {},
              { locale: $locale },
            ),
        };
      }
      if (error.code === 'authenticator_code_rejected')
        return {
          type: 'rejected',
          message: () =>
            m.setup_authenticator_code_rejected({}, { locale: $locale }),
        };
      if (error.code === 'authenticator_enrollment_expired')
        return {
          type: 'rejected',
          message: () =>
            m.setup_authenticator_key_expired({}, { locale: $locale }),
        };
      if (error.status === 401) {
        return {
          type: 'rejected',
          message: () =>
            m.these_details_were_not_accepted({}, { locale: $locale }),
        };
      }
      if (
        error.status === 409 &&
        (error.code === 'authenticator_required' || status.setup_required)
      ) {
        return {
          type: 'rejected',
          message: status.setup_required
            ? () =>
                m.this_installation_cannot_be_set_up_again(
                  {},
                  { locale: $locale },
                )
            : () =>
                m.to_sign_in_as_an_administrator_enable(
                  {},
                  { locale: $locale },
                ),
        };
      }
      if (error.status === 422) {
        return {
          type: 'rejected',
          message: () =>
            m.check_the_fields_and_try_again({}, { locale: $locale }),
        };
      }
      if (error.status === 429)
        return {
          type: 'rejected',
          message: status.setup_required
            ? () =>
                m.setup_authenticator_too_many_attempts({}, { locale: $locale })
            : () =>
                m.too_many_sign_in_attempts_wait_before(
                  {},
                  { locale: $locale },
                ),
        };
      if (error.status === 503) {
        return {
          type: 'rejected',
          message: () =>
            m.this_installation_is_temporarily_unavailable(
              {},
              { locale: $locale },
            ),
        };
      }
    }
    return {
      type: 'rejected',
      message: () => m.could_not_complete_the_request({}, { locale: $locale }),
    };
  }

  async function submit(): Promise<void> {
    if (status.setup_required && setupStep < 3) {
      goToStep(setupStep === 1 ? 2 : 3);
      return;
    }
    if (status.setup_required && setupStep === 5) {
      // The session already exists; the checkbox is required by the form.
      if (codesSaved) globalThis.location.assign('/projects');
      return;
    }
    submitState = { type: 'submitting' };
    try {
      if (status.setup_required) {
        const organizationLocale = $locale;
        if (provider === 'puxiri' && setupStep === 3) {
          // Keep the key already added to the app when only the name or
          // password changed; a new token or email needs a new key.
          if (!authenticator || authenticatorFor !== `${setupToken}\n${email}`)
            await newAuthenticator();
          goToStep(4);
          return;
        }
        if (provider === 'muira') {
          const url = await startMuiraSetup(
            {
              setup_token: setupToken,
              organization_name: organizationName,
              locale: organizationLocale,
              timezone,
              display_name: displayName,
              email,
              issuer,
              client_id: clientId,
              client_secret: clientSecret,
            },
            controller.signal,
          );
          globalThis.location.assign(url);
          return;
        }
        if (!authenticator) {
          goToStep(3);
          return;
        }
        recoveryCodes = await completePuxiriSetup(
          {
            setup_token: setupToken,
            organization_name: organizationName,
            locale: organizationLocale,
            timezone,
            display_name: displayName,
            email,
            password,
            enrollment: authenticator.enrollment,
            totp: authenticatorCode,
          },
          controller.signal,
        );
        authenticator = undefined;
        authenticatorCode = '';
        setupToken = '';
        password = '';
        goToStep(5);
        return;
      }
      if (mode === 'verify') {
        await confirmEmail(verificationToken, controller.signal);
        changeMode('login');
        notice = m.email_confirmed({}, { locale: $locale });
        return;
      }
      if (status.login === 'muira') {
        const url = await startMuiraLogin(controller.signal);
        globalThis.location.assign(url);
        return;
      }
      if (mode === 'signupRequest') {
        await requestLocalSignup(
          email,
          controller.signal,
          captchaToken || undefined,
        );
        changeMode('signup');
        notice = m.if_the_address_can_receive_the_message(
          {},
          { locale: $locale },
        );
        return;
      }
      if (mode === 'signup') {
        await completeLocalSignup(
          invitationToken,
          displayName,
          password,
          controller.signal,
        );
        changeMode('login');
        notice = m.your_signup_is_pending_approval_once_you(
          {},
          { locale: $locale },
        );
        return;
      }
      if (resetting) {
        await resetPassword(invitationToken, password, controller.signal);
        changeMode('login');
        notice = m.password_reset_sign_in_with_your_new(
          {},
          { locale: $locale },
        );
        return;
      }
      if (mode === 'request') {
        await requestPasswordReset(
          email,
          controller.signal,
          captchaToken || undefined,
        );
        changeMode('reset');
        notice = m.if_the_address_can_receive_the_message_2(
          {},
          { locale: $locale },
        );
        return;
      }
      if (registering) {
        await registerPuxiri(
          invitationToken,
          displayName,
          password,
          controller.signal,
        );
      } else {
        await loginPuxiri(
          email,
          password,
          controller.signal,
          totp || undefined,
          invitationToken || undefined,
          captchaToken || undefined,
        );
      }
      globalThis.location.assign('/itens');
    } catch (error) {
      if (
        mode === 'login' &&
        error instanceof EntryRequestError &&
        error.code === 'captcha_rejected'
      )
        loginChallengeRequired = true;
      if (
        mode === 'signupRequest' ||
        mode === 'request' ||
        loginChallengeRequired
      ) {
        captchaToken = '';
        captchaAttempt++;
      }
      if (!controller.signal.aborted) {
        submitState = rejected(error);
        authenticatorError =
          error instanceof EntryRequestError &&
          (error.code === 'authenticator_code_rejected' ||
            error.code === 'authenticator_enrollment_expired' ||
            error.status === 429);
        if (setupStep === 4 && error instanceof EntryRequestError) {
          if (error.code === 'authenticator_enrollment_expired')
            authenticator = undefined;
          authenticatorCode = '';
          void tick().then(() => (codeInput ?? restartButton)?.focus());
        }
      }
    }
  }
</script>

<section class="entry" aria-labelledby="entry-title">
  {#if status.setup_required}
    <ol class="steps">
      {#each setupSteps as label, index (label)}
        <li
          aria-current={setupStep === index + 1 ? 'step' : undefined}
          class:done={setupStep > index + 1}
        >
          <span class="step-number" aria-hidden="true"
            >{setupStep > index + 1 ? '✓' : index + 1}</span
          >
          {label}
        </li>
      {/each}
    </ol>
    <p class="step-count">
      {m.setup_step_of(
        { current: setupStep, total: setupSteps.length },
        { locale: $locale },
      )}
    </p>
  {/if}
  <h1 id="entry-title" bind:this={heading} tabindex="-1">
    {status.setup_required
      ? setupSteps[setupStep - 1]
      : mode === 'signupRequest'
        ? m.request_signup({}, { locale: $locale })
        : mode === 'signup'
          ? m.complete_signup({}, { locale: $locale })
          : mode === 'verify'
            ? m.confirm_email({}, { locale: $locale })
            : mode === 'request'
              ? m.recover_password({}, { locale: $locale })
              : resetting
                ? m.reset_password({}, { locale: $locale })
                : registering
                  ? m.create_an_account_with_an_invitation(
                      {},
                      { locale: $locale },
                    )
                  : m.sign_in_2({}, { locale: $locale })}
  </h1>
  {#if status.setup_required && setupStep === 1}
    <p class="intro">{m.setup_intro({}, { locale: $locale })}</p>
  {:else if status.setup_required && setupStep === 2}
    <p class="intro">{m.setup_sign_in_hint({}, { locale: $locale })}</p>
  {:else if status.setup_required && setupStep === 3}
    <p class="intro">{m.setup_account_hint({}, { locale: $locale })}</p>
  {:else if status.setup_required && setupStep === 4}
    <p class="intro">
      {m.setup_authenticator_hint({}, { locale: $locale })}
    </p>
  {:else if status.setup_required}
    <p class="intro">
      {m.setup_recovery_codes_hint({}, { locale: $locale })}
    </p>
  {:else if status.login === 'muira'}
    <p class="intro">
      {m.muira_verifies_your_identity_puxiri_decides_what(
        {},
        { locale: $locale },
      )}
    </p>
  {/if}
  {#if failure !== undefined}
    <p role="alert">{failure}</p>
  {/if}
  {#if submitState.type === 'rejected'}
    <p role="alert">{submitState.message()}</p>
  {/if}
  {#if notice}<p role="status">{notice}</p>{/if}
  <form
    onsubmit={(event) => {
      event.preventDefault();
      void submit();
    }}
  >
    {#if status.setup_required && setupStep === 1}
      <label>
        {m.setup_token({}, { locale: $locale })}
        <input
          name="setup_token"
          autocomplete="off"
          aria-describedby="setup-token-hint"
          required
          bind:value={setupToken}
        />
        <span class="field-hint" id="setup-token-hint"
          >{m.setup_token_hint({}, { locale: $locale })}</span
        >
      </label>
      <label>
        {m.organization_name({}, { locale: $locale })}
        <input
          name="organization_name"
          required
          bind:value={organizationName}
        />
      </label>
      <div class="field-row">
        <label>
          {m.language({}, { locale: $locale })}
          <select name="locale" bind:value={$locale}>
            <option value="pt-BR">Português (Brasil)</option>
            <option value="en">English</option>
          </select>
        </label>
        <label>
          {m.time_zone({}, { locale: $locale })}
          <input name="timezone" required bind:value={timezone} />
        </label>
      </div>
    {:else if status.setup_required && setupStep === 2}
      <fieldset class="choices">
        <legend class="visually-hidden"
          >{m.how_people_will_sign_in({}, { locale: $locale })}</legend
        >
        <label class="choice">
          <input
            type="radio"
            name="provider"
            value="puxiri"
            required
            bind:group={provider}
          />
          <span>
            <strong
              >{m.password_for_this_installation(
                {},
                { locale: $locale },
              )}</strong
            >
            <span>{m.setup_password_option({}, { locale: $locale })}</span>
          </span>
        </label>
        <label class="choice">
          <input
            type="radio"
            name="provider"
            value="muira"
            required
            bind:group={provider}
          />
          <span>
            <strong
              >Muira <span class="optional"
                >{m.optional({}, { locale: $locale })}</span
              ></strong
            >
            <span>{m.setup_muira_option({}, { locale: $locale })}</span>
          </span>
        </label>
      </fieldset>
      {#if provider === 'muira'}
        <p class="hint">
          {m.muira_verifies_your_identity_puxiri_decides_what(
            {},
            { locale: $locale },
          )}
        </p>
        <label>
          {m.muira_issuer({}, { locale: $locale })}
          <input name="issuer" type="url" required bind:value={issuer} />
        </label>
        <label>
          {m.client_id({}, { locale: $locale })}
          <input name="client_id" required bind:value={clientId} />
        </label>
        <label>
          {m.client_secret({}, { locale: $locale })}
          <input
            name="client_secret"
            type="password"
            autocomplete="off"
            required
            bind:value={clientSecret}
          />
        </label>
      {/if}
    {:else if status.setup_required && setupStep === 4}
      {#if authenticator}
        <div class="enrollment">
          <svg
            class="qr"
            role="img"
            aria-labelledby="setup-qr-title"
            viewBox="0 0 {authenticator.qr_code.size} {authenticator.qr_code
              .size}"
          >
            <title id="setup-qr-title"
              >{m.setup_authenticator_qr_alt({}, { locale: $locale })}</title
            >
            <rect
              width={authenticator.qr_code.size}
              height={authenticator.qr_code.size}
            />
            <path d={authenticator.qr_code.path} />
          </svg>
          <div class="manual-key">
            <span class="key-label" id="setup-key-label"
              >{m.setup_authenticator_manual_key({}, { locale: $locale })}</span
            >
            <code class="secret" aria-labelledby="setup-key-label"
              >{groupedSecret}</code
            >
            <span class="field-hint"
              >{m.setup_authenticator_key_details(
                {},
                { locale: $locale },
              )}</span
            >
            <button
              type="button"
              onclick={() =>
                authenticator &&
                copy(authenticator.secret, () => (keyCopied = true))}
              >{m.setup_authenticator_copy_key({}, { locale: $locale })}</button
            >
            {#if keyCopied}<span role="status" class="field-hint"
                >{m.setup_copied({}, { locale: $locale })}</span
              >{/if}
          </div>
        </div>
        <label>
          {m.setup_authenticator_code({}, { locale: $locale })}
          <input
            name="authenticator_code"
            bind:this={codeInput}
            bind:value={authenticatorCode}
            inputmode="numeric"
            pattern={'[0-9]{6}'}
            minlength="6"
            maxlength="6"
            autocomplete="one-time-code"
            aria-describedby="setup-code-hint"
            required
          />
          <span class="field-hint" id="setup-code-hint"
            >{m.setup_authenticator_code_hint({}, { locale: $locale })}</span
          >
        </label>
      {:else}
        <button
          type="button"
          class="restart"
          bind:this={restartButton}
          disabled={submitState.type === 'submitting'}
          onclick={() => void restartAuthenticator()}
          >{m.setup_authenticator_new_key({}, { locale: $locale })}</button
        >
      {/if}
      <p class="hint">
        {m.setup_authenticator_reload_hint({}, { locale: $locale })}
      </p>
    {:else if status.setup_required && setupStep === 5}
      <p class="warning" role="note">
        <strong
          >{m.setup_recovery_codes_warning({}, { locale: $locale })}</strong
        >
      </p>
      <ol
        class="recovery-codes"
        aria-label={m.setup_step_recovery_codes({}, { locale: $locale })}
      >
        {#each recoveryCodes as code (code)}
          <li><code>{code}</code></li>
        {/each}
      </ol>
      <div class="copy-row">
        <button
          type="button"
          onclick={() =>
            copy(recoveryCodes.join('\n'), () => (codesCopied = true))}
          >{m.setup_recovery_codes_copy({}, { locale: $locale })}</button
        >
        {#if codesCopied}<span role="status" class="field-hint"
            >{m.setup_copied({}, { locale: $locale })}</span
          >{/if}
      </div>
      <label class="confirm">
        <input type="checkbox" required bind:checked={codesSaved} />
        {m.setup_recovery_codes_saved({}, { locale: $locale })}
      </label>
    {:else if status.setup_required}
      <label>
        {m.your_name({}, { locale: $locale })}
        <input
          name="display_name"
          autocomplete="name"
          required
          bind:value={displayName}
        />
      </label>
      <label>
        {m.email({}, { locale: $locale })}
        <input
          name="email"
          type="email"
          autocomplete="username"
          required
          bind:value={email}
        />
      </label>
      {#if provider !== 'muira'}
        <label>
          {m.password({}, { locale: $locale })}
          <input
            name="password"
            type="password"
            autocomplete="new-password"
            required
            bind:value={password}
          />
        </label>
      {/if}
    {:else if mode === 'verify'}
      <label
        >{m.email_confirmation_token({}, { locale: $locale })}<input
          type="password"
          autocomplete="off"
          required
          bind:value={verificationToken}
        /></label
      >
    {:else if status.login === 'muira'}
      <p>
        {m.this_installation_uses_muira_to_verify_your({}, { locale: $locale })}
      </p>
    {:else}
      {#if registering || resetting || mode === 'signup'}
        <label
          >{resetting
            ? m.recovery_token({}, { locale: $locale })
            : mode === 'signup'
              ? m.signup_token({}, { locale: $locale })
              : m.invitation_token({}, { locale: $locale })}<input
            type="password"
            required
            autocomplete="off"
            bind:value={invitationToken}
          /></label
        >
        {#if registering || mode === 'signup'}<label
            >{m.your_name({}, { locale: $locale })}<input
              required
              maxlength="120"
              autocomplete="name"
              bind:value={displayName}
            /></label
          >{/if}
      {:else}
        <label>
          {m.email({}, { locale: $locale })}
          <input
            name="email"
            type="email"
            autocomplete="username"
            required
            bind:value={email}
          />
        </label>
      {/if}
      {#if mode !== 'request' && mode !== 'signupRequest'}<label>
          {m.password({}, { locale: $locale })}
          <input
            name="password"
            type="password"
            autocomplete={mode !== 'login'
              ? 'new-password'
              : 'current-password'}
            required
            bind:value={password}
          />
        </label>{/if}
      {#if mode === 'login'}<label
          >{m.authenticator_code_if_enabled({}, { locale: $locale })}<input
            bind:value={totp}
            inputmode="numeric"
            pattern={'[0-9]{6}'}
            maxlength="6"
            autocomplete="one-time-code"
            aria-describedby="lost-authenticator-hint"
          /><span class="field-hint" id="lost-authenticator-hint"
            >{m.lost_authenticator_hint({}, { locale: $locale })}</span
          ></label
        >{/if}
      {#if mode === 'login' && status.invitations_enabled !== false}<details>
          <summary
            >{m.i_have_an_account_and_received_an(
              {},
              { locale: $locale },
            )}</summary
          ><label
            >{m.token_to_join_the_organization({}, { locale: $locale })}<input
              type="password"
              autocomplete="off"
              bind:value={invitationToken}
            /></label
          >
        </details>{/if}
    {/if}
    {#if challenge}
      {#key captchaAttempt}<SignupChallenge
          config={challenge}
          action={mode === 'login'
            ? 'login'
            : mode === 'request'
              ? 'password_reset'
              : 'signup'}
          change={(token) => (captchaToken = token)}
        />{/key}
    {/if}
    <div class="form-actions">
      {#if status.setup_required && setupStep > 1 && setupStep < 5}
        <button
          type="button"
          disabled={submitState.type === 'submitting'}
          onclick={() =>
            goToStep(setupStep === 4 ? 3 : setupStep === 3 ? 2 : 1)}
          >{m.back({}, { locale: $locale })}</button
        >
      {/if}
      <button
        class="action-primary"
        type="submit"
        disabled={submitState.type === 'submitting' ||
          (!!challenge && !captchaToken) ||
          (status.setup_required && setupStep === 4 && !authenticator)}
      >
        {status.setup_required
          ? setupStep === 5
            ? m.setup_recovery_codes_continue({}, { locale: $locale })
            : setupStep === lastFormStep
              ? m.finish_setup({}, { locale: $locale })
              : m.continue({}, { locale: $locale })
          : mode === 'signup'
            ? m.complete_signup({}, { locale: $locale })
            : mode === 'signupRequest'
              ? m.send_signup_token({}, { locale: $locale })
              : mode === 'verify'
                ? m.confirm_email({}, { locale: $locale })
                : mode === 'request'
                  ? m.request_token({}, { locale: $locale })
                  : resetting
                    ? m.reset_password({}, { locale: $locale })
                    : registering
                      ? m.create_account({}, { locale: $locale })
                      : m.sign_in_2({}, { locale: $locale })}
      </button>
    </div>
    {#if status.setup_required && setupStep >= 3 && setupStep < 5 && submitState.type === 'rejected' && !authenticatorError}
      <p class="hint">
        {m.setup_failed_review_steps({}, { locale: $locale })}
      </p>
    {/if}
  </form>
  <div class="entry-actions">
    {#if !status.setup_required && status.open_registration && status.login === 'puxiri' && mode === 'login'}
      <button
        disabled={submitState.type === 'submitting'}
        onclick={() => changeMode('signupRequest')}
        >{m.request_signup({}, { locale: $locale })}</button
      >
      <button
        disabled={submitState.type === 'submitting'}
        onclick={() => changeMode('signup')}
        >{m.i_have_a_signup_token({}, { locale: $locale })}</button
      >
    {/if}
    {#if !status.setup_required && mode === 'login'}<button
        disabled={submitState.type === 'submitting'}
        onclick={() => changeMode('verify')}
        >{m.i_have_an_email_confirmation_token({}, { locale: $locale })}</button
      >{/if}
    {#if status.login === 'muira' && mode === 'verify'}<button
        disabled={submitState.type === 'submitting'}
        onclick={() => changeMode('login')}
        >{m.back_to_sign_in({}, { locale: $locale })}</button
      >{/if}
    {#if !status.setup_required && status.login === 'puxiri'}
      {#if mode !== 'login' || status.invitations_enabled !== false}<button
          disabled={submitState.type === 'submitting'}
          onclick={() => changeMode(mode === 'login' ? 'register' : 'login')}
          >{mode !== 'login'
            ? m.back_to_sign_in({}, { locale: $locale })
            : m.i_have_an_invitation({}, { locale: $locale })}</button
        >{/if}
      {#if mode === 'login'}<button
          disabled={submitState.type === 'submitting'}
          onclick={() => changeMode('request')}
          >{m.forgot_my_password({}, { locale: $locale })}</button
        ><button
          disabled={submitState.type === 'submitting'}
          onclick={() => changeMode('reset')}
          >{m.i_have_a_recovery_token({}, { locale: $locale })}</button
        >{/if}
    {/if}
  </div>
  {#if !status.setup_required && status.invitations_enabled === false}<p>
      {m.signup_by_invitation_is_suspended_existing_members(
        {},
        { locale: $locale },
      )}
    </p>{/if}
  <p class="hint">
    {m.do_not_use_real_data_in_this({}, { locale: $locale })}
  </p>
</section>

<style>
  .entry {
    max-width: 30rem;
  }

  h1:focus {
    outline: none;
  }

  .steps {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 16px;
    margin: 0 0 6px;
    padding: 0;
    list-style: none;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .steps li {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .steps li[aria-current='step'] {
    color: var(--text);
    font-weight: 550;
  }

  .step-number {
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    border: 1px solid var(--border);
    border-radius: 50%;
    font-size: 0.6875rem;
    font-variant-numeric: tabular-nums;
  }

  .steps li[aria-current='step'] .step-number {
    border-color: transparent;
    color: var(--on-primary);
    background: var(--primary);
  }

  .steps li.done .step-number {
    border-color: transparent;
    background: var(--surface-hover);
  }

  .step-count {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  h1 {
    margin-top: 24px;
  }

  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  fieldset {
    margin: 16px 0 0;
    padding: 0;
    border: 0;
  }

  .choices {
    display: grid;
    gap: 8px;
  }

  label {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 16px;
    font-weight: 500;
  }

  .choices label.choice {
    flex-direction: row;
    align-items: flex-start;
    gap: 12px;
    margin: 0;
    padding: 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
    background: var(--surface-raised);
    cursor: pointer;
  }

  .choices label.choice:has(input:checked) {
    border-color: var(--primary);
    background: var(--primary-soft);
  }

  .choice input {
    margin-top: 3px;
  }

  .choice > span {
    display: grid;
    gap: 2px;
  }

  .optional {
    color: var(--muted);
    font-weight: 400;
  }

  .choice > span > span {
    color: var(--muted);
    font-weight: 400;
    line-height: 1.5;
  }

  .field-row {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr));
    gap: 0 12px;
  }

  .field-hint {
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 400;
  }

  details {
    margin-top: 16px;
  }

  .enrollment {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 11rem), 1fr));
    gap: 16px;
    align-items: start;
    margin-top: 16px;
  }

  /* Scanners need dark modules on a light field in both themes. */
  .qr {
    display: block;
    width: 100%;
    max-width: 14rem;
    height: auto;
    border-radius: var(--radius-panel);
  }

  .qr rect {
    fill: #fff;
  }

  .qr path {
    fill: #000;
  }

  .manual-key {
    display: grid;
    gap: 6px;
    justify-items: start;
  }

  .key-label {
    font-weight: 500;
  }

  .secret {
    font-size: 0.9375rem;
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.04em;
    overflow-wrap: anywhere;
    user-select: all;
  }

  .restart {
    margin-top: 16px;
  }

  .warning {
    margin: 16px 0 0;
    color: var(--warning);
  }

  .recovery-codes {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 11rem), 1fr));
    gap: 6px 16px;
    margin: 16px 0 0;
    padding-left: 1.5rem;
    font-variant-numeric: tabular-nums;
  }

  .recovery-codes code {
    overflow-wrap: anywhere;
    user-select: all;
  }

  .copy-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-top: 16px;
  }

  label.confirm {
    flex-direction: row;
    align-items: flex-start;
    gap: 8px;
  }

  .confirm input {
    margin-top: 3px;
  }

  .form-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 24px;
    padding-top: 16px;
    border-top: 1px solid var(--border);
  }

  .form-actions .action-primary {
    min-width: min(100%, 8rem);
  }

  .entry-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 12px;
    margin-block: 16px;
  }

  .entry-actions button {
    min-height: var(--target);
    padding-inline: 0;
    border: 0;
    color: var(--primary);
    background: none;
    font-weight: 500;
  }

  .entry-actions button:hover:not(:disabled) {
    border: 0;
    background: none;
    color: var(--primary-hover);
    text-decoration: underline;
  }

  .entry-actions:empty {
    display: none;
  }
</style>
