// Spypaper Language Wizard: arayüzü başka bir dile çevirme.
import { html, useEffect, useMemo, useRef, useState } from './vendor/preact.js';
import { call, desktop, native, watch } from './api.js';
import { aiSettings } from './ai.js';
import { fold, t } from './i18n.js';
import { S, update } from './state.js';
import { Button, Progress, Select, Tabs } from './widgets.js';
import { gameFiles } from './gamefiles.js';
import { Frame, ask, error, open } from './dialogs.js';

const BATCH = 40; // bir istekte yapay zekâya gönderilen metin
const SHOWN = 300; // listede aynı anda çizilen satır
/** Spypaper dil kodu -> Minecraft dil kodu: de_AT -> de_at, ja -> ja_jp */
const mcCode = (c) => (!c || c.includes('_') ? c : `${c}_${{ ja: 'jp', ko: 'kr', uk: 'ua', ar: 'sa', en: 'us' }[c] ?? c}`);
const slots = (s) => [...new Set(s.match(/\{[a-zA-Z_]\w*\}/g) ?? [])].sort().join();

function Wizard({ d, done }) {
  const options = [...d.mine.map(([c, n]) => [c, `${n} (${c})`]), ...d.suggested.filter(([c]) => !d.mine.some(([m]) => m === c)).map(([c, n]) => [c, t('Yeni: {name}', { name: `${n} (${c})` })]),
    ['', t('Başka bir dil (kodu kendin yaz)')]];
  const [pick, setPick] = useState(options[0][0]);
  const [code, setCode] = useState('');
  const [name, setName] = useState('');
  const [rows, setRows] = useState([]);
  const [text, setText] = useState({}); // anahtar -> çeviri
  const [dirty, setDirty] = useState({});
  const [only, setOnly] = useState(true);
  const [q, setQ] = useState('');
  const [cur, setCur] = useState(0);
  const [msg, setMsg] = useState(null);
  const [job, setJob] = useState(null);
  const going = useRef(false);
  const box = useRef();
  const changed = Object.keys(dirty).length > 0;

  const load = async (c) => {
    try {
      const r = await call('wizard', { code: c || 'en_GB' });
      setRows(r.rows);
      setText(c ? Object.fromEntries(r.rows.map(([k, , v]) => [k, v])) : {});
      setDirty({});
      setCode(c);
      setName(c ? r.name ?? [...d.mine, ...d.suggested].find(([x]) => x === c)?.[1] ?? '' : '');
      setCur(0);
      setMsg(null);
    } catch (e) {
      error(e);
    }
  };
  useEffect(() => { load(pick); }, [pick]);

  const list = useMemo(() => {
    const want = fold(q.trim());
    // düzenlenmekte olan metin çevrilince listeden hemen kaybolmasın
    return rows.filter(([k, en, old]) => (!only || !old || k in dirty) && (!want || fold(`${en}\n${k}\n${text[k] ?? ''}`).includes(want)));
  }, [rows, q, only]);
  const row = list[Math.min(cur, list.length - 1)];
  const count = rows.filter(([k]) => text[k]).length;
  const bad = row && text[row[0]] && slots(row[1]) !== slots(text[row[0]]);
  const edit = (v) => {
    setText((o) => ({ ...o, [row[0]]: v }));
    setDirty((o) => ({ ...o, [row[0]]: 1 }));
  };
  const step = (n) => {
    setCur((i) => Math.max(0, Math.min(list.length - 1, i + n)));
    box.current?.focus();
  };
  useEffect(() => { document.querySelector('.wizard .on')?.scrollIntoView({ block: 'nearest' }); }, [cur]);
  const save = async () => {
    try {
      const r = await call('wizard_save', { code: code.trim(), name: name.trim(), texts: Object.fromEntries(Object.keys(dirty).map((k) => [k, text[k]])) });
      setDirty({});
      setMsg(['accent', t('Kaydedildi: {file}', { file: r.file })]);
      update({ boot: { ...S.boot, languages: r.languages } });
      return true;
    } catch (e) {
      setMsg(['danger', e.message]);
      return false;
    }
  };
  const translate = async (keys) => {
    if (!code.trim()) return setMsg(['danger', t('Önce dil kodunu yaz, ör. de_AT.')]);
    going.current = true;
    setMsg(null);
    try {
      for (let i = 0; i < keys.length && going.current; i += BATCH) {
        setJob({ got: i, total: keys.length, files: true });
        const got = await watch(await call('wizard_translate', { language: name.trim() || code.trim(), keys: keys.slice(i, i + BATCH) }), () => {});
        setText((o) => ({ ...o, ...got }));
        setDirty((o) => ({ ...o, ...Object.fromEntries(Object.keys(got).map((k) => [k, 1])) }));
      }
    } catch (e) {
      setMsg(['danger', e.message]);
    }
    going.current = false;
    setJob(null);
  };
  const missing = rows.filter(([k]) => !text[k]).map(([k]) => k);
  const translateAll = async () => (await ask(t('Onay'), t('{n} metin yapay zekâyla {lang} diline çevrilecek. Devam edilsin mi?', { n: missing.length, lang: name.trim() || code.trim() }))) && translate(missing);
  const close = async () => {
    going.current = false;
    if (changed && (await ask(t('Kaydet'), t('Değişiklikler kaydedilsin mi?'))) && !(await save())) return;
    done();
  };
  const keys = (e) => {
    if (!e.ctrlKey) return;
    if (e.key === 'Enter') step(1);
    else if (e.code === 'KeyS') save();
    else return;
    e.preventDefault();
  };
  return html`<${Frame} title="Spypaper Language Wizard" wide onClose=${close} footer=${html`<span class="grow path">${html`<bdi class=${msg ? msg[0] : 'muted'}>${msg ? msg[1] : t('{done} / {total} metin çevrildi', { done: count, total: rows.length })}</bdi>`}</span>
      <${Button} title=${t('Eşya adları da bu dilde görünsün')} onClick=${() => gameFiles('', mcCode(code.trim().toLowerCase()))}>${t('Oyun Dosyaları')}</${Button}>${desktop && html`<${Button} onClick=${() => native('open_folder', { path: d.folder }).catch(error)}>${t('Klasörü Aç')}</${Button}>`}<${Button} onClick=${close}>${t('Kapat')}</${Button}><${Button} kind="primary" disabled=${!changed} onClick=${save}>${t('Kaydet')}</${Button}>`}>
    <p class="muted">${t("Spypaper'ı kendi diline çevir. Çeviriler panelin yanındaki Languages klasörüne dil_ÜLKE.json olarak kaydedilir (ör. de_AT.json); istersen dosyayı VS Code'da da düzenleyebilirsin. Kaydedince dil, ☰ menüsündeki dil listesinde görünür.")}</p>
    <div class="fields"><label class="field">${t('Dil')}<${Select} value=${pick} options=${options} onChange=${async (v) => { if (!changed || (await ask(t('Kaydet'), t('Değişiklikler kaydedilsin mi?')) ? await save() : true)) setPick(v); }} /></label>
      <label class="field">${t('Kod')}<input class="mono" placeholder="de_AT" maxlength="8" disabled=${!!pick} value=${code} onInput=${(e) => setCode(e.target.value)} /></label>
      <label class="field">${t('Ad')}<input placeholder=${t('Dilin kendi adı, ör. Deutsch (Österreich)')} value=${name} onInput=${(e) => { setName(e.target.value); setDirty((o) => ({ ...o })); }} /></label></div>
    <div class="wizard"><div class="stack"><input type="search" value=${q} placeholder=${t('Ara…')} aria-label=${t('Ara…')} onInput=${(e) => { setQ(e.target.value); setCur(0); }} />
        <${Tabs} value=${only} onChange=${(v) => { setOnly(v); setCur(0); }} items=${[[true, t('Eksikler')], [false, t('Tümü')]]} />
        <ul>${list.slice(Math.max(0, cur - SHOWN / 2), Math.max(0, cur - SHOWN / 2) + SHOWN).map((r) => html`<li key=${r[0]}><button type="button" class=${r === row ? 'on' : text[r[0]] ? 'muted' : ''} onClick=${() => setCur(list.indexOf(r))}>${text[r[0]] ? '✓ ' : ''}${r[1]}</button></li>`)}</ul></div>
      ${row && html`<div class="stack" onKeyDown=${keys}><h3>${t('Kaynak metin (İngilizce)')}</h3><p class="source pre select" dir="ltr">${row[1]}</p>${row[0] !== row[1] && html`<p class="muted">${t('Türkçe kaynak: {src}', { src: row[0] })}</p>`}
        <h3>${t('Çeviri')}</h3><textarea ref=${box} rows="5" dir="auto" value=${text[row[0]] ?? ''} onInput=${(e) => edit(e.target.value)}></textarea>
        ${bad && html`<p class="danger">${t('Yer tutucular ({…}) kaynaktakiyle aynı olmalı.')}</p>`}
        <div class="row wrap"><${Button} icon="chevron-left" disabled=${cur === 0} onClick=${() => step(-1)}>${t('Önceki')}</${Button}><${Button} onClick=${() => edit(row[1])}>${t('Kaynağı Kopyala')}</${Button}><${Button} icon="sparkles" disabled=${!!job} onClick=${() => translate([row[0]])}>${t('Bunu Yapay Zekâyla Çevir')}</${Button}><span class="grow"></span><${Button} kind="primary" disabled=${cur >= list.length - 1} onClick=${() => step(1)}>${t('Sonraki')}</${Button}></div>
        <p class="muted">${t('Ctrl+Enter: kaydet ve sonraki · Ctrl+S: dosyayı kaydet')}</p></div>`}</div>
    ${job ? html`<div class="row"><div class="grow"><${Progress} ...${job} /></div><${Button} kind="danger" onClick=${() => { going.current = false; }}>${t('Durdur')}</${Button}></div>`
      : html`<div class="row wrap"><${Button} icon="sparkles" disabled=${!missing.length} onClick=${translateAll}>${t('Eksiklerin Hepsini Yapay Zekâyla Çevir')}</${Button}><${Button} onClick=${aiSettings}>${t('Yapay Zeka Ayarları')}</${Button}>
        <span class="muted grow">${t("Yapay zekâ Esplora'nın API anahtarını kullanır; metinler seçtiğin dile sorgusuz çevrilir. Yer tutucusu bozulan çeviriler alınmaz. Gözden geçirmeyi unutma.")}</span></div>`}
  </${Frame}>`;
}

export async function languageWizard() {
  const d = await call('wizard').catch(error);
  if (d?.suggested) await open((done) => html`<${Wizard} d=${d} done=${done} />`);
}
