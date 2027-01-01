// Canlı Konsol. Binlerce satır aktığı için satırlar Preact ile değil doğrudan çizilir.
import { html, useEffect, useRef, useState } from '../vendor/preact.js';
import { call, on } from '../api.js';
import { t } from '../i18n.js';
import { S, running } from '../state.js';
import { Button, Icon, IconButton, MenuButton, Toggle } from '../widgets.js';
import { error } from '../dialogs.js';
import { sendCommand } from '../actions.js';

const STAMP = /^\[[^\]]*\]\s*(?:\[[^\]]*\]\s*)*:?\s*/;
/** Yalnızca saati ve sayıları farklı olan satırlar art arda gelirse tek satırda sayılır. */
const repeatKey = (text) => text.replace(STAMP, '').replace(/-?\d+/g, '#').trim();

/** Sunucu başına: "Temizle"den önceki son satır ve yazılmış komutlar (sayfa kapanınca da durur). */
const memory = new Map();
const remember = (id) => memory.get(id) ?? memory.set(id, { cleared: 0, commands: [] }).get(id);

class Screen {
  constructor(box) {
    this.box = box;
    this.last = 0;
    this.key = null;
    this.times = 1;
  }

  add(lines, limit) {
    const { box } = this;
    const end = box.scrollHeight - box.scrollTop - box.clientHeight < 24; // yukarı kaydırılmadıysa sonda kalır
    const batch = document.createDocumentFragment();
    for (const [n, kind, text] of lines) {
      if (n <= this.last) continue;
      this.last = n;
      const key = repeatKey(text);
      const prev = batch.lastChild ?? box.lastChild;
      if (key && key === this.key && prev) {
        this.times += 1;
        prev.firstChild.data = text;
        prev.dataset.times = `  (×${this.times})`;
        continue;
      }
      this.key = key;
      this.times = 1;
      const row = document.createElement('div');
      row.className = 'l-' + kind;
      row.append(text || ' ');
      batch.append(row);
    }
    box.append(batch);
    while (box.childElementCount > limit) box.firstChild.remove();
    if (end) box.scrollTop = box.scrollHeight;
  }

  clear() {
    this.box.replaceChildren();
    this.key = null;
  }
}

function Find({ box, close, version }) {
  const [text, setText] = useState('');
  const [exact, setExact] = useState(false);
  const [hits, setHits] = useState([]);
  const [at, setAt] = useState(-1);
  const show = (list, i) => {
    box.current.querySelector('.hit-now')?.classList.remove('hit-now');
    setAt(i);
    list[i]?.classList.add('hit-now');
    list[i]?.scrollIntoView({ block: 'center' });
  };
  const search = (keep) => {
    const norm = (x) => (exact ? x : x.toLocaleLowerCase(document.documentElement.lang));
    const want = norm(text);
    const list = [];
    for (const row of box.current.children) {
      const hit = !!want && norm(row.textContent).includes(want);
      row.classList.toggle('hit', hit);
      if (hit) list.push(row);
    }
    setHits(list);
    if (!keep) show(list, list.length - 1);
  };
  useEffect(() => search(false), [text, exact]);
  // yeni satırlar: sayaç güncellenir, bulunulan eşleşme yerinde kalır
  useEffect(() => {
    const wait = setTimeout(() => text && search(true), 300);
    return () => clearTimeout(wait);
  }, [version]);
  useEffect(() => () => box.current?.querySelectorAll('.hit').forEach((r) => r.classList.remove('hit', 'hit-now')), []);
  const step = (d) => hits.length && show(hits, (at + d + hits.length) % hits.length);
  const keys = (e) => {
    if (e.key === 'Enter') step(e.shiftKey ? -1 : 1);
    else if (e.key === 'Escape') close();
  };
  return html`<div class="row find"><${Icon} name="search" />
    <input class="grow" autofocus ref=${(el) => el && !el.dataset.seen && ((el.dataset.seen = 1), el.focus())} value=${text} onInput=${(e) => setText(e.target.value)} onKeyDown=${keys}
      placeholder=${t('Konsolda ara…  (Enter: sonraki · Shift+Enter: önceki · Esc: kapat)')} aria-label=${t('Ara')} />
    <span class="muted count">${text ? `${hits.length ? at + 1 : 0} / ${hits.length}` : ''}</span>
    <${Toggle} label=${t('Büyük/küçük harf')} checked=${exact} onChange=${setExact} />
    <${IconButton} icon="chevron-up" label=${t('Önceki')} onClick=${() => step(-1)} /><${IconButton} icon="chevron-down" label=${t('Sonraki')} onClick=${() => step(1)} />
    <${IconButton} icon="x" label=${t('Kapat')} onClick=${close} /></div>`;
}

export function ConsolePage({ s }) {
  const box = useRef();
  const screen = useRef();
  const input = useRef();
  const past = useRef(-1);
  const [find, setFind] = useState(false);
  const [version, setVersion] = useState(0);
  const mem = remember(s.id);
  const limit = Number(S.settings.console_max_lines) || 5000;

  useEffect(() => {
    const scr = (screen.current = new Screen(box.current));
    scr.last = mem.cleared;
    let early = []; // geçmiş gelmeden önce akan satırlar
    const add = (v) => {
      scr.add(v, limit);
      setVersion((x) => x + 1);
    };
    const load = () => call('server.console', { server: s.id, after: scr.last }).then((v) => {
      add(v);
      add(early ?? []);
      early = null;
    }, error);
    const offs = [on('lines', (e) => e.s === s.id && (early ? early.push(...e.v) : add(e.v))), on('sync', load)];
    load();
    return () => offs.forEach((f) => f());
  }, [s.id]);

  useEffect(() => {
    const keys = (e) => {
      if ((e.ctrlKey || e.metaKey) && e.code === 'KeyF') {
        e.preventDefault();
        setFind(true);
      }
    };
    addEventListener('keydown', keys);
    return () => removeEventListener('keydown', keys);
  }, []);

  const submit = async (e) => {
    e.preventDefault();
    const cmd = input.current.value.trim();
    if (!cmd || !(await sendCommand(s, cmd))) return;
    if (mem.commands.at(-1) !== cmd) mem.commands.push(cmd);
    past.current = -1;
    input.current.value = '';
  };
  const history = (e) => {
    const step = { ArrowUp: 1, ArrowDown: -1 }[e.key];
    if (!step || !mem.commands.length) return;
    past.current = Math.max(-1, Math.min(mem.commands.length - 1, past.current + step));
    input.current.value = past.current < 0 ? '' : mem.commands.at(-1 - past.current);
    e.preventDefault();
  };
  const clear = () => {
    mem.cleared = screen.current.last;
    screen.current.clear();
    setVersion((x) => x + 1);
  };
  const up = running(s);
  const weather = [['Güneşli', 'clear', 'sun'], ['Yağmurlu', 'rain', 'cloud-rain'], ['Fırtınalı', 'thunder', 'cloud-lightning']]
    .map(([text, key, icon]) => ({ text: t(text), icon, disabled: !up, onClick: () => sendCommand(s, `weather ${key}`) }));
  if (!up) weather.push(null, { text: t('Önce sunucuyu başlat'), disabled: true });
  return html`<div class="console-page">
    <div class="console" ref=${box} role="log" aria-live="off" aria-label=${t('Canlı Konsol')} tabindex="0"></div>
    ${find && html`<${Find} box=${box} version=${version} close=${() => { setFind(false); input.current.focus(); }} />`}
    <form class="row" onSubmit=${submit}><input class="grow mono" ref=${input} onKeyDown=${history} autocomplete="off" autocapitalize="off" spellcheck="false"
        aria-label=${t('Komut')} placeholder=${t('Komut yaz (örn. say merhaba, time set day)')} />
      <${Button} kind="primary" type="submit">${t('Gönder')}</${Button}>
      ${!s.proxy && html`<${MenuButton} up items=${weather} title=${t('Havayı değiştir')}>${t('Hava ▾')}</${MenuButton}>`}
      <${Button} onClick=${clear}>${t('Temizle')}</${Button}></form></div>`;
}
