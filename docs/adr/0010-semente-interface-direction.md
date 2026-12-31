# ADR 0010: Semente interface direction — workspace in an L shape, setup before chrome

- **Status:** Accepted
- **Date:** 2026-12-06
- **Context:** [design system](../design-system.md)

## Context

The owner rejected the previous interface. On a fresh install the first screen
showed the full navigation (projects, items, invitations, administration,
sessions) while setup was still pending, and every destination answered
"content unavailable". The app looked broken. Setup was a single ten-field form
with Muira preselected and unexplained terms. The board stacked four
configuration disclosures above the columns, and the issue page led with the
generic label "Leitura da issue" in display size.

The owner named Linear and Rustrak as references and chose, from two rendered
directions with the same fixture data, the "L-shaped workspace" (sidebar plus a
compact header) over a table-first triage layout. The palette had to fit the
name: Puxiri is an Amazonian seed.

## Decision

- **Chrome follows readiness.** The sidebar renders only when the installation
  is set up and `/api/v1/auth/session` did not answer 401. Before setup, while
  signed out, or with browser entry disabled, the app shows a focused layout
  with only the brand and the server status. Other routes say "finish setup
  first" until setup completes.
- **Setup in three steps** (organization, sign-in method, account). Muira is
  optional and nothing configures it before setup, so the installation's own
  password is preselected; each option explains what it requires. The request
  to the server is unchanged and is still sent once, on the last step.
- **Workspace pattern:** neutral sidebar (Trabalho / Instalação), a sticky
  48 px header with the page name, view links and one primary action, and page
  tools (notifications, trash, saved views, project configuration) in one row
  of compact disclosures. The issue page has a content column and a properties
  panel.
- **Semente palette:** warm fiber neutrals, castanha for action, focus and
  selection, and regional status colors (açaí, folha, tucupi, urucum), always
  with an icon or text. Values and contrast are in the design system.

## Alternatives considered

- **Table-first triage (Rustrak-like):** dense and good for comparing many
  issues, but it makes the board secondary, and the board is the product's
  core view. Its table density was kept for the issue list.
- **Keeping navigation visible before setup with disabled items:** still
  signals features that cannot work and adds noise to the one task available.
- **Keeping the previous amora accent:** the owner asked for a palette tied to
  the name; amora had no relation to the seed.

## Consequences and limits

- The app makes one extra request (`GET /api/v1/auth/session`) on load when
  setup is complete. A 401 there also runs the existing session-ended cleanup,
  which clears this tab's drafts.
- With browser entry disabled, `/` no longer links to the sessions screen;
  `e2e/sessions-closed.spec.ts` reaches it by address.
- Signed in, `/` replaces itself with `/itens`: the entry page has nothing
  left to do once a session exists, and the person's own work comes first.
  Signing in (password or Muira) also lands on `/itens`; finishing setup
  still lands on `/projects`.
