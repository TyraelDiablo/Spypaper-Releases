// MOTD: yaş etiketi ("§e[13+]§r Sunucum") ve sunucu listesindeki görünümü.
import { html } from './vendor/preact.js';

export const AGES = ['3+', '7+', '12+', '13+', '16+', '18+'];
const AGE_COLOR = { '3+': 'a', '7+': 'a', '12+': 'e', '13+': 'e', '16+': '6', '18+': 'c' };
// dosyada § işareti \u00A7 kaçışıyla da yazılır
const TAG = /^(?:§|\\u00[aA]7)[0-9a-fk-or]\[(\d{1,2}\+)\](?:§|\\u00[aA]7)r ?/i;
const COLORS = {
  0: '#000000', 1: '#0000AA', 2: '#00AA00', 3: '#00AAAA', 4: '#AA0000', 5: '#AA00AA', 6: '#FFAA00', 7: '#AAAAAA', 8: '#555555', 9: '#5555FF',
  a: '#55FF55', b: '#55FFFF', c: '#FF5555', d: '#FF55FF', e: '#FFFF55', f: '#FFFFFF',
};

export function splitAge(raw) {
  const m = raw.match(TAG);
  return m && AGES.includes(m[1]) ? [m[1], raw.slice(m[0].length)] : ['', raw];
}
export function withAge(age, raw) {
  const rest = splitAge(raw)[1];
  return age ? `\\u00A7${AGE_COLOR[age]}[${age}]\\u00A7r ${rest}` : rest;
}

export function Motd({ text }) {
  const s = text.replace(/\\u([0-9a-f]{4})/gi, (_, h) => String.fromCharCode(parseInt(h, 16))).replace(/\\n/g, '\n');
  const out = [];
  let style = {};
  for (const part of s.split(/(§.)/su)) {
    if (!/^§.$/su.test(part)) {
      if (part) out.push(html`<span style=${{ ...style }}>${part}</span>`);
      continue;
    }
    const c = part[1].toLowerCase();
    if (COLORS[c]) style = { color: COLORS[c] };
    else if (c === 'r') style = {};
    else if (c === 'l') style = { ...style, fontWeight: 'bold' };
    else if (c === 'o') style = { ...style, fontStyle: 'italic' };
    else if (c === 'n' || c === 'm') {
      const line = c === 'n' ? 'underline' : 'line-through';
      style = { ...style, textDecoration: [...new Set([...(style.textDecoration ?? '').split(' ').filter(Boolean), line])].join(' ') };
    }
  }
  return html`<div class="motd">${out}</div>`;
}
