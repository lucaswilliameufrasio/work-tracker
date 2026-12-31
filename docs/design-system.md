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

Superfícies em grafite neutro (saturação 0–5%) e cor só onde marca algo:
ação, foco, seleção e status. Pesquisa de 9/12/2026 em "Referências".

| Token                       | Papel                               | Claro     | Escuro    |
| --------------------------- | ----------------------------------- | --------- | --------- |
| `--background`              | Grafite: fundo e barra lateral      | `#f7f7f8` | `#0f0f10` |
| `--surface`                 | Área de trabalho                    | `#fff`    | `#151517` |
| `--surface-raised`          | Controles, cards e diálogos         | `#fff`    | `#1c1c1f` |
| `--surface-soft`            | Faixas rebaixadas (filtros)         | `#fafafa` | `#121214` |
| `--surface-hover`           | Hover e item atual da navegação     | `#f0f0f2` | `#232327` |
| `--text`                    | Texto                               | `#18181b` | `#ededef` |
| `--muted`                   | Texto secundário                    | `#5f5f68` | `#9b9ba3` |
| `--border`                  | Divisórias (sem papel de contraste) | `#e4e4e7` | `#26262a` |
| `--control-border`          | Contorno de campo                   | `#8a8a93` | `#6b6b74` |
| `--primary`                 | Castanha: ação, foco, seleção       | `#a8501c` | `#e8894a` |
| `--primary-hover`           | Ação em hover                       | `#8c4216` | `#f19c63` |
| `--primary-soft`            | Seleção                             | `#f7e9df` | `#2e2016` |
| `--on-primary`              | Texto sobre ação                    | `#fff`    | `#1a0d04` |
| `--progress`, `--info`      | Açaí: em progresso, informação      | `#5b3f8c` | `#b9a3e0` |
| `--success`, `--brand-leaf` | Folha: concluído e marca            | `#2f6b34` | `#8cc98a` |
| `--warning`                 | Tucupi: alerta                      | `#8a5a00` | `#e6b65c` |
| `--danger`                  | Urucum: erro, urgência              | `#b42318` | `#f19a8f` |
| `--on-danger`               | Texto sobre erro                    | `#fff`    | `#2a0d0a` |

Contrastes WCAG calculados (claro / escuro): texto sobre área 17,7 / 15,6;
texto sobre fundo 16,5 / 16,4; texto secundário sobre área 6,3 / 6,6 e sobre
fundo 5,9 / 6,9; castanha sobre área 5,5 / 7,0; texto sobre ação
5,5 / 7,3; castanha sobre seleção 4,6 / 6,1; contorno de campo 3,4 / 3,5;
açaí 8,3 / 8,1; folha 6,4 / 9,4; tucupi 5,9 / 9,7; urucum 6,6 / 8,5. Cores de
label escolhidas pelas pessoas são dados e ficam fora desta paleta.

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

| Componente             | Anatomia e estados                                                                                                                                                                                                                                                                                                                                                                                                          |
| ---------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Barra lateral          | Marca; grupos **Trabalho** (Meus itens, Projetos) e **Instalação** (Convites, Gestão, Minhas sessões). Item atual: fundo de hover, peso 550 e ícone castanha. Abaixo de 740 px vira barra superior com botão **Menu** (`aria-expanded`).                                                                                                                                                                                    |
| Cabeçalho de página    | O `h1` é o objeto, não a rota: nome do projeto no quadro e na lista, `Projeto › CHAVE` na issue. Vistas do projeto (Board, Lista) como abas segmentadas ao lado do nome. À direita: atualizar (ícone), **Configurar projeto** e a ação principal. Fixo no topo no desktop; no celular, nome numa linha e abas e ações na seguinte.                                                                                          |
| Linha de ferramentas   | `details` compactos de 28 px; aberto, ocupa a largura toda abaixo da linha. Configuração do projeto (tipos, status, campos, labels) não fica aqui: vai para o menu **Configurar projeto** (painel flutuante; no celular, painel inferior).                                                                                                                                                                                  |
| Diálogo de criação     | `<dialog>` modal de 42 rem a 12 vh do topo: contexto `Projeto › Nova issue` e fechar; título 18 px/600 e descrição 15 px sem borda; linha de propriedades em chips; rodapé com a ação principal à direita. Esc e clique fora fecham, exceto com envio pendente ou incerto. No celular ocupa a tela, com o rodapé fixo embaixo. Ao confirmar: fecha, o quadro recarrega e um aviso `CHAVE criada · Abrir` fica 8 s no canto. |
| Botões                 | Secundário: papel com linha; principal: castanha. Desabilitado com 60% de opacidade e cursor bloqueado.                                                                                                                                                                                                                                                                                                                     |
| Campo                  | Contorno `--control-border`, foco castanha de 2 px. Dica em 13 px casca, ligada por `aria-describedby`.                                                                                                                                                                                                                                                                                                                     |
| Card do quadro         | Chave 12 px tabular, título 14 px/500, linha de chips de 22 px (prioridade com barras, prazo com data curta e calendário, labels, campos). Sem chip quando a issue não tem a propriedade. **Movimentar** é o menu `⋯` no canto superior direito, visível no card apontado ou com foco; no toque, sempre.                                                                                                                    |
| Coluna do quadro       | Largura fixa de 20 rem, sem caixa: os cards são a figura. Cabeçalho com marcador, nome e só o número (o texto "issues fora da lixeira" fica para leitor de tela). Vazia: uma linha casca, sem caixa tracejada.                                                                                                                                                                                                              |
| Linha de lista         | Chave tabular, título 500, metadados à direita; 44 px.                                                                                                                                                                                                                                                                                                                                                                      |
| Painel de propriedades | Uma linha por campo: rótulo à esquerda, valor ou controle à direita. Status, prioridade, responsável (avatar e seletor), prazo (data e botão de limpar), tipo e atualização. Os controles salvam ao mudar; aviso de salvando, conflito ou erro aparece logo abaixo. Ferramentas da issue depois de um divisor.                                                                                                              |
| Aviso e erro           | Caixa com borda tingida pelo papel (tucupi ou urucum); caixa de `role="alert"` vazia não desenha nada.                                                                                                                                                                                                                                                                                                                      |
| Notificações           | Item da barra lateral com contador castanha (99+ no máximo). Abre um painel sobreposto: título e ações, lista (não lidas em negrito), preferências de email no rodapé. Fecha com Esc ou clique fora; some ao esconder a página ou encerrar a sessão.                                                                                                                                                                        |
| Paleta de comandos     | `⌘ K`/`Ctrl K`, `?` ou **Ir para…** na barra lateral. `<dialog>` modal com busca sem acento, grupos (Navegação, Este projeto, Projetos), ↑ ↓ e Enter. Atalhos fora de campos: `G P` projetos, `G I` meus itens, `G B`/`G L` quadro e lista e `C` criar issue no projeto.                                                                                                                                                    |
| Leitura do sistema     | Grade de métricas: rótulo casca em 13 px, valor 17 px/600 em unidades legíveis (kB, MB, GB; ms, s, min); valor exato em `title`.                                                                                                                                                                                                                                                                                            |
| Grupo da gestão        | Bloco com borda e título `h3`: estado primeiro, operações depois (Acesso e cadastro, Replicação).                                                                                                                                                                                                                                                                                                                           |
| Etapas do setup        | Lista ordenada com número, ✓ nas concluídas e `aria-current="step"`.                                                                                                                                                                                                                                                                                                                                                        |

## Padrões de tela

| Superfície                               | Primeiro olhar e ação                                                                            | Estados cobertos                                                                                                                           |
| ---------------------------------------- | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------ |
| Entrada fechada (sem `--browser-origin`) | Status do servidor e como habilitar a entrada                                                    | Pronto, não pronto, offline                                                                                                                |
| `/` com sessão                           | Redireciona para `/itens`                                                                        | —                                                                                                                                          |
| Setup `/`                                | Etapa atual e **Continuar**                                                                      | Senha local pré-selecionada, Muira opcional com campos extras, recusa do servidor com orientação para voltar                               |
| Login `/`                                | E-mail e senha; atalhos de convite e recuperação como links                                      | Confirmação, recuperação, cadastro, CAPTCHA, erros                                                                                         |
| Rota antes do setup                      | **Ir para o setup**                                                                              | —                                                                                                                                          |
| `/projects`                              | Linhas de projeto e **Criar projeto**                                                            | Vazio, arquivados, paginado                                                                                                                |
| Quadro                                   | Nome do projeto, colunas e cards; **Criar issue** (botão ou `C`) abre o diálogo sobre o quadro   | Coluna vazia, título longo, chips ausentes, movimento pendente/conflito/erro, criação confirmada/incerta/sem permissão/rascunho descartado |
| Lista e busca                            | Filtros alinhados e linhas                                                                       | Sem resultado, facetas, próxima página                                                                                                     |
| Issue                                    | Título, descrição, comentários, histórico; propriedades à direita (abaixo de 960 px, empilhadas) | Lixeira, só leitura, conflitos                                                                                                             |
| `/gestao`, `/convites`, sessões          | Leitura do estado e operações pertinentes                                                        | Negado, vazio, falhas, confirmações                                                                                                        |

## Diretivas

1. MUST usar só tokens de `style.css` em componentes; sem cor crua, exceto
   cores de label e paleta de avatares, que são dados.
2. MUST NOT renderizar a barra lateral antes do setup, sem sessão ou com a
   entrada fechada.
3. MUST ter no máximo uma ação principal (castanha) por cabeçalho ou formulário.
4. MUST acompanhar cor de status com texto ou forma.
5. MUST manter quadro e lista na largura da área; formulários e texto corrido
   em até 72 caracteres.
6. MUST NOT colocar ferramentas de configuração acima do conteúdo; a
   configuração do projeto fica no menu **Configurar projeto** do cabeçalho.
7. MUST NOT mostrar texto de desenvolvimento ao usuário ("em desenvolvimento",
   limites técnicos, identificadores internos); limites ficam na descrição
   acessível do campo e na mensagem de erro.
8. MUST manter foco visível de 2 px castanha e alvos de 44 px no toque.
9. MUST preservar rótulos, nomes acessíveis e textos verificados pelos testes;
   mudanças de contrato vão para o ADR e para o teste correspondente.

## Antipadrões banidos

- Destinos de navegação que só levam a "indisponível".
- Formulário único para configurar tudo de uma vez.
- Rótulo genérico de página maior que o conteúdo ("Board do projeto",
  "Leitura da issue").
- Página inteira para uma tarefa curta que cabe num diálogo sobre o contexto.
- Botão "Salvar" por propriedade (pendente: painel da issue).
- Superfícies tingidas com a cor de ação; borda lateral colorida como enfeite.

## Checklist antes de entregar

- [ ] Claro e escuro; 390 px e 1440 px; sem rolagem horizontal da página.
- [ ] Instalação nova: setup sem menu, etapas, conclusão leva a `/projects`.
- [ ] Foco visível em todos os controles; ordem de tabulação igual à visual.
- [ ] Título longo no card, na lista e na issue.
- [ ] Estados vazios, de erro e pendentes da tela.
- [ ] Contraste de qualquer par novo calculado e registrado aqui.

## Referências

Quadro de referências (imagens consultadas em 9/12/2026; medidas com
amostragem de pixels, salvo onde indicado "estimado"):

| Referência                                          | Papel                              | O que foi transferido                                                                                                                                                                                                                         | O que não foi                                   |
| --------------------------------------------------- | ---------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------- |
| Linear, página inicial (captura da tela de issue)   | hierarquia do cabeçalho e da issue | cabeçalho com o objeto (`CHAVE Título`, 1/84); título 20 px/600 e descrição 15 px sem rótulos; atividade em linhas de 13 px casca; propriedades à direita                                                                                     | marca, ícones, roxo, textos                     |
| Linear, docs "Creating issues" (diálogo de criação) | criação                            | diálogo ~610 px (estimado) com contexto `ENG › Template` em chip; título 18 px/600 e descrição sem borda; chips de propriedade de 28 px com borda; rodapé separado por linha com a ação à direita; superfície `#1c1d1f` sobre fundo `#101011` | "Create more", sugestões por IA, rascunho salvo |
| Linear, docs (lista com seleção)                    | lista e abas                       | abas de vista segmentadas ao lado do nome do time; grupo com fundo `#181c1c` e contagem casca                                                                                                                                                 | seleção em lote (ainda não existe no Puxiri)    |
| Rustrak, rustrak.dev (captura do painel)            | densidade e contenção              | superfícies neutras (`#161616` fundo, `#262626` cartão), acento só na ação; grupos Triagem/Monitoramento na lateral; contagem ao lado do nome                                                                                                 | verde-limão, gráficos, marca                    |

O quadro do Linear na documentação é um desenho de marketing (barras cinza,
sem texto): só serviu para confirmar colunas de largura fixa sem caixa e o `+`
no cabeçalho da coluna. A criação por coluna não foi adotada porque a API de
criação não recebe status.

Camada de identidade (Semente), que nenhuma referência tem: a paleta
castanha/casca/tucupi/urucum e o marcador de status que "germina" (vazio, meio
cheio, cheio) em coluna, lista e issue.

Paleta (9/12/2026). A versão anterior tingia toda a superfície de marrom
(matiz 30°, saturação 15% em 96% da tela) e foi rejeitada pelo dono. Paletas
dominantes medidas (quantização de pixels): Linear (lista) `#101011`, 3% de
saturação; Rustrak `#161616`, 0%; Dribbble "Dark Mode Kanban Board"
(MadeinFigma) `#141318`/`#3d3c41`, 3–11%; "Dark Mode Kanban Dashboard" (shot 25606179) `#18191b`, 5%; "Issue Tracker Web App" (Paulina Maguda) `#111216`;
única referência tingida, "AI Dashboard Sidebar" (shot 26648282), toda em
vinho e laranja, lê como conceito temático. Três opções foram renderizadas no
mesmo quadro e diálogo, claro e escuro: A grafite neutro + castanha
(escolhida), B grafite levemente quente + castanha (quase igual a A, mantinha
o tom sépia) e C grafite + verde (descartada: a ação ficaria com a cor de
concluído e de sucesso). Pinterest não carregou, a busca do Figma Community
devolveu 403 e o Behance veio vazio para navegador automatizado; ficaram de
fora.

Consultas anteriores (6/12/2026): "How we redesigned the Linear UI", "Linear
Method", "Conceptual model" e o README do Rustrak.

## Histórico

- 2026-12-31 — `/` com sessão e a volta do login (senha ou Muira) abrem
  `/itens`; a conclusão do setup continua levando a `/projects`.
- 2026-12-20 — Telas restantes no padrão aprovado: na issue, propriedades
  salvam ao mudar (sem botões "Salvar"), atividade em linhas compactas com
  avatar e nome (sem UUID), comentários sem texto técnico, edição recolhida em
  "Editar" e caixa de comentário compacta; lista com barra de filtros enxuta e
  chips só para valores definidos; gestão com checkboxes em linha, grade de
  métricas sem célula vazia e "Requisições por rota da API" como bloco; ajudas
  "Sobre o quadro" e "Sobre a busca de issues" removidas.
- 2026-12-09 — Paleta: superfícies em grafite neutro, castanha mais viva
  (`#e8894a` no escuro, `#a8501c` no claro) só em ação, foco e seleção.
- 2026-12-09 — Redesenho por referência (quadro e criação): cabeçalho com o
  nome do projeto e abas, configuração num menu, card com chips, coluna sem
  caixa e de largura fixa, criação em diálogo com aviso de conclusão.
- 2026-12-09 — Coluna centralizada sob cabeçalho de largura total; filtros em
  barra compacta; painel de propriedades com controle e botão na mesma linha;
  convites, sessões e gestão em blocos com título; "Atualizar consulta" no
  cabeçalho; "Movimentar" aparece no card sob o mouse ou com foco.
- 2026-12-07 — Cabeçalho global, notificações na barra lateral, paleta de
  comandos e atalhos, gestão em grupos com unidades legíveis, `/` com sessão
  vai para `/projects`, senha local pré-selecionada no setup.
- 2026-12-06 — Semente: nova direção (ADR 0010), substitui a versão "Trilha de
  trabalho" com acento amora.
