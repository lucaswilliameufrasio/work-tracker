<script lang="ts">
  import { onMount } from 'svelte';
  import { locale } from './lib/locale';
  import { m } from './paraglide/messages.js';
  import { getReadiness, type Readiness } from './lib/health';
  import SessionsPage from './lib/SessionsPage.svelte';
  import WorkPage from './lib/WorkPage.svelte';
  import IssueCreationPage from './lib/IssueCreationPage.svelte';
  import IssueTextPage from './lib/IssueTextPage.svelte';
  import { issueTextDraftStore } from './lib/issue-text-drafts';
  import { onSessionEnded } from './lib/session-lifecycle';
  import ActivityInbox from './lib/ActivityInbox.svelte';
  import CommandPalette from './lib/CommandPalette.svelte';
  import EntryPage from './lib/EntryPage.svelte';
  import InvitationPage from './lib/InvitationPage.svelte';
  import ProjectCreationPage from './lib/ProjectCreationPage.svelte';
  import MyItemsPage from './lib/MyItemsPage.svelte';
  import InvitesPage from './lib/InvitesPage.svelte';
  import ManagementPage from './lib/ManagementPage.svelte';
  import WorkspaceIcon from './lib/WorkspaceIcon.svelte';
  import {
    getInstallationStatus,
    type InstallationStatus,
  } from './lib/entry.ts';
  import { getCurrentSession, SessionRequestError } from './lib/sessions.ts';

  const pathname = globalThis.location.pathname;
  const invitationPage = pathname === '/convite';
  const invitesPage = pathname === '/convites';
  const managementPage = pathname === '/gestao';
  const itemsPage = pathname === '/itens';
  const projectCreationPage = pathname === '/projects/new';
  const sessionsPage = pathname === '/settings/sessions';
  const creationPage =
    pathname.startsWith('/projects/') && pathname.endsWith('/issues/new');
  const editorPage =
    pathname.startsWith('/projects/') && pathname.endsWith('/edit');
  const workPage =
    !projectCreationPage &&
    !itemsPage &&
    (pathname === '/projects' || pathname.startsWith('/projects/'));
  const homePage =
    !invitationPage &&
    !invitesPage &&
    !managementPage &&
    !itemsPage &&
    !projectCreationPage &&
    !sessionsPage &&
    !creationPage &&
    !editorPage &&
    !workPage;

  const navigation = $derived([
    {
      label: m.navigation_work({}, { locale: $locale }),
      items: [
        {
          href: '/itens',
          label: m.my_items({}, { locale: $locale }),
          icon: 'items',
          current: itemsPage,
        },
        {
          href: '/projects',
          label: m.projects({}, { locale: $locale }),
          icon: 'projects',
          current:
            workPage || projectCreationPage || creationPage || editorPage,
        },
      ],
    },
    {
      label: m.installation({}, { locale: $locale }),
      items: [
        {
          href: '/convites',
          label: m.invitations({}, { locale: $locale }),
          icon: 'invites',
          current: invitesPage,
        },
        {
          href: '/gestao',
          label: m.administration({}, { locale: $locale }),
          icon: 'administration',
          current: managementPage,
        },
        {
          href: '/settings/sessions',
          label: m.my_sessions({}, { locale: $locale }),
          icon: 'sessions',
          current: sessionsPage,
        },
      ],
    },
  ]);

  let status = $state<Readiness | 'checking' | 'unavailable'>('checking');
  let installation = $state<InstallationStatus | 'closed'>('closed');
  let loadingInstallation = $state(true);
  // 'signed_out' only after the server answers 401; any other failure keeps
  // the workspace visible so the page can explain its own state.
  let session = $state<'checking' | 'signed_in' | 'signed_out' | 'unknown'>(
    'checking',
  );
  let menuOpen = $state(false);
  const entryOpen = $derived(installation !== 'closed');
  const setupRequired = $derived(
    installation !== 'closed' && installation.setup_required,
  );
  // The workspace chrome only appears once there is something to work in:
  // a configured installation and a session that was not refused.
  const showShell = $derived(
    entryOpen &&
      !setupRequired &&
      (session === 'signed_in' || session === 'unknown'),
  );
  const controller = new AbortController();
  const unsubscribeSessionEnded = onSessionEnded(() => {
    try {
      issueTextDraftStore.clearAll();
    } catch {
      globalThis.console.warn('Could not clear this tab’s private drafts.');
    }
  });

  async function refresh() {
    status = 'checking';
    try {
      const result = await getReadiness(
        AbortSignal.any([controller.signal, AbortSignal.timeout(8000)]),
      );
      if (!controller.signal.aborted) status = result;
    } catch {
      if (!controller.signal.aborted) status = 'unavailable';
    }
  }

  async function loadSession() {
    try {
      await getCurrentSession(controller.signal);
      if (controller.signal.aborted) return;
      if (homePage) {
        // Signed in, the entry page has nothing left to do: open the person's own work.
        globalThis.location.replace('/itens');
        return;
      }
      session = 'signed_in';
    } catch (error) {
      if (!controller.signal.aborted) {
        session =
          error instanceof SessionRequestError && error.status === 401
            ? 'signed_out'
            : 'unknown';
      }
    }
  }

  async function loadInstallation() {
    try {
      const result = await getInstallationStatus(
        AbortSignal.any([controller.signal, AbortSignal.timeout(8000)]),
      );
      if (!controller.signal.aborted) {
        locale.set(result.locale ?? 'pt-BR');
        installation = result;
        if (!result.setup_required) {
          await loadSession();
        }
      }
    } catch {
      if (!controller.signal.aborted) {
        installation = 'closed';
      }
    } finally {
      if (!controller.signal.aborted) {
        loadingInstallation = false;
      }
    }
  }

  $effect(() => {
    document.documentElement.lang = $locale;
  });

  onMount(() => {
    void loadInstallation();
    if (homePage) {
      void refresh();
    }
    return () => {
      unsubscribeSessionEnded();
      controller.abort();
    };
  });
</script>

{#snippet brand()}
  <span class="brand-mark" aria-hidden="true">
    <svg width="18" height="18" viewBox="0 0 36 36" fill="none">
      <path d="M7 28C4 12 12 5 27 6C29 20 23 31 7 28Z" fill="currentColor" />
      <path
        d="M10 26C13 18 18 12 25 8"
        stroke="var(--background)"
        stroke-width="2"
      />
    </svg>
  </span>
  <span translate="no">Puxiri</span>
{/snippet}

{#snippet connection(compact: boolean)}
  <div class="connection" class:compact>
    <p
      role="status"
      aria-live="polite"
      class="status"
      class:healthy={status === 'ready'}
    >
      <span
        class="dot"
        class:ready={status === 'ready'}
        class:failed={status === 'not_ready' || status === 'unavailable'}
        aria-hidden="true"
      ></span>
      {#if status === 'ready'}
        {m.server_ready({}, { locale: $locale })}
      {:else if status === 'not_ready'}
        {m.server_is_not_ready_yet({}, { locale: $locale })}
      {:else if status === 'unavailable'}
        {m.could_not_connect({}, { locale: $locale })}
      {:else}
        {m.checking_connection({}, { locale: $locale })}
      {/if}
    </p>
    {#if !compact || status === 'not_ready' || status === 'unavailable'}
      {#if !compact}
        <p class="hint">
          {#if status === 'not_ready' || status === 'unavailable'}
            {m.check_that_the_server_is_running_and({}, { locale: $locale })}
          {:else}
            {m.this_check_does_not_show_private_installation(
              {},
              { locale: $locale },
            )}
          {/if}
        </p>
      {/if}
      <button onclick={() => void refresh()} disabled={status === 'checking'}>
        {m.check_again({}, { locale: $locale })}
      </button>
    {/if}
  </div>
{/snippet}

{#snippet page()}
  {#if setupRequired && !homePage}
    <main class="entry-main">
      <h1>{m.setup_first_title({}, { locale: $locale })}</h1>
      <p class="intro">{m.setup_first_body({}, { locale: $locale })}</p>
      <a class="action-primary" href="/"
        >{m.go_to_setup({}, { locale: $locale })}</a
      >
    </main>
  {:else if sessionsPage}
    <SessionsPage />
  {:else if invitationPage}
    <InvitationPage />
  {:else if itemsPage}
    <MyItemsPage {setupRequired} />
  {:else if invitesPage}
    <InvitesPage />
  {:else if managementPage}
    <ManagementPage />
  {:else if projectCreationPage}
    <ProjectCreationPage />
  {:else if creationPage}
    <IssueCreationPage />
  {:else if editorPage}
    <IssueTextPage />
  {:else if workPage}
    <WorkPage />
  {:else if installation === 'closed'}
    <main class="entry-main">
      <h1>{m.work_in_motion({}, { locale: $locale })}</h1>
      <p class="intro">
        {m.we_are_laying_the_groundwork_to_organize({}, { locale: $locale })}
      </p>
      <aside
        class="notice"
        aria-label={m.product_availability({}, { locale: $locale })}
      >
        <strong>{m.development_version({}, { locale: $locale })}</strong>
        <p>
          {m.sign_in_editing_and_integrations_are_not({}, { locale: $locale })}
        </p>
        <p class="hint">{m.entry_closed_hint({}, { locale: $locale })}</p>
      </aside>
      <section class="entry-connection" aria-labelledby="connection-title">
        <h2 id="connection-title">
          {m.connection_to_the_installation({}, { locale: $locale })}
        </h2>
        {@render connection(false)}
      </section>
      <footer>
        {m.phase_technical_foundation_under_validation({}, { locale: $locale })}
      </footer>
    </main>
  {:else}
    <main class="entry-main">
      <EntryPage status={installation} />
    </main>
  {/if}
{/snippet}

<a class="skip-link" href="#workspace"
  >{m.skip_to_content({}, { locale: $locale })}</a
>
{#if loadingInstallation || (entryOpen && !setupRequired && session === 'checking')}
  <div class="focus-layout">
    <main><p role="status">{m.loading({}, { locale: $locale })}</p></main>
  </div>
{:else if showShell}
  <div class="shell">
    <aside class="rail">
      <div class="rail-top">
        <a class="brand" href="/projects">{@render brand()}</a>
        <div class="rail-inbox"><ActivityInbox /></div>
        <div class="rail-command">
          <CommandPalette
            destinations={navigation.flatMap((group) => group.items)}
          />
        </div>
        <button
          class="menu-toggle"
          aria-expanded={menuOpen}
          aria-controls="primary-navigation"
          onclick={() => (menuOpen = !menuOpen)}
        >
          {m.navigation_menu({}, { locale: $locale })}
        </button>
      </div>
      <nav
        id="primary-navigation"
        class="account-navigation"
        class:open={menuOpen}
        aria-label={m.account({}, { locale: $locale })}
      >
        {#each navigation as group (group.label)}
          <div class="rail-group">
            <p class="rail-label">{group.label}</p>
            {#each group.items as item (item.href)}
              <a
                href={item.href}
                aria-current={item.current ? 'page' : undefined}
              >
                <WorkspaceIcon name={item.icon} />
                {item.label}
              </a>
            {/each}
          </div>
        {/each}
      </nav>
    </aside>
    <div class="workspace" id="workspace" tabindex="-1">
      {@render page()}
    </div>
  </div>
{:else}
  <div class="focus-layout">
    <header class="focus-bar">
      <a class="brand" href="/">{@render brand()}</a>
      {#if homePage && entryOpen}
        {@render connection(true)}
      {:else if !homePage && entryOpen && !setupRequired}
        <a class="focus-sign-in" href="/"
          >{m.sign_in_2({}, { locale: $locale })}</a
        >
      {/if}
    </header>
    <div class="focus-content" id="workspace" tabindex="-1">
      {@render page()}
    </div>
  </div>
{/if}

<style>
  .rail {
    position: sticky;
    top: 0;
    align-self: start;
    display: flex;
    flex-direction: column;
    max-height: 100svh;
    overflow: auto;
    padding: 10px 10px 16px;
  }

  .rail-top {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .rail-inbox {
    flex-basis: 100%;
    margin-top: 10px;
  }

  .rail-command {
    flex-basis: 100%;
    margin-top: -6px;
  }

  .brand {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-height: 36px;
    padding: 4px 8px;
    border-radius: var(--radius-control);
    color: var(--text);
    font-size: 0.9375rem;
    font-weight: 600;
    letter-spacing: -0.01em;
    text-decoration: none;
  }

  .brand:hover {
    color: var(--text);
    background: var(--surface-hover);
  }

  .brand-mark {
    display: grid;
    place-items: center;
    color: var(--brand-leaf);
  }

  .menu-toggle {
    display: none;
  }

  .account-navigation {
    display: flex;
    flex-direction: column;
    gap: 18px;
    margin-top: 14px;
  }

  .rail-group {
    display: grid;
    gap: 1px;
  }

  .rail-label {
    margin: 0 0 4px;
    padding-inline: 8px;
    color: var(--muted);
    font-size: 0.75rem;
    font-weight: 500;
  }

  .account-navigation a {
    display: flex;
    align-items: center;
    gap: 9px;
    min-height: 30px;
    padding: 4px 8px;
    border-radius: var(--radius-control);
    color: var(--text);
    font-weight: 450;
    text-decoration: none;
    overflow-wrap: anywhere;
  }

  .account-navigation a :global(svg) {
    flex: none;
    color: var(--muted);
  }

  .account-navigation a:hover {
    background: var(--surface-hover);
  }

  .account-navigation a[aria-current='page'] {
    background: var(--surface-hover);
    font-weight: 550;
  }

  .account-navigation a[aria-current='page'] :global(svg) {
    color: var(--primary);
  }

  .skip-link {
    position: fixed;
    inset: 8px auto auto 8px;
    z-index: 3;
    padding: 10px;
    border-radius: var(--radius-control);
    color: var(--on-primary);
    background: var(--primary);
    transform: translateY(calc(-100% - 12px));
  }

  .skip-link:focus {
    transform: none;
  }

  .focus-layout {
    min-height: 100svh;
    display: flex;
    flex-direction: column;
  }

  .focus-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px 16px;
    min-height: 52px;
    padding: 8px var(--pane-gutter);
    border-bottom: 1px solid var(--border);
  }

  .focus-sign-in {
    display: inline-flex;
    align-items: center;
    min-height: var(--target);
    padding: 4px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    color: var(--text);
    font-weight: 500;
    text-decoration: none;
  }

  .focus-sign-in:hover {
    color: var(--text);
    background: var(--surface-hover);
  }

  .focus-content {
    flex: 1;
    outline: none;
  }

  .entry-main {
    max-width: 34rem;
    padding-top: clamp(28px, 8vh, 72px);
  }

  .entry-connection {
    margin-block: 28px 16px;
    padding-top: 20px;
    border-top: 1px solid var(--border);
  }

  .connection {
    display: grid;
    gap: 8px;
    justify-items: start;
  }

  .connection p {
    margin: 0;
  }

  .connection.compact {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 12px;
  }

  .connection.compact .status {
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--control-border);
  }

  .dot.ready {
    background: var(--success);
  }

  .dot.failed {
    background: var(--danger);
  }

  @media (max-width: 740px) {
    .rail {
      position: static;
      max-height: none;
      padding: 6px 12px;
      border-bottom: 1px solid var(--border);
    }

    .menu-toggle {
      display: inline-flex;
    }

    .rail-top {
      flex-wrap: nowrap;
    }

    .rail-inbox {
      flex-basis: auto;
      margin: 0 0 0 auto;
    }

    /* Phones keep the palette for keyboards but drop its sidebar entry. */
    .rail-command {
      display: contents;
    }

    .account-navigation {
      display: none;
      gap: 12px;
      margin-top: 6px;
      padding-bottom: 8px;
    }

    .account-navigation.open {
      display: flex;
    }

    .account-navigation a {
      min-height: var(--target);
    }
  }
</style>
