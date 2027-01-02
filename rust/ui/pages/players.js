// Oyuncular: liste, envanter, istatistik, evler ve oyuncuya uygulanan işlemler.
import { html, useEffect, useRef, useState } from '../vendor/preact.js';
import { call } from '../api.js';
import { duration, fold, t } from '../i18n.js';
import { useEvent } from '../state.js';
import { Button, Card, Empty, Icon, Select, Tabs } from '../widgets.js';
import { Frame, ask, error, info, open } from '../dialogs.js';
import { command } from '../actions.js';
import { Face } from '../faces.js';
import { skinForm } from '../skin.js';
import { Hud } from '../hud.js';
import { gameFiles } from '../gamefiles.js';
import { distance } from '../units.js';

const VIEWS = [['inventory', 'Envanter'], ['armor', 'Zırh'], ['ender', 'Ender Sandığı'], ['offhand', '2. El'], ['stats', 'İstatistikler'], ['homes', 'Evler']];
const MODES = ['Hayatta Kalma', 'Yaratıcı', 'Macera', 'İzleyici'];
const NOTHING = { inventory: '(Envanter boş)', ender: '(Ender sandığı boş)', offhand: '(2. el boş)' };
export const DIMENSIONS = { 'minecraft:overworld': 'Overworld', 'minecraft:the_nether': 'Nether', 'minecraft:the_end': 'End' };
const ACTIONS = [
  ['heal', 'Can Ver', 'primary'], ['feed', 'Tokluk Ver', 'warn'], ['starve', 'Acıktır'], ['give', 'Eşya Ver', 'purple'], ['kill', 'Öldür', 'danger'],
  ['spawn', "Spawn'a Işınla", 'info'], ['death', 'Son Ölüm Noktası', 'info'], ['random', 'Rastgele Işınla', 'info'], ['to', 'Oyuncuya Işınla', 'purple'],
];
const SLOTS = new Set(['Miğfer', 'Göğüslük', 'Pantolon', 'Bot', '2. El']);

/** Eşya ikonları: bir kez sorulur, bulunmayan boş kalır. */
export const icons = new Map();
export function useIcons(s, ids) {
  const [, redraw] = useState(0);
  const key = ids.join();
  useEffect(() => {
    const ask = [...new Set(ids)].filter((id) => !icons.has(id));
    if (!ask.length) return;
    call('server.icons', { server: s.id, ids: ask }).then((r) => {
      ask.forEach((id) => icons.set(id, r[id] ?? null));
      redraw((n) => n + 1);
    }, () => {});
  }, [key]);
}

export function GiveDialog({ s, done }) {
  const [q, setQ] = useState('');
  const [list, setList] = useState([]);
  const [pick, setPick] = useState('');
  const [amount, setAmount] = useState(1);
  useEffect(() => {
    let on = true;
    const wait = setTimeout(() => call('server.items', { server: s.id, q }).then((r) => {
      if (!on) return;
      setList(r);
      setPick((p) => (r.some(([id]) => id === p) ? p : r[0]?.[0] ?? ''));
    }, error), 150);
    return () => { on = false; clearTimeout(wait); };
  }, [q]);
  useIcons(s, list.map(([id]) => id));
  // oyun dosyaları yoksa liste boştur: kimlik elle yazılabilir
  const typed = q.trim().replace(/^minecraft:/, '').toLowerCase();
  const item = list.length ? pick : /^[a-z0-9_]+$/.test(typed) ? typed : '';
  const give = (id) => id && done({ item: id, amount: Math.max(1, Math.min(6400, +amount || 1)) });
  return html`<${Frame} title=${t('Eşya Ver')} onClose=${() => done(null)} footer=${html`<label class="row muted">${t('Miktar:')} <input type="number" min="1" max="6400" value=${amount} onInput=${(e) => setAmount(e.target.value)} /></label><span class="grow"></span>
      <${Button} onClick=${() => done(null)}>${t('İptal')}</${Button}><${Button} kind="primary" disabled=${!item} onClick=${() => give(item)}>${t('Ver')}</${Button}>`}>
    <input type="search" autofocus value=${q} onInput=${(e) => setQ(e.target.value)} onKeyDown=${(e) => e.key === 'Enter' && give(item)} placeholder=${t('Eşya ara (ad ya da ID)…')} aria-label=${t('Eşya ara (ad ya da ID)…')} />
    <div class="folders">${list.map(([id, name]) => html`<button type="button" key=${id} class=${id === pick ? 'on' : ''} onClick=${() => setPick(id)} onDblClick=${() => give(id)}>
      <span class="item-icon" style=${icons.get(id) && { backgroundImage: `url(${icons.get(id)})` }}></span>${name}<span class="muted">${id}</span></button>`)}</div>
  </${Frame}>`;
}

export function TargetDialog({ name, names, done }) {
  const [to, setTo] = useState(names[0] ?? '');
  return html`<${Frame} title=${t('Oyuncuya Işınla')} onClose=${() => done(null)} footer=${html`<${Button} onClick=${() => done(null)}>${t('İptal')}</${Button}>
      <${Button} kind="primary" type="submit" form="tp-form" disabled=${!to.trim()}>${t('Tamam')}</${Button}>`}>
    <form id="tp-form" class="field" onSubmit=${(e) => { e.preventDefault(); done(to.trim()); }}><label for="tp-to">${t('{name} kimin yanına ışınlansın?', { name })}</label>
      <input id="tp-to" autofocus list="tp-names" value=${to} onInput=${(e) => setTo(e.target.value)} spellcheck=${false} />
      <datalist id="tp-names">${names.map((n) => html`<option key=${n} value=${n} />`)}</datalist></form></${Frame}>`;
}

function itemProps(i) {
  const out = [];
  if (i.enchants.length) out.push(i.enchants.join(', '));
  if (i.stored.length) out.push(t('Kitapta: {list}', { list: i.stored.join(', ') }));
  if (i.trim) out.push(t('Kaplama: {trim}', { trim: i.trim }));
  if (i.damage) out.push(i.max ? t('Dayanıklılık {left}/{max}', { left: Math.max(0, i.max - i.damage), max: i.max }) : t('Hasar: {n}', { n: i.damage }));
  if (i.color) out.push(html`<span class="nowrap"><i class="swatch" style=${{ background: i.color }}></i>${i.color}</span>`);
  if (i.unbreakable) out.push(t('Kırılmaz'));
  return out.flatMap((x, n) => (n ? [' · ', x] : [x]));
}

export function Items({ s, rows, empty }) {
  useIcons(s, rows.filter(([, i]) => i).map(([, i]) => i.id));
  if (!rows.length) return html`<p class="muted none">${t(empty ?? '–')}</p>`;
  return html`<div class="table-box"><table class="table items"><thead><tr><th>${t('Slot')}</th><th>${t('Eşya')}</th><th>${t('Miktar')}</th><th>${t('Özellikler')}</th></tr></thead><tbody>
    ${rows.map(([slot, i], n) => html`<tr key=${n} title=${i ? `minecraft:${i.id}` : null}><td class="muted">${SLOTS.has(slot) ? t(slot) : slot}</td>
      <td>${i ? html`<span class="item"><span class="item-icon" style=${icons.get(i.id) && { backgroundImage: `url(${icons.get(i.id)})` }}></span><span class=${i.enchants.length || i.stored.length ? 'magic' : ''}>${i.custom ? `${i.custom}  (${i.name})` : i.name}</span></span>` : '–'}</td>
      <td>${i ? `${i.count}×` : '–'}</td><td>${i && itemProps(i)}</td></tr>`)}</tbody></table></div>`;
}

const day = (secs) => new Date(secs * 1000).toLocaleString(document.documentElement.lang, { dateStyle: 'short', timeStyle: 'short' });
function lastSeen(p) {
  if (p.online) return t('Şu an çevrimiçi');
  if (!p.stats.seen) return '–';
  const days = Math.floor((Date.now() / 1000 - p.stats.seen) / 86400);
  return days <= 0 ? t('{when} (bugün)', { when: day(p.stats.seen) }) : t('{when} ({n} gün önce)', { when: day(p.stats.seen), n: days });
}

function Stats({ s, p }) {
  const [h, setH] = useState(null);
  useEffect(() => {
    let on = true;
    setH(null);
    call('server.player_history', { server: s.id, uuid: p.uuid }).then((r) => on && setH(r), () => {});
    return () => { on = false; };
  }, [p.uuid]);
  const two = (n) => String(n).padStart(2, '0');
  const d = p.stats;
  const rows = d ? [['clock', t('Oynama Süresi'), duration(d.time)], ['skull', t('Ölüm'), d.deaths], ['swords', t('Öldürülen Mob'), d.mobs], ['sword', t('Öldürülen Oyuncu'), d.players],
    ['chevrons-up', t('Zıplama'), d.jumps], ['footprints', t('Yürünen Mesafe'), distance(d.walk)], ['clock', t('Son giriş'), lastSeen(p)]] : [];
  if (h?.count) {
    if (h.locale) rows.push(['', t('Oyun dili'), h.locale]);
    rows.push(['', t('Son 7 gün'), duration(h.week)], ['', t('Son 30 gün'), t('{d} · {n} oturum', { d: duration(h.month), n: h.count })]);
    if (h.hours.length) rows.push(['', t('En aktif saatler'), h.hours.map((x) => `${two(x)}:00–${two((x + 1) % 24)}:00`).join(', ')]);
    rows.push(...h.sessions.map(([date, a, b, secs]) => ['', date, `${a} – ${b ?? t('şu an çevrimiçi')}  (${duration(secs)})`]));
  }
  return html`<div class="table-box"><table class="table"><tbody>${!d && html`<tr><td></td><td>${t('İstatistik bulunamadı')}</td><td></td></tr>`}
    ${rows.map(([icon, name, value], i) => html`<tr key=${i}><td class="muted">${icon && html`<${Icon} name=${icon} />`}</td><td>${name}</td><td>${value}</td></tr>`)}</tbody></table></div>`;
}

function Homes({ s, p, up, setHomes }) {
  const empty = { name: '', dim: 'minecraft:overworld', x: '', y: '', z: '' };
  const [f, setF] = useState(empty);
  const args = { server: s.id, uuid: p.uuid };
  const put = (key) => (e) => setF((o) => ({ ...o, [key]: e?.target ? e.target.value : e }));
  const dims = [...new Set([...Object.keys(DIMENSIONS), f.dim])].map((d) => [d, DIMENSIONS[d] ? t(DIMENSIONS[d]) : d]);
  const num = (v) => (String(v).trim() === '' ? NaN : Number(String(v).replace(',', '.')));
  const add = async (e) => {
    e.preventDefault();
    try {
      setHomes(await call('server.home_add', { ...args, name: f.name, dim: f.dim, x: num(f.x), y: num(f.y), z: num(f.z) }));
      setF(empty);
    } catch (x) {
      error(x);
    }
  };
  const here = async () => {
    const at = p.data?.pos;
    if (!at) return info(t('Evler'), t('Oyuncunun konumu okunamadı.'));
    setF((o) => ({ ...o, dim: at.dim, x: at.x, y: at.y, z: at.z }));
  };
  const remove = async (h) => (await ask(t('Onay'), t("'{name}' evi silinsin mi?", { name: h.name }), { danger: true }))
    && call('server.home_remove', { ...args, name: h.name }).then(setHomes, error);
  return html`${p.homes.length ? html`<div class="table-box"><table class="table"><thead><tr><th>${t('Ev')}</th><th>${t('Boyut')}</th><th>X</th><th>Y</th><th>Z</th><th></th></tr></thead><tbody>
      ${p.homes.map((h) => html`<tr key=${h.name}><td>${h.name}</td><td>${DIMENSIONS[h.dim] ? t(DIMENSIONS[h.dim]) : h.dim}</td><td>${h.x}</td><td>${h.y}</td><td>${h.z}</td>
        <td><div class="row end full-only"><${Button} kind="info" disabled=${!up} onClick=${() => command(s, 'server.player_act', { uuid: p.uuid, action: 'home', name: h.name })}>${t('Işınla')}</${Button}>
          <${Button} kind="danger" onClick=${() => remove(h)}>${t('Sil')}</${Button}></div></td></tr>`)}</tbody></table></div>` : html`<p class="muted none">${t('Henüz ev yok')}</p>`}
    <form class="full-only row wrap home-form" onSubmit=${add}><input class="grow" value=${f.name} maxlength="32" placeholder=${t('Ev adı')} aria-label=${t('Ev adı')} onInput=${put('name')} />
      <${Select} value=${f.dim} options=${dims} onChange=${put('dim')} aria-label=${t('Boyut')} />
      ${['x', 'y', 'z'].map((k) => html`<input key=${k} class="xyz" inputmode="decimal" value=${f[k]} placeholder=${k.toUpperCase()} aria-label=${k.toUpperCase()} onInput=${put(k)} />`)}
      <${Button} title=${t('Oyuncunun son kaydedilen konumunu kutulara yazar')} onClick=${here}>${t('Şu Anki Konum')}</${Button}><${Button} kind="primary" type="submit">${t('Ev Ekle')}</${Button}></form>
    <p class="muted">${t('{n}/{max} ev', { n: p.homes.length, max: p.max_homes })}</p>`;
}

export function PlayersPage({ s }) {
  const [list, setList] = useState(null);
  const [q, setQ] = useState('');
  const [pick, setPick] = useState(null);
  const [p, setP] = useState(null);
  const [view, setView] = useState('inventory');
  const [busy, setBusy] = useState(false);
  const up = s.state === 'running';
  const latest = useRef(null);
  latest.current = pick;

  const load = async (fresh) => {
    setBusy(!!fresh);
    try {
      const r = await call('server.players', { server: s.id, fresh });
      setList(r);
      if (!r.some((x) => x.uuid === latest.current)) setPick(r[0]?.uuid ?? null);
      else if (fresh) loadPlayer(latest.current);
    } catch (e) {
      error(e);
    }
    setBusy(false);
  };
  const loadPlayer = (uuid) => call('server.player', { server: s.id, uuid }).then((r) => latest.current === uuid && setP(r), error);
  useEffect(() => { load(); }, [s.id]);
  useEffect(() => {
    setP((o) => (o?.uuid === pick ? o : null));
    if (pick) loadPlayer(pick);
  }, [pick]);
  // giriş ve çıkışlarda liste yenilenir
  const names = useRef('');
  useEvent('log', async (e) => {
    if (e.s !== s.id) return;
    const now = (await call('server.online', { server: s.id }).catch(() => [])).join();
    if (now === names.current) return;
    names.current = now;
    load();
  }, [s.id]);
  useEvent('state', (e) => e.s === s.id && load(), [s.id]);

  const act = async (action) => {
    const more = {};
    if (action === 'kill' && !(await ask(t('Öldür'), t('{name} öldürülsün mü?', { name: p.name }), { danger: true }))) return;
    if (action === 'give') Object.assign(more, await open((done) => html`<${GiveDialog} s=${s} done=${done} />`));
    if (action === 'give' && !more.item) return;
    if (action === 'to') {
      const others = list.filter((x) => x.uuid !== p.uuid && /^[\w.*~-]+$/.test(x.name)).sort((a, b) => b.online - a.online).map((x) => x.name);
      more.target = await open((done) => html`<${TargetDialog} name=${p.name} names=${others} done=${done} />`);
      if (!more.target) return;
    }
    await command(s, 'server.player_act', { uuid: p.uuid, action, ...more });
  };
  const resetPassword = async () => {
    if (!(await ask(t('Şifresini Sıfırla'), t('{name} oyuncusunun şifresi silinsin mi? Bir sonraki girişte /register ile yeni şifre koyar.', { name: p.name })))) return;
    if (await command(s, 'server.reset_password', { name: p.name })) info(t('Şifresini Sıfırla'), t('{name} oyuncusunun şifresi sıfırlandı.', { name: p.name }));
  };
  const remove = async () => {
    const text = t('{name} oyuncu listesinden silinsin mi? Envanteri, konumu, istatistikleri ve başarımları silinir; tekrar girerse sıfırdan başlar. Dosyalar sunucu klasöründeki spypaper_deleted_players klasörüne taşınır, istersen geri koyabilirsin.', { name: p.name });
    if (!(await ask(t('Listeden Sil'), text, { danger: true }))) return;
    try {
      const n = await call('server.player_delete', { server: s.id, uuid: p.uuid });
      await load();
      info(t('Listeden Sil'), t('{name} listeden silindi ({n} dosya taşındı).', { name: p.name, n }));
    } catch (e) {
      error(e);
    }
  };

  if (!list) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;
  const shown = list.filter((x) => fold(x.name).includes(fold(q.trim())));
  const d = p?.data;
  const account = { premium: ['accent', t('Lisanslı'), t('Mojang/Microsoft hesabıyla giriş yapıyor (resmi başlatıcı ya da lisanslı hesap kullanan bir başlatıcı).')],
    offline: ['warn', t('Lisanssız'), t('Lisanssız hesap (TLauncher, SKLauncher gibi) ya da sunucu çevrimdışı modda. online-mode=false olan sunucularda lisanslı oyuncular da böyle görünür.')] }[list.find((x) => x.uuid === p?.uuid)?.account];
  return html`<div class="players">
    <${Card} class="player-list" title=${t('Oyuncular')} actions=${html`<${Button} disabled=${busy} onClick=${() => load(true)}>${busy ? t('Bekleniyor…') : t('Yenile')}</${Button}>`}>
      <input type="search" value=${q} onInput=${(e) => setQ(e.target.value)} placeholder=${t('Ara…')} aria-label=${t('Ara…')} />
      <ul>${shown.map((x) => html`<li key=${x.uuid}><button type="button" aria-pressed=${x.uuid === pick} class=${x.online ? '' : 'muted'} onClick=${() => setPick(x.uuid)}>
        <${Face} s=${s} ...${x} size=${24} /><span class="grow">${x.name}</span>${x.bedrock && html`<small class="muted" title=${t('Bedrock oyuncusu (Geyser/Floodgate ile bağlanıyor)')}>Bedrock</small>`}</button></li>`)}</ul>
      <p class="muted">${t('{n} oyuncu · {on} çevrimiçi', { n: list.length, on: list.filter((x) => x.online).length })}</p></${Card}>
    <div class="stack">${!p ? html`<${Card}><p class="muted none">${list.length ? t('Oyuncu seçin') : t('Henüz kimse girmemiş.')}</p></${Card}>` : html`
      <${Card}><div class="row"><${Face} key=${p.uuid} s=${s} uuid=${p.uuid} name=${p.name} size=${48} /><div class="grow"><h2>${p.name}</h2>
          <p class="muted facts"><b class=${p.online ? 'accent' : ''}>${p.online ? '● ' + t('Çevrimiçi') : '○ ' + t('Çevrimdışı')}</b>${MODES[d?.gamemode] && html` · <b class="info">${t(MODES[d.gamemode])}</b>`}
            ${account && html` · <b class=${account[0]} title=${account[2]}>${account[1]}</b>`} · <span class="mono">${p.uuid}</span></p></div></div>
        ${d && html`<${Hud} s=${s} d=${d} />`}</${Card}>
      <${Card} class="full-only" title=${t('İşlemler')} sub=${t('Sunucu açıkken seçili oyuncuya uygulanır')}><div class="row wrap">
        ${ACTIONS.map(([key, text, kind]) => html`<${Button} key=${key} kind=${kind} disabled=${!up} onClick=${() => act(key)}>${t(text)}</${Button}>`)}
        <${Button} onClick=${() => skinForm(s, p)}>${t('Skin Değiştir')}</${Button}>
        <${Button} disabled=${!up} onClick=${resetPassword}>${t('Şifresini Sıfırla')}</${Button}>
        <${Button} kind="danger" disabled=${p.online} onClick=${remove}>${t('Listeden Sil')}</${Button}></div></${Card}>
      <${Card}><div class="scroll-x"><${Tabs} value=${view} onChange=${setView} items=${VIEWS.map(([k, n]) => [k, t(n)])} /></div>
        ${view === 'homes' ? html`<${Homes} key=${p.uuid} s=${s} p=${p} up=${up} setHomes=${(homes) => setP((o) => ({ ...o, homes }))} />`
          : view === 'stats' ? html`<${Stats} s=${s} p=${p} />`
            : d ? html`<${Items} s=${s} rows=${d[view]} empty=${NOTHING[view]} />` : html`<p class="muted none">${t('Veri dosyası okunamadı')}</p>`}
        ${p.lang.status !== 'ok' && !['homes', 'stats'].includes(view) && html`<div class="row wrap"><p class="muted grow">${t('Eşya adları ve ikonlar için oyun dosyaları eksik.')}</p><${Button} onClick=${() => gameFiles(s.id)}>${t('Oyun Dosyalarını Al')}</${Button}></div>`}</${Card}>`}
</div>
  </div>`;
}
