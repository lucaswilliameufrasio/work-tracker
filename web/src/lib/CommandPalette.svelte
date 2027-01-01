<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { locale } from './locale';
  import { m } from '../paraglide/messages.js';
  import {
    createSequence,
    filterCommands,
    isTyping,
    projectFromPath,
    type Command,
  } from './commands';
  import { getProjectPage, type AccessibleProject } from './projects';

  type Destination = { href: string; label: string };
  let { destinations }: { destinations: Destination[] } = $props();

  let dialog = $state<globalThis.HTMLDialogElement>();
  let input = $state<globalThis.HTMLInputElement>();
  let query = $state('');
  let active = $state(0);
  let projects = $state<AccessibleProject[]>([]);
  let projectsLoaded = false;
  const project = projectFromPath(globalThis.location.pathname);
  const mac = /Mac|iPhone|iPad/.test(globalThis.navigator.platform);
  const openKeys = mac ? '⌘ K' : 'Ctrl K';

  const commands = $derived.by((): Command[] => {
    const navigationGroup = m.command_group_navigation({}, { locale: $locale });
    const shortcuts: Record<string, string> = {
      '/projects': 'G P',
      '/itens': 'G I',
    };
    const list: Command[] = destinations.map((item) => ({
      id: `nav:${item.href}`,
      group: navigationGroup,
      label: item.label,
      href: item.href,
      shortcut: shortcuts[item.href],
    }));
    list.push({
      id: 'nav:new-project',
      group: navigationGroup,
      label: m.create_project({}, { locale: $locale }),
      href: '/projects/new',
    });
    if (project !== undefined) {
      const group = m.command_group_project({}, { locale: $locale });
      list.push(
        {
          id: 'project:create',
          group,
          label: m.create_issue({}, { locale: $locale }),
          href: `/projects/${project}/issues/new`,
          shortcut: 'C',
        },
        {
          id: 'project:board',
          group,
          label: m.view_board({}, { locale: $locale }),
          href: `/projects/${project}/board`,
          shortcut: 'G B',
        },
        {
          id: 'project:list',
          group,
          label: m.issue_list({}, { locale: $locale }),
          href: `/projects/${project}/issues`,
          shortcut: 'G L',
        },
      );
    }
    const projectsGroup = m.projects({}, { locale: $locale });
    for (const item of projects) {
      list.push({
        id: `projects:${item.id}`,
        group: projectsGroup,
        label: `${item.project_key} · ${item.name}`,
        href: `/projects/${item.id}/board`,
      });
    }
    return list;
  });

  const visible = $derived(filterCommands(commands, query));

  function go(href: string) {
    // A page that can create in place (the work page's dialog) claims the
    // request; any other page navigates to the creation page.
    if (href.endsWith('/issues/new')) {
      const claim = new globalThis.CustomEvent('puxiri:create-issue', {
        cancelable: true,
        detail: { href },
      });
      if (!globalThis.dispatchEvent(claim)) {
        dialog?.close();
        return;
      }
    }
    globalThis.location.assign(href);
  }

  async function open() {
    if (dialog === undefined || dialog.open) {
      return;
    }
    query = '';
    active = 0;
    dialog.showModal();
    await tick();
    input?.focus();
    if (!projectsLoaded) {
      projectsLoaded = true;
      const controller = new AbortController();
      try {
        projects = (await getProjectPage(undefined, false, controller.signal))
          .data;
      } catch {
        // Navigation still works without the project list.
        projectsLoaded = false;
      }
    }
  }

  function choose(command: Command | undefined) {
    if (command !== undefined) {
      dialog?.close();
      go(command.href);
    }
  }

  function onInputKey(event: globalThis.KeyboardEvent) {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      const step = event.key === 'ArrowDown' ? 1 : -1;
      const count = visible.length;
      active = count === 0 ? 0 : (active + step + count) % count;
      void tick().then(() =>
        document
          .getElementById(`command-${active}`)
          ?.scrollIntoView({ block: 'nearest' }),
      );
    } else if (event.key === 'Enter') {
      event.preventDefault();
      choose(visible[active]);
    }
  }

  onMount(() => {
    const press = createSequence({
      'g p': '/projects',
      'g i': '/itens',
      ...(project === undefined
        ? {}
        : {
            'g b': `/projects/${project}/board`,
            'g l': `/projects/${project}/issues`,
            c: `/projects/${project}/issues/new`,
          }),
    });
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (
        event.key.toLowerCase() === 'k' &&
        (event.metaKey || event.ctrlKey) &&
        !event.altKey
      ) {
        event.preventDefault();
        if (dialog?.open) {
          dialog.close();
        } else {
          void open();
        }
        return;
      }
      if (
        dialog?.open ||
        event.defaultPrevented ||
        event.metaKey ||
        event.ctrlKey ||
        event.altKey ||
        event.repeat ||
        isTyping(event.target)
      ) {
        return;
      }
      if (event.key === '?') {
        event.preventDefault();
        void open();
        return;
      }
      const href = press(event.key);
      if (href !== undefined) {
        event.preventDefault();
        go(href);
      }
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  });
</script>

<button type="button" class="command-trigger" onclick={() => void open()}>
  <svg
    viewBox="0 0 24 24"
    width="17"
    height="17"
    fill="none"
    stroke="currentColor"
    stroke-width="1.65"
    stroke-linecap="round"
    aria-hidden="true"
    ><circle cx="11" cy="11" r="6.5" /><path d="m16 16 4 4" /></svg
  >
  <span class="trigger-label"
    >{m.command_palette_open({}, { locale: $locale })}</span
  >
  <kbd aria-hidden="true">{openKeys}</kbd>
</button>

<dialog
  bind:this={dialog}
  class="palette"
  aria-label={m.command_palette_title({}, { locale: $locale })}
  onclick={(event) => {
    if (event.target === dialog) dialog?.close();
  }}
>
  <div class="palette-body">
    <input
      bind:this={input}
      bind:value={query}
      oninput={() => (active = 0)}
      onkeydown={onInputKey}
      type="text"
      role="combobox"
      aria-expanded="true"
      aria-controls="command-list"
      aria-activedescendant={visible.length > 0
        ? `command-${active}`
        : undefined}
      aria-label={m.command_palette_title({}, { locale: $locale })}
      placeholder={m.command_palette_placeholder({}, { locale: $locale })}
      autocomplete="off"
      spellcheck="false"
    />
    <ul id="command-list" role="listbox">
      {#each visible as command, index (command.id)}
        {#if index === 0 || visible[index - 1].group !== command.group}
          <li class="group" role="presentation">{command.group}</li>
        {/if}
        <li
          id={`command-${index}`}
          role="option"
          aria-selected={index === active}
          class:active={index === active}
          onpointermove={() => (active = index)}
          onclick={() => choose(command)}
          onkeydown={() => undefined}
        >
          <span>{command.label}</span>
          {#if command.shortcut}<kbd>{command.shortcut}</kbd>{/if}
        </li>
      {:else}
        <li class="empty" role="presentation">
          {m.command_palette_empty({}, { locale: $locale })}
        </li>
      {/each}
    </ul>
    <p class="palette-help">
      {m.command_palette_help({ keys: openKeys }, { locale: $locale })}
    </p>
  </div>
</dialog>

<style>
  .command-trigger {
    justify-content: flex-start;
    gap: 9px;
    width: 100%;
    min-height: 30px;
    padding: 4px 8px;
    border-color: transparent;
    background: transparent;
    color: var(--muted);
    font-weight: 450;
  }

  .command-trigger:hover:not(:disabled) {
    border-color: transparent;
    color: var(--text);
    background: var(--surface-hover);
  }

  .trigger-label {
    flex: 1;
    text-align: start;
  }

  kbd {
    padding: 0 5px;
    border: 1px solid var(--border);
    border-radius: 4px;
    color: var(--muted);
    background: var(--surface);
    font: inherit;
    font-size: 0.6875rem;
    line-height: 18px;
    white-space: nowrap;
  }

  .palette {
    width: min(560px, calc(100vw - 24px));
    max-height: min(70svh, 520px);
    margin: 12svh auto auto;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
    color: var(--text);
    background: var(--surface-raised);
    box-shadow: 0 16px 48px rgb(0 0 0 / 0.22);
  }

  .palette::backdrop {
    background: rgb(20 16 12 / 0.32);
  }

  .palette-body {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    max-height: inherit;
  }

  .palette input {
    width: 100%;
    min-height: 48px;
    padding: 12px 16px;
    border: 0;
    border-bottom: 1px solid var(--border);
    border-radius: 0;
    background: transparent;
    font-size: 0.9375rem;
  }

  .palette input:focus-visible {
    outline: none;
  }

  ul {
    margin: 0;
    padding: 6px;
    overflow: auto;
    list-style: none;
  }

  li[role='option'] {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: var(--target);
    padding: 6px 10px;
    border-radius: var(--radius-control);
    cursor: pointer;
    overflow-wrap: anywhere;
  }

  li[role='option'].active {
    background: var(--surface-hover);
  }

  .group {
    padding: 8px 10px 4px;
    color: var(--muted);
    font-size: 0.75rem;
    font-weight: 500;
  }

  .empty {
    padding: 16px 10px;
    color: var(--muted);
  }

  .palette-help {
    margin: 0;
    padding: 8px 16px;
    border-top: 1px solid var(--border);
    color: var(--muted);
    font-size: 0.75rem;
  }

  @media (max-width: 740px) {
    .command-trigger {
      display: none;
    }

    li[role='option'] kbd {
      display: none;
    }
  }
</style>
