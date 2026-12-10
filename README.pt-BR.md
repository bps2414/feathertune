<p align="center">
  <img src="site/public/favicon.svg" alt="Logo do feathertune" width="96" height="96">
</p>

<h1 align="center">feathertune</h1>

<p align="center"><strong>Um app leve e não oficial do YouTube Music para Windows, com letra que acende palavra por palavra.</strong><br>Instalador de ~6 MB, sem Chromium embutido, mini player, teclas de mídia, Discord e Last.fm. Grátis e de código aberto.</p>

<p align="center">
  <a href="https://github.com/bps2414/feathertune/releases/latest"><strong>Baixar</strong></a> ·
  <a href="https://bps2414.github.io/feathertune/pt-br/">Site</a> ·
  <a href="#recursos">Recursos</a> ·
  <a href="CHANGELOG.pt-BR.md">Novidades</a> ·
  <a href="README.md">English</a>
</p>

<p align="center">
  <a href="https://github.com/bps2414/feathertune/releases/latest"><img src="https://img.shields.io/github/v/release/bps2414/feathertune?label=release&color=24292f" alt="Versão mais recente"></a>
  <a href="https://github.com/bps2414/feathertune/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/bps2414/feathertune/ci.yml?branch=main&label=CI" alt="Status da CI"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-24292f" alt="Windows 10 e 11">
  <img src="https://img.shields.io/badge/Rust-Tauri%202-24292f" alt="Rust e Tauri 2">
  <a href="LICENSE"><img src="https://img.shields.io/badge/licen%C3%A7a-MIT-24292f" alt="Licença MIT"></a>
</p>

<p align="center"><img src="docs/media/demo.gif" alt="O app num monitor: a letra acende palavra por palavra, depois as cores mudam e vem a tradução na música seguinte" width="720"><br><sub>Gravado no app. Músicas: “Code Monkey” e “Re: Your Brains”, de <a href="https://www.jonathancoulton.com/">Jonathan Coulton</a>, <a href="https://www.jonathancoulton.com/faq/">CC BY-NC</a>.</sub></p>

> **Estável desde a 1.0.** Um projeto pessoal, usado todo dia e atualizado pelos releases do GitHub; o app instala as versões novas sozinho. Em toda a 1.x, seu perfil, as chaves do `config.toml` e a API 1 de extensões continuam funcionando; os recursos marcados como Experimental ainda podem mudar ou sair. Não há suporte formal.

## Por que o feathertune

- **Leve.** Usa o runtime WebView2 que já vem no Windows em vez de embutir um Chromium, como fazem os apps Electron. Medido (árvore de processos, tocando, no início da sessão): ~510 MB de memória privada com a janela aberta (a CPU depende da faixa: 4–13% de um núcleo), ~225 MB de RAM e ~4% de um núcleo na bandeja, cerca de 2 s para abrir, instalador de ~6 MB. São números do início da sessão: numa longa, a memória sobe. Como foi medido e o que segue em aberto: [docs/DESIGN.pt-BR.md](docs/DESIGN.pt-BR.md#medições).
- **Um app de desktop, não uma aba do navegador.** Barra de título própria nas cores do álbum, ícone na bandeja, teclas de mídia e o flyout de mídia do Windows, um mini player sempre no topo e redução de memória enquanto escondido.
- **Letra que acompanha a voz.** Letra sincronizada palavra por palavra de quatro fontes abertas, traduzida linha a linha, também flutuando sobre a área de trabalho.
- **O site oficial.** Você faz login no próprio site. Anúncios nunca são bloqueados nem alterados, e o áudio nunca é baixado.

Uma casca desktop leve para Windows de um player de música na web, escrita em Rust com Tauri 2.

## É para você?

- **Sim**, se você ouve YouTube Music no Windows 10 ou 11 e quer algo mais leve que um app Electron, com letra para cantar junto.
- **Não**, se você quer bloquear anúncios, baixar músicas ou pular trechos patrocinados: o feathertune nunca vai fazer isso.
- **Ainda não**, se você usa macOS ou Linux: ele é feito com peças do Windows (WebView2, Direct2D) e seu único desenvolvedor só tem Windows para testar.

## O que faz e o que não faz

- Carrega o **site oficial** do serviço e acrescenta seus recursos à página no seu PC, como faz uma extensão de navegador (letra, cores, som; cada um pode ser desligado). Você faz login no próprio site; o app nunca vê nem guarda suas credenciais.
- Lê a faixa atual da página só para mostrá-la no flyout de mídia e na bandeja.
- **Não** bloqueia nem altera anúncios, não baixa nem extrai áudio, não usa APIs privadas e não contorna nenhuma proteção. Alguns recursos podem exigir assinatura do serviço, exatamente como no navegador.

## Recursos

**Um app de desktop, não uma aba**
- Uma tela de abertura que procura atualizações (e instala uma versão nova) enquanto o player carrega, então a janela nunca abre numa página em branco.
- Barra de título nativa nas cores do álbum, com a faixa atual; um mini player que fica no topo.
- Ícone na bandeja, fechar para a bandeja com memória reduzida, teclas de mídia e o flyout de mídia do Windows, atalhos globais, aviso de faixa enquanto escondido.
- Anterior / play-pause / próxima na miniatura da barra de tarefas e progresso opcional da faixa no botão da barra.
- Um menu da bandeja no visual do app, com a faixa e os controles, e um timer para dormir (pausa depois de 15 a 60 minutos ou no fim da faixa).
- Perfis com foto e banner, escolhidos ao abrir o app: cada um tem sua conta, ajustes, plugins, Last.fm e histórico.
- Botões de voltar e avançar na barra de título.
- Volume preciso: a roda do mouse sobre o player muda o volume em 2% (10% com Shift), com teclas globais de volume opcionais.

**Letras**
- Letras sincronizadas na aba Letra do site, de quatro fontes abertas (Better Lyrics, Unison, lrcmux, LRCLIB), preferindo as sincronizadas palavra por palavra: linhas e palavras acendem conforme são cantadas (o tempo das palavras é estimado pelo ritmo da música quando nenhuma fonte o tem), uma esmaece enquanto a outra aparece, e a lista rola devagar no ritmo da música.
- Letras imersivas e temas: um visual limpo só com capa e letras (na janela ou em tela cheia, `I` / `F` / `Esc`) com seis temas visuais (`feathertune`, `Bloom`, `Velvet`, `Spark`, `Vinil` com um disco girando e `Capa` de ponta a ponta); a barra some com o mouse parado; sai da frente na hora durante anúncios.
- Tradução da letra: uma tradução linha a linha embaixo de cada linha (no idioma do Windows por padrão), a da própria fonte quando ela tem, senão uma tradução automática feita para letras; também na letra flutuante e no mini player.
- Letra flutuante: a linha atual sobre a área de trabalho, deixando o clique passar, palavra por palavra quando a letra tem tempo por palavra.
- Compartilhar a música, a letra ou um trecho cantado, por um botão na barra de título ou pela bandeja: uma imagem da capa sobre o próprio degradê, quaisquer linhas (pule as que não quiser), ou um vídeo MP4/GIF de um trecho animado palavra por palavra no tempo certo (sem som: coloque a música onde for postar). Doze templates, formatos de story e post, fontes, cores, tradução para qualquer idioma, efeitos e estilos salvos; copie ou salve.
- Palco (experimental): a letra sincronizada como um show em tela cheia, por um botão na barra de título ou pela bandeja depois de ligado (e reiniciado o app): abertura, closes, tipografia editorial, refrão, pausas instrumentais e créditos, cada palavra nascendo quando é cantada, peças de edits de letra e duetos com um lado por cantor, com cortes na batida quando a faixa foi analisada e as cores da capa; sai da frente na hora para os anúncios. Esc sai.
- O mini player também mostra a letra: a linha atual, palavra por palavra, e a próxima.

**Som**
- Áudio só neste PC, no som da própria página, com todo efeito em bypass durante anúncio: equalizador de 10 bandas, compressor, efeitos sonoros combináveis (8D, reverb, festa no outro cômodo, estéreo amplo, karaokê, mono), crossfade entre faixas (experimental), com as duas tocando juntas durante o fade (com eco de saída opcional), pular silêncio no começo e no fim da faixa (experimental) e um visualizer embaixo da capa.
- Análise de faixa (experimental): tempo, tom e contorno de volume de cada faixa, medidos na primeira vez que ela toca; só esses números ficam guardados, nunca áudio.
- Mixes (experimental, junto com o crossfade): por playlist e por par de faixas, uma transição automática ou editada à mão (pontos de saída e entrada, duração, curva, eco, filtro, troca de graves, tempo) na página Mixagens da janela de configurações. Quando a conta deixa, o fim da faixa toca numa segunda voz oculta enquanto o player já passa para a próxima, e as duas se sobrepõem; senão a faixa some e a próxima entra.

**O que você ouve**
- Discord Rich Presence e scrobbles no Last.fm (com fila offline).
- Estatísticas de escuta, guardadas só neste PC: tempo ouvido, artistas, faixas e álbuns mais ouvidos, quando você ouve, sequências; exportação CSV.
- Modo ambiente: a capa desfocada e brilhante atrás do site.
- Modo música: escolhe a versão só áudio quando a faixa também tem vídeo, para o vídeo não ser decodificado.
- Pula faixas que começam já marcadas com "não gostei" (nunca durante um anúncio).

**Leve e privado**
- Modo jogo: um botão na barra de título que desliga na hora os recursos medidos como os mais caros (letra sincronizada na página, modo ambiente, janelas de letra flutuante e de compartilhar), e os traz de volta num segundo clique.
- Um filtro de privacidade para analytics de terceiros (nunca anúncios).
- Exportar diagnóstico (Configurações > Sobre): um arquivo de texto para mandar quando algo der errado.
- Todo recurso vem ligado e é um plugin que você desliga na janela de configurações, menos os experimentais (crossfade e mixes, pular silêncio, análise de faixa, cores na letra, letra na batida, palco, controle remoto), que vêm desligados e marcados como Experimental na página do seu assunto. Depois de uma atualização as configurações abrem no que mudou. As animações seguem esses interruptores, não os efeitos de animação do Windows, e pausam com a janela escondida, minimizada ou em segundo plano.

**Além do PC**
- Controle remoto pelo celular (prévia altamente experimental): um app Android, pareado uma vez por um QR code confirmado no PC, mostra o que toca, a capa e a fila, e controla play/pause, anterior/próxima, busca, volume ao vivo, tocar ao toque, edição da fila (tocar a seguir, remover) e tocar uma playlist da sua biblioteca. Só na rede local, criptografado de ponta a ponta (Noise Protocol), nunca durante um anúncio, exceto pausar. O APK vai anexado a cada release; o app está em [mobile/](mobile/README.pt-BR.md), o protocolo em [docs/REMOTE.pt-BR.md](docs/REMOTE.pt-BR.md).
- Extensões: importe plugins feitos por outras pessoas (ou por você) a partir de uma pasta, um .zip ou um único arquivo .js ou .css, na página Extensões da janela de configurações. Elas são escolha sua: o app não as revisa. Como escrever uma: [docs/EXTENSIONS.pt-BR.md](docs/EXTENSIONS.pt-BR.md).

O que ainda não foi conferido está em [docs/DESIGN.pt-BR.md](docs/DESIGN.pt-BR.md#ainda-não-conferido).

## Instalar

Baixe `feathertune_<versão>_x64-setup.exe` nos [releases](https://github.com/bps2414/feathertune/releases) e rode: por usuário, sem admin, Windows 10/11. Ao desinstalar, ele pergunta se também apaga seus dados (login, `config.toml`); ficam guardados se a caixa não for marcada.

> [!NOTE]
> **O Windows pode mostrar "O Windows protegeu o computador".** O instalador não é assinado: o certificado é pago todo ano, e este é um projeto grátis de uma pessoa só, que não tem como pagar. Para seguir, clique em **Mais informações** e depois em **Executar assim mesmo**. O que dá para conferir no lugar:
> - Todo o código está aqui, e cada instalador é compilado a partir dele, em público, pelo [GitHub Actions](https://github.com/bps2414/feathertune/actions), nunca num PC pessoal.
> - A página de releases mostra o SHA-256 de cada arquivo; compare com `Get-FileHash .\feathertune_<versão>_x64-setup.exe`. As atualizações do próprio app são recusadas quando ele não bate.
> - Ou [compile você mesmo](#compilar).

O APK Android do controle remoto (`feathertune-remote-<versão>.apk`) vai anexado a toda release (refeito só quando ele muda). Desde a 0.2.3 ele é assinado com a chave própria do projeto: um mais antigo precisa ser desinstalado antes, e o celular pareado de novo. Ligue o Controle pelo celular na página Controle pelo celular das configurações, no PC, e escaneie o QR code com o app do celular.

O que mudou em cada versão: [CHANGELOG.pt-BR.md](CHANGELOG.pt-BR.md).

## Compilar

Windows 10/11 com o runtime WebView2 e uma toolchain Rust (stable, MSVC).

```powershell
cd app
cargo build --release
.\target\release\feathertune.exe
```

`cargo check` é o ciclo rápido enquanto edita; `cargo build --profile dist` é o build lento e totalmente otimizado, para releases. Instalador: `cd app; npx @tauri-apps/cli@2.12.3 build -- --profile dist`.

## Configuração

`%LOCALAPPDATA%\feathertune\config.toml` (criado na primeira execução com a lista de plugins, fora do repositório; um arquivo que já existe mantém os valores escritos nele). Cada outro perfil tem o seu em `profiles\<id>\`. A janela de configurações (engrenagem da barra de título, ou menu da bandeja > Configurações) edita tudo abaixo e mantém seus comentários; editar à mão também funciona. Tudo é opcional:

<details>
<summary>Todas as opções, comentadas</summary>

```toml
[plugins]                    # todo recurso opcional; a janela de configurações mostra descrição e custo
launcher = true              # tela de abertura: procura versão nova no GitHub, instala e espera o player
controls = true              # módulo da página que aperta os botões do player
tracker_filter = true        # bloqueia requisições de analytics de terceiros; nunca anúncios (docs/DESIGN.pt-BR.md)
track_notifications = true   # aviso na troca de faixa, só com a janela escondida
global_shortcuts = true
discord = true               # um release já traz um id; senão precisa do client_id abaixo
lastfm = true                # também precisa conectar a conta
mini_player = true
animated_title_bar = true     # cores derivando devagar; pausa escondida, minimizada ou em segundo plano
album_color = true            # barra de título, mini player e site com as cores da capa (uma vez por faixa)
synced_lyrics = true          # letras sincronizadas na aba Letra, rolando no ritmo; algumas requisições por faixa nova, com cache
lyrics_translation = true     # uma tradução embaixo de cada linha da letra; uma requisição por faixa nova, com cache
lyric_effects = true          # pontinhos que se enchem na introdução e nas pausas longas da letra
immersive_lyrics = true       # visual limpo só com capa e letras, seis temas visuais e tela cheia
ambient_mode = true           # capa desfocada e brilhante atrás do site
taskbar_controls = true       # botões na miniatura da barra de tarefas, progresso no botão da barra
themed_tray_menu = true       # menu da bandeja no visual do app; false: o menu do Windows
desktop_lyrics = true         # letra flutuante sobre a área de trabalho (abra pela bandeja)
share_lyrics = true           # compartilhar a música, a letra ou um vídeo delas (abra pela bandeja)
stage = false                 # experimental; um show em tela cheia sobre a letra (barra de título ou bandeja depois de reiniciar; Esc sai)
listening_stats = true        # histórico em stats/plays.jsonl no perfil, mostrado na página Estatísticas das configurações
navigation = true             # botões de voltar e avançar na barra de título
song_mode = true              # escolhe a versão só áudio de uma faixa que também tem vídeo
precise_volume = true         # roda do mouse sobre o player: volume em 2% (Shift: 10%)
skip_disliked = true          # pula uma faixa que começa marcada com "não gostei"
sleep_timer = true            # pausa depois de 15-60 min ou no fim da faixa (menu da bandeja; precisa de controls)
equalizer = true              # plugins de áudio: um grafo Web Audio na página, em bypass durante anúncio
compressor = true
sound_effects = true          # 8D, reverb, festa, estéreo amplo, karaokê, mono (ver [audio] effect)
crossfade = false             # experimental (desligado por padrão); também os mixes e a voz de transição
track_analysis = false        # experimental; tempo, tom e contorno de volume em audio-facts/ no perfil
skip_silence = false          # experimental
lyric_colors = false          # experimental; uma palavra cantada que é nome de cor (red, azul...) brilha nela, estrofes nas cores do álbum
lyric_pulse = false           # experimental; o brilho da linha cantada pulsa na batida (precisa de track_analysis)
remote = false                # experimental; controle remoto: abre uma porta TCP só para celulares pareados (veja [remote])
visualizer = true

[shortcuts]                  # globais; "" desliga um
play_pause = "Ctrl+Alt+Space"
next = "Ctrl+Alt+Right"
previous = "Ctrl+Alt+Left"
mini_player = ""             # abre/fecha o mini player
volume_up = ""               # volume +2% (5% sem precise_volume)
volume_down = ""

[discord]
client_id = ""               # um release já traz o seu; ponha o seu para usá-lo (ou num build local)

[lastfm]
api_key = ""                 # opcional: os builds de release trazem uma chave própria; estes valores têm prioridade
api_secret = ""

[lyrics]
providers = ["betterlyrics", "unison", "lrcmux", "lrclib"]  # fontes de letras; as palavra por palavra vencem, depois esta ordem
estimate_words = true        # estima o tempo das palavras quando a fonte só marca linhas inteiras
offset_ms = 0                # move a letra no tempo; positivo: mais tarde
translate_to = "auto"        # idioma da tradução: auto (idioma do Windows), off, pt, en, es, fr, de, it, ja, ko
font = ""                    # fonte da aba Letras, da pasta fonts do perfil (página Letras: biblioteca ou importar); "": a do site
romanize = false             # a romanização da fonte (ex.: japonês, coreano) embaixo da linha
size = "medium"              # texto da aba Letra: small, medium, large
align = "left"               # left, center ou right
duets = false                # um dueto por voz: a primeira à esquerda, a segunda à direita
glow = "normal"              # off (mais leve), normal, strong
theme = "default"            # default (feathertune), bloom, velvet, spark, turntable, sleeve
immersive_auto = false       # entrar no modo imersivo automaticamente ao abrir a aba Letra

[stage]                      # o show em tela cheia sobre a letra (página Letras)
translation = true           # a tradução embaixo de cada linha, quando a letra tem uma

[taskbar]                    # o botão da barra de tarefas (página Geral, em Controles na barra de tarefas)
progress = true              # mostra o progresso da faixa no botão da barra de tarefas (amarelo enquanto pausado)

[audio]                      # a página Áudio; os mixes ficam em mixes/<playlist>.json no perfil (página Mixagens)
eq_preset = "flat"           # flat (fora do caminho do som), bass, vocal, treble, loudness, custom
eq_bands = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]  # custom: dB de -12 a 12, 31 Hz ... 16 kHz
compressor = "none"          # none (fora do caminho do som), soft, night, strong
effect = "none"              # none, ou 8d, reverb, wide, karaoke, mono, party separados por vírgula
crossfade_ms = 6000          # 0 a 12000; 0: desligado
curve = "equal_power"        # linear, equal_power, s_curve, exponential
fade_in_ms = 1500            # 0 a 5000, entrando na próxima faixa
echo_out = false             # um eco no fim da faixa que some
visualizer = "bars"          # bars, wave

[remote]                     # o controle remoto pelo celular (página Controle pelo celular)
port = 47652                 # TCP, 1024 a 65535; só origens da rede local
name = "feathertune"         # como os celulares pareados chamam este PC (nunca o nome do Windows)

[ui]
language = "auto"            # auto (idioma do Windows: português vira pt-BR, o resto inglês), en, pt-BR; vale depois de reiniciar
effects = "auto"             # auto (mais leve quando a página vê que este PC não dá conta), full, light

[browser]
disable_features = []        # features extras do Chromium a desligar (experimentos, veja docs/DESIGN.pt-BR.md)
```

</details>

As chaves antigas `[injections] controls`, `[privacy] tracker_filter` e `[notifications] track_change` ainda são lidas; a janela de configurações as troca pela entrada em `[plugins]`. "Iniciar com o Windows", "Conectar Last.fm" e o mini player também ficam no menu da bandeja. Um build local sem chave do Last.fm precisa de `api_key` e `api_secret` aqui. O login do Last.fm acontece no navegador; a session key fica no Windows Credential Manager, nunca em arquivo.

## Contribuindo

Pull requests são bem-vindos; abra uma issue antes para qualquer coisa grande. O guia completo (regras, disciplina de build, o que não é aceito, como funciona a revisão) é o [CONTRIBUTING.pt-BR.md](CONTRIBUTING.pt-BR.md). Problemas de segurança: [SECURITY.md](SECURITY.md).

## Aviso

> [!IMPORTANT]
> **Sem afiliação.** O feathertune e seus colaboradores não têm afiliação, autorização, endosso, patrocínio nem qualquer ligação oficial com a Google LLC, o YouTube ou suas subsidiárias e afiliadas. É um projeto independente, sem fins lucrativos e não oficial.
>
> **Marcas.** "Google", "YouTube" e "YouTube Music", e seus logos, são marcas dos respectivos donos. São citados aqui só para dizer qual site o app abre.
>
> **Sua conta.** Você faz login no site oficial e é responsável por usá-lo de acordo com os termos de serviço dele.
>
> **Sem garantia.** O software é fornecido "como está", sem garantia de nenhum tipo, e o uso é por sua conta e risco, nos termos da [Licença MIT](LICENSE).

Licenciado sob a [Licença MIT](LICENSE), exceto as imagens da demonstração (capas e letras de Jonathan Coulton, CC BY-NC), os [banners de perfil](app/banners/README.md) e as [fontes do palco](app/injections/stage/OFL.txt) (SIL Open Font License).

---

<p align="center">
  <a href="https://star-history.com/#bps2414/feathertune&Date"><img src="https://api.star-history.com/svg?repos=bps2414/feathertune&type=Date" alt="Histórico de stars" width="560"></a>
</p>

<p align="center">Se o feathertune deixou sua música mais em casa no Windows, uma ★ no repo ajuda outras pessoas a encontrarem.</p>
