<main>
  {#if globalThis.location.search === '?aguardando=1'}
    <h1>Cadastro aguardando aprovação</h1>
    <p>
      O endereço foi confirmado pelo Muira. Após a aprovação pela administração
      da organização, entre novamente para acessar o Puxiri.
    </p>
  {:else}
    <h1>Convite necessário</h1>
    <p class="intro">
      Você entrou com o Muira, mas esta instalação só abre para quem recebeu um
      convite. Peça um convite a quem administra o Puxiri e entre de novo.
    </p>
  {/if}
  <p>
    <a href="/">Voltar</a>
  </p>
</main>
