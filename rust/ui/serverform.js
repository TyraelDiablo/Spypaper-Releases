// Sunucu ekle / düzenle penceresi.
import { html, useEffect, useRef, useState } from './vendor/preact.js';
import { call, desktop, native } from './api.js';
import { t } from './i18n.js';
import { S, loadServers } from './state.js';
import { Button, Icon, Select, Toggle } from './widgets.js';
import { Frame, ask, error, open } from './dialogs.js';

const LEVEL_INFO = ['Tüm komutlar serbest.', 'Tehlikeli komutlar onay ister.', 'Tehlikeli komutlar engellenir, diğer komutlar onay ister.',
  'Salt okunur: komut gönderilemez, eklenti ve ayarlar değiştirilemez.'];
export const levels = () => S.boot.safe_levels.map((n, i) => ({ value: i, name: t(n), info: t(LEVEL_INFO[i]) }));

/** Tarayıcıda klasör seçici: panelin çalıştığı bilgisayarın klasörleri. */
function Browser({ start, done }) {
  const [at, setAt] = useState(null);
  const load = (path) => call('browse', { path }).then(setAt, error);
  useEffect(() => { load(start); }, []);
  return html`<${Frame} title=${t('Klasör Seç')} onClose=${() => done(null)} footer=${html`<${Button} onClick=${() => done(null)}>${t('İptal')}</${Button}>
      <${Button} kind="primary" disabled=${!at?.path} onClick=${() => done(at.path)}>${t('Bu Klasörü Seç')}</${Button}>`}>
    <p class="muted path"><bdi>${at?.path || t('Bilgisayar')}</bdi></p>
    <div class="folders">${at?.parent != null && html`<button type="button" onClick=${() => load(at.parent)}><${Icon} name="chevron-up" />..</button>`}
      ${at?.dirs.map(([name, path]) => html`<button type="button" key=${path} onClick=${() => load(path)}><${Icon} name="folder-open" />${name}</button>`)}</div>
  </${Frame}>`;
}

export const pickFolder = (start, title = t('Minecraft Sunucu Klasörünü Seçin')) => (desktop ? native('pick_folder', { start, title })
  : open((done) => html`<${Browser} start=${start} done=${done} />`));

function Form({ s, done }) {
  const [f, setF] = useState({
    name: s?.name ?? '', path: s?.path ?? '', jar_name: s?.jar_name ?? '', java_path: s?.java_path ?? 'java',
    ram_min: s?.ram_min ?? '2G', ram_max: s?.ram_max ?? '4G', safe_mode: s?.safe_mode ?? 0, pin_on: !!s?.pin, pin: '', pin2: '',
  });
  const [found, setFound] = useState(null);
  const [busy, setBusy] = useState(false);
  const put = (key) => (e) => setF((o) => ({ ...o, [key]: e?.target ? e.target.value : e }));
  const latest = useRef(0);
  useEffect(() => {
    if (!f.path.trim()) return setFound(null);
    const mine = ++latest.current;
    const wait = setTimeout(() => call('detect', { path: f.path }).then((r) => {
      if (mine !== latest.current) return;
      setFound(r);
      setF((o) => (r.jars.length && !r.jars.includes(o.jar_name) ? { ...o, jar_name: r.jars[0] } : o));
    }), 250);
    return () => clearTimeout(wait);
  }, [f.path]);
  const browse = async () => {
    const d = await pickFolder(f.path).catch(error);
    if (typeof d === 'string') setF((o) => ({ ...o, path: d, name: o.name.trim() || d.split(/[\\/]/).filter(Boolean).at(-1) || '' }));
  };
  const save = async (e) => {
    e.preventDefault();
    if (f.pin_on && f.pin !== f.pin2) return error(t("PIN'ler eşleşmiyor."));
    if (found?.exists && !found.jars.length && !found.software
      && !(await ask(t('Onay'), t('Klasörde .jar dosyası bulunamadı. Yine de kaydedilsin mi?')))) return;
    setBusy(true);
    try {
      const { pin2, ...fields } = f;
      fields.name = f.name.trim() || f.path.split(/[\\/]/).filter(Boolean).at(-1) || '';
      const r = await call(s ? 'server.edit' : 'add', s ? { server: s.id, ...fields } : fields);
      await loadServers();
      done(r);
    } catch (x) {
      setBusy(false);
      error(x);
    }
  };
  const what = !f.path.trim() || !found ? '' : !found.exists ? t('Klasör bulunamadı')
    : found.software || found.version ? t('Bulundu: {info}', { info: [found.software, found.version].filter(Boolean).join(' ') })
      : found.jars.length ? t('{n} jar dosyası bulundu', { n: found.jars.length }) : t('Bu klasörde .jar dosyası yok');
  const title = s ? t('Sunucuyu Düzenle') : t('Sunucu Ekle');
  return html`<${Frame} title=${title} onClose=${() => done(null)} footer=${html`<${Button} onClick=${() => done(null)}>${t('İptal')}</${Button}>
      <${Button} kind="primary" type="submit" form="server-form" disabled=${busy || !f.path.trim()}>${s ? t('Kaydet') : t('Ekle')}</${Button}>`}>
    <p class="muted">${t("Sunucunun klasörünü seç: server.jar, Paper/Purpur/Fabric jar'ı ya da Forge/NeoForge kurulumu otomatik algılanır.")}</p>
    <form id="server-form" class="form" onSubmit=${save}>
      <label for="sf-name">${t('Ad')}</label><input id="sf-name" value=${f.name} onInput=${put('name')} placeholder=${t('örn. Survival Sunucusu')} />
      <label for="sf-path">${t('Klasör')}</label><div><div class="row"><input id="sf-path" class="grow" value=${f.path} onInput=${put('path')} spellcheck=${false} />
        <${Button} onClick=${browse}>${t('Gözat')}</${Button}></div>${what && html`<p class="muted">${what}</p>`}</div>
      <label for="sf-jar">${t('Jar dosyası')}</label><input id="sf-jar" list="jars" value=${f.jar_name} onInput=${put('jar_name')} spellcheck=${false} />
      <datalist id="jars">${found?.jars.map((j) => html`<option key=${j} value=${j} />`)}</datalist>
      <label for="sf-java">${t('Java')}</label><input id="sf-java" value=${f.java_path} onInput=${put('java_path')} spellcheck=${false} />
      <label for="sf-ram">${t('RAM (min / max)')}</label><div class="row"><input id="sf-ram" value=${f.ram_min} onInput=${put('ram_min')} /><input aria-label=${t('RAM (min / max)')} value=${f.ram_max} onInput=${put('ram_max')} /></div>
      <h3>${t('Güvenlik')}</h3>
      <label for="sf-safe">${t('Güvenli mod')}</label><${Select} id="sf-safe" value=${f.safe_mode} onChange=${put('safe_mode')} options=${levels().map((l) => [l.value, `${l.name} — ${l.info}`])} />
      <span></span><${Toggle} label=${t('Paneli açarken PIN iste')} checked=${f.pin_on} onChange=${put('pin_on')} />
      ${f.pin_on && html`<label for="sf-pin">${t('PIN')}</label><div><div class="row"><input id="sf-pin" type="password" inputmode="numeric" maxlength="12" autocomplete="new-password" placeholder=${t('Yeni PIN (4-12 rakam)')} value=${f.pin} onInput=${put('pin')} />
        <input type="password" inputmode="numeric" maxlength="12" autocomplete="new-password" aria-label=${t('PIN tekrar')} placeholder=${t('PIN tekrar')} value=${f.pin2} onInput=${put('pin2')} /></div>
        ${s?.pin && html`<p class="muted">${t('PIN ayarlı. Değiştirmek için yeni PIN yaz, aynı kalsın istiyorsan boş bırak.')}</p>`}</div>`}
    </form></${Frame}>`;
}

/** Yeni sunucu (s verilmezse) ya da düzenleme; kaydedilen sunucuyu, vazgeçilirse null döndürür. */
export const serverForm = (s) => open((done) => html`<${Form} s=${s} done=${done} />`);
