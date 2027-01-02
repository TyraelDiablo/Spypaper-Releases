// Esplora: yapay zeka asistanı.
import { html, useEffect, useLayoutEffect, useRef, useState } from '../vendor/preact.js';
import { call } from '../api.js';
import { t } from '../i18n.js';
import { useEvent, usePoll, useS } from '../state.js';
import { Button, Card, Icon, IconButton, MenuButton } from '../widgets.js';
import { error, warn } from '../dialogs.js';
import { copy, sendCommand } from '../actions.js';
import { running } from '../state.js';
import { pickFile } from '../copies.js';
import { aiSettings } from '../ai.js';
import { accessForm, chatHistory, knowledgeForm, lastReport, pageNames, skillForm, skillList, skillText, styleForm } from '../esplora.js';

const MAX_IMAGES = 4;
const MAX_FILES = 5;
const SIDE = 1568; // sağlayıcıların önerdiği en uzun kenar
const TEXT = '.txt,.log,.yml,.yaml,.json,.toml,.properties,.cfg,.conf,.ini,.md,.mcfunction,.csv,.sk,.js,.gz';

// ------------------------------------------------------------------ metin
const EMOJI = { '📎': 'paperclip', '⚡': 'zap', '🖥️': 'terminal' };
/** **kalın**, `kod` ve 3.0 sohbetlerindeki simgeler. */
const inline = (text) => text.split(/(\*\*.+?\*\*|`[^`]+`|📎|⚡|🖥️)/).map((p) => (p.length > 4 && p.startsWith('**') ? html`<b>${inline(p.slice(2, -2))}</b>`
  : p.length > 2 && p[0] === '`' ? html`<code dir="auto">${p.slice(1, -1)}</code>` : EMOJI[p] ? html`<${Icon} name=${EMOJI[p]} size=${14} />` : p));

const cells = (row) => row.trim().replace(/^\||\|$/g, '').split('|').map((c) => c.trim());

/** Küçük bir Markdown: başlık, madde, tablo ve satırlar. */
function Text({ text }) {
  const out = [];
  let table = null;
  for (const line of text.split('\n')) {
    if (/^\s*\|.*\|\s*$/.test(line)) {
      if (!table) out.push(table = { rows: [] });
      if (!/^[\s|:-]+$/.test(line)) table.rows.push(cells(line));
      continue;
    }
    table = null;
    const head = line.match(/^#{1,6} (.*)$/);
    const item = line.match(/^(\s*)[-*•] (.*)$/);
    out.push(head ? html`<h4>${inline(head[1])}</h4>` : item ? html`<p class="bullet" style=${{ marginInlineStart: `${Math.min(item[1].length, 8) * 0.5}em` }}>${inline(item[2])}</p>`
      : line.trim() ? html`<p>${inline(line)}</p>` : html`<p class="gap"></p>`);
  }
  return out.map((x) => (x.rows ? html`<div class="scroll-x"><table class="table"><thead><tr>${x.rows[0].map((c) => html`<th>${inline(c)}</th>`)}</tr></thead>
    <tbody>${x.rows.slice(1).map((r) => html`<tr>${r.map((c) => html`<td>${inline(c)}</td>`)}</tr>`)}</tbody></table></div>` : x));
}

// ------------------------------------------------------------------ balonlar
function Images({ s, i, n, shown }) {
  const [urls, setUrls] = useState([]);
  useEffect(() => {
    Promise.all(Array.from({ length: n }, (_, k) => call('server.esplora_image', { server: s.id, i, n: k }))).then(setUrls, () => {});
  }, [s.id, i, n]);
  return html`<div class="row wrap">${urls.map((u, k) => (u ? html`<img class="shot" key=${k} src=${u} alt=${t('Görsel')} onLoad=${shown} />` : html`<i class="muted" key=${k}>${t('[görsel]')}</i>`))}</div>`;
}

function Parts({ s, d, m, reload }) {
  const run = async (cmd) => {
    if (!running(s)) return warn(t('Komut'), t('Sunucu kapalı iken komut gönderilemez!'));
    if (await sendCommand(s, cmd)) call('server.esplora_run', { server: s.id, cmd }).then(reload, error);
  };
  const apply = (key, value) => call('server.esplora_apply', { server: s.id, key, value }).then(reload, error);
  const one = ([kind, v], i) => {
    if (kind === 'text') return html`<${Text} key=${i} text=${v} />`;
    if (kind === 'get') return html`<p class="muted" key=${i}><i>${t('Veri istedi: {items}', { items: v })}</i></p>`;
    if (kind === 'code' || (kind === 'cmds' && !d.may_run)) return html`<pre class="mono" dir="ltr" key=${i}>${kind === 'code' ? v : v.join('\n')}</pre>`;
    if (kind === 'cmds') return html`<div class="offers" key=${i}>${v.map((c, k) => html`<div class="row" key=${k}><span class="grow mono" dir="ltr">${c}</span><${Button} kind="primary" icon="play" onClick=${() => run(c)}>${t('Çalıştır')}</${Button}></div>`)}</div>`;
    return html`<div class="offers" key=${i}>${v.map(([key, old, now]) => html`<div class="row" key=${key}><span class="grow mono" dir="ltr">${key}: ${old ?? '—'} → ${now}</span>
        ${d.may_set && html`<${Button} kind="primary" disabled=${old === now} onClick=${() => apply(key, now)}>${old === now ? t('Uygulandı') : t('Uygula')}</${Button}>`}</div>`)}
      ${!d.may_set && html`<p class="muted">${t("Ayar değiştirme Veri İzinleri'nde kapalı.")}</p>`}</div>`;
  };
  return m.parts.map(one);
}

const WHO = { user: ['Sen', 'accent'], assistant: ['Esplora', 'info'], error: ['Esplora', 'danger'], stopped: ['Esplora', 'muted-c'], note: ['Spypaper', 'muted-c'] };

function Bubble({ s, d, m, i, reload, shown }) {
  const [who, color] = WHO[m.role];
  const today = new Date().toLocaleDateString('sv');
  const at = m.date && m.date !== today ? `${m.date.split('-').reverse().join('.')} ${m.time ?? ''}` : m.time;
  return html`<div class="bubble ${m.role} ${color}"><header><b class="tint">${who === 'Sen' ? t('Sen') : who}</b> <small class="muted">${at}</small></header>
    ${m.images > 0 && html`<${Images} s=${s} i=${i} n=${m.images} shown=${shown} />`}
    <div class="select">${m.parts ? html`<${Parts} ...${{ s, d, m, reload }} />` : m.role === 'stopped' || m.role === 'note' ? html`<p class="muted"><i>${inline(m.text)}</i></p>` : m.text && html`<${Text} text=${m.text} />`}</div></div>`;
}

const Hello = () => html`<div class="bubble assistant info"><header><b class="tint">Esplora</b></header>
  <${Text} text=${[t('Merhaba! Ben Esplora. Bu sunucunun ayarları, eklentileri, performansı ve oyuncuları hakkında sorabilirsin. Önerdiğim komutları Çalıştır ile gönderebilirsin; güvenli mod kuralları geçerlidir.'), '', t('Neler sorabilirsin:'),
    ...[t('**Performans:** kasma nedenleri, RAM, görüş mesafesi, Paper/Purpur ayarları'), t('**Hatalar:** son hatalar, çökme raporları, açılmayan sunucu, Java uyumu'), t('**Oyuncular:** günlük özet, şüpheli davranış, whitelist, op yetkileri'),
      t('**Eklentiler ve modlar:** değerlendirme, öneriler, çakışmalar, dil dosyaları'), t('**Güvenlik ve yedek:** güvenlik kontrolü, yedekleme planı, griefing sonrası')].map((x) => `- ${x}`), '',
    t('Aşağıdaki hızlı sorulara ya da “Tüm hazır sorular” menüsüne tıklayabilirsin.')].join('\n')} /></div>`;

const Approval = ({ items, decide }) => html`<div class="bubble warn approval"><header><b class="tint">${t('Esplora veri istiyor')}</b></header>
  <ul>${items.map((x) => html`<li key=${x}>${x}</li>`)}</ul><p class="muted">${t('Bu veriler seçtiğin yapay zeka sağlayıcısına gönderilir.')}</p>
  <div class="row wrap"><${Button} kind="primary" onClick=${() => decide('allow')}>${t('İzin ver')}</${Button}><${Button} onClick=${() => decide('deny')}>${t('Reddet')}</${Button}>
    <${Button} title=${t("Bu veri türleri bundan sonra sormadan verilir (Veri İzinleri'nden değiştirilebilir)")} onClick=${() => decide('always')}>${t('Hep izin ver')}</${Button}></div></div>`;

// ------------------------------------------------------------------ ekler
/** Görsel -> veri adresi: uzun kenarı kısaltılır; saydamsa PNG, değilse (ya da çok büyükse) JPEG. */
async function encode(file) {
  const img = await createImageBitmap(file);
  const k = Math.min(1, SIDE / Math.max(img.width, img.height));
  const c = Object.assign(document.createElement('canvas'), { width: Math.max(1, Math.round(img.width * k)), height: Math.max(1, Math.round(img.height * k)) });
  const g = c.getContext('2d');
  g.drawImage(img, 0, 0, c.width, c.height);
  const png = file.type !== 'image/jpeg' && c.toDataURL('image/png');
  if (png && png.length < 1_500_000) return png;
  g.globalCompositeOperation = 'destination-over';
  g.fillStyle = '#fff';
  g.fillRect(0, 0, c.width, c.height);
  return c.toDataURL('image/jpeg', 0.85);
}

const toBase64 = (blob) => new Promise((ok, no) => {
  const r = new FileReader();
  r.onload = () => ok(r.result.split(',')[1] ?? '');
  r.onerror = no;
  r.readAsDataURL(blob);
});

/** Yazılmakta olan soru; sayfa değişince kaybolmasın. */
const drafts = new Map();

function Composer({ s, d, send }) {
  const [f, setF] = useState(drafts.get(s.id) ?? { text: '', images: [], files: [] });
  const [skills, setSkills] = useState([]);
  const box = useRef();
  const put = (patch) => setF((o) => {
    const now = { ...o, ...(typeof patch === 'function' ? patch(o) : patch) };
    drafts.set(s.id, now);
    return now;
  });
  const loadSkills = () => call('skills').then(setSkills, () => {});
  useEffect(() => { loadSkills(); }, []);
  const addImages = async (all) => {
    for (const file of all) {
      try {
        const url = await encode(file);
        put((o) => {
          if (o.images.length < MAX_IMAGES) return { images: [...o.images, url] };
          warn(t('Görsel ekle'), t('Bir mesaja en fazla {n} görsel eklenebilir.', { n: MAX_IMAGES }));
          return {};
        });
      } catch {
        error(t('Resim açılamadı.'));
      }
    }
  };
  const addFile = async (file) => {
    if (f.files.length >= MAX_FILES) return;
    try {
      // günlüğün sonu önemlidir; çok büyük dosyanın başı okunmaz
      const part = file.name.endsWith('.gz') ? file : file.slice(Math.max(0, file.size - 2_000_000));
      const text = await call('server.esplora_attach', { server: s.id, name: file.name, data: await toBase64(part) });
      put((o) => ({ files: [...o.files, { name: file.name, text }] }));
    } catch (e) {
      error(e);
    }
  };
  const drop = (data, e) => {
    const all = [...data.files];
    if (!all.length) return;
    e.preventDefault();
    addImages(all.filter((x) => x.type.startsWith('image/')));
    all.filter((x) => !x.type.startsWith('image/')).forEach(addFile);
  };
  const insert = (name) => {
    put((o) => ({ text: `/${name} ${o.text.replace(/^\/\S*\s*/, '')}` }));
    box.current.focus();
  };
  const submit = async (e) => {
    e?.preventDefault();
    if (d.busy) return send('stop');
    if ((f.text.trim() || f.images.length || f.files.length) && (await send('ask', f))) put({ text: '', images: [], files: [] });
  };
  const keys = (e) => {
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) submit(e);
  };
  const typed = /^\/\S*$/.test(f.text) && f.text.slice(1).toLowerCase();
  const hints = typed === false ? [] : skills.filter((k) => k.name.startsWith(typed) && k.name !== typed).slice(0, 8);
  const plus = [
    { text: t('Görsel ekle…'), icon: 'image', onClick: async () => addImages([await pickFile('image/*')]) },
    { text: t('Dosya ekle…'), icon: 'file-text', onClick: async () => addFile(await pickFile(TEXT)) }, null,
    { text: t('Komutlar'), icon: 'terminal', onClick: () => insert('') },
    { text: t('Yetenek oluştur…'), icon: 'sparkles', onClick: () => skillForm().then(loadSkills) },
    { text: t('Yetenekleri yönet…'), icon: 'list', onClick: () => skillList().then(loadSkills) }, null,
    { text: t('Samimiyet ayarları…'), icon: 'smile', onClick: styleForm }];
  return html`<div class="composer" onDragOver=${(e) => e.preventDefault()} onDrop=${(e) => drop(e.dataTransfer, e)}>
    ${(f.images.length > 0 || f.files.length > 0) && html`<div class="row wrap">${f.images.map((u, i) => html`<span class="attached" key=${u}><img class="shot" src=${u} alt=${t('Görsel')} /><${IconButton} icon="x" size=${14} label=${t('Kaldır')} onClick=${() => put((o) => ({ images: o.images.filter((_, k) => k !== i) }))} /></span>`)}
      ${f.files.map((x, i) => html`<span class="attached" key=${i}><${Icon} name="paperclip" size=${14} />${x.name}<${IconButton} icon="x" size=${14} label=${t('Kaldır')} onClick=${() => put((o) => ({ files: o.files.filter((_, k) => k !== i) }))} /></span>`)}</div>`}
    ${hints.length > 0 && html`<div class="row wrap hints">${hints.map((k) => html`<${Button} key=${k.name} title=${skillText(k)} onClick=${() => insert(k.name)}><span class="mono">/${k.name}</span></${Button}>`)}</div>`}
    <form class="row" onSubmit=${submit}><${MenuButton} up class="square" kind="ghost" items=${plus} title=${t('Ekle: görsel, dosya, yetenek, komut, üslup')} aria-label=${t('Ekle: görsel, dosya, yetenek, komut, üslup')}><${Icon} name="plus" size=${18} /></${MenuButton}>
      <textarea class="grow" ref=${box} rows="2" value=${f.text} onInput=${(e) => put({ text: e.target.value })} onKeyDown=${keys} onPaste=${(e) => drop(e.clipboardData, e)} aria-label=${t('Esplora')}
        placeholder=${t("Esplora'ya sor… (/ ile komutlar, Ctrl+Enter ile gönder, Ctrl+V ile görsel yapıştır)")}></textarea>
      <${Button} kind=${d.busy ? 'danger' : 'primary'} type="submit">${d.busy ? t('Durdur') : t('Gönder')}</${Button}></form></div>`;
}

// ------------------------------------------------------------------ sayfa
/** Kategorilere ayrılmış hazır sorular. */
const Presets = ({ d, pick, close }) => html`<div class="presets">${d.presets.map(([icon, name, items]) => html`<section key=${name}><h4><${Icon} name=${icon} size=${14} />${t(name)}</h4>
  ${items.map(([label, q]) => html`<button type="button" class="plain-pick" key=${label} title=${t(q)} onClick=${() => { close(); pick(label, q); }}>${t(label)}</button>`)}</section>`)}</div>`;

export function EsploraPage({ s }) {
  useS();
  const [d, load] = usePoll('server.esplora', { server: s.id }, 30000, ['state', 'sync']);
  const [all, setAll] = useState(false);
  const [copied, setCopied] = useState(false);
  const chat = useRef();
  const end = useRef(true); // kullanıcı yukarı kaydırmadıysa sonda kalır
  const toEnd = () => { if (chat.current) chat.current.scrollTop = chat.current.scrollHeight; };
  useEvent('esplora', (e) => e.s === s.id && load(), [s.id]);
  const count = d?.messages.length;
  useLayoutEffect(() => {
    if (count) toEnd();
    setCopied(false);
  }, [count, d?.busy, !!d?.pending]);
  if (!d) return null;
  const act = (name, params) => call(`server.esplora_${name}`, { server: s.id, ...params }).then(() => { load(); return true; }, (e) => { error(e); return false; });
  const pages = pageNames(s);
  const pick = (label, q) => act('ask', { text: t(q), label: t(label), pages });
  const send = (what, f) => act(what, f && { ...f, pages });
  const last = d.messages.at(-1);
  const settings = () => aiSettings().then(load);
  const answer = last && !d.busy && !d.pending && ['assistant', 'error', 'stopped'].includes(last.role);
  return html`<div class="esplora">
    <${Card} title="Esplora" sub=${t('Bu sunucuya özel yapay zeka asistanı. Yalnızca sunucu yönetimiyle ilgili sorulara yanıt verir.')}>
      <div class="row wrap"><p class=${d.ready ? 'muted' : 'warn'}>${d.ready ? t('Model: {model} · {provider}', { model: d.model, provider: d.provider }) : t("API anahtarı ayarlanmamış. Başlamak için Yapay Zeka Ayarları'nı aç.")}</p><span class="grow"></span>
        <${Button} onClick=${() => act('reset')}>${t('Yeni sohbet')}</${Button}>
        <${Button} title=${t("Zamanlanmış Esplora raporunun sonuncusu; Görevler'den kurulur")} onClick=${() => lastReport(s)}>${t('Son Rapor')}</${Button}>
        <${Button} title=${t('Kayıtlı sohbetleri aç ya da sil')} onClick=${() => chatHistory(s)}>${t('Geçmiş')}</${Button}>
        <${Button} title=${t("Esplora'ya sunucun hakkında bilmesi gerekenleri yaz")} onClick=${() => knowledgeForm(s)}>${t('Sunucu Bilgileri')}</${Button}>
        <${Button} title=${t("Esplora'nın hangi verilere ulaşabileceğini ve hangileri için sana soracağını ayarla")} onClick=${() => accessForm(s).then(load)}>${t('Veri İzinleri')}</${Button}>
        <${Button} kind=${d.ready ? 'ghost' : 'primary'} onClick=${settings}>${t('Yapay Zeka Ayarları')}</${Button}></div></${Card}>
    <div class="chat" ref=${chat} onScroll=${(e) => { const b = e.currentTarget; end.current = b.scrollHeight - b.scrollTop - b.clientHeight < 40; }} role="log" aria-label="Esplora" tabindex="0">
      ${!count && html`<${Hello} />`}
      ${d.messages.map((m, i) => html`<${Bubble} key=${i} ...${{ s, d, m, i }} reload=${load} shown=${() => end.current && toEnd()} />`)}
      ${d.pending && html`<${Approval} items=${d.pending} decide=${(choice) => act('decide', { choice })} />`}
      ${d.busy && html`<div class="bubble assistant info thinking"><header><b class="tint">Esplora</b></header><p class="muted">${t('düşünüyor…')}</p></div>`}
      ${answer && html`<div class="row after"><${Button} kind="flat" icon="rotate-ccw" onClick=${() => act('retry', { pages })}>${t('Yeniden oluştur')}</${Button}>
        ${last.role === 'assistant' && html`<${Button} kind="flat" icon=${copied ? 'check' : 'copy'} onClick=${() => { copy(last.text); setCopied(true); }}>${copied ? t('Kopyalandı') : t('Kopyala')}</${Button}>`}</div>`}</div>
    <div class="row wrap chips">${d.quick.map(([label, q]) => html`<${Button} key=${label} title=${t(q)} disabled=${d.busy} onClick=${() => pick(label, q)}>${t(label)}</${Button}>`)}
      <span class="grow"></span><${Button} kind="flat" icon=${all ? 'chevron-down' : 'chevron-up'} aria-expanded=${all} onClick=${() => setAll(!all)}>${t('Tüm hazır sorular ▾').replace('▾', '').trim()}</${Button}></div>
    ${all && html`<${Presets} d=${d} pick=${pick} close=${() => setAll(false)} />`}
    <${Composer} key=${s.id} s=${s} d=${d} send=${send} /></div>`;
}
