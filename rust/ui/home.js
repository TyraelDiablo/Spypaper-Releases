// Ana ekran: sunucular ve panel tasarımları.
import { html, useState } from './vendor/preact.js';
import { desktop, call, native } from './api.js';
import { ago, greeting, t } from './i18n.js';
import { S, go, running, setSetting, update, useS } from './state.js';
import { Button, IconButton, MenuButton, StateBadge, Tabs } from './widgets.js';
import { PRESETS, tokens } from './theme.js';
import { ask, error } from './dialogs.js';
import { serverForm } from './serverform.js';
import { newServerForm } from './newserver.js';
import { openServer, startServer, unlocked } from './actions.js';
import { applyTemplate, cloneServer, exportTemplate } from './copies.js';
import { softwareForm } from './software.js';

export async function addServer() {
  const s = await serverForm();
  if (s && (await ask(t('Sunucu Ekle'), t("'{name}' eklendi. Şimdi açılsın mı?", { name: s.name })))) openServer(s);
}

export async function newServer() {
  const s = await newServerForm();
  if (s && (await ask(t('Yeni Sunucu Oluştur'), t("'{name}' oluşturuldu. Şimdi açılsın mı?", { name: s.name })))) openServer(s);
}

async function removeServer(s) {
  if (!(await ask(t('Onay'), t("'{name}' listeden kaldırılsın mı?\nSunucu dosyaları silinmez.", { name: s.name })))) return;
  await unlocked(s, () => call('server.remove', { server: s.id })).catch(error);
}

async function clone(s) {
  const n = await cloneServer(s);
  if (n && (await ask(t('Kopyasını Oluştur'), t("'{name}' oluşturuldu. Şimdi açılsın mı?", { name: n.name })))) openServer(n);
}

function ServerCard({ s, i }) {
  const on = running(s);
  const quick = () => unlocked(s, () => (on ? call('server.stop', { server: s.id }) : startServer(s))).catch(error);
  const guarded = (fn) => () => unlocked(s, async () => {
    await call('server.open', { server: s.id }); // PIN önce sorulsun
    await fn(s);
  }).catch(error);
  const menu = [
    { text: t('Aç'), onClick: () => openServer(s), disabled: !s.exists },
    { text: t('Düzenle…'), onClick: () => unlocked(s, () => serverForm(s), t('Ayarları değiştirmek için PIN gerekli.')).catch(error) },
    desktop && { text: t('Klasörü Aç'), onClick: () => native('open_folder', { path: s.path }).catch(error), disabled: !s.exists },
    { text: t('Kopyasını Oluştur…'), onClick: guarded(clone), disabled: !s.exists },
    { text: t('Yazılımı Değiştir / Güncelle…'), onClick: guarded(softwareForm), disabled: !s.exists || on },
    null,
    { text: t('Şablon Olarak Dışa Aktar…'), onClick: guarded(exportTemplate), disabled: !s.exists || s.bedrock || s.proxy },
    { text: t('Şablon Uygula…'), onClick: guarded(applyTemplate), disabled: !s.exists || s.bedrock || s.proxy || on },
    null,
    { text: t('Listeden Kaldır'), onClick: () => removeServer(s), disabled: on },
  ].filter((x) => x !== false);
  return html`<article class="server-card" style=${{ '--i': i }} onDblClick=${() => s.exists && openServer(s)}>
    <div class="server-top"><div class="server-icon">${s.icon ? html`<img src=${s.icon} alt="" />` : (s.name[0] ?? '?').toUpperCase()}</div>
      <div class="grow"><h3 title=${s.name}>${s.name}</h3><p class="muted path" title=${s.path}><bdi>${s.path}</bdi></p></div>
      <${MenuButton} kind="flat" class="dots full-only" items=${menu} title=${t('Diğer işlemler')} aria-label=${t('Diğer işlemler')}>•••</${MenuButton}></div>
    <div class="row wrap"><${StateBadge} state=${s.state} quiet />
      ${(s.software || s.version) && html`<span class="badge info">${[s.software, s.version].filter(Boolean).join(' ')}</span>`}
      ${s.pin && html`<span class="badge muted-c">PIN</span>`}
      ${!s.exists && html`<span class="badge danger">${t('Klasör yok')}</span>`}</div>
    <footer class="row"><span class="muted grow">${t('Son açılış: {when}', { when: ago(s.last_opened) })}</span>
      <${IconButton} kind="ghost" class="control-only" icon=${on ? 'square' : 'play'} label=${on ? t('Durdur') : t('Başlat')} disabled=${!s.exists || s.state === 'stopping'} onClick=${quick} />
      <${Button} kind="primary" disabled=${!s.exists} onClick=${() => openServer(s)}>${t('Aç')}</${Button}></footer>
  </article>`;
}

function ThemeCard({ id, i }) {
  const [name, desc] = PRESETS[id];
  const c = tokens(id);
  const active = useS().settings.theme === id;
  const vars = Object.fromEntries(Object.entries(c).map(([k, v]) => ['--' + k.replaceAll('_', '-'), v]));
  return html`<article class="theme-card ${active ? 'active' : ''}" style=${{ '--i': i }}>
    <div class="theme-view" style=${vars} aria-hidden="true"><i class="side"><b></b><b></b><b></b><b></b></i><i class="tiles"><b></b><b></b><b></b></i><i class="wide"><b></b><b></b></i></div>
    <div class="row"><div class="grow"><h3>${t(name)}</h3><p class="muted">${t(desc)}</p></div>
      <${Button} kind=${active ? 'ghost' : 'primary'} disabled=${active} onClick=${() => setSetting('theme', id).catch(error)}>${active ? t('Etkin') : t('Uygula')}</${Button}></div>
  </article>`;
}

export function Home() {
  const { servers } = useS();
  const [tab, setTab] = useState('servers');
  const list = [...servers].sort((a, b) => (b.last_opened || '').localeCompare(a.last_opened || ''));
  return html`<div class="screen">
    <header class="topbar"><${IconButton} icon="menu" size=${20} label=${t('Menü ve ayarlar (Ctrl+,)')} onClick=${() => update({ drawer: true })} />
      <img src="logo.svg" width="28" height="28" alt="" /><h1 class="grow">Spypaper</h1>
      <${Button} class="wide-only full-only" title=${t('Var olan bir sunucu klasörünü ekle')} onClick=${addServer}>${t('Var Olanı Ekle')}</${Button}>
      <${Button} kind="primary" class="full-only" title=${t('Sunucu yazılımını indirip sıfırdan bir sunucu kur')} onClick=${newServer}>${t('Yeni Sunucu Oluştur')}</${Button}></header>
    <main class="home">
      <h2 class="hello">${greeting()}</h2>
      <p class="muted">${list.length ? t('{n} kayıtlı sunucu · {on} çalışıyor', { n: list.length, on: list.filter(running).length })
        : t('Henüz kayıtlı sunucu yok. Yeni bir sunucu oluştur ya da var olan bir sunucu klasörünü ekle.')}</p>
      <${Tabs} value=${tab} onChange=${setTab} items=${[['servers', t('Sunucular')], ['themes', t('Panel Tasarımları')]]} />
      <div class="cards fade" key=${tab}>${tab === 'servers'
        ? html`${list.map((s, i) => html`<${ServerCard} key=${s.id} s=${s} i=${i} />`)}
          <button type="button" class="add-card full-only" style=${{ '--i': list.length }} onClick=${addServer}><b>+</b><h3>${t('Sunucu Ekle')}</h3>
            <span class="muted">${t('Var olan bir sunucu klasörünü ekle')}</span></button>`
        : Object.keys(PRESETS).map((id, i) => html`<${ThemeCard} key=${id} id=${id} i=${i} />`)}</div>
      <p class="muted tip">${t('İpucu: Dil, yazı boyutu ve erişilebilirlik ayarları için sol üstteki ☰ menüsünü kullan.')}</p>
    </main></div>`;
}
