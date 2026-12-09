# Sistema visual do Puxiri — Semente

Fonte de verdade para mudanças de interface. Decisão registrada em
[ADR 0010](adr/0010-semente-interface-direction.md). Valores implementados em
[`web/src/style.css`](../web/src/style.css).

## Conceito

**Semente.** O puxiri é uma semente amazônica. A interface é calma, rápida e
precisa: neutros de fibra e casca, uma cor de castanha para agir e cores da
região só para status. A identidade aparece na cor e na folha da marca, nunca
em ilustração temática nem em grafismos culturais.

**Composição: espaço de trabalho em L.** Barra lateral neutra, cabeçalho
compacto com a ação principal e a área de trabalho em papel. O app só mostra
o que já funciona: antes do setup ou sem sessão, não há barra lateral.

## O que esta versão corrige (auditoria de 6/12/2026)

| Problema observado                                                                | Consequência                                  | Resposta                                                                                 |
| --------------------------------------------------------------------------------- | --------------------------------------------- | ---------------------------------------------------------------------------------------- |
| Menu completo antes do setup; todo destino dizia "Conteúdo indisponível"          | O app parecia quebrado                        | Esqueleto só com instalação pronta e sessão aceita; outras rotas mandam terminar o setup |
| Setup em um formulário de 10 campos, Muira pré-selecionado, termos sem explicação | Abandono e erro de configuração               | Três etapas; senha local como padrão, Muira marcado como opcional e com o que exige      |
| Painel "Conexão" e "Fase 0" ao lado do setup                                      | Ruído na única tarefa disponível              | Status do servidor em uma linha no topo                                                  |
| Quatro sanfonas de configuração acima do quadro                                   | As colunas desciam e competiam com o trabalho | Uma linha de ferramentas compactas; o painel aberto ocupa a largura abaixo               |
| "Leitura da issue" em tamanho de título, antes do título da issue                 | O rótulo genérico era lido primeiro           | Rótulo no cabeçalho em 15 px; título da issue lidera                                     |
| Filtros empilhados em coluna longa                                                | Busca difícil de ler                          | Rótulos e campos alinhados em duas colunas                                               |

## Princípios

1. **Pronto antes de cheio.** Só aparece o que já funciona, para que o app
   nunca ofereça destinos que respondem com erro.
2. **O trabalho lidera.** Títulos de issue e cards vêm antes de ferramentas,
   para que nenhuma configuração empurre o quadro para baixo.
3. **Uma ação principal por contexto.** Castanha só em ação, foco e seleção,
   para que a cor nunca vire decoração.
4. **Status com nome e forma.** Cor de status sempre acompanha ícone ou texto,
   para que nenhuma informação dependa só da cor.
5. **Divisórias, não caixas.** Linhas finas e alinhamento separam dados, para
   que sombras e cartões não deixem itens diferentes com a mesma cara.

## Tokens de cor

| Token                       | Papel                                      | Claro     | Escuro    |
| --------------------------- | ------------------------------------------ | --------- | --------- |
| `--background`              | Fibra: fundo e barra lateral               | `#f5f3ef` | `#161310` |
| `--surface`                 | Papel: área de trabalho                    | `#fff`    | `#1e1a16` |
| `--surface-raised`          | Controles e cards                          | `#fff`    | `#25201b` |
| `--surface-soft`            | Faixas rebaixadas (colunas, filtros)       | `#f8f6f2` | `#1a1613` |
| `--surface-hover`           | Hover e item atual da navegação            | `#efebe5` | `#2d2620` |
| `--text`                    | Texto                                      | `#221d18` | `#f2ece4` |
| `--muted`                   | Casca: texto secundário                    | `#665d54` | `#aba093` |
| `--border`                  | Linha: divisórias (sem papel de contraste) | `#e4ded5` | `#342d26` |
| `--control-border`          | Contorno de campo                          | `#8f857a` | `#857a6e` |
| `--primary`                 | Castanha: ação, foco, seleção              | `#8c4a22` | `#e8a476` |
| `--primary-hover`           | Ação em hover                              | `#6e3816` | `#f3bd97` |
| `--primary-soft`            | Seleção                                    | `#f4e6da` | `#3a2a1e` |
| `--on-primary`              | Texto sobre ação                           | `#fff`    | `#2a1609` |
| `--progress`, `--info`      | Açaí: em progresso, informação             | `#5b3f8c` | `#b9a3e0` |
| `--success`, `--brand-leaf` | Folha: concluído e marca                   | `#2f6b34` | `#8cc98a` |
| `--warning`                 | Tucupi: alerta                             | `#8a5a00` | `#e6b65c` |
| `--danger`                  | Urucum: erro, urgência                     | `#b42318` | `#f19a8f` |
| `--on-danger`               | Texto sobre erro                           | `#fff`    | `#2a0d0a` |

Contrastes WCAG calculados (claro / escuro): texto sobre papel 16,7 / 14,7;
texto sobre fibra 15,1 / 15,8; casca sobre papel 6,4 / 6,7 e sobre fibra
5,8 / 7,2; castanha sobre papel 6,7 / 8,2; texto sobre ação 6,7 / 8,2;
castanha sobre seleção 5,5 / 6,5; contorno de campo 3,6 / 4,1; açaí 8,3 / 7,7;
folha 6,4 / 8,9; tucupi 5,9 / 9,2; urucum 6,6 / 8,0; texto sobre urucum
6,6 / 8,4. Cores de label escolhidas pelas pessoas são dados e ficam fora
desta paleta.

## Tipografia, espaço e forma

- Inter local (`@fontsource/inter`). Corpo 14 px/1,45; dados auxiliares
  12–13 px; título de página no cabeçalho 15 px/600; título de tela de entrada
  24 px/600; título da issue 26 px (22 px no celular). Números comparáveis com
  algarismos tabulares. Texto corrido até 72 caracteres.
- Largura: cabeçalho de página sempre na largura toda da área. Quadro, lista,
  busca e gestão usam a largura toda; issue (68rem), convites, sessões e meus
  itens (56rem) e formulários de criação e edição (42,5rem) ficam numa coluna
  centralizada, nunca colados à esquerda nem num cabeçalho estreito.
- Ritmo de 4 px. Controles com 32 px no desktop e 44 px no toque e abaixo de
  740 px. Barra lateral de 232 px; cabeçalho de 48 px.
- Raio 6 px em controles e cards, 10 px em painéis e na área de trabalho.
  Sem sombra; profundidade por camada de cor e divisória. Exceção: sobreposições
  (painel de notificações e paleta de comandos) usam uma sombra para se
  separar do trabalho por baixo.
- Movimento só em mudança de cor de hover e borda (120 ms), desligado com
  `prefers-reduced-motion`. Sem animação de entrada.
- Ícones de contorno 17 px na navegação, fora da árvore de acessibilidade;
  marcadores de status: círculo vazio (a fazer), meio cheio (em progresso),
  cheio (concluído).

## Componentes

| Componente             | Anatomia e estados                                                                                                                                                                                                                                                       |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Barra lateral          | Marca; grupos **Trabalho** (Meus itens, Projetos) e **Instalação** (Convites, Gestão, Minhas sessões). Item atual: fundo de hover, peso 550 e ícone castanha. Abaixo de 740 px vira barra superior com botão **Menu** (`aria-expanded`).                                 |
| Cabeçalho de página    | `.page-header` em todas as telas do espaço de trabalho: rótulo da página (`h1`), links de vista (atual com fundo), ação principal à direita. Fixo no topo no desktop.                                                                                                    |
| Linha de ferramentas   | `details` compactos de 28 px; aberto, ocupa a largura toda abaixo da linha.                                                                                                                                                                                              |
| Botões                 | Secundário: papel com linha; principal: castanha. Desabilitado com 60% de opacidade e cursor bloqueado.                                                                                                                                                                  |
| Campo                  | Contorno `--control-border`, foco castanha de 2 px. Dica em 13 px casca, ligada por `aria-describedby`.                                                                                                                                                                  |
| Card do quadro         | Chave, título 13 px/500, labels, dicas; "Movimentar" discreto no rodapé.                                                                                                                                                                                                 |
| Coluna do quadro       | Faixa rebaixada sem borda; cabeçalho com marcador, nome e contagem; vazia com placeholder tracejado.                                                                                                                                                                     |
| Linha de lista         | Chave tabular, título 500, metadados à direita; 44 px.                                                                                                                                                                                                                   |
| Painel de propriedades | Pares rótulo/valor, depois responsável, prioridade, prazo e ferramentas da issue.                                                                                                                                                                                        |
| Aviso e erro           | Caixa com borda tingida pelo papel (tucupi ou urucum); caixa de `role="alert"` vazia não desenha nada.                                                                                                                                                                   |
| Notificações           | Item da barra lateral com contador castanha (99+ no máximo). Abre um painel sobreposto: título e ações, lista (não lidas em negrito), preferências de email no rodapé. Fecha com Esc ou clique fora; some ao esconder a página ou encerrar a sessão.                     |
| Paleta de comandos     | `⌘ K`/`Ctrl K`, `?` ou **Ir para…** na barra lateral. `<dialog>` modal com busca sem acento, grupos (Navegação, Este projeto, Projetos), ↑ ↓ e Enter. Atalhos fora de campos: `G P` projetos, `G I` meus itens, `G B`/`G L` quadro e lista e `C` criar issue no projeto. |
| Leitura do sistema     | Grade de métricas: rótulo casca em 13 px, valor 17 px/600 em unidades legíveis (kB, MB, GB; ms, s, min); valor exato em `title`.                                                                                                                                         |
| Grupo da gestão        | Bloco com borda e título `h3`: estado primeiro, operações depois (Acesso e cadastro, Replicação).                                                                                                                                                                        |
| Etapas do setup        | Lista ordenada com número, ✓ nas concluídas e `aria-current="step"`.                                                                                                                                                                                                     |

## Padrões de tela

| Superfície                               | Primeiro olhar e ação                                                                            | Estados cobertos                                                                                             |
| ---------------------------------------- | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------ |
| Entrada fechada (sem `--browser-origin`) | Status do servidor e como habilitar a entrada                                                    | Pronto, não pronto, offline                                                                                  |
| `/` com sessão                           | Redireciona para `/projects`                                                                     | —                                                                                                            |
| Setup `/`                                | Etapa atual e **Continuar**                                                                      | Senha local pré-selecionada, Muira opcional com campos extras, recusa do servidor com orientação para voltar |
| Login `/`                                | E-mail e senha; atalhos de convite e recuperação como links                                      | Confirmação, recuperação, cadastro, CAPTCHA, erros                                                           |
| Rota antes do setup                      | **Ir para o setup**                                                                              | —                                                                                                            |
| `/projects`                              | Linhas de projeto e **Criar projeto**                                                            | Vazio, arquivados, paginado                                                                                  |
| Quadro                                   | Colunas e cards; **Criar issue**                                                                 | Coluna vazia, título longo, movimento pendente/conflito/erro                                                 |
| Lista e busca                            | Filtros alinhados e linhas                                                                       | Sem resultado, facetas, próxima página                                                                       |
| Issue                                    | Título, descrição, comentários, histórico; propriedades à direita (abaixo de 960 px, empilhadas) | Lixeira, só leitura, conflitos                                                                               |
| `/gestao`, `/convites`, sessões          | Leitura do estado e operações pertinentes                                                        | Negado, vazio, falhas, confirmações                                                                          |

## Diretivas

1. MUST usar só tokens de `style.css` em componentes; sem cor crua, exceto
   cores de label e paleta de avatares, que são dados.
2. MUST NOT renderizar a barra lateral antes do setup, sem sessão ou com a
   entrada fechada.
3. MUST ter no máximo uma ação principal (castanha) por cabeçalho ou formulário.
4. MUST acompanhar cor de status com texto ou forma.
5. MUST manter quadro e lista na largura da área; formulários e texto corrido
   em até 72 caracteres.
6. MUST NOT colocar ferramentas de configuração acima do conteúdo como blocos
   largos; use a linha de ferramentas.
7. MUST manter foco visível de 2 px castanha e alvos de 44 px no toque.
8. MUST preservar rótulos, nomes acessíveis e textos verificados pelos testes;
   mudanças de contrato vão para o ADR e para o teste correspondente.

## Antipadrões banidos

- Destinos de navegação que só levam a "indisponível".
- Formulário único para configurar tudo de uma vez.
- Rótulo genérico de página maior que o conteúdo.
- Superfícies tingidas com a cor de ação; borda lateral colorida como enfeite.

## Checklist antes de entregar

- [ ] Claro e escuro; 390 px e 1440 px; sem rolagem horizontal da página.
- [ ] Instalação nova: setup sem menu, etapas, conclusão leva a `/projects`.
- [ ] Foco visível em todos os controles; ordem de tabulação igual à visual.
- [ ] Título longo no card, na lista e na issue.
- [ ] Estados vazios, de erro e pendentes da tela.
- [ ] Contraste de qualquer par novo calculado e registrado aqui.

## Referências

Consultadas em 6/12/2026: a página inicial do Linear, "How we redesigned the
Linear UI", "Linear Method" e "Conceptual model" (casca em L, filtros no
cabeçalho, propriedades em painel lateral, uso contido do acento, Inter);
rustrak.dev e o README do Rustrak (agrupamento Triagem/Monitoramento na
lateral, lista densa com contagens, primeiro boot que cria o admin). As
capturas e a paleta do Rustrak não foram vistas. Nenhuma identidade, ícone ou
texto desses produtos foi copiado.

## Histórico

- 2026-12-09 — Coluna centralizada sob cabeçalho de largura total; filtros em
  barra compacta; painel de propriedades com controle e botão na mesma linha;
  convites, sessões e gestão em blocos com título; "Atualizar consulta" no
  cabeçalho; "Movimentar" aparece no card sob o mouse ou com foco.
- 2026-12-07 — Cabeçalho global, notificações na barra lateral, paleta de
  comandos e atalhos, gestão em grupos com unidades legíveis, `/` com sessão
  vai para `/projects`, senha local pré-selecionada no setup.
- 2026-12-06 — Semente: nova direção (ADR 0010), substitui a versão "Trilha de
  trabalho" com acento amora.
