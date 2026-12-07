<script lang="ts">
  import { onMount } from 'svelte';
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import type { InstallationStatus } from './entry';
  type Widget = {
    render: (
      node: HTMLElement,
      options: Record<string, unknown>,
    ) => string | number;
    remove?: (id: string | number) => void;
    reset: (id: string | number) => void;
  };
  let {
    config,
    action,
    change,
  }: {
    config: NonNullable<InstallationStatus['signup_captcha']>;
    action: 'signup' | 'password_reset' | 'login';
    change: (token: string) => void;
  } = $props();
  let container: HTMLElement;
  let failed = $state(false);
  onMount(() => {
    const apis = globalThis as typeof globalThis & {
      turnstile?: Widget;
      hcaptcha?: Widget;
      grecaptcha?: Widget;
      puxiriChallengeReady?: () => void;
    };
    const sdk = () =>
      config.provider === 'recaptcha_v2'
        ? apis.grecaptcha
        : apis[config.provider];
    let widget: Widget | undefined;
    let id: string | number | undefined;
    let mounted = true;
    let script: ReturnType<typeof createScript> | undefined;
    function createScript() {
      return document.createElement('script');
    }
    const unavailable = () => {
      if (mounted) {
        change('');
        failed = true;
      }
    };
    const render = () => {
      widget = sdk();
      if (!mounted || !widget) return;
      try {
        id = widget.render(container, {
          sitekey: config.sitekey,
          ...(config.provider === 'turnstile'
            ? { action, language: config.language ?? 'auto' }
            : {}),
          callback: (value: string) => {
            if (mounted) {
              failed = false;
              change(value);
            }
          },
          'expired-callback': () => {
            if (mounted) change('');
          },
          'error-callback': unavailable,
        });
      } catch {
        unavailable();
      }
    };
    if (sdk()?.render) {
      render();
    } else {
      const urls = {
        turnstile: 'https://challenges.cloudflare.com/turnstile/v0/api.js',
        hcaptcha: 'https://js.hcaptcha.com/1/api.js',
        recaptcha_v2: 'https://www.google.com/recaptcha/api.js',
      };
      apis.puxiriChallengeReady = render;
      script = createScript();
      script.src = `${urls[config.provider]}?render=explicit&onload=puxiriChallengeReady`;
      if (config.language && config.provider !== 'turnstile') {
        const language =
          config.provider === 'hcaptcha' && config.language === 'pt-BR'
            ? 'pt'
            : config.language;
        script.src += `&hl=${encodeURIComponent(language)}`;
      }
      script.onerror = unavailable;
      document.head.append(script);
    }
    return () => {
      mounted = false;
      delete apis.puxiriChallengeReady;
      script?.remove();
      if (id !== undefined && widget) {
        if (widget.remove) widget.remove(id);
        else widget.reset(id);
      }
    };
  });
</script>

<div bind:this={container}></div>
{#if failed}<p role="alert">
    {m.could_not_load_verification_reload_the_page({}, { locale: $locale })}
  </p>{/if}
