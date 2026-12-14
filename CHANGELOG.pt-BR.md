# Changelog

O que mudou em cada versão do feathertune. Os instaladores estão na [página de releases](https://github.com/bps2414/feathertune/releases). (English: [CHANGELOG.md](CHANGELOG.md))

## 1.8.1 — 2026-12-14

- **Sem stutter no áudio em segundo plano:** removida a coleta de lixo forçada e a limpeza de memória a cada dois minutos que atingiam os processos de áudio e do renderer durante a reprodução. O serviço de áudio do WebView2 agora fica fora do Modo de Eficiência do Windows (EcoQoS), com prioridade acima do normal e sem redução de working set, e o renderer fica fora de EcoQoS enquanto toca. A limpeza completa de memória roda uma única vez depois de 15 segundos pausado em segundo plano.
- **Muito mais leve minimizado ou atrás de jogos:** minimizar a janela agora coloca o WebView2 no mesmo estado econômico da bandeja, buscas de letra e cor do álbum esperam até alguma janela visível precisar delas, a barra de título pula animações de 30 fps quando sem foco, o progresso na barra de tarefas pausa atrás de apps e jogos em tela cheia, e o worker do crossfade dorme até perto da janela do fade.
- **Scripts da página e Web Audio mais leves:** a aba Letra só monta o DOM quando está aberta e visível, os pings de posição em segundo plano passam para 45 s sem reprocessar a fila, e a análise de faixa recicla os buffers do AudioWorklet e da FFT sem alocar por quadro.
- Ainda não conferido no app rodando: sessões longas em segundo plano, carga em jogos e medições do `measure.ps1` neste build.

## 1.8.0 — 2026-12-13

- **App mais leve no Windows:** uma passada em inicialização, CPU, memória e desenho. Os dados da página vão assim que ela fica pronta, o grafo de áudio só começa quando um efeito, a análise, o crossfade ou o visualizador precisa dele, as letras mantêm menos camadas com brilho, e a barra de título, as letras e as capas reaproveitam o que já desenharam.
- **Menos memória na bandeja:** com a janela oculta, o app libera os caches da página e reduz a memória dos seus processos a cada dois minutos.
- **Menos checagens no filtro de rastreadores:** com uma lista curta, só as requisições aos hosts da lista são checadas.
- Ainda não medido: o ganho em CPU, memória e tempo de inicialização.

## 1.7.0 — 2026-12-10

- **Um editor novo de compartilhar:** compartilhe só a música (a capa sobre um fundo feito das cores dela, em gradiente quando a capa tem um), a letra com a capa ou um vídeo curto de um trecho. Abra pelo botão de compartilhar da letra ou por **Compartilhar música...** no menu da bandeja.
- **Vídeos e GIFs da letra:** um MP4 ou GIF de até um minuto (o GIF até 20 s) com as palavras acendendo no tempo, palavra por palavra. Eles não têm som.
- **Doze templates** (Cartão, Capa, Bloom, Vinil, Polaroid, Editorial, Recibo, Vidro, Brat, Tinta, Escuro, Papel) em Story, Post, Quadrado e Largo, com fontes, animações das palavras, efeitos (duotone, dither, halftone, vinheta, grão, brilho) e presets salvos.
- **Tradução na imagem:** abaixo da letra ou no lugar dela, no idioma que você escolher.
- **A marca feathertune é opcional.**
- Ainda não conferido no app rodando: o MP4 em todo PC (precisa do codificador H.264 do navegador), copiar para a área de transferência e cada template em músicas reais.

## 1.6.1 — 2026-12-01

- **Vinil sem o braço:** o tema agora mostra só a capa e o disco girando.
- Ainda não conferido no app rodando: o tema neste build.

## 1.6.0 — 2026-12-01

- **Letras imersivas:** um visual limpo só com a capa, a letra sincronizada e a barra do player, na janela ou em tela cheia. Abra pelo botão novo na barra do player ou com `I`, use `F` para a tela cheia e `Esc` para sair; a barra some com o mouse parado, e o modo sai da frente na hora durante um anúncio.
- **Seis temas de letra:** feathertune, Bloom, Velvet, Spark, Vinil (um disco que gira saindo da capa, com um braço que acompanha a música) e Capa (a capa inteira, de ponta a ponta). Escolha nas configurações, com prévias da faixa tocando, ou no próprio modo. Ele também pode abrir sozinho na aba Letra.
- **A letra acompanha o pulo na música:** o verso cantado continua aceso e no meio depois de ir para outro trecho, sem precisar pausar e dar play de novo.
- **Clicar num verso pula para ele** também enquanto a letra desliza sob o ponteiro, e no modo imersivo.
- Ainda não conferido no app rodando: as duas correções da letra neste build, o botão novo em outras escalas de tela e o custo do modo imersivo.

## 1.5.0 — 2026-12-01

- **Boas-vindas na primeira instalação:** o idioma para onde a letra é traduzida, se o Discord mostra o que você ouve, iniciar com o Windows e os passos até a sua primeira letra sincronizada. Aparece uma vez; quem atualiza não vê.
- **O app de celular é assinado com a chave própria do projeto** (0.2.3): os anteriores usavam uma chave de template que qualquer um tem, então uma atualização falsa poderia passar pela nossa. O Android não instala este por cima deles: **desinstale antes o app antigo do celular** e pareie o celular de novo.
- **O que ele é, dito com todas as letras:** o README e o site dizem qual site o app abre, com um aviso legal completo, e explicam por que o Windows alerta sobre o instalador e como conferi-lo.
- Atualizações de segurança das dependências (tokio e as ferramentas de build do site e do app de celular).
- Ainda não conferido no app rodando: a escolha do Discord das boas-vindas num build de release e o app de celular 0.2.3 num celular.

## 1.4.2 — 2026-11-30

- **Procurar atualizações pelas configurações:** a página Sobre mostra a versão e um botão **Procurar atualizações**; quando há uma mais nova, **Atualizar e reiniciar** a instala e volta no mesmo perfil. Funciona também com o Launcher desligado.
- Ainda não conferido no app rodando: uma atualização de verdade pelo botão (esta é a primeira versão que o tem).

## 1.4.1 — 2026-11-30

- **Seu perfil na barra de título:** a foto (ou a inicial) e o nome do perfil em uso, numa pílula de vidro ao lado do nome do app, com um anel na cor do álbum. Clique nela para abrir a Conta nas configurações; ela acompanha na hora um nome ou foto novos. Numa janela estreita o nome sai primeiro, depois a pílula.
- Ainda não conferido no app rodando: como fica em capas claras, com um nome longo, em 150% de escala e numa janela estreita.

## 1.4.0 — 2026-11-30

- **Perfis:** cada um tem sua própria conta, ajustes, plugins, extensões, Last.fm, histórico, celulares pareados e posição da janela. O que você tem hoje vira o perfil original, intocado; crie outros na nova página **Conta** das configurações, do zero ou copiando só os ajustes. Até 8; ficam separados, não protegidos por senha.
- **Uma tela de perfis ao abrir o app:** o banner do perfil selecionado, em dither nas cores dele, com os perfis numa prateleira fosca. Pergunte sempre, abra o último ou sempre um deles; segure Shift ao abrir para escolher mesmo assim, ou use **Trocar de perfil...** no menu da bandeja. Só aparece quando há mais de um perfil, e nunca ao iniciar com o Windows.
- **Foto e banner** em cada perfil: imagens suas ou um dos quatro banners que vêm com o app. O efeito da tela pode ser dither, vidro ou nenhum (nenhum também desliga a animação dela).
- Ainda não conferido no app rodando: duas contas reais e duas sessões do Last.fm lado a lado, um celular pareado em cada perfil, e atualizar ou desinstalar com vários perfis. A presença no Discord usa sempre a conta do Discord aberta no PC.

## 1.3.1 — 2026-11-27

- **Palco: o cartão de abertura não fica mais por cima da letra.** A capa, o título e o artista da abertura agora saem quando a primeira linha chega, em vez de ficarem atrás da letra pelo resto da música.
- **Palco: a capa do álbum volta a carregar.** Ele tenta primeiro a capa em alta resolução, depois a capa como o site a entrega e depois a do próprio player, então uma capa que falha num tamanho ainda aparece; o endereço em alta resolução agora só muda o tamanho e mantém as outras opções do site.
- Ainda não conferido no app rodando: a abertura saindo na hora certa e a capa em várias faixas.

## 1.3.0 — 2026-11-27

- **Palco reformulado com visual cinematográfico:** saíram o fundo em blocos 8×8, os holofotes artificiais e os cortes bruscos para papel claro, entrando uma tela de capa com blur Gaussiano suave (`128×128`), crossfade A/B entre faixas, lavagens cromáticas lentas e grading escuro consistente (mesmo em capas brancas).
- **Tipografia variada sem esticar nem repetir glow neon:** o Palco agora combina Instrument Serif (regular e itálico), Plus Jakarta Sans, Syne e Anybody em quatro direções de arte (`cinema`, `editorial`, `poster`, `nocturne`) com papéis distintos entre versos e refrões, removendo o esticamento horizontal por palavra e a camada duplicada de brilho neon em todas as palavras.
- **Animações fluidas e transições limpas:** saíram as entradas secas sem fade, letras piscando em 1 ms, saídas em degraus, flashes brancos e estrelas clip-art, entrando revelações cinematográficas suaves (incluindo iluminação progressiva de foco suave), saídas sem colisão e enquadramento equilibrado em oito composições refinadas.
- **Capas corrigidas e fim das capas duplicadas:** removida a capa voadora duplicada e corrigido o ciclo de vida das cenas para atualizar no lugar quando a letra ou o fundo chegam para a mesma faixa; agora as capas ficam em molduras quadradas fixas em alta resolução, com recorte de barras pretas em miniaturas 4:3, fade suave ao carregar, fallback em caso de erro e créditos sem sobreposição com "A seguir".
- Ainda não conferido no app rodando: o fluxo visual do Palco em faixas e capas variadas, o recorte em miniaturas 4:3/16:9 e o custo de CPU/GPU enquanto aberto.

## 1.2.2 — 2026-11-26

- **Progresso na barra de tarefas agora é configurável:** desligue **Progresso na barra de tarefas** em Geral > Janela e bandeja > Controles na barra de tarefas (`[taskbar] progress = false`) para remover na hora a barra de progresso (e o estado amarelo ao pausar) do ícone na barra de tarefas, mantendo os botões na miniatura.

## 1.2.1 — 2026-11-23

- **O Palco agora é Experimental:** vem desligado e o botão dele some da barra de título até você ligá-lo nas configurações e reiniciar o app. Se você usava, ligue de novo nas configurações.

## 1.2.0 — 2026-11-17

- **Palco: a letra em tela cheia dirigida** (Letras): abra o Palco pela aba Letras ou pela barra de título para ver a letra em tela cheia com palavras nascendo junto com a voz, cenas variadas, lados de dueto, cortes instrumentais, linhas em eco e um tema claro de papel além do escuro.
- **Análise de faixa pelo relógio de áudio** (Experimental): as batidas e o volume agora seguem o próprio relógio do áudio e o andamento é refinado ao longo da faixa inteira, mantendo os efeitos na batida firmes e levando a análise junto quando o crossfade sobrepõe.
- **Aba Letras e janela mais leves:** as linhas da letra não ficam mais promovidas em camadas próprias da GPU quando paradas, o ícone da bandeja é reaproveitado nas atualizações, e `config.toml`, estatísticas e dados de extensões salvam de forma atômica para não deixar arquivo pela metade.
- **Crossfade, efeitos sonoros e anúncios mais firmes:** uma faixa que demora um pouco mais para acabar segura o fade em vez de voltar ao volume cheio, pular silêncio e o nível Automático de efeitos evitam disparos falsos, e todo efeito de áudio, fade e voz de transição sai do caminho assim que entra um anúncio.
- **Controle pelo celular 0.2.2 e extensões:** o pareamento espera confirmação criptografada antes de gastar o código único, o app do celular mantém a tela fluida e lida melhor com falhas do cofre do aparelho, requisições de extensões ficam restritas a hosts públicos, extensões WebAssembly rodam com limite de combustível e timers, e uma atualização de extensão que peça permissões novas espera sua aprovação.
- Ainda não conferido no app rodando: o Palco numa sessão completa, os ajustes de tempo do áudio e do crossfade de ouvido, e o pareamento do controle pelo celular 0.2.2 numa rede Wi-Fi real; as medições de custo dos plugins novos ficam pendentes.

## 1.1.1 — 2026-11-16

- **Efeito sonoro novo: festa no outro cômodo** (Áudio): a música abafada atrás de uma parede, como se você estivesse no banheiro ou na garagem de uma festa.
- **Efeitos sonoros combinam:** cada efeito agora tem seu próprio switch, então dá para ligar vários ao mesmo tempo (por exemplo, festa mais reverb). Um `config.toml` com um efeito continua com ele.
- **Fontes para a aba Letras** (Letras): escolha uma fonte, baixe uma de uma biblioteca de fontes gratuitas (cursivas, manuscritas, de destaque, sem serifa e com serifa) ou importe seu próprio arquivo (TTF, OTF, WOFF, WOFF2).
- **Crossfade:** o fade simples agora segue a duração real da faixa quando ela muda tarde (154 s virando 153,6 s), então termina junto com a faixa em vez de vazar para o começo da próxima, que depois subia de uma vez.
- **Letra na batida** (Experimental): o pulso do brilho ficou bem mais suave e não salta mais para ressincronizar a cada poucas batidas; parecia o brilho cintilando.
- Ainda não conferido no app rodando: o efeito novo de ouvido, as fontes na aba Letras e a correção do crossfade na faixa em que apareceu.

## 1.1.0 — 2026-11-16

- **Letras mais leves, com o mesmo visual.** As palavras, a tradução e a romanização agora acendem sem a linha ser pintada de novo a cada quadro, e o brilho atrás da capa é uma imagem pronta em vez de um blur ao vivo. Era aqui que um PC fraco engasgava na aba Letras.
- **Nível de efeitos** (Aparência): Automático, Completo ou Leve. O Leve mantém o visual com menos para desenhar: menos linhas da letra preparadas com antecedência, a barra do player lisa em vez de vidro fosco, o fundo parado, sem pulso no brilho e o visualizador com metade dos quadros. O Automático fica no Completo, a menos que o app veja que o PC não acompanha.
- **Crossfade refeito (Experimental).** O segundo player oculto agora toca o fim da faixa atual enquanto o player passa para a próxima no início do fade. Não há mais salto no meio da próxima faixa, e o título, a letra e o scrobble mudam junto com o som. Ele também copia seu equalizador e compressor. Quando não consegue sobrepor, o app volta ao fade simples, como antes.
- **Efeitos sonoros** (Áudio): 8D, reverb, estéreo amplo, karaokê ou mono. Desligado ("Nenhum") por padrão, e fora do caminho enquanto toca um anúncio. Com um efeito ligado, o crossfade não sobrepõe as faixas.
- **Timer para dormir** no menu da bandeja: pausa a música depois de 15, 30, 45 ou 60 minutos, ou no fim da faixa.
- Ainda não medido: o custo dos recursos novos. O crossfade novo, os efeitos e o nível automático de efeitos não foram testados em muitos PCs e contas; relatos são bem-vindos.

## 1.0.0 — 2026-11-16

- **feathertune 1.0: a primeira versão estável.** Nada novo para aprender: é a 0.7.5 oficializada. Daqui em diante, toda 1.x mantém funcionando seu perfil, as chaves do `config.toml` e as extensões feitas para a API 1. Os recursos marcados como Experimental (crossfade e mixes, pular silêncio, análise de faixa, cores na letra, letra na batida, controle pelo celular) continuam desligados por padrão e ainda podem mudar.
- **Docs mais claras:** o README marca cada recurso experimental, o guia de extensões diz o que a API promete e a política de segurança cobre extensões e o controle pelo celular.

## 0.7.5 — 2026-11-13

- **Configurações redesenhadas.** As configurações agora são páginas num menu lateral com ícones (Geral, Aparência, Letras, Áudio, Mixagens, Atalhos, Integrações, Controle pelo celular, Extensões, Estatísticas, Sobre), agrupadas por assunto. Cada recurso é uma linha: o nome, uma frase curta e o interruptor; a descrição completa e o custo ficam no botão "i", e as opções só aparecem com ele ligado. Os recursos experimentais ficam na página do seu assunto com a marca Experimental, em vez de numa aba própria. A busca mostra as linhas que batem em todas as páginas.
- **A janela de configurações abre centralizada sobre o player** e pertence a ele: sem um segundo botão na barra de tarefas, fica acima do player e minimiza junto. Aberta pela bandeja com o player oculto, abre no centro da tela.
- **O brilho da letra não pisca mais na batida** (Letra na batida, Experimental): ele caía e voltava de uma vez ao máximo a cada batida, e pulava de novo sempre que uma palavra acendia. Agora desce e volta suave.

## 0.7.3 — 2026-11-11

- **Um app menor.** O filtro de rastreadores não carrega mais um motor inteiro de filtros de anúncio para os seus dez hosts: o programa ficou 1,2 MB menor e compila mais rápido. Ele bloqueia os mesmos hosts. Regras extras em `privacy-list.txt` continuam valendo quando nomeiam um host inteiro (`||host^`); os outros tipos de regra agora são ignorados.
- **O segundo player do crossfade vive menos tempo:** ele abre 25 s antes do fade em vez de 40 s.

## 0.7.2 — 2026-11-11

- **Crossfade que sobrepõe de verdade (Experimental).** As duas faixas agora tocam juntas em todo crossfade, não só numa playlist com o mix ligado: um segundo player oculto toca o começo da próxima faixa enquanto a atual some. Ele acompanha seu volume e o mudo e, quando não consegue tocar, o app volta ao fade antigo. As configurações do crossfade mostram como foi a última transição e por quê.
- **Transições mais estáveis.** Um segundo player ainda carregando não conta mais como anúncio ou recusa nem desliga a sobreposição, o fade não se perde mais quando a duração da faixa muda perto do fim, e a playlist é encontrada também fora da página do player.
- **A análise de faixas** também mede a faixa que entrou pelo segundo player, e a duração da faixa é conferida com a da fila.

## 0.7.1 — 2026-11-02

- **O app não abre mais deslogado.** O Google amarrou o login a um cookie de curta duração ligado ao dispositivo, que o navegador embutido não renovava, então toda abertura mostrava "Fazer login" até você clicar. Agora o app pede os cookies de login comuns, de longa duração. Entre mais uma vez depois de atualizar; ele deve passar a ficar.

## 0.7.0 — 2026-10-28

- **Extensões: plugins feitos por qualquer pessoa, importados por você.** Uma aba Extensões nova nas configurações importa uma pasta, um `.zip`, ou um `.css` (um tema) ou `.js` sozinho, escolhido ou solto ali. Uma extensão pode mudar o visual da página, rodar código nela e rodar WebAssembly numa sandbox. Cada uma pede suas permissões (controlar o player, guardar dados, notificações, requisições aos sites que ela nomeia) e começa desligada até você ligá-la. As configurações dela aparecem na aba, e os erros dela aparecem sob ela. Extensões são código seu: o app não as revisa, então importe só o que você confia.
- **Para autores:** um guia (docs/EXTENSIONS.pt-BR.md), tipos da API de página, um crate Rust para o lado WebAssembly e três exemplos: um tema, um cartão da faixa e um contador de faixas.

## 0.6.3 — 2026-10-27

- **Menos faixas sem letra quando uma fonte está ocupada.** O LRCLIB, muitas vezes a única fonte com a letra de uma faixa, responde "ocupado" (503) em rajadas, e uma nova tentativa depois de 1 s não bastava: a letra só aparecia depois de pular a música e voltar. Agora um erro de servidor, um timeout ou um erro de rede é pedido de novo depois de 1, 3 e 8 s.

## 0.6.2 — 2026-10-27

- **Letra achada em faixas cuja duração vinha errada.** O player às vezes informa só o que já carregou (20 s, depois 38 s, depois 50 s...), então as fontes de letra não achavam a faixa até esse número chegar perto do tamanho real. Agora a duração da faixa vem da fila quando os dois valores estão distantes.

## 0.6.1 — 2026-10-27

- **Menos trabalho a cada troca de linha da letra.** Toda vez que a rolagem seguia de uma linha, ela calculava o caminho até o fim da música; agora para onde a tela descansa de novo. O movimento é exatamente o mesmo.
- **A letra flutuante só desenha quando muda** (uma linha ou palavra nova, a rolagem, a trava), não a cada evento do player.
- **Letra reenviada sem mudança não é mais reconstruída** (por exemplo depois de uma configuração que não a altera).

## 0.6.0 — 2026-10-27

- **App mais leve.** A rolagem da letra para de desenhar enquanto a tela descansa numa linha, a barra de título desenha menos vezes, e o fundo do modo ambiente agora é uma imagem suave feita uma vez por capa em vez de um blur refeito a cada passo.
- **Letra: pontinhos nas pausas.** A introdução e cada pausa instrumental de 4 s ou mais mostram três pontinhos que se enchem no tempo da música (Efeitos na letra, ligado).
- **Visual da letra, na aba Letras das configurações:** tamanho do texto, alinhamento (esquerda, centro ou direita) e o brilho (desligado é o mais leve). Passe o mouse numa linha para ver o tempo dela.
- **Opções novas, desligadas por padrão:** layout de dueto (a primeira voz à esquerda, a segunda à direita, juntas no meio), a romanização da fonte embaixo de linhas em outros alfabetos, e dois plugins experimentais: Cores na letra (uma palavra cantada que é nome de cor, como "violet, blue, green, red", brilha nessa cor, e cada estrofe brilha numa das cores do álbum) e Letra na batida (o brilho da linha cantada pulsa no tempo medido pela análise da faixa).
- As letras que já estavam no cache são buscadas de novo uma vez.

## 0.5.3 — 2026-10-27

- **A letra não some mais e volta quando a página muda.** Ir da Home ou da Biblioteca para a página do player com a mesma música tocando apagava as linhas e buscava de novo, com as linhas trocando até três vezes. Agora uma música é o título e o artista, não o id do vídeo.
- **Menos faixas sem letra.** Uma fonte que responde com erro de servidor (503) é consultada mais uma vez após 1 s, e um "não encontrado" guardado de antes consulta de novo só as fontes que falharam. Uma duração que oscila entre faixas não cancela mais uma busca em andamento, e um título com caractere invisível (um word joiner) acha a letra.
- **As primeiras linhas esperam 0,3 s por uma fonte melhor**, então a letra é montada uma vez em vez de mudar duas ou três vezes conforme cada fonte responde.
- **O cache de letras para de encher de "não encontrado".** Agora é por título, artista e duração (não por álbum), e os "não encontrado" são os primeiros a sair quando ele enche. As letras que já estavam no cache são buscadas de novo uma vez.

## 0.5.2 — 2026-10-27

- **A tradução da letra tenta de novo quando o servidor falha.** Quando o serviço de tradução respondia com erro de servidor (503), a faixa ficava sem tradução até a próxima; agora o pedido é enviado de novo após 1 s e após 3 s.

## 0.5.1 — 2026-10-27

- **Tocar uma playlist pelo celular não trava mais.** O PC mostrava um diálogo "Sair do site?" e ficava esperando; agora a playlist só começa.
- **Toque numa faixa da fila do celular para tocar.** O toque chegava ao PC, mas a faixa não começava; agora começa.
- **Tocar a seguir move a faixa.** Antes ela ficava onde estava e uma cópia entrava depois da que toca.
- **Sem arrastar na fila do celular.** O site ignorava o arraste; use o menu da faixa para Tocar a seguir e Remover. APK Android: `feathertune-remote-0.2.1.apk`, anexado a este release; instala por cima do 0.2.0.

## 0.5.0 — 2026-10-26

- **Controle pelo celular: visual novo.** O player fica sobre um degradê das cores do álbum, com uma barra "a seguir", as abas Player e Biblioteca e a fila num painel. O app agora tem ícone próprio (a pena do app do PC) e tela de abertura.
- **Volume ao vivo pelo celular.** O volume do PC acompanha o slider enquanto você arrasta, não só ao soltar.
- **Reordenar a fila pelo celular.** Arraste uma faixa pela alça, ou use o menu da faixa para Tocar a seguir e Remover.
- **Tocar uma playlist da sua biblioteca pelo celular.** A aba Biblioteca lista as playlists da barra lateral do site; toque numa para tocar no PC.
- O protocolo do controle agora é a versão 2. O app de celular 0.1.0 continua funcionando com este PC; o app novo esconde a edição da fila e a biblioteca num PC antigo e pede para atualizá-lo. APK Android: `feathertune-remote-0.2.0.apk`, anexado a este release; instala por cima do 0.1.0.

## 0.4.1 — 2026-10-24

- **Aba Letra habilitada quando letras externas são encontradas.** Quando o YouTube Music indica que a faixa não tem letra (deixando o botão da aba Letra cinza/desabilitado), mas o feathertune encontra letras sincronizadas em fontes externas, o botão da aba agora é habilitado automaticamente e fica clicável para você abrir e acompanhar a letra.

## 0.4.0 — 2026-10-23

- **Controle remoto pelo celular (prévia altamente experimental).** Controle a reprodução do feathertune no PC pelo celular na rede local (Tocando agora, Fila com toque para tocar, busca no tempo, volume, reproduzir/pausar, próxima/anterior). Criptografia de ponta a ponta com o Noise Protocol (`Noise_IKpsk2` no pareamento por QR code único confirmado no PC, `Noise_KK` nas sessões seguintes). Desligado por padrão na aba Experimental das configurações.
- **APK do controle para Android em anexo.** Uma compilação avulsa inicial e altamente experimental para Android (`feathertune-remote-0.1.0.apk`) foi anexada a esta versão para testes e feedback.

## 0.3.1 — 2026-10-23

- **Letra sincronizada em todas as faixas da fila.** Com as faixas tocando uma atrás da outra, a duração e o tempo da música continuavam contando desde a primeira faixa, então a letra era buscada com a duração errada e muitas vezes não era achada, e o crossfade, o pular silêncio e a análise de faixa só funcionavam na primeira. Agora tudo usa o tempo da própria faixa.
- **Aba Letra antes da primeira linha.** As primeiras linhas começam no topo da aba em vez de ficarem embaixo de uma metade vazia, e as linhas que vêm aparecem como as próximas.
- **Botão do modo jogo.** Ligado, ele fica verde com um ponto embaixo, também com o ponteiro em cima. A letra flutuante não reabre mais ao desligar e religar o modo jogo rápido.

## 0.3.0 — 2026-10-22

- **Aba Letra sem lag.** A letra agora desliza pelo lado gráfico, num relógio próprio no ritmo da música, então uma página ocupada não a faz mais engasgar nem perder frames. Uma linha que termina não se repinta mais, as próximas linhas ficam prontas antes de entrar na tela, e o fundo do modo ambiente fica parado enquanto a letra aparece. Mesmo visual, mesma velocidade.
- **Scroll contínuo em músicas rápidas.** Nos trechos rápidos a aba Letra flui no ritmo do trecho, em vez de acelerar e frear a cada linha.
- **Ícone novo.** Uma pena.

## 0.2.7 — 2026-10-22

- **Letras sobrepostas em músicas rápidas.** Quando uma segunda voz ou um eco começa antes de a linha anterior terminar, as duas linhas agora ficam acesas e acendem as próprias palavras até cada uma acabar, em vez de a primeira ser cortada no começo da próxima. Cada linha guarda o fim que a fonte informa.
- **Vozes de fundo.** Letras com vozes de fundo mostram essas vozes numa linha menor embaixo da principal, acesa palavra por palavra, em vez de deixá-las de fora.
- **Aba Letra mais suave.** As linhas agora esmaecem e crescem sem ser repintadas, e o brilho (mesmo visual, mesma cor do álbum) é uma camada própria, então trocar de linha ou acender uma palavra não repinta mais um desfoque. Letras guardadas antes desta versão são buscadas de novo uma vez para pegar o fim das linhas.

## 0.2.6 — 2026-10-21

- **A letra sincronizada não some mais depois de trocar de faixa.** Numa troca automática de faixa ou depois de um anúncio a letra era buscada com a duração errada, então nenhuma fonte batia e a faixa ficava sem letra sincronizada até ser tocada de novo. Agora a busca espera os dados da faixa assentarem, busca de novo se a duração mudar, e uma busca lenta não segura mais a próxima faixa.
- **Traduções chegam antes.** Não esperam mais a fonte de letra mais lenta.
- **Aba Letra mais suave.** Acabou o engasgo quando a próxima linha acende e o scroll estaciona, e o scroll desliza sem degraus de 1 pixel.
- **Modo jogo.** Um botão de controle na barra de título desliga na hora os recursos medidos como os mais caros (letra sincronizada na página, modo ambiente, janelas de letra flutuante e de compartilhar); um segundo clique traz tudo de volta.
- **Exportar diagnóstico** (Configurações > Advanced): um arquivo de texto com o que o app fez, para mandar quando algo der errado.

## 0.2.5 — 2026-10-21

- **Letra palavra por palavra em músicas rápidas.** As palavras acendem na hora em que são cantadas, também com a janela fora de foco, e palavras rápidas acendem de uma vez em vez de surgirem atrás da voz. A aba Letra rola num ritmo constante pelas linhas rápidas em vez de parar a cada uma, e não fica mais atrás da linha atual.

## 0.2.4 — 2026-10-21

- **O app em português.** Menus, mini player, letra flutuante e compartilhada, a tela de início, as configurações e as Novidades seguem o idioma do Windows; escolha English ou Português na aba Geral das configurações (vale depois de reiniciar).

## 0.2.3 — 2026-10-21

- **Tradução da letra.** Uma tradução embaixo de cada linha sincronizada, no idioma do Windows por padrão (ou num escolhido na aba Letras das configurações): a tradução da própria fonte quando ela tem, senão uma tradução automática feita para letras. O original continua acendendo palavra por palavra; a tradução acende com a linha. A letra flutuante e o mini player a mostram no lugar da próxima linha. Linhas que já estão nesse idioma ficam sem tradução, e dá para desligar.

## 0.2.2 — 2026-10-21

- **Discord Rich Presence funciona sem configurar nada.** O release traz o próprio id de aplicativo do Discord; um id digitado nas configurações continua tendo prioridade.

## 0.2.1 — 2026-10-21

- **A janela abre depois da tela de abertura, maximizada.** Ela podia ficar na bandeja, ou aparecer no tamanho normal quando estava maximizada.

## 0.2.0 — 2026-10-21

**Versão experimental.** Os recursos de áudio novos (crossfade, mixes, pular silêncio, análise de faixa) ainda estão crus e podem falhar, então vêm desligados, na nova aba Experimental das configurações. O resto vem ligado como sempre.

### Letras
- **Palavra por palavra com mais frequência.** Mais duas fontes abertas com tempo por palavra, todas consultadas ao mesmo tempo: a primeira resposta aparece na hora e uma com tempo por palavra a substitui quando chega.
- **Tempo estimado por palavra** para letras sincronizadas só por linha, a partir das sílabas e do ritmo da própria música (dá para desligar), mais um ajuste de atraso.
- **Uma aba Lyrics** nas configurações para escolher e ordenar as fontes.

### Áudio
- **Equalizador** (10 bandas, presets) e **compressor** (suave, noturno, forte), só neste PC. Todo efeito fica de fora enquanto toca um anúncio.
- **Visualizador:** barras ou uma onda embaixo da capa no player expandido.
- **Experimental:** crossfade com curvas, fade de entrada e eco de saída; pular silêncio no começo e no fim da faixa; análise local da faixa (tempo, tom, volume); mixes por playlist e por par de faixas, com transições sobrepostas quando a conta deixa.

### Player
- Botões de **voltar e avançar** na barra de título.
- **Modo música:** escolhe a versão música de uma faixa em vez do vídeo, então nenhum vídeo é decodificado.
- **Volume preciso:** a roda do mouse sobre o player muda o volume de 2% em 2% (10% com Shift), com teclas globais opcionais.
- **Pular faixas com dislike** que já começam marcadas.

### Janela e configurações
- **Tela cheia** pelo player ocupa a janela e sai sem travar; a página se reajusta depois de mudar de monitor ou de DPI. "Reload page" na bandeja.
- **As abas das configurações viraram uma barra lateral**, então todas ficam à vista, mais uma busca em todas elas.
- **What's new:** depois de uma atualização as configurações abrem nesta lista.

## 0.1.7 — 2026-10-20

- **Playlists longas não somem mais.** Com o modo ambiente ligado, a lista de faixas de uma playlist ou álbum longo desaparecia poucas linhas abaixo. Agora rola normalmente.

## 0.1.6 — 2026-10-20

### Mini player
- **A letra rola suave.** Na troca de linha, a próxima sobe para o lugar e cresce, a antiga some para cima e a nova próxima aparece de baixo. As linhas não ficam mais uma por cima da outra.
- **Botões maiores e mais claros.** Play/pausa é um disco grande, anterior e próxima têm área maior, e os botões de cima (letra, janela completa, fechar) ficam sobre pílulas suaves e dizem o que fazem ao passar o mouse.

### Compartilhar letra
- **Cartão mais bonito.** A cor principal do álbum pinta as aspas, uma barra ao lado das linhas e os pontinhos de pulo. As linhas ganham uma sombra suave, a capa uma borda clara, Ink e Dark uma vinheta, e todo visual um grão de filme fino.
- **Uma nota musical de verdade** no rodapé, desenhada sobre um disco tingido, no lugar do glifo de fonte antigo.

## 0.1.5 — 2026-10-20

- **Botão de compartilhar na barra de título**, que só aparece quando a faixa tem letra sincronizada.
- **Cartão de compartilhar mais bonito:** aspas grandes, brilho suave, borda de vidro, capa maior e um rodapé com o álbum. Sem nome do app no cartão.
- **Letra no mini player:** um botão novo adiciona uma faixa com a linha atual e a próxima.
- **Correção no menu da bandeja:** ele não fica mais aberto depois de um clique em outro lugar.

## 0.1.4 — 2026-10-20

- **Compartilhar letra:** escolha quaisquer linhas (até 8, Shift-clique para um intervalo) e gere um cartão em quatro visuais: Cover, Ink, Dark e Paper. Copie para a área de transferência ou salve como PNG de 1080 px.
- **Letra flutuante:** a linha atual e a próxima flutuam sobre a área de trabalho, deixando o clique passar quando travada.
- **Controles na barra de tarefas:** anterior, play/pausa e próxima na miniatura, e o progresso da faixa no botão.
- **Menu da bandeja** nas cores do álbum.
- **Estatísticas de escuta:** histórico local com uma aba Stats nas configurações e exportação em CSV.
- **A rolagem da letra** estaciona na linha atual e passa para a próxima em volta da troca, então uma linha que está acabando não fica lá em cima antes da hora.

## 0.1.3 — 2026-10-20

- **Letra:** as linhas fazem transição cruzada e, com a música tocando, a lista rola no ritmo dela, suavizando depois de seeks, cliques e rolagem manual.
- **Animações** seguem os próprios interruptores nas configurações, não os efeitos de animação do Windows.
- **Modo ambiente** ligado por padrão, como todo plugin.
- **Correção:** o fundo do site não se repete mais como uma linha a cada meia tela no modo ambiente.

## 0.1.2 — 2026-10-20

- **Tela de início** que mostra o que o app está fazendo enquanto procura atualizações e pré-carrega o site.
- **Atualização automática** pela última release: baixada, conferida pelo SHA-256 e instalada em silêncio, e o app reinicia. Só cópias instaladas se atualizam.
- **Letra:** texto maior, linhas esmaecem conforme a distância da atual, clique numa linha para pular até ela.
- **Correção:** a barra "Reiniciar agora" das configurações aparecia sempre.

## 0.1.1 — 2026-10-20

- **Correção: scrobble no Last.fm.** O scrobbler parava no primeiro prazo, então nada era registrado.
- **Letra:** texto maior, e entradas com tempo por palavra acendem palavra por palavra.
- **Discord:** presença mais rica, com a capa da faixa, links e um botão.
- **Modo ambiente:** o fundo de cima esmaece direito; caixa de busca sólida.

## 0.1.0 — 2026-10-20

Primeira versão.

- O player web oficial do site numa janela WebView2 enxuta, com teclas de mídia e ícone na bandeja.
- **Barra de título nativa** com visual de vidro líquido nas cores do álbum, e um **mini player nativo**, sempre no topo.
- **Janela de configurações** com um interruptor para cada plugin e campos de atalho.
- **Cores do álbum** na barra de título, no mini player e na página, e um **modo ambiente** opcional.
- **Letra sincronizada** do LRCLIB na aba Letra do site.
- Scrobble no **Last.fm** (com fila offline) e **Rich Presence no Discord**.
- **Filtro de privacidade** contra rastreadores (só listas de privacidade; anúncios e reprodução nunca são tocados).
- **Instalador por usuário**, que também pode apagar seus dados na desinstalação se você marcar a caixa.
