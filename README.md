# Puxiri

Gestor de trabalho self-hosted: uma instalação, uma organização, SQLite local e a interface embutida num único executável Rust.

> **Estado:** primeira versão utilizável, ainda em desenvolvimento. Mantenha a replicação ligada. O que falta está no [plano de desenvolvimento](docs/development-plan.md).

## O que já funciona

- **Projetos e issues:** quadro Kanban, título e descrição, prioridade, prazo, responsável, busca com filtros, comentários e a vista "meus itens".
- **Entrada:** setup com token de uso único, login por um provedor OIDC (Muira) ou pela autenticação própria (incompleta), convites por email (Sabiá, MillionSend ou Resend) e sessões com MFA.
- **MCP** em `/mcp`, autorizado pelo Puxiri.
- **Administração** em `/gestao`: pessoas, banimento, projetos, remetente de email, auditoria e replicação.
- **Recuperação de desastres** com [`sqlite-replication`](https://github.com/lucaswilliameufrasio/sqlite-replication): captura automática, envio opcional para S3 e restauração em arquivo novo.

No setup, escolha **Português (Brasil)** ou **English**. O idioma da organização define a interface, inclusive login, quadro e `/gestao`, e os emails do sistema. Nomes, descrições e outros dados cadastrados são exibidos como foram escritos.

No quadro, abra **Labels do projeto** para criar, renomear, arquivar ou filtrar por label. No detalhe da issue, membros podem aplicar ou remover labels. O filtro é aplicado antes da paginação e inclui usos de labels arquivadas.

Em **Campos customizados**, gerentes configuram campos de texto, inteiro, data, sim/não, opção única ou múltipla escolha. Os valores são preenchidos na criação ou no detalhe da issue. Até dois campos podem aparecer nos cards. Para tornar um campo obrigatório, primeiro preencha as issues abertas fora da lixeira.

O quadro e a página de coluna recebem avisos SSE quando uma alteração do projeto é confirmada pela API. Cada aviso revalida o acesso e contém apenas o ID do projeto, uma versão e o tipo de mudança. A tela consulta os dados novamente e mantém os formulários abertos. Há também uma consulta a cada 30 segundos para recuperar mudanças após interrupções; a tela suspensa desconecta o stream. Anexos e automações continuam pendentes.

No quadro, **Tipos de issue** permite ao gerente criar, renomear, arquivar e reativar tipos. O formulário de criação oferece apenas tipos ativos do projeto. Arquivar um tipo preserva as issues existentes; o tipo padrão de criação permanece ativo.

Na lista de issues, **Filtrar por campo customizado** busca um valor exato ou, em múltipla escolha, as issues que contêm a opção selecionada. Campos e opções arquivados continuam filtráveis. O filtro combina com texto, prazo e os demais critérios e pode ser guardado em uma vista.

Abra **Contagens dos resultados** para ver o total da busca no projeto e a distribuição por prioridade e categoria de status. A contagem inclui todas as páginas e exclui a lixeira.

Na lista de projetos, **Buscar issues nos meus projetos** aceita texto do título ou da descrição e a chave exata da issue. Inclui projetos arquivados dos quais você participa; resultados e contagens excluem a lixeira. Perder acesso a um projeto também remove suas issues da próxima consulta.

Em **Notificações**, novas atribuições avisam o responsável, e novos comentários avisam o criador e o responsável. Quem fez a alteração não recebe aviso. Abrir um aviso marca-o como lido e leva à issue; também é possível marcar todos como lidos. Avisos lidos expiram após 30 dias, não lidos após 90. Remover a participação no projeto apaga os respectivos avisos.

Convites valem sete dias por padrão. Com o servidor parado, use `puxiri invitation-lifetime --data-dir /caminho/dos/dados --days 3` para definir a validade dos próximos convites (1 a 365 dias). Os convites já emitidos mantêm o vencimento original.

Em instalações com senha própria, quem ainda não tem conta escolhe **Tenho um convite** na entrada, informa o token de uso único, o nome e uma senha. O Puxiri confirma o endereço do convite e abre uma sessão com os papéis concedidos. O token não pode ser usado para registrar outra conta.

Quem já tem conta local, mas ainda não participa da organização, usa **Já tenho conta e recebi um convite** no formulário de login. Informe o endereço confirmado do convite, a senha atual, o token e, se estiver ativo, o código do autenticador. O aceite do convite, os papéis e a nova sessão são gravados juntos.

O email de convite usa o idioma da organização (`pt-BR` ou `en`). Para Sabiá, `sabia/templates.json` inclui o modelo `organization-invite` nos dois idiomas. Quem usa uma chave de template personalizada deve disponibilizar a variante correspondente nessa chave.

Para envio direto por SendGrid, selecione **SendGrid** em `/gestao`, informe uma chave com permissão **Mail Send** e um remetente verificado na conta. O Puxiri usa a API global `/v3/mail/send`, sem fallback automático. O recibo HTTP 202 indica aceitação pelo provedor; não confirma entrega ao destinatário. O contrato foi testado localmente, sem homologação de conta ou integração com o Event Webhook do SendGrid.

Para **Cloudflare Email Sending**, habilite o domínio do remetente na Cloudflare e informe em `/gestao` o ID da conta, um token com permissão **Email Sending Write** e o endereço do remetente. O envio usa a [API REST](https://developers.cloudflare.com/email-service/api/send-emails/rest-api/), sem Worker intermediário. A integração de envio foi testada localmente; a entrega em conta real e o consumo de eventos de retorno ainda não foram homologados.

Para congelar cadastros, pare o servidor e execute `puxiri registration-mode --data-dir /caminho/dos/dados --mode disabled`. Contas que já participam da organização continuam entrando. O Puxiri suspende a emissão, o envio pendente e o aceite de convites. Para reabrir, use `--mode invite_only` (padrão); convites não cancelados permanecem sujeitos à validade original.

Em instalações Muira, `--mode open` permite que uma nova identidade com email verificado solicite entrada. Com senha própria, configure primeiro o remetente de email (no Sabiá, também o template `puxiri-signup`). Em **Solicitar cadastro**, a pessoa pede um token válido por 30 minutos e o usa em **Tenho um token de cadastro** para definir nome e senha. O pedido de email não reserva o endereço nem define uma senha.

Nos dois casos, a conta aguarda aprovação sem sessão nem acesso aos projetos. Um owner ou admin consulta os cadastros em `/convites` e emite um convite com os papéis desejados. Para concluir a entrada, a pessoa usa o Muira ou, na instalação com senha própria, o login com o token do convite.

Para impedir **novas contas** de um domínio e seus subdomínios, pare o servidor e use `puxiri registration-domain --data-dir /caminho/dos/dados --domain example.org --action deny`. Use `--action remove` para retirar essa regra. A verificação é local e vale também para convites usados para criar conta. Uma alteração de regra não bloqueia o login ou a recuperação de senha de pessoas já cadastradas.

Use `--action allow` para criar uma exceção, por exemplo em `escola.example.org`. A regra mais específica prevalece. `--action check` informa a decisão e a regra correspondente sem gravar uma alteração. Sem regra aplicável, o domínio é permitido.

Com o servidor parado, `puxiri import-registration-domains --data-dir /caminho/dos/dados --file dominios.txt --list-version 2026-12-01` substitui a lista local de domínios temporários. Use um domínio por linha (até 8 MiB); linhas vazias e comentários iniciados por `#` são ignorados. Um arquivo vazio remove a lista importada. Uma linha inválida preserva a versão anterior. Regras explícitas têm prioridade sobre a lista, que começa vazia; nenhum endereço é enviado a um serviço externo.

O login por senha conta falhas em uma janela de 15 minutos: 5 por endereço de email, 30 por IP de conexão e 300 na instalação. Ao atingir um limite, novas tentativas recebem HTTP 429 durante uma pausa que começa em 30 segundos e pode chegar a cinco minutos. Os contadores ficam no SQLite. Atrás de um proxy reverso, o limite por IP considera o proxy; cabeçalhos enviados pelo cliente não alteram a contagem.

**Diagnóstico de CAPTCHA (CLI).** Para testar um desafio recém-resolvido no seu domínio, use o comando do provedor:

- `puxiri check-turnstile --hostname tracker.example.org --action signup`
- `puxiri check-hcaptcha --hostname tracker.example.org --sitekey <UUID-público>`
- `puxiri check-recaptcha --hostname tracker.example.org` (reCAPTCHA v2 checkbox)

Forneça duas linhas por entrada padrão não interativa: primeiro o segredo, depois a resposta do widget. A verificação consome o token no provedor. O CLI distingue desafio recusado, credencial recusada e serviço indisponível. Esses comandos não ativam CAPTCHA no cadastro, recuperação ou login.

Para proteger **Solicitar cadastro**, use o CLI com o servidor parado e o diretório de dados da instalação. Salve o rascunho com `puxiri draft-captcha --provider turnstile --hostname tracker.example.org --sitekey CHAVE_PUBLICA`, fornecendo somente o segredo por entrada padrão. Use `hcaptcha` ou `recaptcha_v2` para os outros provedores. O comando imprime a revisão. Teste-a com `puxiri test-captcha-draft --revision REVISAO`, fornecendo por entrada padrão uma resposta nova do widget no domínio configurado (no Turnstile, ação `config_test`). Em seguida, use `puxiri signup-captcha --action activate --revision REVISAO` e reinicie o servidor. O formulário de cadastro passa a carregar o widget; no Turnstile, a ação no cadastro é `signup`. Para desativar, use `--action disable` com a revisão ativa. Criar outro rascunho não substitui a proteção em uso.

Para ativar o autenticador de uma conta local, pare o servidor e execute `puxiri enroll-totp --data-dir /caminho/dos/dados --email pessoa@exemplo.org` em um terminal privado, usando a mesma chave mestra da instalação. Insira a chave exibida no aplicativo autenticador e confirme com o código de seis dígitos. No próximo login, use um código novo junto com a senha. O comando não substitui um autenticador já ativo.

Para exigir o mesmo CAPTCHA também em **Esqueci minha senha**, acrescente `--protect-recovery` ao ativar a revisão com `signup-captcha`. Essa proteção continua valendo se o cadastro for suspenso. O Turnstile verifica a ação `password_reset` nesse formulário. Ativações sem a opção protegem apenas o pedido de cadastro.

Use `--protect-login` para pedir um desafio no login local após três falhas do mesmo IP de conexão dentro da janela de 15 minutos. O formulário exibe o widget quando o servidor exige a verificação. No Turnstile, a ação é `login`. Um desafio aceito não substitui senha, TOTP ou limites de tentativas. As duas opções podem ser combinadas.

Por padrão, ativar uma revisão protege o pedido de cadastro. Para proteger somente a recuperação de senha, use `--skip-signup --protect-recovery` na ativação. `--skip-signup` também pode ser combinado com `--protect-login`. É necessário selecionar ao menos um fluxo; para desativar todos, use `--action disable`.

Para não sobrescrever uma mudança feita por outro administrador, passe `--expected-change N` ao ativar, desativar ou restaurar a configuração. Use o número da última alteração mostrado em `/gestao`, ou `0` antes da primeira ativação. A revisão identifica o rascunho; o número muda também quando os fluxos da mesma revisão são alterados.

Se o painel estiver inacessível, `puxiri captcha-status --data-dir /caminho/dos/dados` consulta o SQLite em modo de leitura, sem credenciais do provedor ou chave mestra. Use `active_revision` para desativar, `last_change_revision` para restaurar e `change_number` em `--expected-change`. Uma revisão `null` indica que ela não existe.

Se uma troca de configuração causar problemas, pare o servidor e execute `puxiri signup-captcha --action rollback --revision REVISAO_DA_ULTIMA_ALTERACAO`. O comando restaura a última configuração ativa anterior, inclusive credencial e fluxos, sem exigir um novo desafio. Funciona também após `disable`; repetir o rollback não alterna configurações. Na primeira ativação ainda não há uma configuração anterior: use `disable` para desligá-la.

No setup com senha própria, o cadastro do autenticador faz parte da configuração pela tela. Depois de informar seus dados, a pessoa lê o QR code com o aplicativo autenticador (ou digita a chave exibida) e confirma com o código de seis dígitos. Só então a instalação, a conta de administrador e o autenticador são criados, juntos. A chave vale 10 minutos e aceita até cinco códigos errados; depois disso, gere uma nova chave na própria tela. Se a página for recarregada ou fechada antes da confirmação, nada foi criado: recomece com o mesmo token de setup. Ao terminar, a pessoa já está conectada e, no próximo login, usa a senha e um código novo, sem rodar comandos no servidor. O token de setup, que só sai do terminal do servidor, é a prova de posse exigida para esse cadastro ([ADR 0011](docs/adr/0011-authenticator-enrollment-during-setup.md)).

Para entrar por senha, um administrador da instalação precisa ter o autenticador ativo. Em instalações configuradas antes desse passo, o administrador que ainda não cadastrou o autenticador recebe no login a instrução de usar `puxiri enroll-totp`, descrito acima: como nesse caso só a senha está disponível, e a senha sozinha não basta para cadastrar o autenticador de um administrador, o cadastro continua no terminal do servidor. Membros sem o privilégio de administração da instalação podem continuar entrando apenas com senha se não tiverem ativado o autenticador.

Ao confirmar o autenticador, pela tela do setup ou pelo terminal, guarde os oito códigos de recuperação em local privado fora do servidor. Eles são exibidos uma vez; o SQLite guarda apenas os hashes. Esses códigos não são aceitos no campo de login do autenticador.

Se um administrador da instalação perder o autenticador, pare o servidor e execute `puxiri recover-admin-mfa --data-dir /caminho/dos/dados --email pessoa@exemplo.org` em um terminal privado, com a mesma chave mestra da instalação. O comando pede um código de recuperação ainda não usado, sem mostrar o que é digitado, e exibe uma chave nova para o aplicativo autenticador. Confirme com o código de seis dígitos; até lá nada muda, e o autenticador antigo e o código de recuperação continuam valendo se você errar, cancelar ou o processo cair. Ao confirmar, o autenticador antigo deixa de valer, aparecem oito códigos de recuperação novos (uma única vez), os antigos deixam de valer e todas as sessões dessa conta são encerradas. Depois, entre com a senha e um código do autenticador novo.

Quem perdeu também os códigos de recuperação acrescenta `--without-recovery-codes`. O comando avisa o que vai acontecer, pede que você digite de novo o e-mail da conta e pede a senha atual, também sem mostrá-la. Esse caminho nunca é o padrão e a auditoria registra que ele foi usado; o motivo e o risco estão na [ADR 0012](docs/adr/0012-administrator-authenticator-recovery-from-the-server.md). Senha e códigos nunca entram como argumento ou variável de ambiente. Os mesmos limites de tentativa do login valem aqui. Quem não administra a instalação recupera o acesso com um administrador.

Em instalações com senha própria e remetente configurado, **Esqueci minha senha** solicita um token para o endereço confirmado informado. A página dá a mesma resposta para endereços desconhecidos. O servidor agrupa pedidos para o mesmo endereço por 15 minutos. O email contém um token de uso único válido por 30 minutos; em **Tenho um token de recuperação**, a pessoa define a nova senha e depois entra novamente. As sessões anteriores são revogadas e o autenticador continua ativo. Para usar Sabiá, configure também o template `puxiri-password-reset` de `sabia/templates.json`.

Emails de atribuição e comentário começam desligados. Configure o remetente e libere a categoria em `/gestao`; cada pessoa pode desativá-la nas preferências do sino. Para Sabiá, o template de atividade está em `sabia/templates.json`. O servidor verifica os novos avisos a cada 30 segundos, usa o email primário confirmado e não envia avisos anteriores à ativação nem com mais de 24 horas. O teto padrão é de 100 tentativas por dia no fuso da organização. Com o servidor parado, altere com `puxiri activity-email-budget --data-dir /caminho/dos/dados --limit 50`. Uma tentativa de resultado desconhecido não é repetida automaticamente.

Após uma recusa por limite do provedor (HTTP 429), um email de atividade pode ter até cinco tentativas no total. Cada tentativa usa a configuração de remetente original, conta no teto diário e revalida o destinatário e a relevância do aviso. O intervalo começa em um minuto e respeita `Retry-After`.

**Retornos do Resend.** Consulte `SELECT revision,provider FROM mail_sender_revisions ORDER BY revision` no SQLite. Para cada configuração Resend, cadastre `/callbacks/resend/<revision>` na URL pública da instalação para `email.complained` e `email.bounced`. Guarde o segredo de assinatura de cada endpoint em um arquivo privado JSON no formato `{"1":"whsec_…"}`, indique seu caminho em `PUXIRI_RESEND_WEBHOOK_KEYS_FILE` e reinicie o servidor. Mantenha as chaves anteriores enquanto houver retornos esperados. A reclamação ou devolução permanente do tipo `General` bloqueia envios futuros ao endereço apenas quando configuração, identificador da mensagem e destinatário correspondem a um recibo local. A conta e o sino permanecem ativos. Envios anteriores ao registro de recibos não podem ser correlacionados.

Em **Status do projeto**, o gerente define nome, categoria, ordem e visibilidade no quadro. Para arquivar um status em uso, confira quantas issues estão fora e dentro da lixeira e escolha um status de destino. A migração atualiza a conclusão e o histórico de cada issue sem restaurar itens da lixeira nem emitir eventos de atividade. A categoria de um status em uso não pode ser alterada.

A **Lixeira do projeto** fica na lista de issues. Membros podem enviar e restaurar issues pelo detalhe; gerentes também podem excluí-las permanentemente. O servidor verifica a retenção a cada cinco minutos, em lotes de até 32. O prazo padrão é de 30 dias. Para alterá-lo com o servidor parado, execute `puxiri trash-retention --data-dir /caminho/dos/dados --days 60`. Projetos arquivados e issues com eventos ainda referenciados por jobs não são expurgados automaticamente.

Na lista de issues, combine texto e filtros, incluindo **Sem responsável**, **Sem prazo**, **Somente atrasadas** ou um intervalo inclusivo de datas. Em **Vistas salvas**, qualquer participante pode guardar os filtros em uma vista pessoal; gerentes também podem publicar uma vista para a equipe e defini-la como padrão. Ao abrir o projeto pela lista, a última vista pessoal usada tem preferência sobre a padrão do projeto.

## Rodar com Docker Compose

`compose.yaml` sobe só o Puxiri. Não há TLS: coloque um HTTPS seu na frente da porta publicada.

```sh
cp .env.example .env                              # preencha PUXIRI_BROWSER_ORIGIN
docker compose build                              # precisa de ../sqlite-replication
docker compose run --rm -it puxiri setup-token    # primeira instalação, com o serviço parado
docker compose up -d
```

Imagem publicada, para não compilar: `ghcr.io/lucaswilliameufrasio/puxiri:<versão>` (só `linux/amd64`). Para deploy pelo Uirapuru, use `deploy/uirapuru/compose.yaml` com estratégia `recreate` e uma réplica: o SQLite aceita uma instância só. Detalhes no [ADR 0009](docs/adr/0009-secrets-from-the-environment-and-uirapuru-deploy.md).

O [modelo de variáveis do Uirapuru](deploy/uirapuru/.env.example) sugere `PUXIRI_IMAGE=ghcr.io/lucaswilliameufrasio/puxiri:latest`. Cole o modelo no editor de variáveis ou passe `{"path":"deploy/uirapuru/.env.example"}` à API de descoberta (`POST /v1/services/{id}/env-discovery`). Para fixar a imagem, use uma tag de versão ou um digest.

## Configuração

### Linux com systemd, sem contêiner

Para uma instalação nova em um host com systemd, compile com `mise exec -- make install build` no checkout com `../sqlite-replication`. A unidade em `deploy/systemd/puxiri.service` usa um usuário de sistema dedicado, o diretório `/var/lib/puxiri` e a porta `127.0.0.1:3000`. Configure o proxy HTTPS para essa porta. Não execute o serviço e o Compose sobre o mesmo banco.

```sh
sudo useradd --system --user-group --home-dir /var/lib/puxiri --no-create-home --shell /usr/sbin/nologin puxiri
sudo install -m 0755 target/release/puxiri /usr/local/bin/puxiri
sudo install -m 0644 deploy/systemd/puxiri.service /etc/systemd/system/puxiri.service
sudo install -d -m 0700 -o puxiri -g puxiri /var/lib/puxiri
sudo install -d -m 0700 /etc/puxiri
sudoedit /etc/puxiri/puxiri.env
```

No arquivo de ambiente, defina `PUXIRI_BROWSER_ORIGIN=https://seu-dominio` com a origem pública real, sem `export`. Para a primeira configuração, em um terminal interativo:

```sh
sudo chmod 0600 /etc/puxiri/puxiri.env
sudo -u puxiri /usr/local/bin/puxiri setup-token --data-dir /var/lib/puxiri
sudo systemctl daemon-reload
sudo systemctl enable --now puxiri.service
sudo systemctl status puxiri.service
```

Abra a origem pública e use o token. Os logs ficam em `journalctl -u puxiri.service`. Para conferir o SQLite sem modificá-lo, use `sudo -u puxiri /usr/local/bin/puxiri doctor --data-dir /var/lib/puxiri`.

### Variáveis de ambiente

Tudo vem do ambiente, segredos inclusive. Ciphera, Infisical e Vault entram pelo `run` ou pelo agente de cada um.

| Variável | Padrão | Para quê |
| --- | --- | --- |
| `PUXIRI_BROWSER_ORIGIN` | — | Origem HTTPS pública. Sem ela, a interface autenticada fica desligada. |
| `PUXIRI_BIND` | `127.0.0.1:3000` | Endereço de escuta (`0.0.0.0:3000` na imagem). |
| `PUXIRI_DATA_DIR` | `data` | Banco, réplica local e restaurações. |
| `PUXIRI_MASTER_KEY_BASE64` | — | Master key (32 bytes em base64). Sem ela, é criada em `master.key` no diretório de dados. |
| `PUXIRI_REPLICATION_INTERVAL_SECONDS` | `300` | Intervalo da captura automática; `0` desliga. |
| `PUXIRI_REPLICATION_GENERATION_HOURS` | `24` | Idade em que começa uma geração nova, a partir de um snapshot. |
| `PUXIRI_REPLICATION_RETAIN_GENERATIONS` | `7` | Gerações mantidas no S3. |
| `PUXIRI_REPLICATION_S3_BUCKET` | — | Liga o envio para S3. Também: `_PREFIX`, `_REGION`, `_ENDPOINT`, `_PATH_STYLE`. |
| `PUXIRI_REPLICATION_S3_TIMEOUT_SECONDS` | `300` | Prazo por operação do SDK S3, incluindo retentativas (1–86400 segundos). Não limita a duração total de uma captura ou restauração. |
| `PUXIRI_REPLICATION_S3_ACCESS_KEY_ID`, `_SECRET_ACCESS_KEY` | — | Credenciais do S3, só por ambiente. |
| `RUST_LOG` | `info` | Nível dos logs (JSON). |

**Guarde a master key fora do servidor.** O S3 recupera o banco, mas os segredos dentro dele (TOTP, chaves de email) só abrem com a mesma chave. Para exportar a de uma instalação existente: `docker compose cp puxiri:/data/master.key - | tar -xO | base64 -w0`.

Saúde: `GET /health/live` e `GET /health/ready`.

Se `PUXIRI_REPLICATION_S3_PREFIX` não estiver definida, o prefixo padrão é `puxiri`. Defini-la como uma string vazia desativa a réplica remota mesmo com um bucket configurado; a captura local continua disponível.

Para verificar o banco de uma instalação ou de uma cópia restaurada, execute `puxiri doctor --data-dir /caminho/dos/dados`. O comando abre `puxiri.sqlite3` em modo de leitura e verifica `quick_check`, referências de chaves estrangeiras e o histórico de migrações contra a versão deste binário. Emite o resultado em JSON quando consegue concluir a inspeção e sai com erro se algum teste falhar. Não exige a chave mestra nem testa credenciais ou a disponibilidade do S3.

Para recuperar uma geração anterior, execute `puxiri list-replication-generations` com o destino S3 configurado. O comando lista os IDs com manifesto publicado, do mais recente ao mais antigo. Use `puxiri restore-remote --generation ID --output recuperado.sqlite3` para restaurar o último ponto daquela geração em um arquivo novo. Repositórios legados sem ID continuam acessíveis por `restore-remote` sem `--generation`.

Se você registrou o ponto confirmado de uma captura, acrescente `--txid N` ao comando com `--generation ID` para recuperar exatamente aquele ponto. O TXID pertence à geração: se não existir nela, o comando falha sem publicar o arquivo de saída.

Confira o arquivo recuperado com `puxiri doctor --database recuperado.sqlite3`. Essa opção seleciona o arquivo diretamente, mesmo quando `PUXIRI_DATA_DIR` aponta para a instalação em uso.

Com as variáveis `PUXIRI_REPLICATION_S3_*` do destino configuradas, execute `puxiri check-replication-s3` para testar escrita, metadados, leitura, exclusão e listagem. O comando cria um objeto exclusivo em `<prefixo>/checks/`, confere seu conteúdo e solicita a exclusão mesmo quando a leitura falha. Se uma operação sobre o objeto não for confirmada, retorna código diferente de zero e informa a chave para inspeção. A listagem usa `<prefixo>/generations/`; sem essa permissão, o comando também falha, ainda que o objeto de teste tenha sido limpo. Se a leitura sem credenciais recuperar o conteúdo desse objeto, o comando retorna código diferente de zero. Uma recusa ou um resultado inconclusivo não certifica a privacidade de outros objetos ou endpoints. Esse teste não cria uma réplica nem substitui o ensaio de restauração.

### Recuperar depois de perder o servidor

A retenção da réplica S3 conta gerações com manifesto publicado. Uma transferência interrompida antes do manifesto pode deixar segmentos no bucket; esses segmentos não são pontos de restauração e não reduzem o número de gerações completas mantidas. O Puxiri deixa esses objetos parciais intactos.

Em buckets com versionamento, a retenção remove as gerações antigas da listagem atual. O S3 pode manter marcadores de exclusão e versões anteriores que continuam ocupando espaço. Para limitar esse espaço, configure no bucket a expiração de versões não atuais no prefixo dedicado à réplica, conforme o prazo de recuperação da instalação.

Em um host isolado, use a mesma versão do Puxiri, as variáveis `PUXIRI_REPLICATION_S3_*` do destino e um diretório novo e privado. Não inicie `serve` no volume vazio: uma captura automática poderia publicar outra geração no mesmo prefixo.

```sh
mkdir -m 700 recuperacao
puxiri restore-remote --output recuperacao/puxiri.sqlite3
```

O comando apenas lê do S3 e recusa sobrescrever arquivos. Antes de iniciar a instalação recuperada, forneça a **master key original** por `PUXIRI_MASTER_KEY_BASE64`. No ensaio, mantenha a saída de rede bloqueada, desligue a captura automática (`PUXIRI_REPLICATION_INTERVAL_SECONDS=0`) e não aponte a instância de teste para o prefixo de produção. Confira o login e uma issue com comentário conhecida no ponto recuperado. Convites pendentes no snapshot precisam ser revisados antes de reabilitar envios.

## Desenvolvimento

Versões fixadas em `.mise.toml`: Rust 1.99.1, Node 24.21.0, pnpm 11.21.0. Em uma instalação de desenvolvimento nova, prepare a mesma revisão da biblioteca usada na publicação:

```sh
git clone https://github.com/lucaswilliameufrasio/sqlite-replication ../sqlite-replication
git -C ../sqlite-replication switch --detach "$(cat sqlite-replication.rev)"
```

```sh
mise install
mise exec -- make install    # dependências da interface
mise exec -- make serve      # http://127.0.0.1:3000, dados em ./data
mise exec -- make check      # formatação, lint, testes Rust e web, E2E e contratos S3 (precisa de Docker)
make test-replication-s3     # replicação contra um RustFS descartável
```

### O que os testes de integração comprovam

| Integração | Evidência disponível neste repositório | Validação externa pendente |
| --- | --- | --- |
| Login Muira | Callback HTTP do Puxiri, sessão, vínculo por identidade e descriptografia do segredo; troca de código simulada no ensaio de recuperação | Login HTTPS de ponta a ponta em uma instalação Muira de homologação |
| Email Sabiá | Envio para servidor HTTP local, chave de idempotência, aceite, rejeição e retomada de pendências | Recebimento da mensagem pelo destinatário de teste |
| Email MillionSend e Resend | Construção da mensagem e contratos dos clientes | Envio em conta autorizada e confirmação de recebimento por provedor |
| Réplica S3 | Captura, retenção e restauração em RustFS descartável, com nova sessão e leitura de comentário | Repetir no serviço de armazenamento que a instalação vai usar |

O ensaio de upgrade parte do schema 48 em SQLite e abre uma cópia com o migrador usado no startup, conferindo os checksums históricos e os dados. O [`database-migrator` v1.1.0](https://github.com/lucaswilliameufrasio/database-migrator/releases/tag/v1.1.0) já oferece API estável em Linux x86-64. Adotá-lo ainda exige validar a importação do histórico `_sqlx_migrations`; reaplicar o SQL em uma instalação existente não é um procedimento de migração.

### Carga do quadro durante captura

`puxiri serve --browser-api-concurrency N` (ou `PUXIRI_BROWSER_API_CONCURRENCY`) ajusta o limite simultâneo da API do navegador, de 1 a 64, com padrão 8. `/gestao` mostra o limite e o total de recusas. Quando todas as vagas estão ocupadas, a API responde `503 service_busy` com `Retry-After: 1`. O exemplo lê a mesma variável; para comparar limites em Docker, passe `--env PUXIRI_BROWSER_API_CONCURRENCY=N`.

O exemplo `board_load` usa um banco temporário com o schema do produto, 100 mil issues em um projeto, 50 buscas textuais paginadas e 50 movimentos entre duas colunas. A primeira captura local começa junto com a carga. Para reproduzir em Linux x86-64:

```sh
mise exec -- cargo build --release --locked --example board_load
docker run --rm --network none --cpus 1 --memory 1g --memory-swap 1g \
  --mount "type=bind,src=$PWD/target/release/examples/board_load,dst=/probe,readonly" \
  --entrypoint /probe rust@sha256:f49565f188ee00bc2a18dd418183f2c5f23ef7d6e691890517ed341a598f67c3
```

Na execução local de 26/11/2026, a busca teve p95 de 135 ms, o movimento 14 ms e a captura levou 18,36 s. São tempos dos serviços Rust com uma sequência de operações, sem HTTP, upload nem 20 usuários concorrentes. Não constituem uma garantia de capacidade.

Para exercitar a API por HTTP em loopback, acrescente `10`, `20` ou `40` depois do nome da imagem. Cada cliente tem usuário e sessão próprios; em dez rodadas busca, edita sua issue e consulta o topo da coluna antes de tentar movê-la. Não há retry de erros. A captura começa junto com o tráfego. Sem pausa esse cenário mede uma rajada; para simular aproximadamente uma ação por segundo por pessoa, acrescente `--env PUXIRI_BENCH_PACED=1` às opções do Docker. Cada cliente espera a resposta antes de prosseguir.

Com a busca textual partindo das correspondências do índice FTS, uma execução local no modo espaçado produziu:

| Sessões | Busca p95 | Edição p95 | Movimento p95 (inclui leitura do destino) | Resultado |
|---|---:|---:|---:|---|
| 10 | 4,2 ms | 11,8 ms | 15,3 ms | 299/300 operações concluídas; 1 conflito de ordenação |
| 20 | 6,4 ms | 14,0 ms | 19,3 ms | 599/600 operações concluídas; 1 conflito de ordenação |

Os percentis incluem somente operações bem-sucedidas. Sem pausa, o limite de oito requisições em andamento rejeitou trabalho com HTTP 503: com 20 sessões houve 462 operações rejeitadas em 600. HTTP 409 significa que outro movimento mudou a posição pretendida. Esses resultados medem um único quadro e uma busca seletiva, sem HTTPS, proxy ou SaaS, com gerador e servidor compartilhando a mesma cota; não indicam um limite fixo de membros por equipe.

Em 02/12/2026, o ensaio foi repetido duas vezes no Puxiri `0d839b7` (com o exemplo aceitando 40 sessões), `sqlite-replication` `d708fd2`, 100 mil issues, 1 vCPU e 1 GiB:

| Sessões e ritmo | Operações concluídas (execuções 1 / 2) | HTTP 503 | HTTP 409 |
|---|---:|---:|---:|
| 20, espaçado | 572/600 · 544/600 | 16 · 28 | 12 · 28 |
| 40, espaçado | 1200/1200 · 1145/1200 | 0 · 44 | 0 · 11 |
| 40, rajada | 72/1200 · 106/1200 | 1120 · 1084 | 8 · 10 |

Com 40 sessões espaçadas, o p95 das operações bem-sucedidas variou entre 1,7–1,8 ms na busca, 5,3–39,0 ms na edição e 5,5–10,4 ms no movimento nessas duas execuções. Os resultados variaram entre execuções e não pioraram de forma monotônica com mais sessões. Essas rodadas registraram apenas o status HTTP.

Na repetição com classificação dos erros, as 40 sessões espaçadas concluíram 1.200/1.200 operações (p95 de 1,8 ms na busca, 5,2 ms na edição e 5,4 ms no movimento). A rajada concluiu 81/1.200, com 7 conflitos e 1.112 respostas `503`; todas as 1.112 foram `service_busy`, o limite de concorrência da API. Nenhuma resposta foi `storage_unavailable`. Isso identifica o gargalo observado nessa rajada; não comprova capacidade sustentada, ausência de contenção interna no SQLite nem um limite de membros por equipe.

Com o Puxiri `e051efb`, repetimos a comparação com as mesmas 40 sessões, 100 mil issues, 1 vCPU e 1 GiB. Cada linha de rajada contém duas execuções; a carga espaçada foi executada uma vez por limite:

| Vagas na API | Operações concluídas na rajada | `503 service_busy` | Conflitos `409` | Operações concluídas no ritmo espaçado |
|---:|---:|---:|---:|---:|
| 8 | 115/1200 · 114/1200 | 1074 · 1075 | 11 · 11 | 1200/1200 |
| 16 | 229/1200 · 213/1200 | 929 · 948 | 42 · 39 | 1200/1200 |
| 32 | 667/1200 · 652/1200 | 295 · 289 | 238 · 259 | 1200/1200 |

Não houve `storage_unavailable`. Na rajada, o p95 dos movimentos bem-sucedidos aumentou de 14,9–22,5 ms (8 vagas) para 76,2–92,1 ms (32 vagas). Mais vagas aumentaram o total concluído, mas também expuseram mais disputas de ordenação: todos os clientes movem cards para o topo das mesmas duas colunas. Como a carga espaçada concluiu todas as operações nos três limites, mantivemos o padrão de oito. A comparação não é um teste de capacidade sustentada.

## Documentação

- [Plano de desenvolvimento](docs/development-plan.md): fases, decisões e o que falta.
- [Decisões (ADRs)](docs/adr/): v1 utilizável com Muira (0006), recuperação e administração (0007), S3 e gerações (0008), segredos e Uirapuru (0009).
- [Spikes e validações da Fase 0](docs/validation-spikes.md): o que cada harness de teste cobre e o que deixa de fora.
- Desenho de cada área em [`docs/`](docs/).

## Licença

Sem licença por enquanto: o código está público para leitura, mas todos os direitos são reservados.
