// Bedrock oyuncuları: veriler dünyanın veritabanından okunur; izin listesi ve yetkiler buradan yönetilir.
import { html, useEffect, useRef, useState } from '../vendor/preact.js';
import { call } from '../api.js';
import { fold, t } from '../i18n.js';
import { useEvent } from '../state.js';
import { Button, Card, Empty, Select, Tabs } from '../widgets.js';
import { ask, choose, error, info, open, prompt } from '../dialogs.js';
import { command } from '../actions.js';
import { Face } from '../faces.js';
import { Hud } from '../hud.js';
import { DIMENSIONS, GiveDialog, Items, TargetDialog } from './players.js';

const VIEWS = [['inventory', 'Envanter'], ['armor', 'Zırh'], ['ender', 'Ender Sandığı'], ['offhand', '2. El']];
const NOTHING = { inventory: '(Envanter boş)', ender: '(Ender sandığı boş)', offhand: '(2. el boş)' };
const MODES = ['Hayatta Kalma', 'Yaratıcı', 'Macera', 'İzleyici'];
const PICK_MODE = [['survival', 'Hayatta Kalma'], ['creative', 'Yaratıcı'], ['adventure', 'Macera'], ['spectator', 'İzleyici'], ['default', 'Varsayılan']];
const ACTIONS = [
  ['heal', 'Can Ver', 'primary'], ['feed', 'Tokluk Ver', 'warn'], ['starve', 'Acıktır'], ['give', 'Eşya Ver', 'purple'], ['kill', 'Öldür', 'danger'],
  ['random', 'Rastgele Işınla', 'info'], ['to', 'Oyuncuya Işınla', 'purple'], ['mode', 'Oyun Modu…'],
];
const LEVELS = [
  ['visitor', 'Ziyaretçi', 'Dünyayı gezer ama blok koyamaz, kıramaz, kapı/sandık kullanamaz, saldıramaz.'],
  ['member', 'Üye', 'Blok koyar, kırar, kapı ve sandık kullanır, oyunculara ve yaratıklara saldırır.'],
  ['operator', 'Operatör', 'Üyenin yaptığı her şey ve ek olarak komut kullanır, ışınlanır, başkalarının yetkisini değiştirir.'],
  ['custom', 'Özel', 'Aşağıda seçtiğin yetenekler: ne yapabileceğini tek tek belirlersin.'],
];
const ABILITIES = {
  build: 'Blok koyabilir', mine: 'Blok kırabilir', doorsandswitches: 'Kapı ve şalter kullanabilir', opencontainers: 'Sandık ve kutu açabilir',
  attackplayers: 'Oyunculara saldırabilir', attackmobs: 'Yaratıklara saldırabilir', op: 'Operatör komutlarını kullanabilir', teleport: 'Işınlanabilir',
};

function Permission({ s, x, p, reload }) {
  const [level, setLevel] = useState(p.level);
  const [can, setCan] = useState(Object.fromEntries(p.abilities.map(([k, on]) => [k, on])));
  const custom = level === 'custom';
  const apply = async () => {
    const r = await command(s, 'server.bedrock_permission', { key: x.key, level, abilities: can });
    if (!r) return;
    if (r.waiting) await info(t('Yetki'), t('Oyuncu henüz girmediği için Özel yetki bekletiliyor; ilk girişinden sonra sunucu yeniden başlarken uygulanır.'));
    reload();
  };
  return html`<div class="stack"><div class="row wrap"><label for="be-level">${t('Yetki')}</label><${Select} id="be-level" value=${level} disabled=${!x.xuid} options=${LEVELS.map(([k, n]) => [k, t(n)])} onChange=${setLevel} />
      <${Button} disabled=${!x.xuid || (custom && s.state !== 'stopped')} onClick=${apply}>${t('Yetkiyi Uygula')}</${Button}></div>
    <p class="muted">${!x.xuid ? t('Oyuncunun Xbox kimliği bilinmiyor. Sunucuya bir kez girince yetki verilebilir.') : t(LEVELS.find(([k]) => k === level)[2])}</p>
    ${custom && s.state !== 'stopped' && html`<p class="tint warn">${t('Özel yetki dünyaya yazılır; bunun için önce sunucuyu durdur.')}</p>`}
    ${custom && html`<div class="checks boxes">${p.abilities.map(([k]) => html`<label key=${k}><input type="checkbox" checked=${can[k]} onChange=${(e) => setCan({ ...can, [k]: e.target.checked })} /> ${t(ABILITIES[k])}</label>`)}</div>`}</div>`;
}

export function BedrockPlayersPage({ s }) {
  const [list, setList] = useState(null);
  const [q, setQ] = useState('');
  const [pick, setPick] = useState(null);
  const [p, setP] = useState(null);
  const [view, setView] = useState('inventory');
  const [busy, setBusy] = useState(false);
  const latest = useRef(null);
  latest.current = pick;
  const up = s.state === 'running';
  const loadPlayer = (key) => call('server.bedrock_player', { server: s.id, key }).then((r) => latest.current === key && setP(r), error);
  const load = async (fresh) => {
    setBusy(!!fresh);
    try {
      const r = await call('server.bedrock_players', { server: s.id, fresh });
      setList(r);
      if (!r.some((x) => x.key === latest.current)) setPick(r[0]?.key ?? null);
      else loadPlayer(latest.current);
    } catch (e) {
      setList((o) => o ?? []);
      error(e);
    }
    setBusy(false);
  };
  useEffect(() => { load(); }, [s.id]);
  useEffect(() => {
    setP((o) => (o?.key === pick ? o : null));
    if (pick) loadPlayer(pick);
  }, [pick]);
  const names = useRef('');
  useEvent('log', async (e) => {
    if (e.s !== s.id) return;
    const now = (await call('server.online', { server: s.id }).catch(() => [])).join();
    if (now === names.current) return;
    names.current = now;
    load();
  }, [s.id]);
  useEvent('state', (e) => e.s === s.id && load(), [s.id]);
  if (!list) return html`<${Empty} icon="clock" title=${t('Oyuncu verileri okunuyor…')} />`;

  const x = list.find((i) => i.key === pick);
  const act = async (action) => {
    const more = {};
    if (action === 'kill' && !(await ask(t('Öldür'), t('{name} öldürülsün mü?', { name: x.name }), { danger: true }))) return;
    if (action === 'give') Object.assign(more, await open((done) => html`<${GiveDialog} s=${s} done=${done} />`));
    if (action === 'give' && !more.item) return;
    if (action === 'to') {
      const others = list.filter((i) => i.online && i.key !== pick).map((i) => i.name);
      if (!others.length) return info(t('Oyuncuya Işınla'), t('Işınlanacak çevrimiçi başka oyuncu yok.'));
      more.target = await open((done) => html`<${TargetDialog} name=${x.name} names=${others} done=${done} />`);
      if (!more.target) return;
    }
    if (action === 'mode') {
      const n = await choose('question', t('Oyun Modu…'), t('{name} için oyun modu:', { name: x.name }), PICK_MODE.map(([, text]) => [t(text), 'ghost']));
      if (!PICK_MODE[n]) return;
      more.mode = PICK_MODE[n][0];
    }
    command(s, 'server.bedrock_act', { key: pick, action, ...more });
  };
  const later = () => (up ? setTimeout(load, 800) : load()); // açık sunucu listeyi komuttan sonra yazar
  const allow = async (args) => (await command(s, 'server.bedrock_allow', args)) && later();
  const add = async () => {
    const name = (await prompt(t('İzin listesine ekle'), t('Oyuncunun Xbox oyuncu etiketi (gamertag):')))?.trim();
    if (name) allow({ name, on: true });
  };
  const d = p?.key === pick ? p.data : null;
  const shown = list.filter((i) => fold(i.name).includes(fold(q.trim())));
  return html`<div class="players">
    <${Card} class="player-list" title=${t('Oyuncular')} actions=${html`<${Button} disabled=${busy} onClick=${() => load(true)}>${busy ? t('Bekleniyor…') : t('Yenile')}</${Button}>`}>
      <input type="search" value=${q} onInput=${(e) => setQ(e.target.value)} placeholder=${t('Ara…')} aria-label=${t('Ara…')} />
      <ul>${shown.map((i) => html`<li key=${i.key}><button type="button" aria-pressed=${i.key === pick} class=${i.online ? '' : 'muted'} onClick=${() => setPick(i.key)}>
        <${Face} s=${s} uuid="" name=${i.name} online=${i.online} size=${24} /><span class="grow">${i.name}</span></button></li>`)}</ul>
      <p class="muted">${t('{n} oyuncu · {on} çevrimiçi', { n: list.length, on: list.filter((i) => i.online).length })}</p>
      <${Button} kind="primary" onClick=${add}>${t('Oyuncu Ekle (izin listesi)…')}</${Button}></${Card}>
    <div class="stack">${!x || !p ? html`<${Card}><p class="muted none">${list.length ? t('Oyuncu seçin') : t('Henüz oyuncu yok. Bir oyuncu sunucuya girip çıkınca burada görünür.')}</p></${Card}>` : html`
      <${Card}><div class="row"><${Face} key=${x.key} s=${s} uuid="" name=${x.name} size=${48} /><div class="grow"><h2>${x.name}</h2>
          <p class="muted facts"><b class=${x.online ? 'accent' : ''}>${x.online ? '● ' + t('Çevrimiçi') : '○ ' + t('Çevrimdışı')}</b>${MODES[d?.gamemode] && html` · <b class="info">${t(MODES[d.gamemode])}</b>`}
            ${' · '}${t(LEVELS.find(([k]) => k === p.level)[1])} · ${x.allowed ? t('İzin listesinde') : t('İzin listesinde değil')}${x.xuid && html` · <span class="mono">xuid ${x.xuid}</span>`}</p></div></div>
        ${d ? html`<${Hud} s=${s} d=${d} />${d.pos && html`<p class="muted">${t('Konum: {pos} ({dim})', { pos: [d.pos.x, d.pos.y, d.pos.z].map(Math.round).join(', '), dim: t(DIMENSIONS[d.pos.dim]) })}</p>`}` : html`<p class="muted">${t('Bu oyuncu sunucuya henüz girmemiş.')}</p>`}</${Card}>
      <${Card} title=${t('İşlemler')} sub=${t('Sunucu açıkken seçili oyuncuya uygulanır')}><div class="row wrap">
          ${ACTIONS.map(([key, text, kind]) => html`<${Button} key=${key} kind=${kind} disabled=${!up || !x.online} onClick=${() => act(key)}>${t(text)}</${Button}>`)}</div>
        <${Permission} key=${x.key + p.level + JSON.stringify(p.abilities)} s=${s} x=${x} p=${p} reload=${load} />
        <div><${Button} onClick=${() => allow({ key: x.key, on: !x.allowed })}>${x.allowed ? t('İzin listesinden çıkar') : t('İzin listesine ekle')}</${Button}></div></${Card}>
      ${d && html`<${Card}><div class="scroll-x"><${Tabs} value=${view} onChange=${setView} items=${VIEWS.map(([k, n]) => [k, t(n)])} /></div><${Items} s=${s} rows=${d[view]} empty=${NOTHING[view]} /></${Card}>`}`}</div></div>`;
}
