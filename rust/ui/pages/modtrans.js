// Mod Dil Dosyaları: jar'lardaki İngilizce dil dosyaları ve çevirileri yan yana.
import { html, useEffect, useMemo, useRef, useState } from '../vendor/preact.js';
import { call } from '../api.js';
import { fold, t } from '../i18n.js';
import { S, running } from '../state.js';
import { Button, Card, Empty, Select, Tabs } from '../widgets.js';
import { ask, error, info } from '../dialogs.js';
import { pickFile } from '../copies.js';
import { pickFolder } from '../serverform.js';

const LANGS = ['tr_tr', 'de_de', 'fr_fr', 'es_es', 'pt_br', 'it_it', 'nl_nl', 'pl_pl', 'ru_ru', 'uk_ua', 'az_az', 'ja_jp', 'ko_kr', 'zh_cn', 'ar_sa'];
const PAGE = 200;
// %player%, %1$s, §a, &c, <red>, {0}, satır sonu
const CODES = /%[A-Za-z_][A-Za-z0-9_.-]*%|%(?:\d+\$)?[-#+ 0,(]*\d*(?:\.\d+)?[sdfxXc%]|[§&][0-9a-fk-orx]|<[a-z_#:0-9/!.-]+>|\{[^{}]*\}|\n/gi;
const codes = (s) => (s.match(CODES) ?? []).map((x) => x.toLowerCase()).sort().join('\0');
/** Biçim kodları İngilizce ile aynı mı (sıra önemsiz)? */
export const codesMatch = (en, text) => !text || codes(en) === codes(text);

export function ModTransPage({ s }) {
  const [lang, setLang] = useState(() => LANGS.find((l) => l.startsWith(S.settings.language.slice(0, 2).toLowerCase())) ?? 'tr_tr');
  const [d, setD] = useState(null);
  const [cur, setCur] = useState(null); // {m, file}
  const [data, setData] = useState(null); // {en, text}
  const [dirty, setDirty] = useState(false);
  const [only, setOnly] = useState('all');
  const [q, setQ] = useState('');
  const [page, setPage] = useState(0);
  const [keep, setKeep] = useState(null); // süzgeç açıldığındaki satırlar: çevrilen satır yazarken kaybolmasın
  const last = useRef(0);
  const box = useRef();
  const args = { server: s.id, lang };
  const title = t('Mod Dil Dosyaları');

  const scan = async (extra = {}, open) => {
    const n = ++last.current;
    try {
      const r = await call('server.modlang', { ...args, ...extra });
      if (n !== last.current) return;
      setD(r);
      const m = open && r.list.find((x) => x.path === open.path);
      if (!m) {
        setCur(null);
        setData(null);
        setDirty(false);
      } else await load(m, open.file, r);
    } catch (e) {
      setD((o) => o ?? { folder: '', found: false, list: [] });
      error(e);
    }
  };
  const load = async (m, file) => {
    const r = await call('server.modlang_open', { ...args, path: m.path, file });
    setCur({ m, file });
    setData(r);
    setDirty(false);
    setPage(0);
  };
  useEffect(() => { scan(); }, [s.id, lang]);
  const leave = async () => !dirty || ask(t('Onay'), t('Kaydedilmemiş değişiklikler var. Vazgeçilsin mi?'), { danger: true });
  const pick = async (m, file = m.files[0]) => {
    if (m.error) return error(m.error);
    if (cur?.m.path === m.path && cur.file === file) return undefined;
    return (await leave()) && load(m, file).catch(error);
  };

  const keys = useMemo(() => Object.keys(data?.en ?? {}), [data?.en]);
  const text = data?.text ?? {};
  const bad = (k) => !codesMatch(data.en[k], text[k]);
  const badCount = keys.filter((k) => text[k] && bad(k)).length;
  const done = keys.filter((k) => text[k] || !data.en[k]).length;
  useEffect(() => {
    const on = { missing: (k) => !text[k] && data.en[k], bad: (k) => text[k] && bad(k) }[only];
    setKeep(on && data ? new Set(keys.filter(on)) : null);
    setPage(0);
  }, [only, data?.en]);
  const want = fold(q.trim());
  const list = keys.filter((k) => (!keep || keep.has(k)) && (!want || fold(`${k}\n${data.en[k]}\n${text[k] ?? ''}`).includes(want)));
  const pages = Math.max(1, Math.ceil(list.length / PAGE));
  const at = Math.min(page, pages - 1);
  const edit = (x) => {
    setData((o) => ({ ...o, text: { ...o.text, ...x } }));
    setDirty(true);
  };
  const go = (n) => {
    setPage(n);
    box.current.scrollTop = 0;
  };

  const save = async () => {
    if (badCount && !(await ask(t('Onay'), t('{n} satırda biçim kodları uyuşmuyor; oyunda hata verebilir. Yine de kaydedilsin mi?', { n: badCount })))) return;
    if (running(s) && !(await ask(t('Onay'), t('Sunucu çalışıyor. Değişiklik yeniden başlatınca geçerli olur. Kaydedilsin mi?')))) return;
    try {
      const r = await call('server.modlang_save', { ...args, path: cur.m.path, file: cur.file, texts: text });
      await scan({}, { path: cur.m.path, file: cur.file });
      info(title, t('{n} satır {file} içine kaydedildi.', r) + (r.copy ? '\n' + t('Eklentinin kullandığı kopya da güncellendi: {path}', { path: r.copy }) : ''));
    } catch (e) {
      error(e);
    }
  };
  const restore = async () => {
    if (!(await ask(t('Onay'), t("'{name}' çeviri öncesi orijinal hâline döndürülsün mü?", { name: cur.m.name }), { danger: true }))) return;
    try {
      if (await call('server.modlang_restore', { ...args, path: cur.m.path })) await scan({}, { path: cur.m.path, file: cur.file });
      else info(title, t('Bu mod için yedek yok; daha önce panelden değiştirilmemiş.'));
    } catch (e) {
      error(e);
    }
  };
  const importFile = async () => {
    const f = await pickFile('.json,.yml,.yaml');
    if (!f) return;
    try {
      const all = Object.entries(await call('server.modlang_read', { ...args, name: f.name, text: await f.text() })).filter(([k, v]) => v && k in data.en);
      edit(Object.fromEntries(all));
      info(title, t("{n} satır içe aktarıldı. Jar'a yazmak için Kaydet'e bas.", { n: all.length }));
    } catch (e) {
      error(e);
    }
  };
  const exportFile = async () => {
    const folder = await pickFolder('', t('Dışa aktarılacak klasörü seçin')).catch(error);
    if (typeof folder !== 'string') return;
    try {
      const path = await call('server.modlang_export', { ...args, path: cur.m.path, file: cur.file, folder });
      info(title, t('Dosyalar dışa aktarıldı:\n{path}\n\nÇeviriyi bitirince İçe Aktar ile geri yükle.', { path }));
    } catch (e) {
      error(e);
    }
  };
  const browse = async () => {
    const folder = await pickFolder(d.folder, t('Mod klasörünü seçin')).catch(error);
    if (typeof folder === 'string' && (await leave())) scan({ folder });
  };
  if (!d) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;
  const full = d.list.filter((m) => !m.missing && !m.error).length;
  return html`<div class="stack tall"><${Card} title=${title} sub=${t("Mod ve eklenti jar'larındaki İngilizce dil dosyalarını (JSON, YAML) bulur; çeviriyi sen yazarsın. Kaydedince jar'ın içine hedef dil dosyası olarak yazılır, orijinal jar yedeklenir.")}>
      <div class="row wrap"><label class="row grow">${t('Klasör')} <input class="mono grow" spellcheck=${false} key=${d.folder} value=${d.folder} onChange=${async (e) => ((await leave()) ? scan({ folder: e.target.value }) : (e.target.value = d.folder))} /></label>
        <${Button} onClick=${browse}>${t('Gözat')}</${Button}><${Button} onClick=${async () => (await leave()) && scan()}>${t('Tara')}</${Button}>
        <label class="row">${t('Hedef dil')} <${Select} value=${lang} options=${LANGS.map((l) => [l, l])} onChange=${async (l) => (await leave()) && setLang(l)} /></label></div></${Card}>
    <div class="modlang"><${Card} class="fill" title=${t('Modlar ve Eklentiler')}><div class="hits">${d.list.map((m) => html`<button type="button" key=${m.path} title=${m.error || m.jar} aria-pressed=${m.path === cur?.m.path} onClick=${() => pick(m)}>
          <span class="grow">${m.name}</span><b class=${m.error ? 'danger' : m.missing ? 'warn' : 'accent'}>${m.error ? '!' : m.missing || '✓'}</b></button>`)}</div>
        <p class="muted">${d.found ? t('{n} mod/eklentide dil dosyası var · {done} tamamen çevrilmiş', { n: d.list.length, done: full }) : t('Klasör bulunamadı: {path}', { path: d.folder })}</p></${Card}>
      <${Card} class="fill" title=${cur ? cur.m.name : t('Bir mod seçin')} sub=${cur?.m.jar} actions=${cur?.m.files.length > 1 && html`<${Select} aria-label=${t('Dosya')} value=${cur.file} options=${cur.m.files.map((f) => [f, f])} onChange=${(f) => pick(cur.m, f)} />`}>
        ${data && html`<div class="row wrap"><${Tabs} value=${only} onChange=${setOnly} items=${[['all', t('Tümü')], ['missing', t('Eksik')], ['bad', t('Hatalı')]]} />
            <input type="search" class="grow" value=${q} placeholder=${t('Anahtar ya da metin ara…')} aria-label=${t('Anahtar ya da metin ara…')} onInput=${(e) => { setQ(e.target.value); setPage(0); }} /></div>
          <div class="table-box grow" ref=${box}><table class="table texts"><thead><tr><th>${t('Anahtar')}</th><th>${t('İngilizce')}</th><th>${t('Çeviri')}</th></tr></thead><tbody>
            ${list.slice(at * PAGE, (at + 1) * PAGE).map((k) => html`<tr key=${k}><td class="muted select"><bdi>${k}</bdi></td><td class="pre select" dir="ltr">${data.en[k]}</td>
              <td><textarea rows=${Math.min(8, Math.max(1, Math.ceil(data.en[k].length / 46), data.en[k].split('\n').length))} dir="auto" aria-label=${k} class=${text[k] && bad(k) ? 'wrong' : ''} title=${text[k] && bad(k) ? t('Biçim kodları İngilizce metinle aynı değil (%s, %player%, §a, &c, <red>, {0}…).') : null}
                value=${text[k] ?? ''} onInput=${(e) => edit({ [k]: e.target.value })}></textarea></td></tr>`)}</tbody></table></div>
          ${pages > 1 && html`<div class="row"><${Button} icon="chevron-left" disabled=${!at} onClick=${() => go(at - 1)}>${t('Önceki')}</${Button}><span class="muted">${at + 1} / ${pages}</span><${Button} disabled=${at >= pages - 1} onClick=${() => go(at + 1)}>${t('Sonraki')}</${Button}></div>`}
          <p class="muted" role="status">${[t('{done}/{total} çevrildi', { done, total: keys.length }), badCount && t('{n} hatalı', { n: badCount }), dirty && t('kaydedilmedi')].filter(Boolean).join(' · ')}</p>
          <div class="row wrap"><span class="grow"></span>
            <${Button} onClick=${restore}>${t('Orijinali Geri Yükle')}</${Button}><${Button} onClick=${importFile}>${t('İçe Aktar')}</${Button}><${Button} onClick=${exportFile}>${t('Dışa Aktar')}</${Button}>
            <${Button} title=${t('Boş satırlara İngilizce metni kopyalar (çeviriye başlangıç noktası)')} onClick=${() => edit(Object.fromEntries(keys.filter((k) => !text[k]).map((k) => [k, data.en[k]])))}>${t('İngilizceyi Kopyala')}</${Button}>
            <${Button} kind="primary" disabled=${!dirty} onClick=${save}>${t('Kaydet')}</${Button}></div>`}</${Card}></div></div>`;
}
