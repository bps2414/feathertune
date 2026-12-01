export const locales = ['en', 'pt-br'] as const;
export type Locale = (typeof locales)[number];

export const htmlLang: Record<Locale, string> = { en: 'en', 'pt-br': 'pt-BR' };

const REPO = 'https://github.com/bps2414/feathertune';
export const links = {
  repo: REPO,
  latest: `${REPO}/releases/latest`,
  releases: `${REPO}/releases`,
  license: `${REPO}/blob/main/LICENSE`,
};

const en = {
  meta: {
    title: 'feathertune: a light, unofficial YouTube Music app for Windows',
    description:
      'A light, unofficial Windows app for YouTube Music. Lyrics that light up word by word, a mini player, media keys, Discord and Last.fm, in a download of about 6 MB. Free and open source.',
  },
  nav: { github: 'GitHub', language: 'Language' },
  suggest: { text: 'This page is also in Portuguese.', go: 'Ver em português', dismiss: 'Keep English' },
  hero: {
    sung: 'Your music, without the weight.',
    next: 'A light, unofficial Windows app for YouTube Music, with lyrics that light up word by word.',
    download: 'Download for Windows',
    fine: 'Free and open source. Windows 10 and 11, about 6 MB, installs without admin, updates itself.',
    source: 'Read the source on GitHub',
    replay: 'Sing it again',
  },
  weight: {
    title: 'Weighed, not guessed',
    lede: 'It uses the WebView2 runtime that already ships with Windows instead of bundling its own Chromium, and does the desktop parts in Rust.',
    stats: [
      { value: '6', unit: 'MB', label: 'to download' },
      { value: '2', unit: 's', label: 'from click to playing' },
      { value: '225', unit: 'MB', label: 'of memory while it plays from the tray' },
      { value: '4', unit: '%', label: 'of one CPU core while it plays from the tray' },
    ],
    note: 'Measured on the maintainer’s PC, whole process tree, medians of several runs at the start of a session. With the window open, the CPU depends on the track.',
    noteLink: 'How it was measured',
  },
  records: {
    title: 'It takes the color of the record',
    lede: 'The title bar, the mini player and the site take the colors of the cover, once per track. Ambient mode puts the cover, blurred and glowing, behind the page.',
    pick: 'Pick a record',
    by: 'by',
    mini: 'Mini player, always on top',
    tabs: ['Up next', 'Lyrics', 'Related'],
  },
  lyrics: {
    title: 'Lyrics that light up as they’re sung',
    lede: 'Time-synced lyrics from four open sources, in the site’s own Lyrics tab.',
    items: [
      {
        title: 'Word by word',
        text: 'Each word lights up as it is sung. When a source only times whole lines, the words are timed from the song’s own pace.',
      },
      { title: 'A translation under each line', text: 'Into your Windows language, from the source when it has one.' },
      { title: 'Floating lyrics', text: 'The current line over your desktop, and clicks pass right through it.' },
      { title: 'Lyric cards', text: 'Pick the lines you want, choose a look, then copy or save a picture.' },
    ],
    card: ['Your music,', 'without the weight.'],
  },
  never: {
    title: 'What it will never do',
    lede: 'It opens the official site and adds to it on your PC, like a browser extension. These lines don’t move.',
    items: [
      { title: 'Block, skip or mute ads', text: 'Every audio effect steps aside while an ad plays.' },
      { title: 'See your password', text: 'You sign in on the site itself, exactly as in a browser.' },
      { title: 'Download or record audio', text: 'Only numbers like tempo and key are kept, on your PC.' },
      { title: 'Use private APIs', text: 'No stream extraction, no pretending to be another browser.' },
      { title: 'Send your history anywhere', text: 'Listening stats stay on this PC. Last.fm only if you connect it.' },
    ],
  },
  switches: {
    title: 'Every feature is a switch',
    lede: 'Everything starts on and can be turned off in the settings, which show what each one costs. Experimental ones start off. Extensions you write or import yourself get a tab of their own.',
    on: 'On by default',
    off: 'Experimental, off by default',
    experimental: 'Experimental',
    items: [
      { title: 'Media keys and the Windows media flyout', on: true },
      { title: 'Tray icon that trims memory while hidden', on: true },
      { title: 'Discord status and Last.fm scrobbling', on: true },
      { title: 'Equalizer, compressor and visualizer', on: true },
      { title: 'Listening stats, kept on this PC', on: true },
      { title: 'Game mode: one click turns off the costliest features', on: true },
      { title: 'Crossfade where both tracks overlap, and hand-made mixes', on: false },
      { title: 'Phone remote, end-to-end encrypted', on: false },
    ],
  },
  install: {
    title: 'Install it in a minute',
    steps: [
      { title: 'Download', text: 'Get the installer from the latest release.' },
      { title: 'Run it', text: 'It installs for your user only, no admin. New versions install themselves.' },
      { title: 'Sign in on the site', text: 'Inside the app, like in any browser. Your sign-in stays on your PC.' },
    ],
    terminal: [
      '$ get the installer',
      '> 6 MB, installs for your user, no admin',
      '$ sign in on the site',
      '> your sign-in stays on this PC',
      '$ play',
      '> enjoy the music',
    ],
    unsigned:
      'Windows may say it “protected your PC”: the installer is not code signed, because a certificate is paid for every year and this is a free project by one person. Choose More info, then Run anyway. The source is open, and every installer is built from it in public.',
    remote: 'Android phone remote (experimental): the APK is attached to the releases.',
    releases: 'See all releases',
  },
  footer: {
    disclaimer:
      'An independent, non-profit and unofficial project, not affiliated with, authorized, endorsed or sponsored by Google LLC, YouTube or any of their affiliates. “Google”, “YouTube” and “YouTube Music” are trademarks of their owners, named here only to say which website the app opens. Provided as is, without warranty.',
    license: 'MIT license',
    made: 'Made with Rust and Tauri.',
  },
};

export type Strings = typeof en;

const ptBr: Strings = {
  meta: {
    title: 'feathertune: um app leve e não oficial do YouTube Music para Windows',
    description:
      'Um app leve e não oficial do YouTube Music para Windows. Letra que acende palavra por palavra, mini player, teclas de mídia, Discord e Last.fm, num download de cerca de 6 MB. Grátis e de código aberto.',
  },
  nav: { github: 'GitHub', language: 'Idioma' },
  suggest: { text: 'This page is also in Portuguese.', go: 'Ver em português', dismiss: 'Keep English' },
  hero: {
    sung: 'Sua música, sem o peso.',
    next: 'Um app leve e não oficial do YouTube Music para Windows, com letra que acende palavra por palavra.',
    download: 'Baixar para Windows',
    fine: 'Grátis e de código aberto. Windows 10 e 11, cerca de 6 MB, instala sem admin e se atualiza sozinho.',
    source: 'Ver o código no GitHub',
    replay: 'Cantar de novo',
  },
  weight: {
    title: 'Pesado, não chutado',
    lede: 'Ele usa o runtime WebView2 que já vem no Windows em vez de carregar um Chromium próprio, e faz a parte de desktop em Rust.',
    stats: [
      { value: '6', unit: 'MB', label: 'para baixar' },
      { value: '2', unit: 's', label: 'do clique até tocar' },
      { value: '225', unit: 'MB', label: 'de memória tocando da bandeja' },
      { value: '4', unit: '%', label: 'de um núcleo da CPU tocando da bandeja' },
    ],
    note: 'Medido no PC do mantenedor, árvore de processos inteira, mediana de várias execuções no início da sessão. Com a janela aberta, a CPU depende da faixa.',
    noteLink: 'Como foi medido',
  },
  records: {
    title: 'Ele pega a cor do disco',
    lede: 'A barra de título, o mini player e o site pegam as cores da capa, uma vez por faixa. O modo ambiente põe a capa, desfocada e brilhando, atrás da página.',
    pick: 'Escolha um disco',
    by: 'de',
    mini: 'Mini player, sempre por cima',
    tabs: ['A seguir', 'Letra', 'Relacionados'],
  },
  lyrics: {
    title: 'Letras que acendem enquanto são cantadas',
    lede: 'Letras sincronizadas de quatro fontes abertas, na própria aba Letra do site.',
    items: [
      {
        title: 'Palavra por palavra',
        text: 'Cada palavra acende quando é cantada. Quando a fonte só marca o tempo das linhas, as palavras seguem o ritmo da própria música.',
      },
      { title: 'Tradução embaixo de cada linha', text: 'No idioma do seu Windows, da própria fonte quando ela tem.' },
      { title: 'Letra flutuante', text: 'A linha atual por cima da área de trabalho, e os cliques passam direto por ela.' },
      { title: 'Cartões de letra', text: 'Escolha as linhas, escolha um visual, copie ou salve a imagem.' },
    ],
    card: ['Sua música,', 'sem o peso.'],
  },
  never: {
    title: 'O que ele nunca vai fazer',
    lede: 'Ele abre o site oficial e acrescenta coisas a ele no seu PC, como uma extensão de navegador. Estas linhas não mudam.',
    items: [
      { title: 'Bloquear, pular ou silenciar anúncios', text: 'Todo efeito de áudio sai do caminho enquanto um anúncio toca.' },
      { title: 'Ver sua senha', text: 'Você entra no próprio site, igual num navegador.' },
      { title: 'Baixar ou gravar áudio', text: 'Só números como tempo e tom ficam guardados, no seu PC.' },
      { title: 'Usar APIs privadas', text: 'Nada de extrair stream nem se passar por outro navegador.' },
      { title: 'Mandar seu histórico para algum lugar', text: 'As estatísticas ficam neste PC. Last.fm só se você conectar.' },
    ],
  },
  switches: {
    title: 'Cada recurso é um interruptor',
    lede: 'Tudo começa ligado e pode ser desligado nas configurações, que mostram quanto cada um custa. Os experimentais começam desligados. Extensões que você escreve ou importa ganham uma aba própria.',
    on: 'Ligado por padrão',
    off: 'Experimental, desligado por padrão',
    experimental: 'Experimental',
    items: [
      { title: 'Teclas de mídia e o painel de mídia do Windows', on: true },
      { title: 'Ícone na bandeja que enxuga a memória quando escondido', on: true },
      { title: 'Status no Discord e scrobble no Last.fm', on: true },
      { title: 'Equalizador, compressor e visualizador', on: true },
      { title: 'Estatísticas de escuta, guardadas neste PC', on: true },
      { title: 'Modo jogo: um clique desliga os recursos mais pesados', on: true },
      { title: 'Crossfade com as duas faixas sobrepostas, e mixes feitas à mão', on: false },
      { title: 'Controle pelo celular, criptografado de ponta a ponta', on: false },
    ],
  },
  install: {
    title: 'Instale em um minuto',
    steps: [
      { title: 'Baixe', text: 'Pegue o instalador na versão mais recente.' },
      { title: 'Rode', text: 'Instala só para o seu usuário, sem admin. As versões novas se instalam sozinhas.' },
      { title: 'Entre no site', text: 'Dentro do app, como em qualquer navegador. Seu login fica no seu PC.' },
    ],
    terminal: [
      '$ baixe o instalador',
      '> 6 MB, instala para o seu usuário, sem admin',
      '$ entre no site',
      '> seu login fica neste PC',
      '$ toque',
      '> aproveite a música',
    ],
    unsigned:
      'O Windows pode dizer que “protegeu o computador”: o instalador não é assinado, porque o certificado é pago todo ano e este é um projeto grátis de uma pessoa só. Clique em Mais informações e depois em Executar assim mesmo. O código é aberto, e cada instalador é compilado a partir dele em público.',
    remote: 'Controle pelo celular Android (experimental): o APK vem junto das versões.',
    releases: 'Ver todas as versões',
  },
  footer: {
    disclaimer:
      'Um projeto independente, sem fins lucrativos e não oficial, sem afiliação, autorização, endosso ou patrocínio da Google LLC, do YouTube ou de suas afiliadas. “Google”, “YouTube” e “YouTube Music” são marcas dos seus donos, citadas aqui só para dizer qual site o app abre. Fornecido como está, sem garantia.',
    license: 'Licença MIT',
    made: 'Feito com Rust e Tauri.',
  },
};

export const strings: Record<Locale, Strings> = { en, 'pt-br': ptBr };

export const records = [
  {
    id: 'a',
    title: 'Lanterns on the Water',
    artist: 'Mira Holt',
    lines: [
      'we let the lanterns go',
      'and watched the river carry them',
      'past the bridge, past the light',
      'little flames on borrowed time',
      'every one a word we never said',
      'floating home without us',
    ],
  },
  {
    id: 'b',
    title: 'Low Tide Radio',
    artist: 'The Quiet Engines',
    lines: [
      'static on the low tide station',
      'someone plays our song again',
      'and the harbor hums along',
      'gulls are keeping time tonight',
      'the dial is drifting out to sea',
      'leave it on, leave it on',
    ],
  },
  {
    id: 'c',
    title: 'Honey in the Cracks',
    artist: 'Saul Ambrose',
    lines: [
      'sun gets in through every crack',
      'honey on the windowsill',
      'slow as Sunday, sweet and still',
      'the kettle sings a half a tone too low',
      'nobody here is in a hurry',
      'let the afternoon run over',
    ],
  },
] as const;
