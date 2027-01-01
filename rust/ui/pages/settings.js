// Sunucu Ayarları: logo ve MOTD, panel ayarları, dünya sınırı, server.properties.
import { html, useEffect, useRef, useState } from '../vendor/preact.js';
import { call } from '../api.js';
import { t } from '../i18n.js';
import { S, loadServers, running } from '../state.js';
import { Button, Card, Empty, Select, Toggle } from '../widgets.js';
import { error, info, warn } from '../dialogs.js';
import { sendCommand } from '../actions.js';
import { javaManager } from '../java.js';
import { AGES, Motd, splitAge, withAge } from '../motd.js';

const FIELDS = ['java_path', 'jar_name', 'ram_min', 'ram_max', 'java_args', 'bluemap_url', 'backup_keep', 'auto_restart'];
const isBool = (v) => /^(true|false)$/i.test(v);

const num = (v, digits = 0) => v.toLocaleString(document.documentElement.lang, { maximumFractionDigits: digits });
/** Blok sayısının gerçek uzunluğu (1 blok = 1 metre). */
const length = (n) => (S.settings.units === 'imperial' ? `${num(n * 3.28084)} ft` : n < 1000 ? `${num(n)} m` : `${num(n / 1000, 2)} km`);

/** Resmi 64×64 PNG yapar (oranı korunur); base64 döndürür. */
async function iconOf(file) {
  const img = await createImageBitmap(file);
  const c = Object.assign(document.createElement('canvas'), { width: 64, height: 64 });
  const k = Math.min(64 / img.width, 64 / img.height);
  const [w, h] = [img.width * k, img.height * k];
  const g = c.getContext('2d');
  g.imageSmoothingEnabled = k < 1; // küçük piksel resim büyürken bulanıklaşmasın
  g.imageSmoothingQuality = 'high';
  g.drawImage(img, (64 - w) / 2, (64 - h) / 2, w, h);
  return c.toDataURL('image/png').split(',')[1];
}

const BORDER = { mode: 'corners', dimension: 'minecraft:overworld', seconds: 0, x1: -500, z1: -500, x2: 500, z2: 500, cx: 0, cz: 0, radius: 500 };
const DIMENSIONS = [['minecraft:overworld', 'Overworld'], ['minecraft:the_nether', 'Nether'], ['minecraft:the_end', 'End']];

function BorderCard({ s, d }) {
  const [f, setF] = useState({ ...BORDER, ...d.border });
  const put = (key) => (v) => setF((o) => ({ ...o, [key]: v?.target ? v.target.value : v }));
  const n = (key) => Number(f[key]) || 0;
  const [max, biggest] = d.border_max;
  const corners = f.mode === 'corners';
  const [w, h] = corners ? [Math.abs(n('x2') - n('x1')), Math.abs(n('z2') - n('z1'))] : [n('radius') * 2, n('radius') * 2];
  const b = { x: corners ? (n('x1') + n('x2')) / 2 : n('cx'), z: corners ? (n('z1') + n('z2')) / 2 : n('cz'), size: Math.max(w, h) };
  const words = ({ x, z, size }) => ({ cx: num(x, 1), cz: num(z, 1), size: num(size, 1), real: length(size),
    x0: num(x - size / 2, 1), x1: num(x + size / 2, 1), z0: num(z - size / 2, 1), z1: num(z + size / 2, 1) });
  const now = d.border_now && { x: d.border_now[0], z: d.border_now[1], size: d.border_now[2] };

  const send = async (remove) => {
    const form = Object.fromEntries(Object.entries(BORDER).map(([k, v]) => [k, typeof v === 'number' ? n(k) : f[k]]));
    try {
      const commands = await call('server.border', { server: s.id, remove, dimension: f.dimension, seconds: n('seconds'), ...b, form });
      if (s.state !== 'running') return warn(t('Dünya Sınırı'), t('Dünya sınırı sunucu çalışırken uygulanır. Önce sunucuyu başlat.'));
      for (const c of commands) if (!(await sendCommand(s, c))) return;
      info(t('Dünya Sınırı'), remove ? t('Sınır kaldırıldı.') : t('Sınır uygulandı: {size}×{size} blok ({real}), merkez {cx}, {cz}.', words(b)));
    } catch (e) {
      error(e);
    }
  };
  const field = (key, label, more = {}) => html`<label class="field">${label}<input type="number" step="any" min=${-max} max=${max} value=${f[key]} onInput=${put(key)} ...${more} /></label>`;
  return html`<${Card} title=${t('Dünya Sınırı')} sub=${t('Köşe koordinatlarını (X ve Z) gir; sınır bu alanı kapsayan kare olarak çizilir.')}>
    <div class="fields"><label class="field">${t('Biçim')}<${Select} value=${f.mode} options=${[['corners', t('İki köşe')], ['center', t('Merkez ve yarıçap')]]} onChange=${put('mode')} /></label>
      <label class="field">${t('Dünya')}<${Select} value=${f.dimension} options=${DIMENSIONS.map(([k, v]) => [k, t(v)])} onChange=${put('dimension')} /></label>
      ${field('seconds', t('Geçiş süresi') + ` (${t('sn')})`, { min: 0, max: 86400, step: 1 })}</div>
    <div class="fields">${corners ? html`${field('x1', t('1. köşe') + ' X')}${field('z1', t('1. köşe') + ' Z')}${field('x2', t('2. köşe') + ' X')}${field('z2', t('2. köşe') + ' Z')}`
      : html`${field('cx', t('Merkez') + ' X')}${field('cz', t('Merkez') + ' Z')}${field('radius', t('Yarıçap'), { min: 1, max: biggest / 2 })}`}</div>
    <p class="muted pre">${b.size < 1 ? t('Köşeler aynı olamaz.') : t('Merkez {cx}, {cz} · {size}×{size} blok ({real}) · X {x0}…{x1}, Z {z0}…{z1}', words(b))
      + (w !== h ? '\n' + t('Sınır her zaman karedir: alanı kapsamak için uzun kenar kullanıldı.') : '')}</p>
    <div class="row wrap"><${Button} kind="primary" disabled=${b.size < 1} onClick=${() => send(false)}>${t('Sınırı Uygula')}</${Button}><${Button} onClick=${() => send(true)}>${t('Sınırı Kaldır')}</${Button}></div>
    <p class="muted">${!now ? t('Kayıtlı sınır okunamadı (dünya henüz oluşmadı ya da bu sürümde farklı).') : now.size >= biggest ? t('Şu an: sınır yok.')
      : t('Son kaydedilen sınır (Overworld): merkez {cx}, {cz} · {size} blok ({real}) · X {x0}…{x1}, Z {z0}…{z1}', words(now))}</p>
  </${Card}>`;
}

export function SettingsPage({ s }) {
  const [d, setD] = useState(null);
  const [f, setF] = useState({});
  const [props, setProps] = useState({});
  const [query, setQuery] = useState('');
  const [busy, setBusy] = useState(false);
  const file = useRef();
  const load = async () => {
    const v = await call('server.settings', { server: s.id });
    setD(v);
    setF(Object.fromEntries(FIELDS.map((k) => [k, v[k]])));
    setProps(Object.fromEntries(v.props ?? []));
  };
  useEffect(() => { load().catch(error); }, [s.id]);
  if (!d) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;

  const put = (key) => (v) => setF((o) => ({ ...o, [key]: v?.target ? v.target.value : v }));
  const prop = (key, v) => setProps((o) => ({ ...o, [key]: v }));
  const changed = {
    ...Object.fromEntries(FIELDS.filter((k) => String(f[k]) !== String(d[k])).map((k) => [k, k === 'backup_keep' ? Number(f[k]) || 0 : f[k]])),
    props: Object.fromEntries((d.props ?? []).filter(([k, v]) => props[k] !== v).map(([k]) => [k, props[k]])),
  };
  const dirty = Object.keys(changed).length > 1 || Object.keys(changed.props).length > 0;
  const save = async (e) => {
    e.preventDefault();
    setBusy(true);
    try {
      await call('server.save_settings', { server: s.id, ...changed });
      await load();
      info(t('Sunucu Ayarları'), t('Ayarlar kaydedildi.') + (running(s) ? '\n' + t('Değişiklik sunucu yeniden başlatılınca geçerli olur.') : ''));
    } catch (x) {
      error(x);
    }
    setBusy(false);
  };
  const pickJava = async () => {
    if (!(await javaManager(s))) return;
    const v = await call('server.settings', { server: s.id });
    setD((o) => ({ ...o, java_path: v.java_path }));
    put('java_path')(v.java_path);
  };
  const setIcon = async (e) => {
    const [img] = e.target.files;
    e.target.value = '';
    if (!img) return;
    try {
      const png = await iconOf(img).catch(() => { throw new Error(t('Bu dosya bir resim değil.')); });
      await call('server.set_icon', { server: s.id, png });
      setD((o) => ({ ...o, icon: `data:image/png;base64,${png}` }));
      await loadServers();
    } catch (x) {
      error(x);
    }
  };
  const motd = props.motd;
  const q = query.trim().toLowerCase();
  const shown = (d.props ?? []).filter(([k]) => k.toLowerCase().includes(q));
  const text = (key, label, more) => html`<label for=${'st-' + key}>${label}</label><input id=${'st-' + key} spellcheck=${false} autocomplete="off" value=${f[key]} onInput=${put(key)} ...${more} />`;
  return html`<form class="stack" onSubmit=${save}>
    <div class="columns"><${Card} title=${t('Görsel Kimlik')} sub=${t('Sunucu listesinde görünen logo (64×64 PNG)')}>
        <div class="row"><div class="server-icon">${d.icon ? html`<img src=${d.icon} alt="" />` : html`<span class="muted small">${t('yok')}</span>`}</div>
          <${Button} onClick=${() => file.current.click()}>${t('Logo Değiştir')}</${Button}><input type="file" accept="image/*" hidden ref=${file} onChange=${setIcon} /></div>
        ${motd !== undefined && html`<label class="field" title=${t("Sunucu listesinde açıklamanın (MOTD) başına renkli bir etiket ekler, ör. [13+]. Kaydet'e basınca server.properties'e yazılır.")}>${t('Yaş etiketi')}
            <${Select} value=${splitAge(motd)[0]} options=${[['', t('Yok')], ...AGES.map((a) => [a, a])]} onChange=${(a) => prop('motd', withAge(a, motd))} /></label>
          <div title=${t('Sunucu listesinde MOTD böyle görünür')}><${Motd} text=${motd} /></div>`}</${Card}>
      <${Card} title=${t('Panel Ayarları')} sub=${t('Sunucunun nasıl başlatılacağı')}><div class="form">
        <label for="st-java_path">${t('Java')}</label><div class="row"><input id="st-java_path" class="grow" spellcheck=${false} value=${f.java_path} onInput=${put('java_path')} />
          <${Button} title=${t("Bu sunucuya uygun Java'yı seç ya da indir")} onClick=${pickJava}>${t('Java Yöneticisi')}</${Button}></div>
        ${text('jar_name', t('Jar dosyası'), { list: 'st-jars' })}<datalist id="st-jars">${d.jars.map((j) => html`<option key=${j} value=${j} />`)}</datalist>
        <label for="st-ram_min">${t('RAM (min / max)')}</label><div class="row"><input id="st-ram_min" class="grow" value=${f.ram_min} onInput=${put('ram_min')} /><input id="st-ram_max" class="grow" aria-label=${t('En fazla RAM')} value=${f.ram_max} onInput=${put('ram_max')} /></div>
        ${text('java_args', t('Ek Java parametreleri'), { placeholder: t('İsteğe bağlı, ör. {a}', { a: '-XX:+UseG1GC' }),
          title: t("Sunucu başlarken Java'ya verilir. RAM ve jar'ı buraya yazma. Boşluk içeren yolları tırnak içine al. Ne yaptığını bilmediğin parametreleri ekleme.") })}
        ${text('bluemap_url', t('BlueMap adresi'))}
        ${text('backup_keep', t('Saklanacak yedek'), { type: 'number', min: 0, max: 999, title: t('Yeni yedek alınınca en eski yedekler silinir') + ` (0: ${t('Sınırsız')})` })}</div>
        <${Toggle} label=${t('Çökünce otomatik yeniden başlat')} title=${t('Sunucu durdurulmadan kapanırsa 10 saniye sonra yeniden başlatılır. 10 dakikada 3 kez çökerse durur.')} checked=${f.auto_restart} onChange=${put('auto_restart')} /></${Card}></div>
    <${BorderCard} s=${s} d=${d} />
    <${Card} title="server.properties" sub=${t('Değişikliklerin çoğu sunucu yeniden başlatılınca geçerli olur')}
      actions=${html`<input type="search" value=${query} onInput=${(e) => setQuery(e.target.value)} placeholder=${t('Ayar ara…')} aria-label=${t('Ayar ara…')} onKeyDown=${(e) => e.key === 'Enter' && e.preventDefault()} />`}>
      ${d.props ? html`<div class="props">${shown.map(([k, old]) => html`<label key=${k} class="prop ${props[k] !== old ? 'changed' : ''}"><span class="mono muted">${k}</span>
          ${isBool(old) ? html`<${Toggle} checked=${props[k].toLowerCase() === 'true'} onChange=${(v) => prop(k, (v ? 'true' : 'false') === old.toLowerCase() ? old : String(v))} />`
            : html`<input class="mono" spellcheck=${false} autocomplete="off" value=${props[k]} onInput=${(e) => prop(k, e.target.value)} />`}</label>`)}</div>`
        : html`<p class="muted">${t('server.properties bulunamadı. Sunucuyu bir kez başlatın.')}</p>`}</${Card}>
    <p class="muted">${t('Yapı Yüksekliği, Oyunculara Giden Mesajlar ve Lisanssız oyuncular kartları sonraki derlemelerde gelecek.')}</p>
    <div class="save-bar"><${Button} disabled=${!dirty || busy} onClick=${() => load().catch(error)}>${t('Geri Al')}</${Button}>
      <${Button} kind="primary" type="submit" disabled=${!dirty || busy}>${t('Kaydet')}</${Button}></div>
  </form>`;
}
