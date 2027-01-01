// Oyuncu kafası: skin'in yüzü ve şapka katmanı; skin yoksa baş harf.
import { html, useEffect, useState } from './vendor/preact.js';
import { call } from './api.js';

const known = new Map(); // uuid -> resim ya da null
const waiting = new Set();
const watchers = new Set();
let busy = false;

// Mojang'a aynı anda tek istek gider
async function work() {
  if (busy) return;
  busy = true;
  for (const job of waiting) {
    waiting.delete(job);
    const r = await call('server.skin', { ...job, fetch: true }).catch(() => null);
    if (r?.png) known.set(job.uuid, r.png);
    watchers.forEach((f) => f());
  }
  busy = false;
}

async function load(server, uuid, name) {
  if (known.has(uuid)) return;
  known.set(uuid, null);
  const r = await call('server.skin', { server, uuid, name }).catch(() => null);
  if (!r) return known.delete(uuid);
  known.set(uuid, r.png);
  watchers.forEach((f) => f());
  if (r.ask) {
    waiting.add({ server, uuid, name });
    work();
  }
}

/** Skin değişti: resim yeniden sorulur. */
export function forgetSkin(s, { uuid, name }) {
  known.delete(uuid);
  load(s.id, uuid, name);
}

export function Face({ s, uuid, name, size = 24, online }) {
  const [, redraw] = useState(0);
  useEffect(() => {
    const f = () => redraw((n) => n + 1);
    watchers.add(f);
    if (uuid) load(s.id, uuid, name);
    return () => watchers.delete(f);
  }, [uuid]);
  const skin = known.get(uuid);
  const hue = ([...name].reduce((n, c) => n + c.codePointAt(0), 0) * 37) % 360;
  const at = (x, y) => `-${(x * size) / 8}px -${(y * size) / 8}px / ${size * 8}px auto url(${skin})`;
  return html`<span class="face" style=${{ width: `${size}px`, height: `${size}px`, fontSize: `${size * 0.55}px`, background: skin ? `${at(40, 8)}, ${at(8, 8)}` : `hsl(${hue} 35% 27%)` }} aria-hidden="true">
    ${!skin && (name[0] ?? '?').toUpperCase()}${online !== undefined && html`<i class=${online ? 'on' : ''}></i>`}</span>`;
}
