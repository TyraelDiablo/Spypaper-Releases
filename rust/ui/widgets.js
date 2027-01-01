// Ortak bileşenler.
import { html, useEffect, useLayoutEffect, useRef, useState } from './vendor/preact.js';
import ICONS from './icons.js';
import { t } from './i18n.js';

export const Icon = ({ name, size = 16, color }) => html`<svg class="icon" width=${size} height=${size} viewBox="0 0 24 24"
  fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
  style=${color && { color }} dangerouslySetInnerHTML=${{ __html: ICONS[name] ?? '' }} />`;

/** kind: primary | danger | warn | info | ghost | flat */
export const Button = ({ kind = 'ghost', icon, class: cls = '', children, ...rest }) => html`<button type="button"
  class="btn ${kind} ${cls}" ...${rest}>${icon && html`<${Icon} name=${icon} />`}${children}</button>`;

/** Yalnızca simgeli düğme: yazısı üzerine gelince görünür. */
export const IconButton = ({ icon, label, kind = 'flat', size = 18, class: cls = '', ...rest }) => html`<button type="button"
  class="btn square ${kind} ${cls}" title=${label} aria-label=${label} ...${rest}><${Icon} name=${icon} size=${size} /></button>`;

export const Card = ({ title, sub, tip, actions, class: cls = '', children }) => html`<section class="card ${cls}" title=${tip}>
  ${title && html`<header class="card-head"><div class="grow"><h3>${title}</h3>${sub && html`<p class="muted">${sub}</p>`}</div>${actions}</header>`}
  ${children}
</section>`;

export const Toggle = ({ label, title, checked, onChange, disabled, ...rest }) => html`<label class="toggle" title=${title}>
  <input type="checkbox" role="switch" ...${rest} checked=${!!checked} disabled=${disabled} onChange=${(e) => onChange(e.target.checked)} />
  <span class="track"></span><span>${label}</span></label>`;

/** options: [[değer, yazı], …] */
export const Select = ({ value, options, onChange, ...rest }) => html`<select ...${rest}
  onChange=${(e) => onChange(options[e.target.selectedIndex][0])}>
  ${options.map(([v, text]) => html`<option key=${v} selected=${String(v) === String(value)}>${text}</option>`)}</select>`;

/** Seçili öğenin altında/yanında kayan gösterge. `box` içinde [aria-selected=true] öğesini izler. */
export function useMarker(box, deps, side) {
  const [at, setAt] = useState(null);
  useLayoutEffect(() => {
    const place = () => {
      const el = box.current?.querySelector('[aria-selected=true], [aria-current=page]');
      if (!el || !el.offsetParent) return setAt(null);
      setAt(side
        ? { top: el.offsetTop + el.offsetHeight * 0.25, height: el.offsetHeight * 0.5 }
        : { left: el.offsetLeft + 12, width: el.offsetWidth - 24 });
    };
    place();
    const ro = new ResizeObserver(place);
    if (box.current) ro.observe(box.current);
    return () => ro.disconnect();
  }, deps);
  return at && html`<span class="marker ${side ? 'side' : 'under'}" style=${Object.fromEntries(Object.entries(at).map(([k, v]) => [k, v + 'px']))}></span>`;
}

const arrows = (e) => {
  const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
  if (!step) return;
  const all = [...e.currentTarget.querySelectorAll('button')];
  const next = all[(all.indexOf(document.activeElement) + step + all.length) % all.length];
  next?.focus();
  next?.click();
  e.preventDefault();
};

/** Yan yana seçenekler. items: [[değer, yazı], …] */
export function Tabs({ value, items, onChange, kind = 'segments', label }) {
  const box = useRef();
  const marker = useMarker(box, [value, items.map((i) => i[1]).join()]);
  return html`<div class=${kind} role="tablist" aria-label=${label} ref=${box} onKeyDown=${arrows}>
    ${items.map(([v, text]) => html`<button type="button" role="tab" key=${v} aria-selected=${v === value}
      tabindex=${v === value ? 0 : -1} data-text=${text} onClick=${() => onChange(v)}>${text}</button>`)}${marker}</div>`;
}

/** Açılır menü. items: {text, icon, onClick, disabled, checked, hint} ya da null (ayraç). */
export function MenuButton({ items, children, up, ...rest }) {
  const [open, setOpen] = useState(false);
  const box = useRef();
  useEffect(() => {
    if (!open) return;
    const away = (e) => !box.current?.contains(e.target) && setOpen(false);
    document.addEventListener('pointerdown', away);
    box.current.querySelector('[role^=menuitem]:not(:disabled)')?.focus();
    return () => document.removeEventListener('pointerdown', away);
  }, [open]);
  const keys = (e) => {
    if (!open) return;
    const all = [...box.current.querySelectorAll('[role^=menuitem]:not(:disabled)')];
    const i = all.indexOf(document.activeElement);
    if (e.key === 'ArrowDown') all[(i + 1) % all.length]?.focus();
    else if (e.key === 'ArrowUp') all[(i - 1 + all.length) % all.length]?.focus();
    else if (e.key === 'Escape') {
      setOpen(false);
      box.current.querySelector('button').focus();
    } else return;
    e.preventDefault();
    e.stopPropagation();
  };
  return html`<div class="menu-box" ref=${box} onKeyDown=${keys} onDblClick=${(e) => e.stopPropagation()}>
    <${Button} aria-haspopup="menu" aria-expanded=${open} onClick=${() => setOpen(!open)} ...${rest}>${children}</${Button}>
    ${open && html`<div class="menu ${up ? 'up' : ''}" role="menu">${items.map((it, i) => it
      ? html`<button type="button" key=${i} role=${'checked' in it ? 'menuitemradio' : 'menuitem'} aria-checked=${it.checked} disabled=${it.disabled}
          class=${it.checked ? 'on' : ''} onClick=${() => { setOpen(false); it.onClick(); }}>
          ${it.icon && html`<${Icon} name=${it.icon} />`}<span><b>${it.text}</b>${it.hint && html`<small>${it.hint}</small>`}</span></button>`
      : html`<hr key=${i} />`)}</div>`}</div>`;
}

/** İlerleme çubuğu; toplam bilinmiyorsa hareketli. `files`: bayt değil dosya sayısı. */
export const Progress = ({ got = 0, total = 0, files }) => html`<div class="progress"><progress max="1" value=${total ? got / total : null}></progress>
  <span class="muted">${got > 0 && files ? `${got} / ${total}` : got > 0 && `${(got / 1048576).toFixed(1)}${total ? ` / ${(total / 1048576).toFixed(1)}` : ''} MB`}</span></div>`;

export const Empty = ({ icon = 'info', title, children }) => html`<div class="empty"><${Icon} name=${icon} size=${34} /><h3>${title}</h3><p class="muted">${children}</p></div>`;

const STATES = { stopped: ['Kapalı', 'danger'], starting: ['Başlatılıyor…', 'warn'], running: ['Çalışıyor', 'accent'], stopping: ['Kapanıyor…', 'warn'] };
/** Durum rozeti; ana ekranda kapalı sunucu soluk görünür. */
export const StateBadge = ({ state, quiet }) => {
  const [text, color] = STATES[state] ?? STATES.stopped;
  return html`<span class="badge ${quiet && state === 'stopped' ? 'muted-c' : color}"><i class="dot"></i>${t(text)}</span>`;
};
