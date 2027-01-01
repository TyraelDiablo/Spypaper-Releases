// Hazır haritalar ve kendi haritanı içe aktarma: yeni sunucuda ve Tehlikeli Bölge'de kullanılır.
import { html, useEffect, useState } from './vendor/preact.js';
import { call, upload } from './api.js';
import { t } from './i18n.js';
import { Button, Icon } from './widgets.js';
import { Frame, error, open } from './dialogs.js';
import { pickFile } from './copies.js';
import { pickFolder } from './serverform.js';

const key = (v) => [...(v.match(/\d+/g) ?? []).slice(0, 3).map(Number), 0, 0, 0].slice(0, 3);
/** Eski dünya yeni sürümde açılır, tersi olmaz. */
const fits = (map, mc) => {
  if (!map || !mc) return true;
  const [a, b] = [key(map), key(mc)];
  const i = a.findIndex((n, k) => n !== b[k]);
  return i < 0 || b[i] > a[i];
};

/** value: seçilen harita {id | upload | path, name, mc} ya da null. mc: sunucunun Minecraft sürümü. */
export function MapPicker({ mc, value, onChange }) {
  const [list, setList] = useState(null); // null: alınıyor, metin: hata
  const [own, setOwn] = useState(null);
  const [pics, setPics] = useState({});
  const [busy, setBusy] = useState('');
  const load = async () => {
    setList(null);
    try {
      const all = await call('maps');
      setList(all);
      if (all[0] && !own) onChange(all[0]);
      for (const m of all) call('map_image', { id: m.id }).then((src) => setPics((o) => ({ ...o, [m.id]: src })), () => {});
    } catch (e) {
      setList(t('Harita listesi alınamadı: {e}', { e: e.message }));
    }
  };
  useEffect(() => { load(); }, []);
  const take = (m, desc) => {
    const x = { ...m, desc: t('İçe aktarılan harita: {path}', { path: desc }) };
    setOwn(x);
    onChange(x);
  };
  const zip = async () => {
    const f = await pickFile('.zip,.mcworld');
    if (!f) return;
    setBusy(t('{name} yükleniyor…', { name: f.name }));
    try {
      take(await upload('-', new File([f], f.name.replace(/\.[^.]*$/, '') + '.spymap')), f.name);
    } catch (e) {
      error(e);
    }
    setBusy('');
  };
  const folder = async () => {
    const path = await pickFolder('', t('Dünya klasörünü seç (içinde level.dat olan)')).catch(error);
    if (typeof path === 'string') call('map_own', { path }).then((m) => take({ ...m, path }, path), error);
  };
  const all = [...(own ? [own] : []), ...(Array.isArray(list) ? list : [])];
  const v = value;
  return html`<div class="stack maps"><div class="row wrap"><span class="muted grow" role="status">${busy || (list === null ? t('Haritalar alınıyor…') : typeof list === 'string' ? list : all.length ? t('{n} harita', { n: all.length }) : t('Henüz harita yok.'))}</span>
      ${typeof list === 'string' && html`<${Button} onClick=${load}>${t('Yeniden dene')}</${Button}>`}</div>
    ${all.length > 0 && html`<div class="map-cards" role="radiogroup">${all.map((m) => html`<button type="button" role="radio" key=${m.id ?? 'own'} aria-checked=${m === v || (m.id && m.id === v?.id)} onClick=${() => onChange(m)}>
      <span class="pic" style=${pics[m.id] && { backgroundImage: `url("${pics[m.id]}")` }}>${!m.id && html`<${Icon} name="folder-open" size=${34} />`}</span><b>${m.name}</b></button>`)}</div>`}
    ${v && html`<p>${v.desc}</p><p class="muted">${t('Minecraft {v} ve sonrası', { v: v.mc || '?' })}${v.size > 0 && ` · ${(v.size / 1048576).toFixed(1)} MB`}</p>
      ${!fits(v.mc, mc) && html`<p class="danger">${t('Bu harita Minecraft {v} ile yapıldı; seçili sürümde açılmaz. Sürümü {v} ya da daha yeni yap.', { v: v.mc })}</p>`}`}
    <div class="row wrap"><${Button} disabled=${!!busy} onClick=${zip}>${t("Zip'ten İçe Aktar…")}</${Button}><${Button} disabled=${!!busy} onClick=${folder}>${t('Klasörden İçe Aktar…')}</${Button}></div></div>`;
}
export const mapArg = (m) => m && { id: m.id, upload: m.upload, path: m.path };

function Pick({ mc, done }) {
  const [map, setMap] = useState(null);
  return html`<${Frame} title=${t('Dünyayı Taslakla Değiştir')} wide onClose=${() => done(null)} footer=${html`<${Button} onClick=${() => done(null)}>${t('İptal')}</${Button}>
      <${Button} kind="primary" disabled=${!map || !fits(map.mc, mc)} onClick=${() => done(map)}>${t('Devam')}</${Button}>`}><${MapPicker} mc=${mc} value=${map} onChange=${setMap} /></${Frame}>`;
}
export const pickMap = (mc) => open((done) => html`<${Pick} mc=${mc} done=${done} />`);
