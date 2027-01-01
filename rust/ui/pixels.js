// Doku tasarımının çizim işleri: 2B ızgara, blok yüzleri ve vokseller. Renk: '#rrggbb' ya da null (boş).
import { TEMPLATES } from './templates.js';

export const N = 16;
export const FACES = ['up', 'down', 'north', 'south', 'east', 'west'];
const NORMALS = { up: [0, 1, 0], down: [0, -1, 0], north: [0, 0, -1], south: [0, 0, 1], east: [1, 0, 0], west: [-1, 0, 0] };
const SHADE = { up: 1, down: 0.55, north: 0.8, south: 0.8, east: 0.68, west: 0.68 };

export const blank = (w = N, h = N) => ({ w, h, px: Array(w * h).fill(null) });
const hex = (r, g, b) => '#' + [r, g, b].map((v) => Math.round(v).toString(16).padStart(2, '0')).join('');
const rgb = (c) => [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16));

/** Açar (f > 1) ya da koyulaştırır. */
function tone(c, f) {
  return hex(...rgb(c).map((v) => (f >= 1 ? v + (255 - v) * (f - 1) : v * f)));
}

export function toCanvas(g) {
  const c = Object.assign(document.createElement('canvas'), { width: g.w, height: g.h });
  const x = c.getContext('2d');
  const d = x.createImageData(g.w, g.h);
  g.px.forEach((p, i) => p && d.data.set([...rgb(p), 255], i * 4));
  x.putImageData(d, 0, 0);
  return c;
}
export const toBase64 = (canvas) => canvas.toDataURL('image/png').split(',')[1];

/** Resmi ızgaraya alır. `part`: [x, y, en, boy] kaynak bölgesi. Yarıdan saydam pikseller boş sayılır. */
export function fromImage(img, w = N, h = N, part = [0, 0, img.width, img.height]) {
  const c = Object.assign(document.createElement('canvas'), { width: w, height: h });
  const x = c.getContext('2d', { willReadFrequently: true });
  x.imageSmoothingEnabled = false;
  x.drawImage(img, ...part, 0, 0, w, h);
  const d = x.getImageData(0, 0, w, h).data;
  return { w, h, px: Array.from({ length: w * h }, (_, i) => (d[i * 4 + 3] < 128 ? null : hex(d[i * 4], d[i * 4 + 1], d[i * 4 + 2]))) };
}
export const loadImage = (url) => new Promise((ok, no) => {
  const img = new Image();
  img.onload = () => ok(img);
  img.onerror = () => no(new Error('image'));
  img.src = url;
});

/** Hazır şablon, seçilen renklerle. */
export function template(key, first, second) {
  const [, , art, [p0, s0]] = TEMPLATES[key];
  const [p, s] = [first ?? p0, second ?? s0];
  const colors = { o: '#1d1d22', a: p, l: tone(p, 1.35), d: tone(p, 0.7), b: s, c: tone(s, 0.7), w: '#ffffff' };
  return { w: N, h: N, px: [...art.trim().replaceAll('\n', '')].map((ch) => colors[ch] ?? null) };
}
/** Şablonun 3B taslağında piksel başına kalınlık. */
export function depths(key) {
  const [, , art, , deep] = TEMPLATES[key];
  return [...art.trim().replaceAll('\n', '')].map((ch) => deep[ch] ?? 1);
}

/** Düz resimden voksel model: her piksel ortaya göre iki yana `depth` kadar uzar. */
export function extrude(g, depth = 2) {
  const vox = {};
  g.px.forEach((c, i) => {
    if (!c) return;
    const d = Array.isArray(depth) ? depth[i] : depth;
    const z0 = Math.floor((N - d) / 2);
    for (let z = z0; z < z0 + d; z += 1) vox[`${i % N},${N - 1 - Math.floor(i / N)},${z}`] = c;
  });
  return vox;
}
/** Modelin önden görünüşü (envanter resmi). */
export function frontOf(vox) {
  const g = blank();
  const near = Array(N * N).fill(-1);
  for (const [k, c] of Object.entries(vox)) {
    const [x, y, z] = k.split(',').map(Number);
    const i = (N - 1 - y) * N + x;
    if (z > near[i]) [near[i], g.px[i]] = [z, c];
  }
  return g;
}
export const layer = (vox, y) => ({ w: N, h: N, px: Array.from({ length: N * N }, (_, i) => vox[`${i % N},${y},${Math.floor(i / N)}`] ?? null) });

export const sameFaces = (g) => Object.fromEntries(FACES.map((f) => [f, { ...g, px: [...g.px] }]));
/** Altı yüz yan yana. */
export function strip(faces) {
  const c = Object.assign(document.createElement('canvas'), { width: N * 6, height: N });
  FACES.forEach((f, i) => c.getContext('2d').drawImage(toCanvas(faces[f]), i * N, 0));
  return c;
}
export const fromStrip = (img) => Object.fromEntries(FACES.map((f, i) => [f, fromImage(img, N, N, [i * N, 0, N, N])]));

export function flood(g, start, color) {
  const from = g.px[start];
  if (from === color) return;
  const todo = [start];
  while (todo.length) {
    const i = todo.pop();
    if (g.px[i] !== from) continue;
    g.px[i] = color;
    const x = i % g.w;
    if (x > 0) todo.push(i - 1);
    if (x < g.w - 1) todo.push(i + 1);
    if (i >= g.w) todo.push(i - g.w);
    if (i < g.w * (g.h - 1)) todo.push(i + g.w);
  }
}

// ------------------------------------------------------------------ 3B
/** Yüz dokusunun (u, v) pikselinin köşeleri; yönler Minecraft'ın küpüyle aynı. */
function texel(f, u, v) {
  const [a, b] = [N - v - 1, N - v];
  return {
    north: [[N - u, b, 0], [N - u - 1, b, 0], [N - u - 1, a, 0], [N - u, a, 0]],
    south: [[u, b, N], [u + 1, b, N], [u + 1, a, N], [u, a, N]],
    east: [[N, b, N - u], [N, b, N - u - 1], [N, a, N - u - 1], [N, a, N - u]],
    west: [[0, b, u], [0, b, u + 1], [0, a, u + 1], [0, a, u]],
    up: [[u, N, v], [u + 1, N, v], [u + 1, N, v + 1], [u, N, v + 1]],
    down: [[u, 0, N - v], [u + 1, 0, N - v], [u + 1, 0, N - v - 1], [u, 0, N - v - 1]],
  }[f];
}
function side(x, y, z, f) {
  const [X, Y, Z] = [x + 1, y + 1, z + 1];
  return {
    up: [[x, Y, z], [X, Y, z], [X, Y, Z], [x, Y, Z]], down: [[x, y, z], [X, y, z], [X, y, Z], [x, y, Z]],
    north: [[x, y, z], [X, y, z], [X, Y, z], [x, Y, z]], south: [[x, y, Z], [X, y, Z], [X, Y, Z], [x, Y, Z]],
    east: [[X, y, z], [X, Y, z], [X, Y, Z], [X, y, Z]], west: [[x, y, z], [x, Y, z], [x, Y, Z], [x, y, Z]],
  }[f];
}

/** Görünen yüzler, uzaktan yakına: {key, points, color, shade}. key: blokta [yüz, sıra], vokselde [x, y, z, yüz] */
export function scene({ faces, vox }, { yaw, pitch, zoom }, w, h) {
  const r = Math.PI / 180;
  const [cy, sy, cp, sp] = [Math.cos(yaw * r), Math.sin(yaw * r), Math.cos(pitch * r), Math.sin(pitch * r)];
  const turn = ([x, y, z]) => {
    const [a, b] = [x * cy - z * sy, x * sy + z * cy];
    return [a, y * cp - b * sp, y * sp + b * cp];
  };
  const s = (Math.min(w, h) / (N * 1.85)) * zoom;
  const seen = FACES.filter((f) => turn(NORMALS[f])[2] > 1e-6);
  const out = [];
  const add = (key, corners, f, color) => {
    const p = corners.map((c) => turn(c.map((v) => v - N / 2)));
    out.push({ key, color, shade: SHADE[f], depth: p[0][2] + p[1][2] + p[2][2] + p[3][2], points: p.map(([x, y]) => [w / 2 + x * s, h / 2 - y * s]) });
  };
  if (faces) seen.forEach((f) => faces[f].px.forEach((c, i) => add([f, i], texel(f, i % N, Math.floor(i / N)), f, c)));
  else {
    for (const [k, c] of Object.entries(vox)) {
      const [x, y, z] = k.split(',').map(Number);
      for (const f of seen) {
        const n = NORMALS[f];
        if (!vox[`${x + n[0]},${y + n[1]},${z + n[2]}`]) add([x, y, z, f], side(x, y, z, f), f, c);
      }
    }
  }
  return out.sort((a, b) => a.depth - b.depth);
}
export function draw3d(ctx, list, grid, hover) {
  const path = (q) => {
    ctx.beginPath();
    q.points.forEach(([x, y], i) => (i ? ctx.lineTo(x, y) : ctx.moveTo(x, y)));
    ctx.closePath();
  };
  for (const q of list) {
    path(q);
    ctx.fillStyle = q.color ? hex(...rgb(q.color).map((v) => v * q.shade)) : 'rgb(136 136 136 / .11)';
    ctx.fill();
    ctx.strokeStyle = grid ? 'rgb(0 0 0 / .18)' : ctx.fillStyle;
    ctx.lineWidth = 0.6;
    if (grid || q.color) ctx.stroke();
  }
  const at = hover && list.find((q) => String(q.key) === hover);
  if (at) {
    path(at);
    ctx.strokeStyle = '#fff';
    ctx.lineWidth = 1.6;
    ctx.stroke();
  }
}
/** Noktadaki en yakın yüz. */
export function hit(list, x, y) {
  for (let i = list.length - 1; i >= 0; i -= 1) {
    const p = list[i].points;
    let inside = false;
    for (let a = 0, b = 3; a < 4; b = a, a += 1) {
      if (p[a][1] > y !== p[b][1] > y && x < ((p[b][0] - p[a][0]) * (y - p[a][1])) / (p[b][1] - p[a][1]) + p[a][0]) inside = !inside;
    }
    if (inside) return list[i].key;
  }
  return null;
}
export const neighbour = ([x, y, z, f]) => {
  const p = [x, y, z].map((v, i) => v + NORMALS[f][i]);
  return p.every((v) => v >= 0 && v < N) ? p.join() : null;
};
