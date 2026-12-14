// Immersive lyrics view and visual themes (plugin `immersive_lyrics`).
// Hides the site's sidebar, top search bar and tab strip to present only the album art, the synced
// lyrics (`#feathertune-lyrics`, reused in place with zero DOM duplication) and the player bar.
//
// - Rust sends `{ enabled, paused, theme, auto, labels }` via `feathertune.immersive.set`, and the two
//   display fonts of the themes via `feathertune.immersiveFont.set` (loaded when their theme is first used).
// - The page stays untrusted: quick theme changes in the HUD apply live for the current session;
//   the persistent choice lives in Settings > Lyrics (`config.toml`).
// - Opened and closed by the button in the player bar, I, and F (with full screen). Leaving full screen
//   (F, Esc, the site's own button) leaves the view too; only the HUD's restore button keeps it, windowed.
// - The player bar, the HUD and the pointer fade out together when the mouse rests (`...-idle`).
// - Ads: as soon as an ad starts (`#movie_player.ad-showing` / `.ad-interrupting` / `adPlaying`),
//   the immersive layout steps aside immediately so the official player and ad remain untouched.
// - Animations run on `transform` / `opacity` only, pausing whenever the media is paused, the window is
//   hidden or unfocused, or light effects are on (`...-still`).
const THEMES = ['default', 'bloom', 'velvet', 'spark', 'turntable', 'sleeve'];
const THEME_FONTS = { velvet: 'ft-imm-serif', spark: 'ft-imm-poster' };
const ART_HOSTS = ['googleusercontent.com', 'ggpht.com', 'ytimg.com'];
const LYRICS_PAGE = 'MUSIC_PAGE_TYPE_TRACK_LYRICS';
const IDLE_MS = 2500;
// How long the player page may take to open after the button before the view gives up.
const OPENING_MS = 2000;
const SWITCH_MS = 180;
const SVG_NS = 'http://www.w3.org/2000/svg';
// Read at each use: the script runs before the page has its <html>.
const html = () => document.documentElement;

// Built with createElementNS so YouTube Music's Trusted Types CSP never blocks it.
const makeIcon = (paths, circles = []) => {
  const s = document.createElementNS(SVG_NS, 'svg');
  s.setAttribute('viewBox', '0 0 24 24');
  s.setAttribute('aria-hidden', 'true');
  for (const d of paths) {
    const p = document.createElementNS(SVG_NS, 'path');
    p.setAttribute('d', d);
    s.append(p);
  }
  for (const [cx, cy, r] of circles) {
    const c = document.createElementNS(SVG_NS, 'circle');
    c.setAttribute('cx', String(cx));
    c.setAttribute('cy', String(cy));
    c.setAttribute('r', String(r));
    c.setAttribute('fill', 'currentColor');
    c.setAttribute('stroke', 'none');
    s.append(c);
  }
  return s;
};
// A cover with lines of lyrics beside it: what the view shows, unlike the full-screen arrows next to it.
const iconImmersive = () =>
  makeIcon(['M4 3h7a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z', 'M17 6h5', 'M17 12h5', 'M17 18h3']);
const iconClose = () => makeIcon(['M18 6L6 18M6 6l12 12']);
const iconFullscreen = () => makeIcon(['M8 3H5a2 2 0 0 0-2 2v3m18 0V5a2 2 0 0 0-2-2h-3m0 18h3a2 2 0 0 0 2-2v-3M3 16v3a2 2 0 0 0 2 2h3']);
const iconExitFullscreen = () =>
  makeIcon(['M8 3v3a2 2 0 0 1-2 2H3m18 0h-3a2 2 0 0 1-2-2V3m0 18v-3a2 2 0 0 1 2-2h3M3 16h3a2 2 0 0 1 2 2v3']);
const iconPalette = () =>
  makeIcon(
    ['M12 2a10 10 0 1 0 0 20c1.4 0 2.2-.8 2.2-1.8 0-.5-.2-.9-.5-1.3-.3-.4-.5-.8-.5-1.3 0-1 .8-1.8 1.8-1.8h2.2A4.8 4.8 0 0 0 22 11C22 6 17.5 2 12 2Z'],
    [
      [7.5, 11.5, 1.2],
      [10.5, 7.5, 1.2],
      [15, 8, 1.2],
    ],
  );

let config = {
  enabled: true,
  paused: false,
  theme: 'default',
  auto: false,
  labels: {
    immersive: 'Immersive',
    exit: 'Exit immersive',
    fullscreen: 'Full screen',
    exit_fullscreen: 'Exit full screen',
    theme: 'Theme',
    themes: {
      default: 'feathertune',
      bloom: 'Bloom',
      velvet: 'Velvet',
      spark: 'Spark',
      turntable: 'Turntable',
      sleeve: 'Sleeve',
    },
  },
};

// Session theme (follows Settings whenever Settings changes; can also be previewed live from the HUD).
let activeTheme = 'default';
// Whether the user wants immersive mode open right now.
let wanted = false;
// The user left by hand: `auto` stays out of the way until the Lyrics tab is opened again.
let dismissed = false;
// Remember if an ad temporarily hid immersive mode so it can come back once the ad finishes.
let hiddenByAd = false;
// The stage covers the site (its full screen is the window's, so the page's is left alone meanwhile).
let hiddenByStage = false;
// Currently active state applied to <html>.
let active = false;
// The player page was asked to open and may still be opening.
let openingUntil = 0;
let fullscreenBefore = false;
let keepOnLeave = false;
let menuOpen = false;
let idleTimer = 0;
let switchTimer = 0;
let pointer = { x: -1, y: -1 };
let lastArt = '';
let lastTitle = '';
let lastArtist = '';

const el = (tag, className, text) => {
  const n = document.createElement(tag);
  if (className) n.className = className;
  if (text !== undefined) n.textContent = text;
  return n;
};

let cachedLayout = null;
let cachedPage = null;
const appLayout = () =>
  cachedLayout?.isConnected ? cachedLayout : (cachedLayout = document.querySelector('ytmusic-app-layout'));
const playerBar = () => feathertune.dom?.playerBar?.() ?? document.querySelector('ytmusic-player-bar');
const playerPage = () =>
  cachedPage?.isConnected ? cachedPage : (cachedPage = document.querySelector('ytmusic-player-page'));

const adShowing = () => {
  if (feathertune.ad?.showing()) return true;
  const p = feathertune.dom?.player?.() ?? document.querySelector('#movie_player');
  if (p && (p.classList.contains('ad-showing') || p.classList.contains('ad-interrupting'))) return true;
  try {
    return playerBar()?.getState?.()?.player?.adPlaying === true;
  } catch {
    return false;
  }
};

const uiState = () => appLayout()?.getAttribute('player-ui-state') ?? '';
const trackLoaded = () => playerOpen() || !['', 'INACTIVE'].includes(uiState());
const playerOpen = () => {
  const layout = appLayout();
  const state = layout?.getAttribute('player-ui-state') ?? '';
  if (state === 'FULLSCREEN' || state === 'PLAYER_PAGE_OPEN') return true;
  if (layout?.hasAttribute('player-page-open')) return true;
  const p = playerPage();
  if (!p) return false;
  if (p.hasAttribute('player-page-open')) return true;
  // When ytmusic-app-layout reports an explicit closed state, avoid forcing a synchronous layout read.
  if (state) return false;
  const r = p.getBoundingClientRect();
  return r.width > 200 && r.height > 200 && r.top < window.innerHeight - 100 && getComputedStyle(p).visibility !== 'hidden';
};
const lyricsTab = () => document.querySelector(`ytmusic-tab-renderer#tab-renderer[page-type="${LYRICS_PAGE}"]`);
const lyricsTabOpen = () => {
  const t = lyricsTab();
  return !!t && playerOpen() && !t.hidden && t.offsetParent !== null;
};
const lyricsTabButton = () => {
  const tabs = [...(playerPage()?.querySelectorAll('tp-yt-paper-tab') ?? [])];
  return tabs.find((t) => /lyrics|letra|paroles|songtext|testo|letras|tekst/i.test(t.textContent || '')) ?? tabs[1];
};
// The player page is closed, or another of its tabs is the chosen one.
const leftLyrics = () => {
  if (!playerOpen()) return true;
  const chosen = playerPage()?.querySelector('tp-yt-paper-tab[aria-selected="true"]');
  return !!chosen && chosen !== lyricsTabButton();
};
// One of the site's menus or dialogs is open.
const popupOpen = () =>
  [...document.querySelectorAll('ytmusic-popup-container :is(tp-yt-iron-dropdown, tp-yt-paper-dialog)')].some(
    (n) => n.offsetWidth > 0 && n.offsetHeight > 0,
  );
const media = () => feathertune.dom?.video?.() ?? document.querySelector('video');

let lastArtRaw = '';
let lastArtUrls = { cover: '', vinyl: '', mini: '' };
const sizedArtUrl = (url, size) => {
  const h = url.hostname;
  if (['googleusercontent.com', 'ggpht.com'].some((d) => h === d || h.endsWith('.' + d))) {
    return url.href.replace(/=w\d+-h\d+[^&]*/i, `=w${size}-h${size}-l90-rj`);
  }
  return url.href;
};
const safeArtUrls = (src) => {
  if (!src) return { cover: '', vinyl: '', mini: '' };
  if (src === lastArtRaw) return lastArtUrls;
  lastArtRaw = src;
  try {
    const u = new URL(src);
    const ok = u.protocol === 'https:' && ART_HOSTS.some((h) => u.hostname === h || u.hostname.endsWith('.' + h));
    lastArtUrls = ok
      ? {
          cover: sizedArtUrl(u, 800),
          vinyl: sizedArtUrl(u, 320),
          mini: sizedArtUrl(u, 120),
        }
      : { cover: '', vinyl: '', mini: '' };
  } catch {
    lastArtUrls = { cover: '', vinyl: '', mini: '' };
  }
  return lastArtUrls;
};

const readTrack = () => {
  const m = navigator.mediaSession?.metadata;
  let artSrc = m?.artwork?.length ? m.artwork[m.artwork.length - 1].src : '';
  if (!artSrc) {
    const img = document.querySelector('ytmusic-player-page #song-image img, ytmusic-player-bar .image.ytmusic-player-bar');
    artSrc = img?.src || '';
  }
  const urls = safeArtUrls(artSrc);
  const title =
    (m?.title || document.querySelector('ytmusic-player-bar .title.ytmusic-player-bar')?.textContent || '').trim();
  const artist =
    (
      m?.artist ||
      document.querySelector('ytmusic-player-bar .byline.ytmusic-player-bar')?.textContent?.split('•')[0] ||
      ''
    ).trim();
  return { art: urls.cover, vinyl: urls.vinyl, mini: urls.mini, title, artist };
};

// --- DOM elements owned by this module ---

// 1. Backdrop (lets #feathertune-ambient shine through when enabled, else uses album colors), and the
//    shade the player bar sits on, over the art and the lyrics and under the bar.
const bg = el('div', '');
bg.id = 'feathertune-immersive-bg';
bg.setAttribute('aria-hidden', 'true');
bg.append(el('div', 'ft-bg-light ft-bg-light-a'), el('div', 'ft-bg-light ft-bg-light-b'), el('div', 'ft-bg-glow'), el('div', 'ft-bg-vignette'));
const shade = el('div', '');
shade.id = 'feathertune-immersive-shade';
shade.setAttribute('aria-hidden', 'true');

// 2. Artwork stage: the record (Turntable only), the cover (two pictures that cross-fade)
//    and the track's title and artist, the only place that shows them.
const artStage = el('div', '');
artStage.id = 'feathertune-immersive-art';
artStage.setAttribute('aria-hidden', 'true');

const picture = (className) => {
  const img = document.createElement('img');
  img.className = className;
  img.alt = '';
  img.decoding = 'async';
  return img;
};
const artFrame = el('div', 'ft-art-frame');
const artImgs = [picture('ft-art-img'), picture('ft-art-img')];
let artShown = 0;
artFrame.append(...artImgs);

const vinyl = el('div', 'ft-vinyl');
const vinylDisc = el('div', 'ft-vinyl-disc');
const vinylLabel = picture('ft-vinyl-label');
vinylDisc.append(vinylLabel, el('div', 'ft-vinyl-hole'));
vinyl.append(vinylDisc, el('div', 'ft-vinyl-sheen'));

const artMeta = el('div', 'ft-art-meta');
const artTitle = el('div', 'ft-art-title');
const artArtist = el('div', 'ft-art-artist');
artMeta.append(artTitle, artArtist);

artStage.append(vinyl, artFrame, artMeta);

// 3. The button in the player bar, next to the site's own.
const enterBtn = el('button', 'ft-imm-enter');
enterBtn.type = 'button';
enterBtn.append(iconImmersive());

// 4. HUD: one capsule in the top-right corner.
const hud = el('div', '');
hud.id = 'feathertune-immersive-hud';

const hudButton = (className, icon) => {
  const b = el('button', `ft-hud-btn ${className}`);
  b.type = 'button';
  b.append(icon);
  return b;
};
const themeBtn = hudButton('ft-hud-theme', iconPalette());
const fsEnterIcon = iconFullscreen();
const fsExitIcon = iconExitFullscreen();
const fsBtn = hudButton('ft-hud-fs', fsEnterIcon);
const exitBtn = hudButton('ft-hud-exit', iconClose());

const themeMenu = el('div', 'ft-hud-menu');
themeMenu.hidden = true;
const themeButtons = new Map();
for (const id of THEMES) {
  const b = el('button', 'ft-hud-option');
  b.type = 'button';
  const mini = el('span', `ft-mini ft-mini-${id}`);
  const text = el('span', 'ft-mini-lines');
  text.append(el('i'), el('i', 'ft-mini-now'), el('i'));
  mini.append(el('span', 'ft-mini-disc'), el('span', 'ft-mini-art'), text);
  b.append(mini, el('span', 'ft-opt-label'));
  b.addEventListener('click', (e) => {
    e.stopPropagation();
    setTheme(id);
  });
  themeButtons.set(id, b);
  themeMenu.append(b);
}
const hudBar = el('div', 'ft-hud-bar');
hudBar.append(themeBtn, fsBtn, exitBtn);
hud.append(hudBar, themeMenu);

const labelOf = (k) => config.labels?.[k] || k;
const themeLabel = (id) => config.labels?.themes?.[id] || id;

const syncLabels = () => {
  const enter = labelOf(active ? 'exit' : 'immersive');
  enterBtn.title = `${enter} (I)`;
  enterBtn.setAttribute('aria-label', enter);
  enterBtn.setAttribute('aria-pressed', String(active));

  themeBtn.title = `${labelOf('theme')}: ${themeLabel(activeTheme)}`;
  themeBtn.setAttribute('aria-label', themeBtn.title);
  for (const [id, b] of themeButtons) {
    b.querySelector('.ft-opt-label').textContent = themeLabel(id);
    b.setAttribute('aria-pressed', String(id === activeTheme));
  }

  const inFs = !!document.fullscreenElement;
  fsBtn.replaceChildren(inFs ? fsExitIcon : fsEnterIcon);
  fsBtn.title = labelOf(inFs ? 'exit_fullscreen' : 'fullscreen');
  fsBtn.setAttribute('aria-label', fsBtn.title);

  exitBtn.title = `${labelOf('exit')} (Esc)`;
  exitBtn.setAttribute('aria-label', labelOf('exit'));
};

let lastVinylArt = '';
let lastMiniArt = '';
let artClearTimer = 0;

const syncMiniArt = () => {
  if (menuOpen && lastMiniArt) hud.style.setProperty('--ft-mini-art', `url(${JSON.stringify(lastMiniArt)})`);
  else hud.style.removeProperty('--ft-mini-art');
};

const syncVinylArt = () => {
  if (active && activeTheme === 'turntable' && lastVinylArt) {
    if (vinylLabel.getAttribute('src') !== lastVinylArt) vinylLabel.src = lastVinylArt;
  } else {
    vinylLabel.removeAttribute('src');
  }
};

const releaseArtTextures = () => {
  clearTimeout(artClearTimer);
  artClearTimer = 0;
  lastArt = '';
  lastVinylArt = '';
  lastMiniArt = '';
  for (const img of artImgs) {
    img.onload = null;
    img.classList.remove('ft-show');
    img.removeAttribute('src');
  }
  vinylLabel.removeAttribute('src');
  hud.style.removeProperty('--ft-mini-art');
};

const setMenuOpen = (open) => {
  menuOpen = open;
  themeMenu.hidden = !open;
  themeBtn.setAttribute('aria-expanded', String(open));
  syncMiniArt();
};

// Shows the player bar, the HUD and the pointer, and hides them again once the mouse rests.
const wake = () => {
  clearTimeout(idleTimer);
  html().removeAttribute('data-feathertune-immersive-idle');
  if (active) idleTimer = setTimeout(rest, IDLE_MS);
};
const rest = () => {
  if (!active) return;
  const held =
    menuOpen ||
    hud.matches(':hover') ||
    !!hud.querySelector(':focus-visible') ||
    playerBar()?.matches(':hover') ||
    popupOpen();
  if (held) {
    idleTimer = setTimeout(rest, IDLE_MS);
    return;
  }
  html().setAttribute('data-feathertune-immersive-idle', '');
};

const notifyLyricsRelayout = () => {
  requestAnimationFrame(() => {
    requestAnimationFrame(() => {
      try {
        feathertune.lyrics?.relayout?.();
      } catch {}
    });
  });
};

// --- The themes' display fonts ---

let fontData = new Map(); // family -> [{ style, weight, data }] not loaded yet
const faces = [];
const loadThemeFont = () => {
  const family = THEME_FONTS[activeTheme];
  const list = family && fontData.get(family);
  if (!list) return;
  fontData.delete(family);
  const loads = list.map(async (f) => {
    const bytes = Uint8Array.from(atob(f.data), (c) => c.charCodeAt(0));
    const face = new FontFace(family, bytes.buffer, {
      style: f.style,
      weight: f.weight,
      ...(f.stretch ? { stretch: f.stretch } : {}),
    });
    await face.load();
    document.fonts.add(face);
    faces.push(face);
  });
  Promise.allSettled(loads).then((all) => {
    for (const r of all) if (r.status === 'rejected') console.warn('feathertune: a theme font did not load', r.reason);
    notifyLyricsRelayout();
  });
};

feathertune.immersiveFont = Object.freeze({
  set(data) {
    for (const f of faces.splice(0)) document.fonts.delete(f);
    fontData = new Map();
    if (!Array.isArray(data?.fonts)) return;
    for (const f of data.fonts) {
      if (typeof f?.data !== 'string' || typeof f.family !== 'string') continue;
      fontData.set(f.family, [...(fontData.get(f.family) ?? []), f]);
    }
    loadThemeFont();
  },
});

const applyTheme = () => {
  if (config.enabled && !config.paused) html().setAttribute('data-feathertune-lyrics-theme', activeTheme);
  loadThemeFont();
  syncVinylArt();
  syncLabels();
  if (active) notifyLyricsRelayout();
};

// While the view is up the old composition fades out, the theme changes and the new one fades in.
const setTheme = (id) => {
  const next = THEMES.includes(id) ? id : 'default';
  if (next === activeTheme) return applyTheme();
  activeTheme = next;
  clearTimeout(switchTimer);
  if (!active) {
    html().removeAttribute('data-feathertune-immersive-switching');
    applyTheme();
    return;
  }
  html().setAttribute('data-feathertune-immersive-switching', '');
  syncLabels();
  switchTimer = setTimeout(() => {
    applyTheme();
    requestAnimationFrame(() =>
      requestAnimationFrame(() => html().removeAttribute('data-feathertune-immersive-switching')),
    );
  }, SWITCH_MS);
};

const openLyricsTabIfNeeded = () => {
  const tab = lyricsTabButton();
  if (tab && !tab.hasAttribute('disabled') && tab.getAttribute('aria-selected') !== 'true') tab.click();
};

const openPlayerIfNeeded = () => {
  if (playerOpen()) return;
  const toggle = document.querySelector('ytmusic-player-bar .toggle-player-page-button');
  if (toggle instanceof HTMLElement) toggle.click();
};

const showArt = (art, vinylUrl, miniUrl) => {
  lastArt = art;
  lastVinylArt = vinylUrl;
  lastMiniArt = miniUrl;
  artStage.classList.toggle('ft-no-art', !art);
  syncMiniArt();
  syncVinylArt();
  if (!art) {
    clearTimeout(artClearTimer);
    artClearTimer = 0;
    for (const img of artImgs) {
      img.onload = null;
      img.classList.remove('ft-show');
      img.removeAttribute('src');
    }
    return;
  }
  const prev = artImgs[artShown];
  const next = artImgs[1 - artShown];
  next.onload = () => {
    if (lastArt !== art) return;
    artShown = artImgs.indexOf(next);
    for (const img of artImgs) img.classList.toggle('ft-show', img === next);
    clearTimeout(artClearTimer);
    artClearTimer = setTimeout(() => {
      artClearTimer = 0;
      if (!prev.classList.contains('ft-show')) prev.removeAttribute('src');
    }, 750);
  };
  next.src = art;
};

const syncTrackUi = () => {
  const { art, vinyl: vinylUrl, mini: miniUrl, title, artist } = readTrack();
  if (art !== lastArt) showArt(art, vinylUrl, miniUrl);
  else {
    syncVinylArt();
    syncMiniArt();
  }
  if (title !== lastTitle) {
    lastTitle = title;
    artTitle.textContent = title;
  }
  if (artist !== lastArtist) {
    lastArtist = artist;
    artArtist.textContent = artist;
  }
  const box = document.getElementById('feathertune-lyrics');
  html().toggleAttribute('data-feathertune-immersive-no-lyrics', active && (!box || box.hidden));
};

const syncMotion = () => {
  const v = media();
  const paused = !v || v.paused;
  artStage.classList.toggle('ft-paused', paused);
  html().toggleAttribute('data-feathertune-immersive-still', active && (paused || document.hidden || !document.hasFocus()));
};

// The player bar's height (72 px in the window, more in full screen).
let barHeight = 0;
const barSize = new ResizeObserver(() => syncBar());
let watchedBar = null;
const syncBar = () => {
  const bar = playerBar();
  if (!bar) return;
  if (bar !== watchedBar) {
    barSize.disconnect();
    barSize.observe(bar);
    watchedBar = bar;
  }
  const h = Math.round(bar.getBoundingClientRect().height);
  if (h > 0 && h !== barHeight) {
    barHeight = h;
    html().style.setProperty('--ft-bar', `${h}px`);
    if (active) notifyLyricsRelayout();
  }
};

const ensureMounted = () => {
  if (!document.body) return;
  for (const n of [bg, shade, hud]) if (!n.isConnected) document.body.append(n);
  const bar = playerBar();
  if (bar && !bar.contains(enterBtn)) {
    const buttons = bar.querySelector('.right-controls-buttons');
    if (buttons) buttons.append(enterBtn);
    else bar.querySelector('.toggle-player-page-button')?.before(enterBtn);
  }
  const mainPanel = playerPage()?.querySelector('#main-panel');
  if (mainPanel && artStage.parentNode !== mainPanel) mainPanel.append(artStage);
};

const leaveFullscreen = () => {
  if (document.fullscreenElement) document.exitFullscreen?.().catch(() => {});
};

const deactivate = () => {
  active = false;
  clearTimeout(idleTimer);
  clearTimeout(switchTimer);
  setMenuOpen(false);
  releaseArtTextures();
  for (const a of ['', '-idle', '-no-lyrics', '-still', '-switching']) html().removeAttribute(`data-feathertune-immersive${a}`);
  if (!hiddenByStage) leaveFullscreen();
  notifyLyricsRelayout();
};

const applyState = () => {
  const allowed = config.enabled && !config.paused;
  if (!allowed) {
    html().removeAttribute('data-feathertune-lyrics-theme');
    for (const n of [enterBtn, hud, bg, shade, artStage]) n.hidden = true;
    wanted = false;
    hiddenByAd = hiddenByStage = false;
    if (active) deactivate();
    return;
  }

  ensureMounted();
  ensureObservers();
  if (!html().hasAttribute('data-feathertune-lyrics-theme')) applyTheme();

  const isAd = adShowing();
  const isPlayerOpen = playerOpen();
  const covered = !!feathertune.covered;
  if (isPlayerOpen) openingUntil = 0;

  // Ads always win immediately: step aside cleanly and remember to restore after the ad.
  if (isAd) {
    if (wanted) {
      hiddenByAd = true;
      wanted = false;
    }
  } else if (hiddenByAd) {
    hiddenByAd = false;
    wanted = isPlayerOpen;
  }

  // Auto-open on the Lyrics tab when configured, unless the user left the view since opening the tab.
  if (dismissed && !active && leftLyrics()) dismissed = false;
  if (!isAd && config.auto && !wanted && !dismissed && lyricsTabOpen()) wanted = true;

  // If the user navigated away / closed the player page, exit immersive cleanly.
  if (wanted && !isPlayerOpen && Date.now() > openingUntil) {
    wanted = false;
    // F asked for full screen too, and the player page never opened.
    if (openingUntil) leaveFullscreen();
    openingUntil = 0;
  }

  const next = wanted && isPlayerOpen && !isAd && !covered;
  const changed = next !== active;
  if (changed && !next) {
    hiddenByStage = covered && wanted;
    deactivate();
  } else if (changed) {
    active = true;
    html().setAttribute('data-feathertune-immersive', '');
    if (hiddenByStage) {
      // The stage gave the window its size back; the page leaves full screen with it.
      hiddenByStage = false;
      keepOnLeave = !!document.fullscreenElement;
      leaveFullscreen();
    }
  }

  for (const n of [bg, shade, artStage, hud]) n.hidden = !active;
  enterBtn.hidden = isAd;

  if (active) {
    syncBar();
    syncTrackUi();
    syncMotion();
  }
  if (changed) {
    syncLabels();
    if (active) {
      wake();
      notifyLyricsRelayout();
    }
  }
};

const enterImmersive = () => {
  if (!config.enabled || config.paused || adShowing() || feathertune.covered) return;
  dismissed = false;
  hiddenByAd = false;
  if (!playerOpen()) openingUntil = Date.now() + OPENING_MS;
  openPlayerIfNeeded();
  openLyricsTabIfNeeded();
  wanted = true;
  applyState();
  // Give the Lyrics tab a tick to mount if the player page was just opened.
  setTimeout(() => {
    if (!wanted) return;
    openLyricsTabIfNeeded();
    applyState();
    notifyLyricsRelayout();
  }, 120);
  setTimeout(applyState, OPENING_MS + 50);
};

const exitImmersive = () => {
  dismissed = true;
  hiddenByAd = hiddenByStage = false;
  wanted = false;
  leaveFullscreen();
  applyState();
};

// --- Event wiring ---

// The site opens and closes the player page on a click on the bar: the button's stay its own.
for (const type of ['click', 'mousedown', 'mouseup', 'pointerdown', 'pointerup']) {
  enterBtn.addEventListener(type, (e) => e.stopPropagation());
}
enterBtn.addEventListener('click', () => {
  if (active) exitImmersive();
  else enterImmersive();
  enterBtn.blur();
});

themeBtn.addEventListener('click', (e) => {
  e.stopPropagation();
  setMenuOpen(!menuOpen);
});

// The only way out of full screen that keeps the view.
fsBtn.addEventListener('click', (e) => {
  e.stopPropagation();
  if (document.fullscreenElement) {
    keepOnLeave = true;
    leaveFullscreen();
  } else {
    html().requestFullscreen?.().catch(() => {});
  }
  fsBtn.blur();
});

exitBtn.addEventListener('click', (e) => {
  e.stopPropagation();
  exitImmersive();
});

document.addEventListener('click', (e) => {
  if (menuOpen && !hud.contains(e.target)) setMenuOpen(false);
});

// The browser also sends a mousemove when the lyrics glide under a still pointer: only a real move counts.
document.addEventListener(
  'mousemove',
  (e) => {
    if (!active || (e.screenX === pointer.x && e.screenY === pointer.y)) return;
    pointer = { x: e.screenX, y: e.screenY };
    wake();
  },
  { passive: true },
);

document.addEventListener('fullscreenchange', () => {
  const inFs = !!document.fullscreenElement;
  const left = fullscreenBefore && !inFs;
  const keep = keepOnLeave;
  fullscreenBefore = inFs;
  keepOnLeave = false;
  if (left && active && !keep) exitImmersive();
  syncLabels();
  if (active) {
    syncBar();
    wake();
    notifyLyricsRelayout();
  }
});

const isEditable = (target) =>
  target instanceof HTMLElement &&
  (target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName));

document.addEventListener(
  'keydown',
  (e) => {
    if (!e.isTrusted || !config.enabled || config.paused || feathertune.covered) return;
    if (active) wake();
    if (e.ctrlKey || e.altKey || e.metaKey || e.shiftKey || isEditable(e.target)) return;
    const take = () => {
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    if (e.key === 'Escape' && active && !document.fullscreenElement) {
      if (menuOpen) {
        take();
        setMenuOpen(false);
      } else if (!popupOpen()) {
        take();
        exitImmersive();
      }
      return;
    }
    const key = e.key.toLowerCase();
    // With the player page closed too: the site's own F would fill the screen with the cover or video.
    if ((key !== 'f' && key !== 'i') || !trackLoaded() || adShowing()) return;
    // Full screen that the site opened by itself (its button): its own key closes it.
    if (key === 'f' && !active && (document.fullscreenElement || uiState() === 'FULLSCREEN')) return;
    take();
    if (e.repeat) return;
    if (key === 'i') {
      if (active) exitImmersive();
      else enterImmersive();
    } else if (active && document.fullscreenElement) {
      exitImmersive();
    } else {
      if (!active) enterImmersive();
      html().requestFullscreen?.().catch(() => {});
    }
  },
  true,
);

for (const type of ['play', 'pause', 'loadedmetadata', 'ended']) {
  document.addEventListener(
    type,
    (e) => {
      if (!(e.target instanceof HTMLVideoElement)) return;
      if (document.hidden && !active) return;
      applyState();
    },
    true,
  );
}

document.addEventListener(
  'timeupdate',
  () => {
    if (document.hidden || !config.enabled || config.paused || !(active || wanted || hiddenByAd)) return;
    const { art, title, artist } = readTrack();
    if (art !== lastArt || title !== lastTitle || artist !== lastArtist) syncTrackUi();
    if (adShowing() !== hiddenByAd) applyState();
  },
  true,
);

feathertune.ad?.listen(() => applyState());

document.addEventListener('visibilitychange', () => {
  syncMotion();
  if (!document.hidden) applyState();
});
window.addEventListener('focus', syncMotion);
window.addEventListener('blur', syncMotion);
window.addEventListener('resize', () => {
  if (active) notifyLyricsRelayout();
});

// Watch player-page open/close, tab switches, lyrics visibility and stage overlay without observing
// class changes across the entire document.body subtree.
let pendingCheck = 0;
const scheduleCheck = () => {
  if (pendingCheck) return;
  pendingCheck = requestAnimationFrame(() => {
    pendingCheck = 0;
    applyState();
  });
};

let obsLayout = null;
let obsPage = null;
let obsTab = null;
let obsLyrics = null;
const attrObserver = new MutationObserver(scheduleCheck);
let bootActive = false;
const bootObserver = new MutationObserver(() => {
  if (!config.enabled || config.paused) {
    bootObserver.disconnect();
    bootActive = false;
    return;
  }
  if (appLayout() && playerPage() && playerBar()) scheduleCheck();
});

const ensureObservers = () => {
  const layout = appLayout();
  const page = playerPage();
  const tab = document.querySelector('ytmusic-tab-renderer#tab-renderer');
  const lyricsEl = document.getElementById('feathertune-lyrics');
  const changed =
    (obsLayout && !obsLayout.isConnected) ||
    (obsPage && !obsPage.isConnected) ||
    (obsTab && !obsTab.isConnected) ||
    (obsLyrics && !obsLyrics.isConnected) ||
    layout !== obsLayout ||
    page !== obsPage ||
    tab !== obsTab ||
    lyricsEl !== obsLyrics;
  if (changed) {
    attrObserver.disconnect();
    obsLayout = layout;
    obsPage = page;
    obsTab = tab;
    obsLyrics = lyricsEl;
    if (layout) attrObserver.observe(layout, { attributes: true, attributeFilter: ['player-page-open', 'player-ui-state'] });
    if (page) attrObserver.observe(page, { attributes: true, attributeFilter: ['player-page-open'] });
    if (tab) attrObserver.observe(tab, { attributes: true, attributeFilter: ['page-type', 'hidden'] });
    if (lyricsEl) attrObserver.observe(lyricsEl, { attributes: true, attributeFilter: ['hidden'] });
  }
  const ready = !!layout && !!page && !!playerBar() && !!tab;
  if (ready && bootActive) {
    bootObserver.disconnect();
    bootActive = false;
  } else if (!ready && !bootActive && document.body) {
    bootObserver.observe(document.body, { childList: true, subtree: true });
    bootActive = true;
  }
};

const startObserving = () => {
  if (!document.body) {
    document.addEventListener('DOMContentLoaded', startObserving, { once: true });
    return;
  }
  // Stage overlay and lyrics-open attributes on <html> drive immersive state and lyrics box attachment.
  new MutationObserver(scheduleCheck).observe(html(), {
    attributes: true,
    attributeFilter: ['data-feathertune-stage', 'data-feathertune-lyrics-open'],
  });
  ensureObservers();
  syncLabels();
  applyState();
};
startObserving();

feathertune.onGc?.(() => {
  if (!active || document.hidden) {
    if (!active) releaseArtTextures();
    else if (!menuOpen) hud.style.removeProperty('--ft-mini-art');
  }
});

feathertune.immersive = Object.freeze({
  set(data) {
    if (!data || typeof data !== 'object') return;
    const prevTheme = config.theme;
    config = {
      enabled: data.enabled !== false,
      paused: data.paused === true,
      theme: THEMES.includes(data.theme) ? data.theme : 'default',
      auto: data.auto === true,
      labels: data.labels && typeof data.labels === 'object' ? data.labels : config.labels,
    };
    if (config.theme !== prevTheme) setTheme(config.theme);
    syncLabels();
    applyState();
  },
  exit: exitImmersive,
});
