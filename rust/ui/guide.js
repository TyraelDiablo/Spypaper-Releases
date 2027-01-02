// Kullanım kılavuzu, ilk açılış turu, yenilikler ve yasal metinler.
import { html, useEffect, useMemo, useRef, useState } from './vendor/preact.js';
import { call, openLink } from './api.js';
import { fold, t } from './i18n.js';
import { S, setSetting } from './state.js';
import { pageTitle } from './nav.js';
import { Button, Tabs } from './widgets.js';
import { Frame, error, open } from './dialogs.js';
import { SECTIONS, TOUR } from './guidetext.js';

export const SOURCE = 'https://github.com/TyraelDiablo/Spypaper-Releases';
const NEWS_VERSION = '3.1';
const NEWS = [
  'Spypaper Rust ile baştan yazıldı. Ayarların, sunucuların ve yedeklerin olduğu gibi duruyor.',
  'Panel artık tarayıcıda da açılır: telefonda Termux ile ya da ekranı olmayan bir bilgisayarda çalıştırabilirsin.',
  'Linux ve macOS sürümleri geldi.',
];
const DISCLAIMER = [
  'Spypaper olduğu gibi, hiçbir garanti verilmeden sunulur ve kullanımı kendi sorumluluğundadır. Yasaların izin verdiği ölçüde geliştirici; dünya kaybı, sunucu çökmesi ya da veri kaybından sorumlu tutulamaz. Önemli işlemlerden önce yedek al.',
  'Spypaper yapay zeka yardımıyla geliştirildi; kodda ve çevirilerde hata olabilir.',
];

function Tour({ done }) {
  const [i, setI] = useState(0);
  const [head, body] = TOUR[i];
  const last = i === TOUR.length - 1;
  return html`<${Frame} title=${t("Spypaper'a hoş geldin")} onClose=${() => done()} footer=${html`<${Button} kind="flat" onClick=${() => done()}>${t('Turu Atla')}</${Button}><span class="grow"></span>
      <${Button} disabled=${!i} onClick=${() => setI(i - 1)}>${t('Geri')}</${Button}><${Button} kind="primary" autofocus onClick=${() => (last ? done() : setI(i + 1))}>${last ? t('Bitir') : t('İleri')}</${Button}>`}>
    <p class="muted">${t('{n} / {total}', { n: i + 1, total: TOUR.length })}</p><h2>${t(head)}</h2><p class="tour">${t(body)}</p></${Frame}>`;
}
const tour = () => open((done) => html`<${Tour} done=${done} />`);

const pageName = (key) => (key ? pageTitle(key, S.settings) + (key.startsWith('Bedrock') ? ' (Bedrock)' : '') : '');

function Guide({ page, done }) {
  const [q, setQ] = useState('');
  const first = SECTIONS.find(([, , items]) => items.some(([k]) => k === page)) ?? SECTIONS[0];
  const [pick, setPick] = useState(first[0]);
  const shown = useMemo(() => {
    const want = fold(q.trim());
    return SECTIONS.filter(([, title, items]) => fold([t(title), ...items.flatMap(([k, x]) => [pageName(k), t(x)])].join('\n')).includes(want));
  }, [q]);
  const at = shown.find(([id]) => id === pick) ?? shown[0];
  const box = useRef();
  useEffect(() => { box.current?.querySelector(`[data-page="${page}"]`)?.scrollIntoView({ block: 'nearest' }); }, []);
  return html`<${Frame} title=${t('Kullanım Kılavuzu')} wide onClose=${() => done()} footer=${html`<${Button} onClick=${tour}>${t('Turu Göster')}</${Button}><span class="grow"></span><${Button} kind="primary" onClick=${() => done()}>${t('Kapat')}</${Button}>`}>
    <input type="search" autofocus value=${q} onInput=${(e) => setQ(e.target.value)} placeholder=${t('Kılavuzda ara…')} aria-label=${t('Kılavuzda ara…')} />
    <div class="guide"><ul>${shown.map(([id, title]) => html`<li key=${id}><button type="button" class=${id === at?.[0] ? 'on' : ''} onClick=${() => setPick(id)}>${t(title)}</button></li>`)}</ul>
      <div ref=${box}>${at && html`<h2>${t(at[1])}</h2>${at[2].map(([k, text]) => html`<section key=${k} data-page=${k}>${k && html`<h3>${pageName(k)}</h3>`}<p>${t(text)}</p></section>`)}`}</div></div>
  </${Frame}>`;
}
export const guide = (page) => open((done) => html`<${Guide} page=${page} done=${done} />`);

const Disclaimer = () => html`<div class="note warnbox"><h3>${t('Sorumluluk reddi')}</h3>${DISCLAIMER.map((d) => html`<p>${t(d)}</p>`)}</div>`;

const news = () => open((done) => html`<${Frame} title=${t('Spypaper {v} ile gelenler', { v: NEWS_VERSION })} onClose=${() => done()} footer=${html`<${Button} kind="flat" onClick=${() => openLink(SOURCE + '/releases')}>${t('Sürüm notları')}</${Button}><span class="grow"></span>
    <${Button} kind="primary" autofocus onClick=${() => done()}>${t('Devam')}</${Button}>`}>
  <ul class="news">${NEWS.map((n) => html`<li>${t(n)}</li>`)}</ul><${Disclaimer} /><p class="muted">${t('Devam ederek bu uyarıyı okuduğunu onaylarsın.')}</p></${Frame}>`);

/** İlk açılışta tur, yeni sürümün ilk açılışında yenilikler; birer kez. */
export async function firstRun() {
  const { settings: s, boot } = S;
  if (!boot.version.includes('-') && s.news_seen !== NEWS_VERSION) {
    setSetting('news_seen', NEWS_VERSION).catch(error);
    await news();
  }
  if (!s.tour_done) {
    setSetting('tour_done', true).catch(error);
    await tour();
  }
}

/** Yasal metinlerin kullandığı kadar Markdown: başlık, liste, tablo, kalın, bağlantı. */
function Markdown({ text }) {
  const link = (url, name = url) => html`<a href=${url} onClick=${(e) => { e.preventDefault(); openLink(url); }}>${name}</a>`;
  const one = (p) => {
    const named = p.match(/^\[([^\]]+)\]\(([^)]*)\)$/);
    if (named) return /^https?:/.test(named[2]) ? link(named[2], named[1]) : named[1];
    return p.startsWith('**') ? html`<b>${p.slice(2, -2)}</b>` : p.startsWith('`') ? html`<code>${p.slice(1, -1)}</code>` : /^https?:/.test(p) ? link(p)
      : p.length > 2 && p.startsWith('*') ? html`<i>${p.slice(1, -1)}</i>` : p;
  };
  const inline = (s) => s.split(/(\[[^\]]+\]\([^)]*\)|\*\*.+?\*\*|\*[^*\s][^*]*\*|`.+?`|https?:\/\/[^\s)>|]+)/).map(one);
  // ``` arasındaki lisans metinleri olduğu gibi gösterilir
  const parts = text.split(/^```.*$/m);
  if (parts.length > 2) return parts.map((p, i) => (i % 2 ? html`<pre dir="ltr">${p.trim()}</pre>` : html`<${Markdown} text=${p} />`));
  return text.split(/\n{2,}/).map((b) => {
    const lines = b.trim().split('\n');
    const head = lines[0].match(/^(#+)\s+(.*)/);
    if (head) return html`${head[1].length < 3 ? html`<h2>${inline(head[2])}</h2>` : html`<h3>${inline(head[2])}</h3>`}${lines.length > 1 && html`<${Markdown} text=${lines.slice(1).join('\n')} />`}`;
    if (lines[0].startsWith('|')) {
      return html`<div class="table-box"><table class="table">${lines.filter((l) => !/^\|[\s:|-]+$/.test(l)).map((l) => html`<tr>${l.replace(/^\||\|\s*$/g, '').split('|').map((c) => html`<td>${inline(c.trim())}</td>`)}</tr>`)}</table></div>`;
    }
    if (/^\s*[-*] /.test(lines[0])) return html`<ul>${b.trim().split(/\n\s*[-*] /).map((l) => html`<li>${inline(l.replace(/^\s*[-*] /, '').replace(/\n\s*/g, ' '))}</li>`)}</ul>`;
    return /^-{3,}$/.test(b.trim()) ? html`<hr />` : html`<p>${inline(lines.join(' '))}</p>`;
  });
}

function Legal({ d, done }) {
  const [tab, setTab] = useState('license');
  return html`<${Frame} title=${t('Lisans ve Gizlilik')} wide onClose=${() => done()} footer=${html`<${Button} onClick=${() => done()}>${t('Kapat')}</${Button}>`}>
    <${Tabs} value=${tab} onChange=${setTab} items=${[['license', t('Lisans')], ['privacy', t('Gizlilik')], ['third', t('Üçüncü Taraf')]]} />
    <div class="legal" key=${tab} tabindex="0">${tab === 'license' ? html`<h3>Spypaper v${S.boot.version} · GPL-3.0</h3><p>© 2026-2027 Serkan Aynacı (TyraelDiablo)</p>
        <p>${t('Spypaper özgür ve açık kaynak bir yazılımdır: GNU Genel Kamu Lisansı sürüm 3 (GPL-3.0) ile lisanslanmıştır. Programı ücretsiz kullanabilir, inceleyebilir, değiştirebilir ve paylaşabilirsin. Değiştirilmiş bir sürümü dağıtırsan onun kaynak kodunu da aynı lisansla paylaşman gerekir. Program hiçbir garanti olmadan sunulur.')}</p>
        <${Disclaimer} /><p>${t('Kaynak kodu ve sürümler:')} <a href=${SOURCE} onClick=${(e) => { e.preventDefault(); openLink(SOURCE); }}>${SOURCE}</a></p>
        <p class="muted">${t('Aşağıda lisansın resmî İngilizce metni yer alır; bağlayıcı olan bu metindir.')}</p><pre dir="ltr">${d.license}</pre>`
      : html`<${Markdown} text=${d[tab]} />`}</div></${Frame}>`;
}
export async function legal() {
  const d = await call('legal').catch(error);
  if (d?.license) await open((done) => html`<${Legal} d=${d} done=${done} />`);
}
