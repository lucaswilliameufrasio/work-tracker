<script lang="ts">
  import { onMount } from 'svelte';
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
    type InstallationStatus,
  } from './entry.ts';

  let { status }: { status: InstallationStatus } = $props();

  type Provider = 'muira' | 'puxiri';
  type SubmitState =
    | { type: 'idle' }
    | { type: 'submitting' }
    | { type: 'rejected'; message: string };

  let provider = $state<Provider>('muira');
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
  let locale = $state<'pt-BR' | 'en'>('pt-BR');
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
            ? 'Resolva o desafio antes de entrar novamente.'
            : 'Recarregue a página para verificar os requisitos de entrada.',
        };
      if (
        mode === 'request' &&
        (error.code === 'captcha_changed' || error.code === 'captcha_rejected')
      )
        return {
          type: 'rejected',
          message:
            'Recarregue a página e faça a verificação para solicitar a recuperação.',
        };
      if (mode === 'signupRequest' && error.code === 'captcha_changed') {
        return {
          type: 'rejected',
          message:
            'A configuração de cadastro mudou. Recarregue a página antes de solicitar outro token.',
        };
      }
      if (mode === 'signupRequest' && error.code === 'captcha_rejected') {
        return {
          type: 'rejected',
          message:
            'A verificação de cadastro não foi aceita. Recarregue a página e resolva um novo desafio.',
        };
      }
      if (error.status === 401) {
        return {
          type: 'rejected',
          message: 'Esses dados não foram aceitos.',
        };
      }
      if (
        error.status === 409 &&
        (error.code === 'authenticator_required' || status.setup_required)
      ) {
        return {
          type: 'rejected',
          message: status.setup_required
            ? 'Esta instalação não aceita outro setup agora.'
            : 'Para entrar como administrador, ative o autenticador no servidor com puxiri enroll-totp.',
        };
      }
      if (error.status === 422) {
        return {
          type: 'rejected',
          message: 'Confira os campos e tente de novo.',
        };
      }
      if (error.status === 429)
        return {
          type: 'rejected',
          message:
            'Muitas tentativas de entrada. Aguarde antes de tentar novamente.',
        };
      if (error.status === 503) {
        return {
          type: 'rejected',
          message: 'A instalação está temporariamente indisponível.',
        };
      }
    }
    return {
      type: 'rejected',
      message: 'Não foi possível concluir o acesso.',
    };
  }

  async function submit(): Promise<void> {
    submitState = { type: 'submitting' };
    try {
      if (status.setup_required) {
        if (provider === 'muira') {
          const url = await startMuiraSetup(
            {
              setup_token: setupToken,
              organization_name: organizationName,
              locale,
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
        await completePuxiriSetup(
          {
            setup_token: setupToken,
            organization_name: organizationName,
            locale,
            timezone,
            display_name: displayName,
            email,
            password,
          },
          controller.signal,
        );
        globalThis.location.assign('/projects');
        return;
      }
      if (mode === 'verify') {
        await confirmEmail(verificationToken, controller.signal);
        changeMode('login');
        notice = 'E-mail confirmado.';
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
        notice =
          'Se o endereço puder receber a mensagem, enviaremos um token de cadastro válido por 30 minutos.';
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
        notice =
          'Cadastro aguardando aprovação. Após receber um convite, use sua senha e o token do convite para entrar.';
        return;
      }
      if (resetting) {
        await resetPassword(invitationToken, password, controller.signal);
        changeMode('login');
        notice = 'Senha redefinida. Entre com a nova senha.';
        return;
      }
      if (mode === 'request') {
        await requestPasswordReset(
          email,
          controller.signal,
          captchaToken || undefined,
        );
        changeMode('reset');
        notice =
          'Se o endereço puder receber a mensagem, enviaremos um token válido por 30 minutos.';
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
      globalThis.location.assign('/projects');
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
      }
    }
  }
</script>

<section class="entry" aria-labelledby="entry-title">
  <h2 id="entry-title">
    {status.setup_required
      ? 'Configurar a instalação'
      : mode === 'signupRequest'
        ? 'Solicitar cadastro'
        : mode === 'signup'
          ? 'Concluir cadastro'
          : mode === 'verify'
            ? 'Confirmar e-mail'
            : mode === 'request'
              ? 'Recuperar senha'
              : resetting
                ? 'Redefinir senha'
                : registering
                  ? 'Criar conta por convite'
                  : 'Entrar'}
  </h2>
  <p>
    O Muira confirma quem é a pessoa. O Puxiri decide o que ela pode ver. Sem
    convite, a entrada pelo Muira não abre projetos.
  </p>
  {#if failure !== undefined}
    <p role="alert">{failure}</p>
  {/if}
  {#if submitState.type === 'rejected'}
    <p role="alert">{submitState.message}</p>
  {/if}
  {#if notice}<p role="status">{notice}</p>{/if}
  <form
    onsubmit={(event) => {
      event.preventDefault();
      void submit();
    }}
  >
    {#if status.setup_required}
      <fieldset>
        <legend>Como as pessoas vão entrar</legend>
        <label>
          <input
            type="radio"
            name="provider"
            value="muira"
            bind:group={provider}
          />
          Muira
        </label>
        <label>
          <input
            type="radio"
            name="provider"
            value="puxiri"
            bind:group={provider}
          />
          Senha desta instalação
        </label>
      </fieldset>
      <label>
        Token de setup
        <input
          name="setup_token"
          autocomplete="off"
          required
          bind:value={setupToken}
        />
      </label>
      <label>
        Nome da organização
        <input
          name="organization_name"
          required
          bind:value={organizationName}
        />
      </label>
      <label>
        Idioma
        <select name="locale" bind:value={locale}>
          <option value="pt-BR">Português (Brasil)</option>
          <option value="en">English</option>
        </select>
      </label>
      <label>
        Fuso horário
        <input name="timezone" required bind:value={timezone} />
      </label>
      <label>
        Seu nome
        <input
          name="display_name"
          autocomplete="name"
          required
          bind:value={displayName}
        />
      </label>
      <label>
        E-mail
        <input
          name="email"
          type="email"
          autocomplete="username"
          required
          bind:value={email}
        />
      </label>
      {#if provider === 'muira'}
        <label>
          Emissor do Muira
          <input name="issuer" type="url" required bind:value={issuer} />
        </label>
        <label>
          Identificador do cliente
          <input name="client_id" required bind:value={clientId} />
        </label>
        <label>
          Segredo do cliente
          <input
            name="client_secret"
            type="password"
            autocomplete="off"
            required
            bind:value={clientSecret}
          />
        </label>
      {:else}
        <label>
          Senha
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
        >Token de confirmação de e-mail<input
          type="password"
          autocomplete="off"
          required
          bind:value={verificationToken}
        /></label
      >
    {:else if status.login === 'muira'}
      <p>A instalação usa o Muira para confirmar a sua identidade.</p>
    {:else}
      {#if registering || resetting || mode === 'signup'}
        <label
          >{resetting
            ? 'Token de recuperação'
            : mode === 'signup'
              ? 'Token de cadastro'
              : 'Token do convite'}<input
            type="password"
            required
            autocomplete="off"
            bind:value={invitationToken}
          /></label
        >
        {#if registering || mode === 'signup'}<label
            >Seu nome<input
              required
              maxlength="120"
              autocomplete="name"
              bind:value={displayName}
            /></label
          >{/if}
      {:else}
        <label>
          E-mail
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
          Senha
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
          >Código do autenticador (se ativado)<input
            bind:value={totp}
            inputmode="numeric"
            pattern={'[0-9]{6}'}
            maxlength="6"
            autocomplete="one-time-code"
          /></label
        >{/if}
      {#if mode === 'login' && status.invitations_enabled !== false}<details>
          <summary>Já tenho conta e recebi um convite</summary><label
            >Token para entrar na organização<input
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
    <button
      type="submit"
      disabled={submitState.type === 'submitting' ||
        (!!challenge && !captchaToken)}
    >
      {status.setup_required
        ? 'Continuar'
        : mode === 'signup'
          ? 'Concluir cadastro'
          : mode === 'signupRequest'
            ? 'Enviar token de cadastro'
            : mode === 'verify'
              ? 'Confirmar e-mail'
              : mode === 'request'
                ? 'Solicitar token'
                : resetting
                  ? 'Redefinir senha'
                  : registering
                    ? 'Criar conta'
                    : 'Entrar'}
    </button>
  </form>
  {#if !status.setup_required && status.open_registration && status.login === 'puxiri' && mode === 'login'}
    <button
      disabled={submitState.type === 'submitting'}
      onclick={() => changeMode('signupRequest')}>Solicitar cadastro</button
    >
    <button
      disabled={submitState.type === 'submitting'}
      onclick={() => changeMode('signup')}>Tenho um token de cadastro</button
    >
  {/if}
  {#if !status.setup_required && mode === 'login'}<button
      disabled={submitState.type === 'submitting'}
      onclick={() => changeMode('verify')}
      >Tenho um token de confirmação de e-mail</button
    >{/if}
  {#if status.login === 'muira' && mode === 'verify'}<button
      disabled={submitState.type === 'submitting'}
      onclick={() => changeMode('login')}>Voltar ao login</button
    >{/if}
  {#if !status.setup_required && status.login === 'puxiri'}
    {#if mode !== 'login' || status.invitations_enabled !== false}<button
        disabled={submitState.type === 'submitting'}
        onclick={() => changeMode(mode === 'login' ? 'register' : 'login')}
        >{mode !== 'login' ? 'Voltar ao login' : 'Tenho um convite'}</button
      >{/if}
    {#if mode === 'login'}<button
        disabled={submitState.type === 'submitting'}
        onclick={() => changeMode('request')}>Esqueci minha senha</button
      ><button
        disabled={submitState.type === 'submitting'}
        onclick={() => changeMode('reset')}
        >Tenho um token de recuperação</button
      >{/if}
  {/if}
  {#if !status.setup_required && status.invitations_enabled === false}<p>
      O cadastro por convite está suspenso. Quem já participa pode entrar
      normalmente.
    </p>{/if}
  <p>Não use dados reais nesta versão.</p>
</section>

<style>
  .entry {
    margin-top: 32px;
    padding: 20px;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 8px;
  }
  fieldset {
    border: 1px solid var(--border);
    border-radius: 8px;
    margin: 16px 0;
  }
  label {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 14px;
    font-weight: 600;
    margin-top: 16px;
  }
  input,
  select {
    font: inherit;
    min-height: 44px;
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 8px 12px;
    background: var(--surface);
    color: var(--text);
  }
  input:focus-visible,
  select:focus-visible {
    outline: 3px solid var(--primary);
    outline-offset: 4px;
  }
</style>
