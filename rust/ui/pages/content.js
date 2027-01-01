// İçerik Editörü: tablo, müzik diski, alet, yiyecek, HUD (Java) ve add-on eşyaları, blok (Bedrock).
import { html, useEffect, useRef, useState } from '../vendor/preact.js';
import { call, upload, watch } from '../api.js';
import { t } from '../i18n.js';
import { Button, Card, Empty, Icon, MenuButton, Select, Toggle } from '../widgets.js';
import { ask, error, info, warn } from '../dialogs.js';
import { command } from '../actions.js';
import { pickFile } from '../copies.js';
import { design } from '../designer.js';
import { toBase64 } from '../pixels.js';
import { icons, useIcons } from './players.js';

const TYPES = { painting: ['Tablo', 'image'], disc: ['Müzik Diski', 'disc'], tool: ['Alet / Silah', 'sword'], food: ['Yiyecek', 'apple'], hud: ['HUD', 'heart'], block: ['Blok', 'package'] };
const JAVA = ['painting', 'disc', 'tool', 'food', 'hud'];
const BEDROCK = ['tool', 'food', 'block'];
const COLORS = ['white', 'yellow', 'gold', 'red', 'dark_red', 'light_purple', 'dark_purple', 'aqua', 'dark_aqua', 'green', 'dark_green', 'blue', 'dark_blue', 'gray', 'dark_gray', 'black'];
const TOOLS = ['diamond_sword', 'netherite_sword', 'iron_sword', 'golden_sword', 'stone_sword', 'wooden_sword', 'diamond_axe', 'netherite_axe', 'iron_axe', 'diamond_pickaxe',
  'netherite_pickaxe', 'iron_pickaxe', 'diamond_shovel', 'diamond_hoe', 'mace', 'trident', 'bow', 'crossbow', 'stick', 'blaze_rod'];
const FOODS = ['apple', 'golden_apple', 'bread', 'cookie', 'cooked_beef', 'cooked_porkchop', 'baked_potato', 'pumpkin_pie', 'cake', 'melon_slice', 'sweet_berries', 'honey_bottle', 'carrot', 'mushroom_stew'];
const DISCS = ['13', 'cat', 'blocks', 'chirp', 'far', 'mall', 'mellohi', 'stal', 'strad', 'ward', 'wait', 'pigstep', 'otherside'].map((x) => 'music_disc_' + x);
const MAX_ENCHANTS = 12;
/** Oyuncuyu fırlatan büyüler ve vanilla'daki en yüksek seviyeleri. */
const LAUNCH = { wind_burst: 3, riptide: 3, knockback: 2, punch: 2 };
const START = {
  painting: { width: 2, height: 2, author: '', image: '' },
  disc: { sound: '', artist: '', length: 60, comparator: 1, base: 'music_disc_13' },
  tool: { base: 'diamond_sword', damage: 7, speed: 1.6, durability: 0, mining: 0, unbreakable: false, glint: false, enchants: [] },
  food: { base: 'apple', nutrition: 4, saturation: 2.4, seconds: 1.6, always_eat: false, effects: [] },
  hud: { sprite: 'heart/full', image: '' },
  block: { hardness: 1.5, light: 0, model: 'cube' },
};
const plain = (id) => id.trim().toLowerCase().replace(/^minecraft:/, '');
const TR = { ç: 'c', ğ: 'g', ı: 'i', ö: 'o', ş: 's', ü: 'u' };
const slug = (name) => name.toLocaleLowerCase('tr').replace(/[çğıöşü]/g, (c) => TR[c]).replace(/[^a-z0-9_]+/g, '_').replace(/^_+|_+$/g, '').slice(0, 32) || 'icerik';
const valid = (id) => /^[a-z0-9_]{1,32}$/.test(id);
const IMAGES = 'image/png,image/jpeg,image/gif,image/webp,image/bmp';

/** Seçilen resim; vazgeçilirse null. */
async function pickImage(accept = IMAGES) {
  const f = await pickFile(accept);
  if (!f) return null;
  try {
    return await createImageBitmap(f);
  } catch {
    await warn(t('İçerik Editörü'), t('Resim açılamadı.'));
    return null;
  }
}
function fit(img, w, h, { cover, smooth } = {}) {
  const c = Object.assign(document.createElement('canvas'), { width: w, height: h });
  const x = c.getContext('2d');
  Object.assign(x, { imageSmoothingEnabled: !!smooth, imageSmoothingQuality: 'high' });
  const k = cover ? Math.max(w / img.width, h / img.height) : 0;
  const [dw, dh] = cover ? [img.width * k, img.height * k] : [w, h];
  x.drawImage(img, (w - dw) / 2, (h - dh) / 2, dw, dh);
  return toBase64(c);
}
const url = (b64) => 'data:image/png;base64,' + b64;

const Num = ({ v, on, ...rest }) => html`<input type="number" value=${v} ...${rest} onChange=${(e) => {
  const n = Number(e.target.value);
  const ok = e.target.value !== '' && Number.isFinite(n);
  on((e.target.value = ok ? Math.min(rest.max, Math.max(rest.min, n)) : v) * 1);
}} />`;
const Thumb = ({ src, size = 40 }) => html`<span class="thumb" style=${{ width: size + 'px', height: size + 'px', ...(src && { backgroundImage: `url(${src})` }) }}></span>`;

/** Eşya kimliği; yazdıkça önerir, geçerli eşyanın ikonu yanında görünür. */
function ItemInput({ s, v, on, first = [], ...rest }) {
  const [list, setList] = useState(first);
  const key = useRef('items-' + Math.random().toString(36).slice(2));
  const type = (x) => {
    on(x);
    if (x.trim().length > 1) call('server.items', { server: s.id, q: plain(x) }).then((r) => setList([...new Set([...r.map(([id]) => id), ...first])]), () => {});
  };
  return html`<span class="row item-input"><${Thumb} src=${icons.get(v)} size=${24} /><input list=${key.current} spellcheck=${false} value=${v} ...${rest} onInput=${(e) => type(e.target.value)} onChange=${(e) => on(plain(e.target.value))} />
    <datalist id=${key.current}>${list.map((x) => html`<option key=${x} value=${x} />`)}</datalist></span>`;
}

function Enchants({ c, put, all, combat }) {
  const set = (i, v) => put({ enchants: c.enchants.map((e, n) => (n === i ? v : e)) });
  const over = c.enchants.filter(([n, l]) => l > (LAUNCH[plain(n)] ?? Infinity));
  return html`<h4>${t('Büyüler')}</h4>${c.enchants.map(([n, l], i) => html`<div class="row" key=${i}><${Select} class="grow" aria-label=${t('Büyüler')} value=${plain(n)} options=${[['', '—'], ...all.map((e) => [e, e])]} onChange=${(e) => set(i, [e, l])} />
      <${Num} v=${l} min=${1} max=${255} aria-label=${t('Seviye')} on=${(x) => set(i, [n, Math.round(x)])} /><${Button} aria-label=${t('Kaldır')} onClick=${() => put({ enchants: c.enchants.filter((_, k) => k !== i) })}>×</${Button}></div>`)}
    <div class="row"><${Button} disabled=${c.enchants.length >= MAX_ENCHANTS} onClick=${() => put({ enchants: [...c.enchants, ['', 1]] })}>${t('Büyü ekle')}</${Button}></div>
    ${over.length > 0 && html`<p class="warn">${t("{list}: oyuncuyu vanilla'da mümkün olmayan bir hızla fırlatır. Anti-hile eklentileri bunu uçma ya da hız hilesi sanıp oyuncuyu geri çekebilir veya atabilir.", { list: over.map((e) => e.join(' ')).join(', ') })}
      ${combat && ' ' + t('Bu sunucuda Savaş Hilesi Denetimi açık.')}</p>`}`;
}

function Effects({ c, put, all }) {
  const rows = [0, 1, 2].map((i) => c.effects[i] ?? ['', 10, 0]);
  const set = (i, v) => put({ effects: rows.map((e, n) => (n === i ? v : e)) });
  return html`<h4>${t('Yiyince verilen efektler')}</h4>${rows.map(([n, secs, amp], i) => html`<div class="row wrap" key=${i}><${Select} class="grow" aria-label=${t('Yiyince verilen efektler')} value=${plain(n)} options=${[['', '—'], ...all.map((e) => [e, e])]} onChange=${(e) => set(i, [e, secs, amp])} />
    <label class="row muted"><${Num} v=${secs} min=${1} max=${3600} on=${(x) => set(i, [n, Math.round(x), amp])} /> ${t('sn')}</label><label class="row muted">${t('Seviye')} <${Num} v=${amp + 1} min=${1} max=${10} on=${(x) => set(i, [n, secs, Math.round(x) - 1])} /></label></div>`)}`;
}

function Recipe({ s, c, put }) {
  const r = c.recipe;
  const set = (x) => put({ recipe: { ...r, ...x } });
  useIcons(s, [...r.grid, c.base].filter((x) => x && valid(x)));
  return html`<${Card} title=${t('Tarif')} sub=${t('Çalışma masasında nasıl yapıldığı')}><${Toggle} label=${t('Bu eşya için tarif ekle')} checked=${r.enabled} onChange=${(enabled) => set({ enabled })} />
    ${r.enabled && html`<div class="recipe"><div class="grid3">${r.grid.map((v, i) => html`<${ItemInput} key=${i} s=${s} v=${v} aria-label=${t('{r}. satır, {c}. sütun', { r: Math.floor(i / 3) + 1, c: (i % 3) + 1 })} on=${(x) => set({ grid: r.grid.map((o, n) => (n === i ? x : o)) })} />`)}</div>
      <span class="arrow" aria-hidden="true">→</span><div class="stack"><${Thumb} src=${icons.get(c.base)} size=${56} /><label class="row">× <${Num} v=${r.count} min=${1} max=${64} aria-label=${t('Miktar:')} on=${(x) => set({ count: Math.round(x) })} /></label></div></div>`}</${Card}>`;
}

function Packs({ s, d, setD, dirty, build }) {
  const [f, setF] = useState({ ...d.share, address: d.share.address || d.addresses[0] || '' });
  const [busy, setBusy] = useState(false);
  const put = (key) => (v) => setF((o) => ({ ...o, [key]: v }));
  const run = async (fn) => {
    setBusy(true);
    await fn().catch(error);
    setBusy(false);
  };
  const share = async () => {
    const r = await call('server.content_share', { server: s.id, enabled: f.enabled, address: f.address.trim(), port: +f.port || 0, required: f.required });
    setD(r.state);
    const title = t('Paketler');
    if (!r.url) return info(title, t('Paylaşım kapatıldı.'));
    return info(title, t('Kaynak paketi paylaşılıyor: {url}', { url: r.url }) + '\n' + (r.pushed ? t('Çevrimiçi oyunculara paket hemen gönderildi.') : t('Değişiklik sunucu yeniden başlatılınca geçerli olur.')));
  };
  return html`<${Card} title=${t('Paketler')} sub=${t('İçerikleri oyuna eklemek için veri paketini ve kaynak paketini oluştur')}>
    <p>${t('{n} içerik.', { n: d.items.length })}${d.pack != null && !d.bedrock && ' ' + t('Kaynak paketi: {size} KB.', { size: Math.round(d.pack / 1024) })}${dirty && html` <b>${t('Değişiklikler için paketleri yeniden oluştur.')}</b>`}</p>
    <div class="row"><${Button} kind="primary" disabled=${busy || !d.supported} onClick=${() => run(build)}>${t('Paketleri Oluştur')}</${Button}></div>
    ${d.bedrock ? html`<p class="muted">${t("Bedrock: içerikler sunucunun dünyasına add-on olarak eklenir (behavior_packs ve resource_packs/spypaper_content). Oyuncular girerken dokuları kendileri indirir; değişiklik sunucu yeniden başlayınca gelir. Bedrock'ta özel müzik diski, tablo, HUD, eşyaya hazır büyü ve yiyince efekt yok; buna karşılık yeni blok eklenebilir.")}</p>`
      : html`<p class="muted">${t("Kaynak paketi (tablo resimleri, müzikler, dokular) oyunculara bir adresten indirtilir. Spypaper açıkken paketi kendisi paylaşabilir: ev ağı ve Tailscale'de çalışır; internetteki oyuncular için bu portu da yönlendirmen gerekir. İstersen paketi başka bir yere yükleyip adresini Eklentiler → Kaynak Paketi'ne yazabilirsin.")}</p>
      <${Toggle} label=${t('Kaynak paketini Spypaper paylaşsın')} checked=${f.enabled} onChange=${put('enabled')} />
      <div class="row wrap"><input class="grow" list="share-to" spellcheck=${false} aria-label=${t('Adres')} value=${f.address} onInput=${(e) => put('address')(e.target.value)} /><datalist id="share-to">${d.addresses.map((a) => html`<option key=${a} value=${a} />`)}</datalist>
        <${Num} v=${f.port} min=${1024} max=${65535} aria-label=${t('Port')} on=${put('port')} /><${Toggle} label=${t('Zorunlu')} checked=${f.required} onChange=${put('required')} /><${Button} disabled=${busy} onClick=${() => run(share)}>${t('Uygula')}</${Button}></div>`}</${Card}>`;
}

/** Seçili içeriğin formu. e: {old, c, files, view, src} */
function Editor({ s, d, e, setE, save, remove }) {
  const { c, view } = e;
  const be = d.bedrock;
  const [song, setSong] = useState(c.newgrounds ?? '');
  const [busy, setBusy] = useState('');
  const [who, setWho] = useState('');
  const [names, setNames] = useState([]);
  useEffect(() => { call('server.players', { server: s.id }).then((r) => setNames((r.list ?? r).map((p) => p.name).filter((n) => n && !n.includes(' '))), () => {}); }, [s.id]);
  const put = (x) => setE((o) => ({ ...o, c: { ...o.c, ...x }, dirty: true }));
  /** Dosya değişiklikleri kaydedilene kadar burada durur. */
  const file = (files, seen, x = {}) => setE((o) => ({ ...o, files: { ...o.files, ...files }, view: { ...o.view, ...seen }, c: { ...o.c, ...x }, dirty: true }));
  const title = t('İçerik Editörü');
  const hud = d.hud.find(([k]) => k === c.sprite);
  const rename = (name) => put({ name, ...(!e.old && !e.typed && { id: slug(name) }) });

  const painting = (img, w = c.width, h = c.height) => {
    const b = fit(img, w * 16, h * 16, { cover: true, smooth: true });
    file({ image: b }, { image: url(b) }, { width: w, height: h });
  };
  const resize = (w, h) => (e.src ? painting(e.src, w, h) : put({ width: w, height: h })); // kaynak resim duruyorsa yeniden kırpılır
  const choose = async () => {
    const img = await pickImage();
    if (!img) return;
    setE((o) => ({ ...o, src: img }));
    painting(img);
  };
  const drawPainting = async () => {
    const r = await design({ kind: 'painting', server: s.id, w: c.width * 16, h: c.height * 16, now: view });
    if (!r) return;
    setE((o) => ({ ...o, src: null }));
    file({ image: r.texture }, { image: url(r.texture) });
  };
  const chooseHud = async () => {
    const img = await pickImage();
    if (!img) return;
    const [, , w, h] = hud;
    const k = Math.max(1, Math.min(8, Math.round(img.width / w)));
    const b = fit(img, w * k, h * k);
    file({ image: b }, { image: url(b) });
    if (Math.abs(img.width / img.height - w / h) >= 0.06) warn(title, t('Resmin en-boy oranı bu parçaya ({w}×{h}) uymuyor; sığdırmak için uzatıldı.', { w, h }));
  };
  const drawHud = async () => {
    const r = await design({ kind: 'hud', server: s.id, w: hud[2], h: hud[3], now: view });
    if (r) file({ image: r.texture }, { image: url(r.texture) });
  };
  /** Elle çizilmiş yüzler ve 3B model bırakılır; blok görünümü kalır. */
  const bare = { faces: undefined, voxels: undefined, model: c.type === 'block' ? 'cube' : c.model === 'voxel' ? undefined : c.model };
  const chooseTexture = async () => {
    const img = await pickImage('image/png');
    if (!img) return;
    const side = Math.max(img.width, img.height) <= 16 ? 16 : 32;
    const b = fit(img, side, side);
    file({ texture: b, faces: null, voxels: null }, { texture: url(b), faces: null, voxels: null }, bare);
  };
  const clearTexture = () => file({ texture: null, faces: null, voxels: null }, { texture: null, faces: null, voxels: null }, { ...bare, texture: undefined, model: c.type === 'block' ? 'cube' : undefined });
  const drawTexture = async () => {
    const shapes = c.type === 'block' ? ['cube', 'item', 'voxel'] : ['item', 'cube', 'voxel'];
    const r = await design({ kind: c.type, server: s.id, shapes, now: { ...view, image: view.texture, shape: c.model || 'item' } });
    if (!r) return;
    const faces = r.faces ?? null;
    const voxels = r.voxels ?? null;
    file({ texture: r.texture, faces, voxels }, { texture: url(r.texture), faces: faces && url(faces), voxels: voxels && { voxels } },
      { ...(!faces && { faces: undefined }), ...(!voxels && { voxels: undefined }), model: r.shape === 'item' ? undefined : r.shape });
  };
  const sound = async (get, done) => {
    if (!valid(c.id)) return warn(title, t('Önce geçerli bir kimlik yaz (küçük harf, rakam, _).'));
    try {
      const r = await get();
      if (!r) return;
      setE((o) => {
        const name = o.c.name.trim() || r.title;
        return { ...o, dirty: true, c: { ...o.c, sound: r.sound, length: r.length, newgrounds: done.id, soundcloud: undefined, rights_ok: false, name, id: o.c.id || slug(name), artist: o.c.artist.trim() || r.artist || '' } };
      });
    } catch (x) {
      error(x);
    }
    setBusy('');
  };
  const chooseSound = () => sound(async () => {
    const f = await pickFile('.mp3,.ogg,.wav,.flac');
    if (!f) return null;
    setBusy(t('Ses dönüştürülüyor…'));
    return { ...(await upload(s.id, new File([f], c.id + '.spysound'))), title: f.name.replace(/\.[^.]*$/, '') };
  }, { id: '' });
  const fetchSong = (x) => {
    x.preventDefault();
    const id = song.trim();
    if (!id) return;
    sound(async () => {
      setBusy(t("Newgrounds'tan indiriliyor…"));
      return watch(await call('server.content_song', { server: s.id, id: c.id, song: id }), (j) => j.stage && setBusy(j.stage));
    }, { id });
  };
  const give = async (x) => {
    x.preventDefault();
    if (!who.trim()) return;
    if (e.dirty && !(await save())) return;
    if (await command(s, 'server.content_give', { id: c.id, player: who.trim() })) setWho('');
  };
  const texture = html`<div class="row wrap"><${Thumb} src=${view.texture} /><${Button} kind="primary" onClick=${drawTexture}>${t('Tasarla…')}</${Button}><${Button} onClick=${chooseTexture}>${t('Doku Seç (16×16)')}</${Button}><${Button} disabled=${!view.texture} onClick=${clearTexture}>${t('Dokuyu Kaldır')}</${Button}>
      ${c.model === 'voxel' && html`<span class="muted">${t('3B model (16×16×16 voksel)')}</span>`}</div>${!be && html`<p class="muted">${t('Doku isteğe bağlı; seçmezsen temel eşyanın görünümü kullanılır (Minecraft 1.21.4+).')}</p>`}`;
  const field = (label, body, when = true) => when && html`<label class="field">${label}${body}</label>`;
  const mmss = (n) => `${Math.floor(n / 60)}:${String(Math.floor(n % 60)).padStart(2, '0')}`;

  return html`<${Card} title=${t('Genel')} actions=${html`<span class="muted">${t(TYPES[c.type][0])}</span>`}><div class="fields two">
      ${field(t('Ad'), html`<input id="c-name" maxlength="80" value=${c.name} onInput=${(x) => rename(x.target.value)} />`)}
      ${field(t('Kimlik'), html`<input class="mono" maxlength="32" spellcheck=${false} placeholder="ates_kilici" value=${c.id} onInput=${(x) => { put({ id: x.target.value.trim().toLowerCase() }); setE((o) => ({ ...o, typed: true })); }} />`)}
      ${field(t('Ad rengi'), html`<${Select} value=${c.color} options=${[['', t('Varsayılan')], ...COLORS.map((x) => [x, x])]} onChange=${(color) => put({ color })} />`, !be && c.type !== 'hud')}</div>
      ${field(t('Açıklama'), html`<textarea rows="3" placeholder=${t('Eşyanın altında görünen açıklama (her satır ayrı)')} value=${c.lore} onInput=${(x) => put({ lore: x.target.value })}></textarea>`, !be && c.type !== 'hud')}</${Card}>

    ${c.type === 'painting' && html`<${Card} title=${t('Tablo')} sub=${t('Resim, blok başına 16 piksele ölçeklenir')}><div class="row top"><span class="picture">${view.image ? html`<img src=${view.image} alt="" />` : t('Resim yok')}</span>
      <div class="stack grow"><div class="fields">${field(t('Genişlik (blok)'), html`<${Num} v=${c.width} min=${1} max=${16} on=${(w) => resize(Math.round(w), c.height)} />`)}${field(t('Yükseklik (blok)'), html`<${Num} v=${c.height} min=${1} max=${16} on=${(h) => resize(c.width, Math.round(h))} />`)}
        ${field(t('Ressam'), html`<input value=${c.author} onInput=${(x) => put({ author: x.target.value })} />`)}</div>
        <div class="row wrap"><${Button} kind="primary" onClick=${drawPainting}>${t('Tasarla…')}</${Button}><${Button} onClick=${choose}>${t('Resim Seç')}</${Button}></div></div></div></${Card}>`}

    ${c.type === 'disc' && html`<${Card} title=${t('Müzik Diski')} sub=${t("Newgrounds ID'si gir ya da kendi ses dosyanı seç")}>
      <form class="row wrap" onSubmit=${fetchSong}><input class="grow" inputmode="numeric" value=${song} onInput=${(x) => setSong(x.target.value)} placeholder=${t('Newgrounds ID (ör. 467339)')} aria-label="Newgrounds ID" /><${Button} type="submit" kind="primary" disabled=${!!busy}>${t('Getir')}</${Button}><${Button} disabled=${!!busy} onClick=${chooseSound}>${t('Ses Dosyası Seç')}</${Button}></form>
      <p role="status">${busy || (c.sound ? t('Ses hazır: {file} · {len} · kaynak: {src}', { file: c.sound, len: mmss(c.length), src: c.newgrounds ? `Newgrounds #${c.newgrounds}` : t('kendi dosyan') }) : t('Henüz ses yok.'))}</p>
      <div class="fields">${field(t('Sanatçı'), html`<input value=${c.artist} onInput=${(x) => put({ artist: x.target.value })} />`)}${field(t('Disk görünümü'), html`<${Select} value=${c.base} options=${DISCS.map((x) => [x, x])} onChange=${(base) => put({ base })} />`)}
        ${field(t('Karşılaştırıcı sinyali'), html`<${Num} v=${c.comparator} min=${1} max=${15} on=${(x) => put({ comparator: Math.round(x) })} />`)}</div>
      <${Toggle} label=${t('Bu ses dosyasını kullanma ve oyunculara dağıtma hakkım var')} title=${t('İşaretlenmeden disk paketlenmez ve paylaşılmaz. Telifli parçaları izinsiz dağıtma.')} checked=${c.rights_ok} onChange=${(rights_ok) => put({ rights_ok })} />
      <p class="muted">${t("Newgrounds'taki parçaların hakları sanatçılarına aittir. Yalnızca kullanma iznin olan parçaları ekle; sanatçının adı diskin açıklamasında görünür.")}</p>${texture}</${Card}>`}

    ${c.type === 'tool' && html`<${Card} title=${t('Alet / Silah')}><div class="fields">${field(t('Temel eşya'), html`<${ItemInput} s=${s} v=${c.base} first=${TOOLS} on=${(base) => put({ base })} />`, !be)}
        ${field(t('Saldırı hasarı'), html`<${Num} v=${c.damage} min=${0} max=${1000} step="0.5" on=${(damage) => put({ damage })} />`)}${field(t('Saldırı hızı'), html`<${Num} v=${c.speed} min=${0.1} max=${20} step="0.1" on=${(speed) => put({ speed })} />`, !be)}
        ${field(t('Dayanıklılık'), html`<${Num} v=${c.durability} min=${0} max=${100000} title=${t('0: temel eşyanınki')} on=${(x) => put({ durability: Math.round(x) })} />`)}${field(t('Kazma hızı bonusu'), html`<${Num} v=${c.mining} min=${0} max=${100} step="0.5" on=${(mining) => put({ mining })} />`)}</div>
      <div class="row wrap"><${Toggle} label=${t('Kırılmaz')} checked=${c.unbreakable} onChange=${(unbreakable) => put({ unbreakable })} /><${Toggle} label=${t('Büyülü parıltı')} checked=${c.glint} onChange=${(glint) => put({ glint })} /></div>
      ${!be && html`<${Enchants} c=${c} put=${put} all=${d.enchants} combat=${d.combat} />`}${texture}</${Card}>`}

    ${c.type === 'food' && html`<${Card} title=${t('Yiyecek')}><div class="fields">${field(t('Temel eşya'), html`<${ItemInput} s=${s} v=${c.base} first=${FOODS} on=${(base) => put({ base })} />`, !be)}
        ${field(t('Besin (açlık çubuğu, 2 = 1 but)'), html`<${Num} v=${c.nutrition} min=${0} max=${20} on=${(x) => put({ nutrition: Math.round(x) })} />`)}${field(t('Doygunluk'), html`<${Num} v=${c.saturation} min=${0} max=${20} step="0.1" on=${(saturation) => put({ saturation })} />`)}
        ${field(t('Yeme süresi (sn)'), html`<${Num} v=${c.seconds} min=${0.1} max=${30} step="0.1" on=${(seconds) => put({ seconds })} />`)}</div>
      <${Toggle} label=${t('Tokken de yenebilir')} checked=${c.always_eat} onChange=${(always_eat) => put({ always_eat })} />${!be && html`<${Effects} c=${c} put=${put} all=${d.effects} />`}${texture}</${Card}>`}

    ${c.type === 'hud' && html`<${Card} title="HUD" sub=${t('Oyuncuların ekranındaki kalp, açlık, zırh, hotbar gibi görsellerin yerine kendi resmin')}>
      ${field(t('Değiştirilecek parça'), html`<${Select} value=${c.sprite} options=${d.hud.map(([k, n, w, h]) => [k, `${t(n)}  (${w}×${h})`])} onChange=${(sprite) => put({ sprite })} />`)}
      <div class="row wrap"><span class="picture wide">${view.image ? html`<img src=${view.image} alt="" />` : t('Resim yok')}</span><${Button} kind="primary" onClick=${drawHud}>${t('Tasarla…')}</${Button}><${Button} onClick=${chooseHud}>${t('Resim Seç')}</${Button}></div>
      <p>${t('Boyut: {w}×{h} piksel', { w: hud[2], h: hud[3] })}</p>
      <p class="muted">${t('Resim parçanın boyutuna ya da tam katına (2×, 4×…) ölçeklenir; piksel sanatı için keskin büyütme kullanılır. Yalnızca kaynak paketine girer, veri paketi ve tarif gerekmez. Paketi kabul eden her oyuncunun ekranında görünür.')}</p></${Card}>`}

    ${c.type === 'block' && html`<${Card} title=${t('Blok')} sub=${t("Bedrock'ta mod olmadan yeni, yerleştirilebilir blok")}><div class="fields">${field(t('Kırma süresi (elle)'), html`<${Num} v=${c.hardness} min=${0} max=${100} step="0.5" on=${(hardness) => put({ hardness })} />`)}
        ${field(t('Işık (0-15)'), html`<${Num} v=${c.light} min=${0} max=${15} on=${(x) => put({ light: Math.round(x) })} />`)}</div>
      <p class="muted">${t('Tasarla… ekranında Blok görünümünü seçersen altı yüzün her biri ayrı boyanır; düz dokuda aynı doku altı yüze de gelir.')}</p>${texture}</${Card}>`}

    ${c.type !== 'hud' && html`<${Recipe} s=${s} c=${c} put=${put} />`}
    <${Card}><div class="row wrap"><${Button} kind="primary" disabled=${!e.dirty} onClick=${save}>${t('Kaydet')}</${Button}><${Button} kind="danger" onClick=${remove}>${t('Sil')}</${Button}><span class="grow"></span>
      ${c.type !== 'hud' && html`<form class="row wrap" onSubmit=${give}><input list="give-to" value=${who} placeholder=${t('Oyuncu')} aria-label=${t('Oyuncu')} spellcheck=${false} onInput=${(x) => setWho(x.target.value)} /><datalist id="give-to">${[...names, '@a'].map((n) => html`<option key=${n} value=${n} />`)}</datalist>
        <${Button} type="submit" kind="info" disabled=${!who.trim() || s.state !== 'running'}>${t('Oyuncuya Ver')}</${Button}></form>`}</div></${Card}>`;
}

const full = (c) => ({ id: '', name: '', color: '', lore: '', ...START[c.type], ...c, recipe: { enabled: false, count: 1, ...c.recipe, grid: Array.from({ length: 9 }, (_, i) => plain(c.recipe?.grid?.[i] ?? '')) } });

export function ContentPage({ s }) {
  const [d, setD] = useState(null);
  const [e, setE] = useState(null);
  const [stale, setStale] = useState(false); // kaydedildi ama paketlenmedi
  const now = useRef();
  now.current = e;
  const show = async (c) => {
    const view = (await call('server.content_files', { server: s.id, id: c.id }).catch(error)) || {};
    setE({ old: c.id, c: full(c), files: {}, view });
  };
  useEffect(() => {
    call('server.content', { server: s.id }).then((r) => {
      setD(r);
      if (r.items[0]) show(r.items[0]);
    }, error);
  }, [s.id]);
  if (!d) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;

  const leave = async () => !now.current?.dirty || ask(t('Onay'), t('Kaydedilmemiş değişiklikler var. Vazgeçilsin mi?'), { danger: true });
  const pick = async (c) => c.id !== e?.old && (await leave()) && show(c);
  const add = async (type) => {
    if (!(await leave())) return;
    setE({ old: '', c: full({ type }), files: {}, view: {}, dirty: true });
    setTimeout(() => document.getElementById('c-name')?.focus());
  };
  const save = async () => {
    const x = now.current;
    const files = Object.fromEntries(Object.entries(x.files).filter(([, v]) => v));
    const item = { ...x.c, name: x.c.name.trim() };
    if (item.enchants) item.enchants = item.enchants.filter(([n]) => n);
    if (item.effects) item.effects = item.effects.filter(([n]) => n);
    try {
      const r = await call('server.content_save', { server: s.id, old: x.old, item, files });
      setD(r);
      setStale(true);
      setE((o) => ({ ...o, old: item.id, c: full(r.items.find((i) => i.id === item.id)), files: {}, dirty: false }));
      return true;
    } catch (err) {
      await warn(t('İçerik Editörü'), err.message);
      return false;
    }
  };
  const remove = async () => {
    if (!(await ask(t('Onay'), t("'{name}' silinsin mi?", { name: e.c.name || '?' }), { danger: true }))) return;
    if (e.old) {
      try {
        setD(await call('server.content_delete', { server: s.id, id: e.old }));
      } catch (x) {
        return error(x);
      }
      setStale(true);
    }
    setE(null);
  };
  const build = async () => {
    const x = now.current;
    if (x?.dirty && (x.old || x.c.id) && !(await save())) return;
    const r = await call('server.content_build', { server: s.id });
    const title = t('Paketler');
    if (r.problem) return warn(title, `${r.problem.name}: ${r.problem.text}`);
    setStale(false);
    setD(await call('server.content', { server: s.id }));
    const say = [];
    if (r.bedrock) {
      say.push(t("Bedrock add-on'u oluşturuldu ve dünyada açıldı: {n} içerik.", { n: r.count }));
      if (r.skipped.length) say.push(t("Atlananlar (dokusu yok ya da Bedrock'ta desteklenmiyor): {list}", { list: r.skipped.join(', ') }));
      for (const [name, empty, part] of r.faces) {
        if (empty) say.push(t('{name}: boyanmamış {n} yüze ana doku kondu.', { name, n: empty }));
        if (part) say.push(t('{name}: {n} yüz yarım boyalı; boş pikseller oyunda saydam görünür. Tasarla… ekranında tamamlayabilirsin.', { name, n: part }));
      }
      say.push(t('Değişiklikler sunucu yeniden başlayınca gelir; oyuncular girerken paketi kendileri indirir.'));
    } else {
      say.push(t('Veri paketi oluşturuldu.'));
      if (r.pack) say.push(r.shared ? t('Kaynak paketi yenilendi ve paylaşılıyor.') : t('Kaynak paketi hazır: {file}', { file: 'spypaper_resourcepack.zip' }));
      if (r.live) say.push(t('Canlı eklendi: aletler, yiyecekler, tarifler ve HUD sunucu kapanmadan geldi.'));
      if (r.pushed) say.push(t('Yeni kaynak paketi çevrimiçi oyunculara gönderildi; ekranlarında kabul etmeleri yeterli.'));
      if (r.restart) say.push(t('Tablolar ve müzik diskleri oyunun kayıt listesine eklendiği için yalnızca sunucu yeniden başlayınca görünür.'));
    }
    return info(title, say.join('\n'));
  };
  const note = d.bedrock || d.supported ? '' : d.mc ? t('İçerik editörü için sunucu en az Minecraft {v} olmalı.', { v: '1.21' }) : t('Sunucunun Minecraft sürümü bilinmiyor; sunucuyu bir kez başlatınca belirlenir.');
  const menu = (d.bedrock ? BEDROCK : JAVA).map((k) => ({ text: t(TYPES[k][0]), icon: TYPES[k][1], onClick: () => add(k) }));
  const draft = e && !e.old && e.c;
  return html`${note && html`<p class="warn">${note}</p>`}<div class="content-page"><${Card} title=${t('İçerikler')} actions=${html`<${MenuButton} kind="primary" items=${menu}>${t('Yeni ▾')}</${MenuButton}>`}>
      <div class="hits">${[...d.items, ...(draft ? [draft] : [])].map((c) => html`<button type="button" key=${c === draft ? '+' : c.id} aria-pressed=${c === draft || c.id === e?.old} onClick=${() => c !== draft && pick(c)}><${Icon} name=${TYPES[c.type]?.[1] ?? 'file'} size=${18} />
        <span class="grow"><b>${c.name || '…'}</b><small class="muted"> · ${t(TYPES[c.type]?.[0] ?? c.type)}</small></span></button>`)}</div>
      ${!d.bedrock && html`<p class="muted">${t('Yeni blok eklenemez; veri paketleri yalnızca tablo, müzik diski ve var olan eşyaların değiştirilmiş hallerini ekleyebilir.')}</p>`}</${Card}>
    <div class="stack">${e ? html`<${Editor} key=${e.old || e.c.type} s=${s} d=${d} e=${e} setE=${setE} save=${save} remove=${remove} />` : html`<${Empty} icon="paperclip" title=${t('Soldan bir içerik seç ya da yenisini ekle.')} />`}
      <${Packs} s=${s} d=${d} setD=${setD} dirty=${stale} build=${build} /></div></div>`;
}
