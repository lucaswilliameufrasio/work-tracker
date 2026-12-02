<script lang="ts">
  import { onDestroy } from 'svelte';
  import { putFields, PutRequestError } from './custom-fields';
  let { admin = false }: { admin?: boolean } = $props();
  const names = {
    assignment: 'Atribuições',
    comment: 'Comentários',
    automation: 'Automações',
  };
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
        message =
          'O limite diário mudou. Confira o valor atual antes de tentar novamente.';
      } else if (change)
        message =
          'daily_limit' in change
            ? 'Limite diário salvo.'
            : 'Preferência salva.';
    } catch {
      categories = null;
      delivery = null;
      budget = null;
      message =
        'Não foi possível verificar as preferências. Consulte os valores atuais antes de tentar novamente.';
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
      ? 'Categorias de email da instalação'
      : 'Minhas preferências de email'}</summary
  >
  <p>
    {admin
      ? 'Permita emails de atividade por categoria.'
      : 'Você pode desligar os emails permitidos pela instalação.'} O sino continua
    ativo.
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
            >Limite diário de tentativas<input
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
            >Salvar limite diário</button
          >
        </form>
        <p>
          Orçamento de email de atividade em {budget.local_day} ({budget.timezone}):
          {budget.attempts} tentativas usadas; limite diário de {budget.daily_limit}.
          Novas tentativas também contam.
        </p>
      {/if}
      <p>
        Sem tentativa: {delivery.unattempted}. Aguardando nova tentativa com o
        remetente original: {delivery.retries}. Sem confirmação do provedor
        (inclui envios em andamento): {delivery.unknown}. Endereços bloqueados
        por reclamação ou devolução permanente: {delivery.blocked_addresses}.
      </p>
      <button type="button" disabled={busy} onclick={() => update()}
        >Atualizar contagens</button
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
      >Consultar preferências</button
    >{/if}
</details>
