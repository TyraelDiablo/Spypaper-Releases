// Günlük: latest.log'un ve eski günlüklerin olayları; tür ve metne göre süzülür.
import { html, useEffect, useRef, useState } from '../vendor/preact.js';
import { call } from '../api.js';
import { fold, t } from '../i18n.js';
import { useEvent } from '../state.js';
import { Button, Card, Empty, Select, Tabs } from '../widgets.js';
import { error } from '../dialogs.js';

const KINDS = {
  join: ['Giriş', 'accent'], leave: ['Çıkış', 'muted-c'], chat: ['Sohbet', ''], death: ['Ölüm', 'danger'], adv: ['Başarım', 'warn'], cmd: ['Komut', 'info'],
  lag: ['Gecikme', 'warn'], warn: ['Uyarı', 'warn'], error: ['Hata', 'danger'], start: ['Başladı', 'accent'], stop: ['Durdu', 'danger'],
};
const FILTERS = [
  ['all', 'Tümü', null], ['join', 'Giriş/Çıkış', ['join', 'leave', 'start', 'stop']], ['chat', 'Sohbet', ['chat']], ['death', 'Ölüm', ['death']],
  ['adv', 'Başarım', ['adv']], ['cmd', 'Komut', ['cmd']], ['bad', 'Uyarı/Hata', ['warn', 'error', 'lag']],
];
const MAX_ROWS = 2000;

export function LogsPage({ s }) {
  const [files, setFiles] = useState([]);
  const [file, setFile] = useState('');
  const [log, setLog] = useState(null); // { gen, total, events }
  const [filter, setFilter] = useState('all');
  const [query, setQuery] = useState('');
  const [follow, setFollow] = useState(true);
  const [copied, setCopied] = useState(null);
  const box = useRef();
  const find = useRef();
  const now = useRef({}); // istekler sırayla: aynı olaylar iki kez eklenmesin
  const live = !file;

  const load = async (fresh) => {
    const q = now.current;
    if (q.busy && !fresh) return (q.again = true);
    const mine = (now.current = { busy: true, log: fresh ? null : q.log });
    try {
      const r = await call('server.events', { server: s.id, file, gen: mine.log?.gen, after: mine.log?.total });
      if (now.current !== mine) return;
      const more = mine.log && r.gen === mine.log.gen;
      mine.log = more ? { ...r, events: [...mine.log.events, ...r.events] } : r;
      setLog(mine.log);
    } catch (e) {
      if (now.current === mine) error(e);
    } finally {
      mine.busy = false;
      if (mine.again && now.current === mine) {
        mine.again = false;
        load();
      }
    }
  };
  useEffect(() => {
    setLog(null);
    load(true);
    return () => { now.current = {}; };
  }, [s.id, file]);
  useEffect(() => { call('server.log_files', { server: s.id }).then(setFiles, error); }, [s.id, log?.gen]);
  useEvent('log', (e) => e.s === s.id && live && load(), [s.id, file]);
  useEvent('sync', () => live && load(true), [s.id, file]);
  useEffect(() => {
    const keys = (e) => {
      if (!(e.ctrlKey || e.metaKey) || e.code !== 'KeyF') return;
      e.preventDefault();
      find.current.focus();
      find.current.select();
    };
    addEventListener('keydown', keys);
    return () => removeEventListener('keydown', keys);
  }, []);

  const kinds = FILTERS.find(([k]) => k === filter)[2];
  const q = fold(query.trim());
  const hits = (log?.events ?? []).filter(([, kind, who, text]) => (!kinds || kinds.includes(kind)) && (!q || fold(who).includes(q) || fold(text).includes(q)));
  const rows = hits.slice(-MAX_ROWS);
  useEffect(() => {
    if (live && follow && box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [log, filter, query, follow]);
  const copy = async (raw, i) => {
    await navigator.clipboard.writeText(raw).catch(() => {});
    setCopied(i);
    setTimeout(() => setCopied(null), 1200);
  };
  const state = (on) => t('Canlı takip: {state}', { state: on ? t('açık') : t('kapalı') });
  return html`<${Card} class="fill">
    <div class="row wrap"><${Select} aria-label=${t('Günlük')} value=${file} onChange=${setFile}
        options=${[['', '● ' + t('Canlı (latest.log)')], ...files.map(([n, d]) => [n, `${d}  ·  ${n}`])]} />
      <span class="grow"></span><input ref=${find} type="search" value=${query} onInput=${(e) => setQuery(e.target.value)} placeholder=${t('Oyuncu ya da metin ara…')} aria-label=${t('Oyuncu ya da metin ara…')} /></div>
    <div class="scroll-x"><${Tabs} label=${t('Tür')} value=${filter} onChange=${setFilter} items=${FILTERS.map(([k, n]) => [k, t(n)])} /></div>
    <div class="table-box grow" ref=${box} tabindex="0">${!log ? html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`
      : rows.length ? html`<table class="table log"><thead><tr><th>${t('Saat')}</th><th>${t('Tür')}</th><th>${t('Oyuncu')}</th><th>${t('Mesaj')}</th></tr></thead><tbody>
        ${rows.map(([time, kind, who, text, raw], i) => html`<tr key=${i} title=${raw} class=${copied === i ? 'copied' : ''} onDblClick=${() => copy(raw, i)}>
          <td class="muted">${time}</td><td><b class=${KINDS[kind]?.[1]}>${t(KINDS[kind]?.[0] ?? kind)}</b></td><td>${who}</td><td class="msg-cell">${text}</td></tr>`)}</tbody></table>`
        : html`<${Empty} icon="search" title=${t('Veri yok')} />`}</div>
    <div class="row wrap"><p class="muted grow">${log && t('{src} · {shown} olay gösteriliyor · toplam {total} satır  —  çift tıkla: ham satırı kopyala', { src: file || 'latest.log', shown: rows.length, total: log.total })}</p>
      ${live && html`<${Button} onClick=${() => setFollow(!follow)}>${state(follow)}</${Button}>`}</div>
  </${Card}>`;
}
