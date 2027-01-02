// Tek sunucunun paneli: kenar çubuğu, üst çubuk, alt sekmeler ve açık sayfa.
import { html, useEffect, useRef, useState } from './vendor/preact.js';
import { call, setTitle } from './api.js';
import { language, t } from './i18n.js';
import { go, running, server, setSetting, update, useS } from './state.js';
import { Button, Empty, Icon, IconButton, MenuButton, StateBadge, Tabs, useMarker } from './widgets.js';
import { NAV_WIDTH, groupOf, pageDesc, pageTitle, serverNav } from './nav.js';
import { ask, error, prompt } from './dialogs.js';
import { startServer, unlocked } from './actions.js';
import { levels } from './serverform.js';
import { guide } from './guide.js';
import { AdminPage } from './pages/admin.js';
import { ConfigsPage } from './pages/configs.js';
import { ConsolePage } from './pages/console.js';
import { DangerPage } from './pages/danger.js';
import { DashboardPage } from './pages/dashboard.js';
import { DiscordPage } from './pages/discord.js';
import { FilesPage } from './pages/files.js';
import { LogsPage } from './pages/logs.js';
import { MaintenancePage } from './pages/maintenance.js';
import { NotesPage } from './pages/notes.js';
import { PlayersPage } from './pages/players.js';
import { PluginsPage } from './pages/plugins.js';
import { SettingsPage } from './pages/settings.js';
import { TasksPage } from './pages/tasks.js';
import { TeamsPage } from './pages/teams.js';
import { GeyserPage } from './pages/geyser.js';
import { GuardPage } from './pages/guard.js';
import { TunnelPage } from './pages/tunnel.js';
import { VelocityPage } from './pages/velocity.js';
import { BedrockAddonsPage } from './pages/bedrockaddons.js';
import { BedrockPlayersPage } from './pages/bedrockplayers.js';
import { BedrockSettingsPage } from './pages/bedrocksettings.js';
import { BotsPage } from './pages/bots.js';
import { MapPage } from './pages/map.js';
import { ContentPage } from './pages/content.js';
import { ModTransPage } from './pages/modtrans.js';
import { EsploraPage } from './pages/esplora.js';

// Taşınmış sayfalar; diğerleri 3. aşamada eklenecek
const READY = {
  AdminPage, BedrockAddonsPage, BedrockPlayersPage, BedrockSettingsPage, BotsPage, ConfigsPage, ConsolePage, ContentPage, DangerPage, DashboardPage,
  DiscordPage, EsploraPage, FilesPage, GeyserPage, GuardPage, LogsPage, MaintenancePage, MapPage, ModTransPage, NotesPage, PlayersPage, PluginsPage,
  SettingsPage, TasksPage, TeamsPage, TunnelPage, VelocityPage,
};
const Missing = () => html`<${Empty} icon="clock" title=${t('Bu sayfa henüz hazır değil')}>${t("3.1 geliştiriliyor; bu sayfa sonraki derlemelerden birinde gelecek. Şimdilik Spypaper 3.0'ı kullan.")}</${Empty}>`;

const clamp = (w) => Math.max(NAV_WIDTH.min, Math.min(NAV_WIDTH.max, Math.round(w)));

/** Kenar çubuğunun kenarı: sürükleyince genişlik değişir, çift tıklama varsayılana döndürür. */
function Grip({ width, setWidth }) {
  const down = (e) => {
    const x0 = e.clientX;
    const el = e.currentTarget;
    const sign = document.documentElement.dir === 'rtl' ? -1 : 1;
    const zoom = el.getBoundingClientRect().width / el.offsetWidth || 1;
    let w = width;
    el.setPointerCapture(e.pointerId);
    el.onpointermove = (m) => setWidth((w = clamp(width + ((m.clientX - x0) * sign) / zoom)));
    el.onpointerup = () => {
      el.onpointermove = el.onpointerup = null;
      setSetting('nav_width', w).catch(error);
    };
  };
  const reset = () => {
    setWidth(NAV_WIDTH.normal);
    setSetting('nav_width', NAV_WIDTH.normal).catch(error);
  };
  return html`<div class="grip" onPointerDown=${down} onDblClick=${reset}
    title=${t('Sürükleyerek kenar çubuğunu genişlet ya da daralt. Çift tıklama varsayılana döndürür.')}></div>`;
}

function Sidebar({ s, nav, page, shown, close }) {
  const { settings } = useS();
  const closed = new Set(settings.nav_collapsed ?? []);
  const box = useRef();
  const active = nav.tabs[page]?.[0] ?? page;
  const [width, setWidth] = useState(clamp(Number(settings.nav_width) || NAV_WIDTH.normal));
  useEffect(() => setWidth(clamp(Number(settings.nav_width) || NAV_WIDTH.normal)), [settings.nav_width]);
  const marker = useMarker(box, [active, [...closed].join(), nav, settings.page_names], true);
  const toggle = (key) => {
    closed.has(key) ? closed.delete(key) : closed.add(key);
    setSetting('nav_collapsed', [...closed].sort()).catch(error);
  };
  return html`<aside class="sidebar ${shown ? 'shown' : ''}" style=${{ width: `${width}px` }}>
    <header><h2>${s.name}</h2><p class="muted">${[s.software, s.version].filter(Boolean).join(' ') || t('Sunucu Yönetim Paneli')}</p></header>
    <nav ref=${box} aria-label=${t('Sekmeler')}>${nav.groups.map((g) => html`<section key=${g.key}>
      <button type="button" class="nav-group" aria-expanded=${!closed.has(g.key)} title=${closed.has(g.key) ? t('Grubu aç') : t('Grubu kapat')} onClick=${() => toggle(g.key)}>
        <${Icon} name=${closed.has(g.key) ? 'chevron-right' : 'chevron-down'} size=${12} />${t(g.title)}</button>
      ${!closed.has(g.key) && g.pages.map((p) => html`<button type="button" class="nav-item" key=${p} aria-current=${p === active ? 'page' : null}
        title=${pageDesc(p, settings)} onClick=${() => { go(s.id, p); close(); }}>${p === 'DangerPage' && html`<${Icon} name="triangle-alert" color="var(--danger)" />`}${pageTitle(p, settings, s)}</button>`)}</section>`)}${marker}</nav>
    <p class="muted path foot"><bdi>${s.path}</bdi></p>
    <${Grip} width=${width} setWidth=${setWidth} />
  </aside>`;
}

function SafeMode({ s }) {
  const all = levels();
  const color = ['muted-c', 'info', 'warn', 'danger'][s.safe_mode];
  const set = (level) => unlocked(s, () => call('server.safe_mode', { server: s.id, level }))
    .catch(async (e) => {
      if (level > s.safe_mode || !s.pin) return error(e);
      // düşürmek, panel açıkken bile PIN ister
      const pin = await prompt(t('PIN gerekli'), t('Güvenli mod seviyesini düşürmek için PIN gerekli.'), { type: 'password', mode: 'numeric' });
      if (pin !== null) await call('server.safe_mode', { server: s.id, level, pin }).catch(error);
    });
  return html`<${MenuButton} kind="flat" class="safe full-only ${color}" icon="shield" title=${t('Güvenli mod seviyesi')}
    items=${all.map((l) => ({ text: l.name, hint: l.info, checked: l.value === s.safe_mode, onClick: () => l.value !== s.safe_mode && set(l.value) }))}>
    <span class="wide-only">${t('Güvenli mod: {lvl}', { lvl: all[s.safe_mode].name })}</span></${MenuButton}>`;
}

export function ServerPanel({ id, page: asked }) {
  const { settings } = useS();
  const s = server(id);
  const [navOpen, setNavOpen] = useState(false);
  const nav = serverNav(s, settings);
  const page = nav.has(asked) ? asked : nav.first;
  const tabs = nav.tabs[page] ?? [];
  const title = pageTitle(page, settings, s);
  const View = READY[page] ?? Missing;

  useEffect(() => {
    setTitle(`${s.name} — Spypaper`);
    return () => setTitle('Spypaper');
  }, [s.name]);

  // kapalı gruptaki sekmeye gidilince grup açılır
  useEffect(() => {
    const g = groupOf(nav.tabs[page]?.[0] ?? page);
    const closed = settings.nav_collapsed ?? [];
    if (closed.includes(g)) setSetting('nav_collapsed', closed.filter((x) => x !== g)).catch(error);
  }, [page]);

  const start = () => unlocked(s, async () => {
    if (await startServer(s)) go(id, 'ConsolePage');
  }).catch(error);
  const stop = () => unlocked(s, () => call('server.stop', { server: id })).catch(error);
  const restart = () => unlocked(s, async () => {
    const names = await call('server.online', { server: id });
    if (names.length && !(await ask(t('Yeniden Başlat'), t('Sunucuda {n} oyuncu var: {names}. Bağlantıları kesilecek. Yeniden başlatılsın mı?',
      { n: names.length, names: names.slice(0, 10).join(', ') })))) return;
    await call('server.restart', { server: id });
    go(id, 'ConsolePage');
  }).catch(error);

  const keys = useRef();
  keys.current = (e) => {
    if (e.ctrlKey && e.shiftKey && e.code === 'KeyR') {
      e.preventDefault(); // tarayıcıda sayfayı yenilemesin
      if (s.state === 'running') restart();
    }
  };
  useEffect(() => {
    const f = (e) => keys.current(e);
    addEventListener('keydown', f);
    return () => removeEventListener('keydown', f);
  }, []);

  const on = s.state === 'running';
  return html`<div class="panel">
    ${navOpen && html`<div class="scrim nav-scrim" onClick=${() => setNavOpen(false)}></div>`}
    <${Sidebar} s=${s} nav=${nav} page=${page} shown=${navOpen} close=${() => setNavOpen(false)} />
    <div class="main">
      <header class="topbar">
        <${IconButton} icon="menu" size=${20} label=${t('Menü ve ayarlar (Ctrl+,)')} onClick=${() => update({ drawer: true })} />
        <${Button} kind="flat" icon="arrow-left" class="back" title=${t('Ana ekrana dön')} onClick=${() => go()}><span class="wide-only">${t('Sunucular')}</span></${Button}>
        <${IconButton} icon="list" class="nav-toggle" label=${t('Sekmeler')} onClick=${() => setNavOpen(true)} />
        <h1>${title}</h1><${IconButton} icon="circle-help" class="wide-only" label=${t('Kullanım Kılavuzu')} onClick=${() => guide(page)} /><span class="grow"></span>
        <${SafeMode} s=${s} />
        <${StateBadge} state=${s.state} />
        ${on ? html`<${IconButton} kind="ghost" class="control-only" icon="rotate-ccw" label=${t('Yeniden Başlat') + ' (Ctrl+Shift+R)'} onClick=${restart} />`
          : html`<${IconButton} kind="primary" class="control-only" icon="play" label=${t('Başlat')} disabled=${s.state !== 'stopped'} onClick=${start} />`}
        <${IconButton} kind="danger" class="control-only" icon="square" label=${t('Durdur')} disabled=${!running(s) || s.state === 'stopping'} onClick=${stop} />
      </header>
      ${tabs.length > 1 && html`<${Tabs} kind="subtabs" label=${title} value=${page} onChange=${(p) => go(id, p)} items=${tabs.map((p) => [p, pageTitle(p, settings, s)])} />`}
      <main class="page fade" key=${id + page + language()}><${View} s=${s} /></main>
    </div></div>`;
}
