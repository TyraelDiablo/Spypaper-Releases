// Doku Tasarımı: piksel piksel boyama, blok yüzleri ve 3B (voksel) model.
import { html, useEffect, useRef, useState } from './vendor/preact.js';
import { call } from './api.js';
import { t } from './i18n.js';
import { Button, Select } from './widgets.js';
import { Frame, error, open } from './dialogs.js';
import { TEMPLATES } from './templates.js';
import { N, blank, depths, draw3d, extrude, flood, fromImage, fromStrip, frontOf, hit, layer, loadImage, neighbour, sameFaces, scene, strip, template, toBase64, toCanvas } from './pixels.js';

const PALETTE = ['#000000', '#3b3b3b', '#7f7f7f', '#c6c6c6', '#ffffff', '#5b3a1e', '#7a5230', '#c98a3c', '#e0b030', '#ffe066', '#f08a24', '#d9332b',
  '#a8483a', '#e0457b', '#c86bff', '#6b3fb5', '#2f4fd8', '#5fd7e6', '#2fa3a3', '#3fa34d', '#7ed957', '#1f5d2b', '#e8e0d0', '#1d1d22'];
const TOOLS = [['pen', 'Kalem', 'B'], ['eraser', 'Silgi', 'E'], ['fill', 'Kova', 'G'], ['pick', 'Damlalık', 'I']];
const VIEWS = [['Çapraz', -35, 25], ['Ön', 0, 0], ['Arka', 180, 0], ['Sol', 90, 0], ['Sağ', -90, 0], ['Üst', 0, 89], ['Alt', 0, -89]];
const SHAPES = [['item', 'Eşya (düz)'], ['cube', 'Blok (16×16×16 küp)'], ['voxel', '3B model (16×16×16 voksel)']];

/** Oyundan Al: bu bilgisayardaki (panelin çalıştığı) Minecraft Java'dan bir eşya dokusu. */
function Game({ kind, done }) {
  const [jars, setJars] = useState(null);
  const [jar, setJar] = useState(0);
  const [list, setList] = useState([]);
  const [q, setQ] = useState('');
  const [pick, setPick] = useState(null);
  const [msg, setMsg] = useState('');
  useEffect(() => { call('server.content_game', { server: kind.server }).then((r) => { setJars(r); if (!r.length) setMsg(t("Bu bilgisayarda Minecraft Java bulunamadı. Minecraft'ı bir kez açıp bir sürüm indir, sonra yeniden dene.")); }, error); }, []);
  useEffect(() => {
    if (!jars?.length) return;
    setList([]);
    call('server.content_game', { server: kind.server, jar, kind: kind.type }).then((r) => { setList(r); setMsg(t('{n} doku bulundu.', { n: r.length })); }, (e) => setMsg(e.message));
  }, [jars, jar]);
  const shown = list.filter(([n]) => n.includes(q.trim().toLowerCase()));
  const take = async (row) => {
    const img = await loadImage('data:image/png;base64,' + row[1]);
    done(fromImage(img, N, N, [0, 0, img.width, Math.min(img.width, img.height)])); // canlandırmalı dokunun ilk karesi
  };
  return html`<${Frame} title=${t('Oyundan Al')} onClose=${() => done(null)} footer=${html`<span class="grow muted">${msg}</span><${Button} onClick=${() => done(null)}>${t('Vazgeç')}</${Button}><${Button} kind="primary" disabled=${!pick} onClick=${() => take(pick)}>${t('Taslak Olarak Yükle')}</${Button}>`}>
    <p class="muted">${t("Spypaper Minecraft'ın oyun dosyalarını içermez ve dağıtmaz. Orijinal dokular (ör. oyundaki plaklar) yalnızca bu bilgisayarda kurulu Minecraft Java'dan okunur; Minecraft'ı olmayan biri orijinal dokuları kullanamaz, Spypaper'ın kendi şablonlarını ya da kendi çizimini kullanabilir.")}</p>
    <div class="row"><input type="search" class="grow" autofocus value=${q} onInput=${(e) => setQ(e.target.value)} placeholder=${t('Ara (ör. music_disc, sword, apple)')} aria-label=${t('Ara…')} />
      ${jars?.length > 0 && html`<${Select} value=${jar} options=${jars.map((n, i) => [i, n])} onChange=${setJar} />`}</div>
    <div class="textures">${shown.slice(0, 600).map((r) => html`<button type="button" key=${r[0]} title=${r[0]} class=${r === pick ? 'on' : ''} onClick=${() => setPick(r)} onDblClick=${() => take(r)}>
      <i style=${{ backgroundImage: `url(data:image/png;base64,${r[1]})` }}></i><small>${r[0]}</small></button>`)}</div></${Frame}>`;
}

/** doc: {flat, faces, vox} — üç görünüm de saklanır, biçim değişince kaybolmaz. */
function Designer({ kind, server, w, h, first, done }) {
  const solid = first.allow3d && w === N && h === N;
  const doc = useRef(first.doc);
  const [shape, setShape] = useState(solid ? first.shape : 'item');
  const [tool, setTool] = useState('pen');
  const [color, setColor] = useState('#d9332b');
  const [recent, setRecent] = useState([]);
  const [mirror, setMirror] = useState(false);
  const [grid, setGrid] = useState(true);
  const [layers, setLayers] = useState(false);
  const [y, setY] = useState(0);
  const [cam, setCam] = useState({ yaw: -35, pitch: 25, zoom: 1 });
  const [, redraw] = useState(0);
  const undo = useRef([]);
  const redo = useRef([]);
  const box = useRef();
  const side = useRef();
  const list = useRef([]);
  const drag = useRef(null);
  const hover = useRef(null);
  const names = Object.keys(TEMPLATES).sort((a, b) => (TEMPLATES[b][1] === kind) - (TEMPLATES[a][1] === kind));
  const [tpl, setTpl] = useState(names[0]);
  const three = shape === 'cube' || (shape === 'voxel' && !layers);
  const d = doc.current;

  const use = (c) => {
    if (c !== color) setRecent((r) => [color, ...r.filter((x) => x !== color && x !== c)].slice(0, 6));
    setColor(c);
    if (tool === 'eraser' || tool === 'pick') setTool('pen');
  };
  const copyDoc = () => structuredClone(doc.current);
  const keep = () => {
    undo.current = [...undo.current, copyDoc()].slice(-60);
    redo.current = [];
  };
  const swap = (from, to) => {
    if (!from.current.length) return;
    to.current.push(copyDoc());
    doc.current = from.current.pop();
    redraw((n) => n + 1);
  };
  const edit = (fn) => {
    keep();
    fn(doc.current);
    redraw((n) => n + 1);
  };

  const change = (next) => {
    const flat = doc.current.flat;
    if (next === 'cube' && !doc.current.faces) doc.current.faces = sameFaces(flat);
    if (next === 'voxel' && !doc.current.vox) doc.current.vox = extrude(flat, 2);
    setShape(next);
  };
  const plane = () => (shape === 'voxel' ? layer(doc.current.vox, y) : doc.current.flat);

  // ---------------------------------------------------------------- çizim
  const paint = () => {
    const c = box.current;
    const [cw, ch] = [c.clientWidth, c.clientHeight];
    const dpr = devicePixelRatio || 1;
    if (c.width !== Math.round(cw * dpr) || c.height !== Math.round(ch * dpr)) Object.assign(c, { width: Math.round(cw * dpr), height: Math.round(ch * dpr) });
    const x = c.getContext('2d');
    x.setTransform(dpr, 0, 0, dpr, 0, 0);
    x.clearRect(0, 0, cw, ch);
    if (three) {
      list.current = scene(shape === 'cube' ? { faces: doc.current.faces } : { vox: doc.current.vox }, cam, cw, ch);
      draw3d(x, list.current, grid, hover.current);
    } else {
      const g = plane();
      const below = shape === 'voxel' && y > 0 ? layer(doc.current.vox, y - 1) : null;
      const s = Math.max(1, Math.floor(Math.min(cw / g.w, ch / g.h)));
      const [ox, oy] = [Math.floor((cw - s * g.w) / 2), Math.floor((ch - s * g.h) / 2)];
      list.current = { s, ox, oy, w: g.w, h: g.h };
      g.px.forEach((p, i) => {
        const [px, py] = [i % g.w, Math.floor(i / g.w)];
        x.fillStyle = (px + py) % 2 ? '#3a3a40' : '#2e2e34';
        x.fillRect(ox + px * s, oy + py * s, s, s);
        if (p || below?.px[i]) {
          x.globalAlpha = p ? 1 : 0.27;
          x.fillStyle = p ?? below.px[i];
          x.fillRect(ox + px * s, oy + py * s, s, s);
          x.globalAlpha = 1;
        }
      });
      x.strokeStyle = 'rgb(0 0 0 / .25)';
      x.lineWidth = 1;
      if (grid && s >= 8) {
        x.beginPath();
        for (let i = 0; i <= g.w; i += 1) x.moveTo(ox + i * s, oy) ?? x.lineTo(ox + i * s, oy + g.h * s);
        for (let i = 0; i <= g.h; i += 1) x.moveTo(ox, oy + i * s) ?? x.lineTo(ox + g.w * s, oy + i * s);
        x.stroke();
      }
      if (mirror) {
        x.strokeStyle = getComputedStyle(c).getPropertyValue('--accent');
        x.strokeRect(ox + (g.w * s) / 2, oy, 0, g.h * s);
      }
      if (hover.current != null) {
        x.strokeStyle = '#fff';
        x.strokeRect(ox + (hover.current % g.w) * s + 0.5, oy + Math.floor(hover.current / g.w) * s + 0.5, s - 1, s - 1);
      }
    }
    const p = side.current.getContext('2d');
    p.clearRect(0, 0, 180, 180);
    p.imageSmoothingEnabled = false;
    if (shape === 'item') {
      const k = Math.max(0.1, Math.min(150 / w, 150 / h));
      p.drawImage(toCanvas(doc.current.flat), 90 - (w * k) / 2, 90 - (h * k) / 2, w * k, h * k);
    } else draw3d(p, scene(shape === 'cube' ? { faces: doc.current.faces } : { vox: doc.current.vox }, { yaw: -35, pitch: 25, zoom: 1.1 }, 180, 180), false);
  };
  useEffect(paint);
  useEffect(() => {
    const ro = new ResizeObserver(() => redraw((n) => n + 1));
    ro.observe(box.current);
    return () => ro.disconnect();
  }, []);

  // ---------------------------------------------------------------- fare ve dokunma
  const at = (e) => {
    const r = box.current.getBoundingClientRect();
    const k = box.current.clientWidth / r.width; // arayüz ölçeği
    const [x, z] = [(e.clientX - r.left) * k, (e.clientY - r.top) * k];
    if (three) return hit(list.current, x, z);
    const { s, ox, oy, w: gw, h: gh } = list.current;
    const [px, py] = [Math.floor((x - ox) / s), Math.floor((z - oy) / s)];
    return px >= 0 && py >= 0 && px < gw && py < gh ? py * gw + px : null;
  };
  const get = (k) => {
    if (k == null) return null;
    if (!three) return plane().px[k];
    return shape === 'cube' ? doc.current.faces[k[0]].px[k[1]] : doc.current.vox[k.slice(0, 3).join()];
  };
  const put = (k, c) => {
    if (three && shape === 'cube') {
      if (tool === 'fill' && c) flood(doc.current.faces[k[0]], k[1], c);
      else doc.current.faces[k[0]].px[k[1]] = c;
    } else if (shape === 'voxel') {
      const key = three ? k.slice(0, 3).join() : null;
      const set = (id) => (c ? (doc.current.vox[id] = c) : delete doc.current.vox[id]);
      if (three) set(key);
      else if (tool === 'fill' && c) {
        const g = plane();
        flood(g, k, c);
        g.px.forEach((p, i) => p && (doc.current.vox[`${i % N},${y},${Math.floor(i / N)}`] = p));
      } else for (const i of mirror ? [k, Math.floor(k / N) * N + N - 1 - (k % N)] : [k]) set(`${i % N},${y},${Math.floor(i / N)}`);
    } else {
      const g = doc.current.flat;
      for (const i of mirror ? [k, Math.floor(k / g.w) * g.w + g.w - 1 - (k % g.w)] : [k]) (tool === 'fill' && c ? flood(g, i, c) : (g.px[i] = c));
    }
  };
  const down = (e) => {
    e.preventDefault();
    box.current.setPointerCapture(e.pointerId);
    const k = at(e);
    if (e.button === 1 || tool === 'pick') {
      const c = get(k);
      if (c) use(c);
      return;
    }
    if (three && (tool === 'turn' || e.button === 2)) {
      drag.current = { turn: true, x: e.clientX, y: e.clientY, cam, k, erase: e.button === 2 };
      return;
    }
    const erase = e.button === 2 || tool === 'eraser';
    drag.current = { erase };
    if (k == null) return;
    keep();
    drag.current.kept = true;
    if (three && shape === 'voxel' && (tool === 'add' || e.shiftKey) && !erase) {
      const n = neighbour(k);
      if (n) doc.current.vox[n] = color;
      drag.current = null;
    } else put(k, erase ? null : color);
    redraw((n) => n + 1);
  };
  const move = (e) => {
    const g = drag.current;
    if (g?.turn) {
      const [dx, dy] = [e.clientX - g.x, e.clientY - g.y];
      if (Math.abs(dx) + Math.abs(dy) > 3) g.moved = true;
      if (g.moved) setCam({ ...g.cam, yaw: g.cam.yaw + dx * 0.6, pitch: Math.max(-89, Math.min(89, g.cam.pitch + dy * 0.6)) });
      return;
    }
    const k = at(e);
    if (g && k != null && tool !== 'fill') {
      const c = g.erase ? null : color;
      if ((get(k) ?? null) !== c) {
        if (!g.kept) keep();
        g.kept = true;
        put(k, c);
        redraw((n) => n + 1);
      }
    }
    const now = three && k ? String(k) : k;
    if (now !== hover.current) {
      hover.current = now;
      redraw((n) => n + 1);
    }
  };
  const up = () => {
    const g = drag.current;
    drag.current = null;
    if (g?.turn && g.erase && !g.moved && g.k) edit(() => put(g.k, null)); // sürüklenmeyen sağ tık siler
  };
  const wheel = (e) => {
    if (!three) return;
    e.preventDefault();
    setCam((c) => ({ ...c, zoom: Math.max(0.4, Math.min(3, c.zoom * (e.deltaY < 0 ? 1.1 : 1 / 1.1))) }));
  };
  useEffect(() => {
    const c = box.current;
    c.addEventListener('wheel', wheel, { passive: false });
    return () => c.removeEventListener('wheel', wheel);
  }, [three]);
  const keys = (e) => {
    if (e.target.matches('input, select')) return;
    if (e.ctrlKey && e.code === 'KeyZ') swap(...(e.shiftKey ? [redo, undo] : [undo, redo]));
    else if (e.ctrlKey && e.code === 'KeyY') swap(redo, undo);
    else {
      const k = !e.ctrlKey && TOOLS.find(([, , key]) => e.code === 'Key' + key);
      if (!k) return;
      setTool(k[0]);
    }
    e.preventDefault();
  };

  // ---------------------------------------------------------------- düğmeler
  const stamp = (g) => edit((o) => {
    if (shape === 'voxel' && three) o.vox = extrude(g, 1);
    else if (shape === 'cube') o.faces = sameFaces(g);
    else {
      const f = shape === 'voxel' ? null : o.flat;
      const [ox, oy] = f ? [Math.floor((f.w - N) / 2), Math.floor((f.h - N) / 2)] : [0, 0];
      g.px.forEach((c, i) => { // boş pikseller alttakini bozmaz
        const [px, py] = [(i % N) + ox, Math.floor(i / N) + oy];
        if (!c) return;
        if (f) { if (px >= 0 && py >= 0 && px < f.w && py < f.h) f.px[py * f.w + px] = c; } else o.vox[`${px},${y},${py}`] = c;
      });
    }
  });
  const apply = () => (shape === 'voxel' && three ? edit((o) => { o.vox = extrude(template(tpl, color, recent[0]), depths(tpl)); }) : stamp(template(tpl, color, recent[0])));
  const game = async () => {
    const g = await open((close) => html`<${Game} kind=${{ type: kind, server }} done=${close} />`);
    if (g) stamp(g);
  };
  const all = (c) => edit((o) => {
    if (shape === 'cube') o.faces = sameFaces({ w: N, h: N, px: Array(N * N).fill(c) });
    else if (shape === 'item') o.flat = { w, h, px: Array(w * h).fill(c) };
    else if (!layers) o.vox = c ? Object.fromEntries(Object.keys(o.vox).map((k) => [k, c])) : {};
    else for (let i = 0; i < N * N; i += 1) c ? (o.vox[`${i % N},${y},${Math.floor(i / N)}`] = c) : delete o.vox[`${i % N},${y},${Math.floor(i / N)}`];
  });
  const below = () => edit((o) => layer(o.vox, y - 1).px.forEach((c, i) => c && (o.vox[`${i % N},${y},${Math.floor(i / N)}`] = c)));
  const save = () => {
    if (shape === 'cube') return done({ shape, texture: toBase64(toCanvas(d.faces.south)), faces: toBase64(strip(d.faces)) });
    if (shape === 'voxel') return done({ shape, texture: toBase64(toCanvas(frontOf(d.vox))), voxels: d.vox });
    return done({ shape, texture: toBase64(toCanvas(d.flat)) });
  };
  const toggle = (on, label, click) => html`<${Button} aria-pressed=${on} class=${on ? 'on' : ''} onClick=${click}>${label}</${Button}>`;
  return html`<${Frame} title=${t('Doku Tasarımı')} wide onClose=${() => done(null)} footer=${html`<span class="muted grow">${t('Boyut: {w}×{h} piksel', { w, h })}</span><${Button} onClick=${() => done(null)}>${t('İptal')}</${Button}><${Button} kind="primary" onClick=${save}>${t('Kaydet')}</${Button}>`}>
    <p class="muted">${three ? t('Sol tık boyar, sağ tık siler, sağ tuşla sürükle döndürür, tekerlek yakınlaştırır, orta tık renk alır. 3B eşyada Shift+tık tıklanan yüzün yanına voksel ekler.')
      : t('Piksel piksel boya: sol tık boyar, sağ tık siler, orta tık renk alır. Ctrl+Z geri al, Ctrl+Y yinele.')}</p>
    <div class="designer" tabindex="-1" autofocus onKeyDown=${keys}>
      <div class="tools">${TOOLS.map(([k, n, key]) => toggle(tool === k, `${t(n)} (${key})`, () => setTool(k)))}
        ${three && toggle(tool === 'turn', t('Döndür'), () => setTool('turn'))}${three && shape === 'voxel' && toggle(tool === 'add', t('Voksel Ekle'), () => setTool('add'))}
        ${!three && toggle(mirror, t('Ayna (simetri)'), () => setMirror(!mirror))}${toggle(grid, t('Izgara'), () => setGrid(!grid))}
        <${Button} disabled=${!undo.current.length} onClick=${() => swap(undo, redo)}>${t('Geri Al')}</${Button}><${Button} disabled=${!redo.current.length} onClick=${() => swap(redo, undo)}>${t('Yinele')}</${Button}>
        <${Button} onClick=${() => all(null)}>${t('Temizle')}</${Button}><${Button} onClick=${() => all(color)}>${t('Hepsini Boya')}</${Button}></div>
      <div class="stage">${(three || shape === 'voxel') && html`<div class="row wrap">${three && VIEWS.map(([n, yaw, pitch]) => html`<${Button} key=${n} onClick=${() => setCam((c) => ({ ...c, yaw, pitch }))}>${t(n)}</${Button}>`)}
            ${shape === 'voxel' && toggle(layers, t('Katmanlar'), () => setLayers(!layers))}</div>`}
        ${shape === 'voxel' && layers && html`<div class="row wrap"><label class="row grow">${t('Katman (yükseklik)')}<input class="grow" type="range" min="0" max="15" value=${y} onInput=${(e) => setY(+e.target.value)} /></label><span class="muted">${y + 1}/16</span>
            <${Button} disabled=${!y} onClick=${below}>${t('Alttakini Kopyala')}</${Button}></div><p class="muted">${t('3B modelde tuval, seçili yükseklikteki katmana yukarıdan bakar. Soluk pikseller alttaki katmandır.')}</p>`}
        <canvas ref=${box} onPointerDown=${down} onPointerMove=${move} onPointerUp=${up} onPointerLeave=${() => { hover.current = null; redraw((n) => n + 1); }} onContextMenu=${(e) => e.preventDefault()}></canvas></div>
      <div class="stack"><canvas ref=${side} class="preview" width="180" height="180" role="img" aria-label=${t('Önizleme')}></canvas><input type="color" title=${t('Özel renk seç')} aria-label=${t('Özel renk seç')} value=${color} onChange=${(e) => use(e.target.value)} />
        <div class="swatches">${[...PALETTE, ...recent].map((c, i) => html`<button type="button" key=${i} title=${c} aria-label=${c} class=${c === color ? 'on' : ''} style=${{ background: c }} onClick=${() => use(c)}></button>`)}</div>
        ${w >= N && h >= N && kind !== 'hud' && html`<h3>${t('Şablon')}</h3><${Select} aria-label=${t('Şablon')} value=${tpl} options=${names.map((k) => [k, t(TEMPLATES[k][0])])} onChange=${setTpl} />
          <p class="muted">${t('Şablon ana renk = seçili renk, ikinci renk = son kullanılan renk.')}</p>
          <div class="row wrap"><${Button} onClick=${apply}>${t('Şablonu Uygula')}</${Button}><${Button} onClick=${game}>${t('Oyundan Al')}</${Button}></div>`}
        ${solid && html`<h3>${t('Görünüm')}</h3><${Select} aria-label=${t('Görünüm')} value=${shape} options=${SHAPES.filter(([k]) => first.shapes.includes(k)).map(([k, n]) => [k, t(n)])} onChange=${change} />`}</div></div>
  </${Frame}>`;
}

/**
 * kind: tool | food | disc | block | painting | hud. now: {image, faces, voxels, shape} (adresler; yoksa boş).
 * Sonuç: {shape, texture, faces, voxels} (base64 PNG, voksel tablosu) ya da null.
 */
export async function design({ kind, server, w = N, h = N, now = {}, shapes = ['item'] }) {
  const doc = { flat: blank(w, h), faces: null, vox: null };
  if (now.image) doc.flat = fromImage(await loadImage(now.image), w, h);
  if (now.faces) doc.faces = fromStrip(await loadImage(now.faces));
  if (now.voxels?.voxels) doc.vox = { ...now.voxels.voxels };
  let shape = shapes.includes(now.shape) ? now.shape : shapes[0];
  if (shape === 'cube' && !doc.faces) doc.faces = sameFaces(doc.flat);
  if (shape === 'voxel' && !doc.vox) shape = 'item';
  const first = { doc, shape, shapes, allow3d: shapes.length > 1 };
  return open((done) => html`<${Designer} ...${{ kind, server, w, h, first, done }} />`);
}
