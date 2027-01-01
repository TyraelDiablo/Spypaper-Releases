// Can, zırh, açlık ve XP göstergesi. Kullanıcının kendi oyunundan alınmış görseller varsa onlar, yoksa bizim çizimimiz.
import { html, useEffect, useState } from './vendor/preact.js';
import { call } from './api.js';
import { t } from './i18n.js';

// . boş, K kenar, R ana renk, H parlama, D koyu
const ART = {
  heart: ['..KK.KK..', '.KRRKRRK.', 'KRHRRRRRK', 'KRRRRRRDK', 'KRRRRRRDK', '.KRRRRDK.', '..KRRDK..', '...KDK...', '....K....'],
  food: ['......KK.', '.....KHHK', '....KHHK.', '..KKRRK..', '.KRRRRK..', 'KRRRRDK..', 'KRRRDK...', '.KDDK....', '..KK.....'],
  armor: ['KKKK.KKKK', 'KHHRKRRDK', 'KHRRRRRDK', 'KRRRRRRDK', '.KRRRRDK.', '.KRRRRDK.', '.KRRRRDK.', '.KRRDRDK.', '.KKK.KKK.'],
};
ART.gold = ART.heart;
const COLORS = {
  heart: { K: '#1d0303', R: '#d62a2a', H: '#ff9b9b', D: '#8f1414' }, gold: { K: '#251a00', R: '#e6b412', H: '#fff1a0', D: '#9a7400' },
  food: { K: '#2a1606', R: '#b8702f', H: '#f0e6d8', D: '#7a4518' }, armor: { K: '#1a1a1a', R: '#c8c8c8', H: '#ffffff', D: '#7d7d7d' },
};
/** Oyundaki dosya adları: [dolu, yarım, boş] */
const FILES = {
  heart: ['heart_full', 'heart_half', 'heart_container'], gold: ['heart_absorbing_full', 'heart_absorbing_half', null],
  food: ['food_full', 'food_half', 'food_empty'], armor: ['armor_full', 'armor_half', 'armor_empty'],
};

function draw(kind, state) {
  const c = Object.assign(document.createElement('canvas'), { width: 9, height: 9 });
  const g = c.getContext('2d');
  ART[kind].forEach((line, y) => [...line].forEach((p, x) => {
    if (p === '.') return;
    const off = p !== 'K' && (state === 2 || (state === 1 && (kind === 'food' ? x < 4 : x > 4)));
    g.fillStyle = off ? '#2a2a2a' : COLORS[kind][p];
    g.fillRect(x, y, 1, 1);
  }));
  return c.toDataURL();
}
const drawn = {};
const own = (kind, state) => (drawn[kind + state] ??= draw(kind, state));

let game = null;
function Row({ kind, value, flip, all = true }) {
  const pics = [...Array(10)].map((_, i) => {
    const left = Math.round(value) - i * 2;
    const state = left >= 2 ? 0 : left === 1 ? 1 : 2;
    if (state === 2 && !all) return null;
    const file = (n) => game?.[FILES[kind][n]];
    const top = file(state) ?? own(kind, state);
    // oyunun görsellerinde çerçeve ayrı dosyadadır
    return html`<i key=${i} style=${{ backgroundImage: [top, state < 2 && file(2)].filter(Boolean).map((u) => `url(${u})`).join(', ') }}></i>`;
  });
  return html`<div class="pips ${flip ? 'flip' : ''}">${pics}</div>`;
}

export function Hud({ s, d }) {
  const [, redraw] = useState(0);
  useEffect(() => {
    if (!game) call('server.icons', { server: s.id, hud: true, ids: Object.values(FILES).flat().filter(Boolean) }).then((r) => { game = r; redraw(1); }, () => {});
  }, []);
  const text = t('Can {hp}/20 · Açlık {food}/20 · Zırh {ar} · Seviye {lvl}', { hp: Math.round(d.health), food: d.food, ar: d.armor_points, lvl: d.level });
  // yaratıcı ve izleyicide oyunda can ve açlık görünmez
  return html`<div class="hud-row"><div class="hud" role="img" aria-label=${text}>
      <div class="pair ${[1, 3].includes(d.gamemode) ? 'faint' : ''}">${d.armor_points > 0 ? html`<${Row} kind="armor" value=${d.armor_points} />` : html`<span></span>`}
        ${d.absorption > 0 ? html`<${Row} kind="gold" value=${d.absorption} all=${false} />` : html`<span></span>`}
        <${Row} kind="heart" value=${d.health} /><${Row} kind="food" value=${d.food} flip /></div>
      <div class="xp"><i style=${{ width: `${d.progress * 100}%` }}></i>${d.level > 0 && html`<b>${d.level}</b>`}</div></div>
    <span class="muted">${text}</span></div>`;
}
