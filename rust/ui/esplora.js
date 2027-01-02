// Esplora'nın pencereleri: veri izinleri, sohbet geçmişi, sunucu bilgileri, yetenekler, üslup, rapor.
import { html, useState } from './vendor/preact.js';
import { call } from './api.js';
import { fold, t } from './i18n.js';
import { S, go, setSetting } from './state.js';
import { Button, Icon, Select, Toggle } from './widgets.js';
import { Frame, ask, error, open } from './dialogs.js';
import { pickFile } from './copies.js';
import { PAGES, pageTitle } from './nav.js';

/** Sayfaların panelde görünen adları: Esplora yönlendirirken bunları kullanır. */
export const pageNames = (s) => Object.fromEntries(PAGES.map((p) => [p, pageTitle(p, S.settings, s)]));

/** Başka bir sayfadan soru: Esplora sayfasını açar ve sorar. `label` balonda görünen kısa metindir. */
export async function askEsplora(s, text, label) {
  try {
    await call('server.esplora_ask', { server: s.id, text, label, pages: pageNames(s) });
    go(s.id, 'EsploraPage');
  } catch (e) {
    error(e);
  }
}

const LEVELS = { off: 'Erişim yok', ask: 'Onaylı', allow: 'Onaysız' };

function Access({ s, groups, done }) {
  const all = groups.flatMap((g) => g[2]);
  const [v, setV] = useState(Object.fromEntries(all.map((i) => [i.key, i.level])));
  const options = (write) => Object.entries(LEVELS).filter(([k]) => !write || k !== 'allow').map(([k, n]) => [k, t(n)]);
  const limit = (i, level) => (i.write && level === 'allow' ? 'ask' : level);
  const save = () => call('server.esplora_access', { server: s.id, levels: v }).then(done, error);
  const group = ([key, name, items]) => {
    const now = new Set(items.map((i) => v[i.key]));
    const one = now.size === 1 ? [...now][0] : 'mixed';
    const set = (level) => level !== 'mixed' && setV((o) => ({ ...o, ...Object.fromEntries(items.map((i) => [i.key, limit(i, level)])) }));
    return html`<section key=${key}><div class="row access-head"><h3 class="grow">${t(name)}</h3>${items.length > 1 && html`<${Select} aria-label=${t(name)} value=${one} onChange=${set}
        options=${[...options(items.every((i) => i.write)), ...(one === 'mixed' ? [['mixed', t('Karışık')]] : [])]} />`}</div>
      ${items.map((i) => html`<label class="row access-row" key=${i.key}><span class="grow">${t(i.name)}</span><${Select} value=${v[i.key]} options=${options(i.write)} onChange=${(x) => setV((o) => ({ ...o, [i.key]: x }))} /></label>`)}</section>`;
  };
  return html`<${Frame} title=${t('Esplora hangi verilere ulaşabilir?')} wide onClose=${() => done()} footer=${html`<${Button} onClick=${() => setV(Object.fromEntries(all.map((i) => [i.key, i.usual])))}>${t('Varsayılanlara dön')}</${Button}><span class="grow"></span>
      <${Button} onClick=${() => done()}>${t('İptal')}</${Button}><${Button} kind="primary" onClick=${save}>${t('Kaydet')}</${Button}>`}>
    <p class="muted">${t('Erişim yok: hiç verilmez. Onaylı: Esplora isteyince sohbette sana sorulur. Onaysız: sormadan verilir. Verilen her şey seçtiğin yapay zeka sağlayıcısına gönderilir. Ayar değiştirme ve komut önerme her zaman düğmeyle onaylanır.')}</p>
    ${groups.map(group)}</${Frame}>`;
}

export async function accessForm(s) {
  const groups = await call('server.esplora_access', { server: s.id }).catch(error);
  if (Array.isArray(groups)) await open((done) => html`<${Access} ...${{ s, groups, done }} />`);
}

const when = (iso) => (iso ? new Date(iso).toLocaleString(document.documentElement.lang, { dateStyle: 'medium', timeStyle: 'short' }) : '');

function History({ s, d: first, done }) {
  const [d, setD] = useState(first);
  const [q, setQ] = useState('');
  const load = () => call('server.esplora_chats', { server: s.id }).then(setD, error);
  const list = d.list.filter((c) => fold(c.title).includes(fold(q.trim())));
  const openChat = (id) => call('server.esplora_open', { server: s.id, id }).then(() => done(true), error);
  const remove = async (id) => {
    const text = id ? t('Bu sohbet silinsin mi?') : t('Bu sunucunun bütün kayıtlı sohbetleri silinsin mi? Bu geri alınamaz.');
    if (!(await ask(t('Sohbet Geçmişi'), text, { yes: id ? t('Sil') : t('Tümünü sil'), danger: true }))) return;
    await call('server.esplora_delete', { server: s.id, id }).catch(error);
    load();
  };
  return html`<${Frame} title=${t('Sohbet Geçmişi')} wide onClose=${() => done()} footer=${html`<${Button} disabled=${!d.list.length} onClick=${() => remove()}>${t('Tümünü sil')}</${Button}><span class="grow"></span><${Button} onClick=${() => done()}>${t('Kapat')}</${Button}>`}>
    <p class="muted">${t('Sohbetler bu sunucu için bu bilgisayarda saklanır. Görseller kaydedilmez. Bir sohbeti açınca kaldığın yerden devam edersin.')}</p>
    <${Toggle} label=${t('Sohbetleri bu bilgisayarda kaydet')} checked=${d.save} onChange=${(on) => setSetting('esplora_save_chats', on).then(load, error)} />
    ${d.list.length > 0 && html`<input type="search" value=${q} placeholder=${t('Başlıkta ara…')} aria-label=${t('Başlıkta ara…')} onInput=${(e) => setQ(e.target.value)} />`}
    ${list.length ? html`<ul class="plain-list chats">${list.map((c) => html`<li class="row" key=${c.id}><button type="button" class="plain-pick grow" onClick=${() => openChat(c.id)}><b>${c.title || t('(başlıksız)')}</b>
        <small class="muted">${when(c.updated)} · ${t('{n} soru', { n: c.count })}${c.id === d.current ? ` · ${t('şu an açık')}` : ''}</small></button><${Button} kind="danger" onClick=${() => remove(c.id)}>${t('Sil')}</${Button}></li>`)}</ul>`
      : html`<p class="muted none">${t('Kayıtlı sohbet yok.')}</p>`}</${Frame}>`;
}

export async function chatHistory(s) {
  const d = await call('server.esplora_chats', { server: s.id }).catch(error);
  if (d?.list) await open((done) => html`<${History} ...${{ s, d, done }} />`);
}

function Knowledge({ s, d, done }) {
  const [text, setText] = useState(d.text);
  const save = () => call('server.esplora_knowledge', { server: s.id, text }).then(() => done(true), error);
  return html`<${Frame} title=${t('Esplora\'ya sunucunu anlat')} wide onClose=${() => done()} footer=${html`<span class="grow muted">${t('{n} / {max} karakter', { n: text.length, max: d.max })}</span>
      <${Button} onClick=${() => done()}>${t('İptal')}</${Button}><${Button} kind="primary" onClick=${save}>${t('Kaydet')}</${Button}>`}>
    <p class="muted">${t('Esplora bunları her soruda bilir: sunucunun amacı, kuralları, yetkililer, ekonomi, eklentileri nasıl kullandığın, bilinen sorunlar… Parola ya da gizli bilgi yazma.')}</p>
    <textarea rows="14" maxlength=${d.max} aria-label=${t('Sunucu Bilgileri')} value=${text} onInput=${(e) => setText(e.target.value)}
      placeholder=${t("Örnek:\n- Survival sunucusu, 15-20 oyuncu, Türkçe konuşuluyor.\n- Kurallar: hile, griefing ve hakaret yasak; ilk ihlalde 1 gün ban.\n- Yetkililer: Ali (kurucu), Ayşe (moderatör).\n- Ekonomi EssentialsX ile; başlangıç parası 500.\n- Haftalık bakım Pazartesi 04:00.\n- Bilinen sorun: büyük demir çiftliği spawn'da kasma yapıyor.")}></textarea></${Frame}>`;
}

export async function knowledgeForm(s) {
  const d = await call('server.esplora_knowledge', { server: s.id }).catch(error);
  if (d?.max) await open((done) => html`<${Knowledge} ...${{ s, d, done }} />`);
}

const SCOPES = [['all', 'Tüm veriler'], ['players', 'Yalnızca oyuncular'], ['config', 'Ayarlar ve eklentiler'], ['logs', 'Loglar ve çökmeler']];
const BLANK = { name: '', description: '', scope: 'all', high: false, body: '' };
/** Yerleşik yeteneklerin açıklaması çevrilir, kullanıcınınki yazdığı gibi görünür. */
export const skillText = (k) => (k.builtin ? t(k.description) : k.description);

function toMd(k) {
  const line = (x) => x.replace(/[\r\n]+/g, ' ').trim();
  return `---\nname: ${line(k.name).toLowerCase().replace(/^\/+/, '')}\ndescription: ${line(k.description)}\n${k.scope === 'all' ? '' : `scope: ${k.scope}\n`}${k.high ? 'effort: high\n' : ''}---\n${k.body.trim()}\n`;
}

function Skill({ skill, done }) {
  const [k, setK] = useState(skill ? { ...skill, description: skillText(skill) } : BLANK);
  const [msg, setMsg] = useState(skill?.builtin ? ['muted', t('Bu yerleşik bir yetenek. Kaydedersen aynı adla senin sürümün kullanılır; silince yerleşik olana döner.')] : null);
  const put = (key) => (e) => setK((o) => ({ ...o, [key]: e?.target ? e.target.value : e }));
  const fail = (e) => setMsg(['danger', e.message]);
  const save = () => call('skill_save', { md: toMd(k), old: skill && !skill.builtin ? skill.name : '' }).then(done, fail);
  const read = async () => {
    const file = await pickFile('.md');
    call('skill_read', { md: await file.text() }).then((r) => { setK(r); setMsg(['accent', t('İçe aktarıldı: {path}', { path: file.name })]); }, fail);
  };
  const write = async () => {
    try {
      const r = await call('skill_read', { md: toMd(k) });
      if (window.SpypaperApp) return window.SpypaperApp.save('SKILL.md', r.md); // Android uygulaması
      const url = URL.createObjectURL(new Blob([r.md], { type: 'text/markdown' }));
      Object.assign(document.createElement('a'), { href: url, download: 'SKILL.md' }).click();
      setTimeout(() => URL.revokeObjectURL(url), 10000);
    } catch (e) {
      fail(e);
    }
  };
  return html`<${Frame} title=${skill ? t('Yetenek: /{name}', { name: skill.name }) : t('Yetenek oluştur')} wide onClose=${() => done()} footer=${html`<${Button} onClick=${read}>${t('SKILL.md İçe Aktar…')}</${Button}><${Button} onClick=${write}>${t('SKILL.md Dışa Aktar…')}</${Button}><span class="grow"></span>
      <${Button} onClick=${() => done()}>${t('İptal')}</${Button}><${Button} kind="primary" onClick=${save}>${t('Kaydet')}</${Button}>`}>
    <p class="muted">${t("Yetenek, Esplora'ya bir iş için özel talimatlar verir. Sohbette /ad yazarak çağrılır (ör. /yedekkontrol). SKILL.md biçiminde içe ve dışa aktarabilirsin.")}</p>
    <div class="form"><label for="sk-name">${t('Komut adı')}</label><div class="row"><span class="mono">/</span><input id="sk-name" class="grow mono" maxlength="31" spellcheck=${false} autocapitalize="off" placeholder="ornek-yetenek" value=${k.name} onInput=${put('name')} /></div>
      <label for="sk-desc">${t('Açıklama')}</label><input id="sk-desc" maxlength="300" placeholder=${t('Bu yetenek ne yapar? (komut listesinde görünür)')} value=${k.description} onInput=${put('description')} />
      <label for="sk-scope">${t('Görebildiği veriler')}</label><${Select} id="sk-scope" value=${k.scope} options=${SCOPES.map(([v, n]) => [v, t(n)])} onChange=${put('scope')} /></div>
    <h3>${t('Talimatlar')}</h3>
    <textarea rows="10" maxlength="6000" aria-label=${t('Talimatlar')} value=${k.body} onInput=${put('body')}
      placeholder=${t("Esplora bu yetenek çağrıldığında ne yapsın? Örnek:\n1. Son yedeğin ne zaman alındığına bak.\n2. 24 saatten eskiyse uyar ve Zamanlanmış Görevler'de yedek görevi öner.\n3. Cevabı tek bir tabloyla ver.")}></textarea>
    ${msg && html`<p class=${msg[0]} role="status">${msg[1]}</p>`}</${Frame}>`;
}

/** Kaydedildiyse yeni liste. */
export const skillForm = (skill) => open((done) => html`<${Skill} skill=${skill} done=${done} />`);

function Skills({ first, done }) {
  const [list, setList] = useState(first);
  const edit = async (k) => {
    const r = await skillForm(k);
    if (Array.isArray(r)) setList(r);
  };
  const remove = async (k) => (await ask(t('Onay'), t("'{name}' silinsin mi?", { name: `/${k.name}` }), { danger: true }))
    && call('skill_delete', { name: k.name }).then(setList, error);
  return html`<${Frame} title=${t('Yetenekler')} wide onClose=${() => done()} footer=${html`<${Button} kind="primary" icon="plus" onClick=${() => edit()}>${t('Yeni…')}</${Button}><span class="grow"></span><${Button} onClick=${() => done()}>${t('Kapat')}</${Button}>`}>
    <p class="muted">${t('Sohbette /ad yazarak çağır. Yerleşik yetenekleri açıp kendi sürümünü kaydedebilirsin.')}</p>
    <ul class="plain-list chats">${list.map((k) => html`<li class="row" key=${k.name}><button type="button" class="plain-pick grow" onClick=${() => edit(k)}><b class="mono">/${k.name}</b> <small class="muted tag">${k.builtin ? t('yerleşik') : k.edited ? t('düzenlenmiş') : t('senin')}</small>
      <small>${skillText(k)}</small></button>${!k.builtin && html`<${Button} kind="danger" onClick=${() => remove(k)}>${t('Sil')}</${Button}>`}</li>`)}</ul></${Frame}>`;
}

export async function skillList() {
  const first = await call('skills').catch(error);
  if (Array.isArray(first)) await open((done) => html`<${Skills} first=${first} done=${done} />`);
}

const TONES = [['formal', 'Resmî'], ['balanced', 'Dengeli'], ['friendly', 'Samimi'], ['playful', 'Esprili']];
const LENGTHS = [['short', 'Kısa'], ['normal', 'Normal'], ['detailed', 'Ayrıntılı']];

function Style({ done }) {
  const s = S.settings;
  const [f, setF] = useState({ esplora_tone: s.esplora_tone || 'balanced', esplora_length: s.esplora_length || 'normal', esplora_user_name: s.esplora_user_name || '', esplora_emoji: !!s.esplora_emoji });
  const put = (key) => (e) => setF((o) => ({ ...o, [key]: e?.target ? e.target.value : e }));
  const save = async () => {
    try {
      for (const [k, v] of Object.entries(f)) await setSetting(k, v);
      done(true);
    } catch (e) {
      error(e);
    }
  };
  return html`<${Frame} title=${t('Esplora nasıl konuşsun?')} onClose=${() => done()} footer=${html`<${Button} onClick=${() => done()}>${t('İptal')}</${Button}><${Button} kind="primary" onClick=${save}>${t('Kaydet')}</${Button}>`}>
    <div class="form"><label for="es-tone">${t('Üslup')}</label><${Select} id="es-tone" value=${f.esplora_tone} options=${TONES.map(([v, n]) => [v, t(n)])} onChange=${put('esplora_tone')} />
      <label for="es-length">${t('Cevap uzunluğu')}</label><${Select} id="es-length" value=${f.esplora_length} options=${LENGTHS.map(([v, n]) => [v, t(n)])} onChange=${put('esplora_length')} />
      <label for="es-name">${t('Sana nasıl hitap etsin?')}</label><input id="es-name" maxlength="40" placeholder=${t('İsteğe bağlı')} value=${f.esplora_user_name} onInput=${put('esplora_user_name')} />
      <span></span><${Toggle} label=${t('Emoji kullanabilsin')} checked=${f.esplora_emoji} onChange=${put('esplora_emoji')} /></div></${Frame}>`;
}

export const styleForm = () => open((done) => html`<${Style} done=${done} />`);

/** Rapor satırları: baştaki `[[ad]] ` ikondur. */
const ReportLine = ({ text }) => {
  const [, icon, rest] = text.match(/^\[\[([a-z0-9-]+)\]\] (.*)$/s) ?? [null, null, text];
  return html`<p class=${icon ? 'row' : 'sub-line'}>${icon && html`<${Icon} name=${icon} />`}<span>${rest}</span></p>`;
};

function Report({ s, first, done }) {
  const [r, setR] = useState(first);
  const fresh = () => call('server.esplora_report', { server: s.id, new: true }).then(setR, error);
  const explain = () => {
    done();
    askEsplora(s, `${t('Bu sunucu raporunu yorumla; sorun varsa nedenini ve ne yapmam gerektiğini söyle.')}\n\n${r.text}`, t('Son raporu yorumla'));
  };
  return html`<${Frame} title=${t('Esplora raporu')} wide onClose=${() => done()} footer=${html`<${Button} icon="rotate-ccw" onClick=${fresh}>${t('Yeni rapor (son 24 saat)')}</${Button}><span class="grow"></span>
      <${Button} onClick=${() => done()}>${t('Kapat')}</${Button}><${Button} kind="primary" icon="sparkles" onClick=${explain}>${t("Esplora'ya Yorumlat")}</${Button}>`}>
    <h3>${r.title}</h3><div class="report select">${r.lines.filter(Boolean).map((x, i) => html`<${ReportLine} key=${i} text=${x} />`)}</div></${Frame}>`;
}

export async function lastReport(s) {
  const first = await call('server.esplora_report', { server: s.id }).catch(error);
  if (first?.lines) await open((done) => html`<${Report} ...${{ s, first, done }} />`);
}
