// Sorular, uyarılar ve pencereler. Hepsi söz (promise) döndürür: const ok = await ask(...)
import { html, useEffect, useRef, useState } from './vendor/preact.js';
import { Button, Icon, IconButton } from './widgets.js';
import { openLink } from './api.js';
import { t } from './i18n.js';

let stack = [];
let redraw = () => {};
const show = (make) => new Promise((done) => {
  const item = { id: Symbol() };
  const focus = document.activeElement;
  item.close = (v) => {
    stack = stack.filter((x) => x !== item);
    redraw();
    focus?.focus?.();
    done(v);
  };
  item.view = make(item.close);
  stack = [...stack, item];
  redraw();
});

/** Açık pencere var mı (Esc çekmeceyi değil pencereyi kapatsın)? */
export const dialogOpen = () => stack.length > 0;

export function Dialogs() {
  const [, set] = useState(0);
  redraw = () => set((n) => n + 1);
  return stack.map((d) => html`<div class="scrim center" key=${d.id}>${d.view}</div>`);
}

/** Pencere çerçevesi: odak içinde kalır, Esc kapatır. */
export function Frame({ title, kind, wide, onClose, children, footer }) {
  const box = useRef();
  useEffect(() => {
    (box.current.querySelector('[autofocus]') ?? box.current.querySelector('input, select, .btn.primary') ?? box.current).focus();
  }, []);
  const keys = (e) => {
    if (e.key === 'Escape') {
      e.stopPropagation();
      onClose?.();
    }
    if (e.key !== 'Tab') return;
    const all = [...box.current.querySelectorAll('button, input, select, textarea, a[href], [tabindex="0"]')].filter((x) => !x.disabled && x.offsetParent);
    const [first, last] = [all[0], all.at(-1)];
    if (e.shiftKey && document.activeElement === first) {
      last.focus();
      e.preventDefault();
    } else if (!e.shiftKey && document.activeElement === last) {
      first.focus();
      e.preventDefault();
    }
  };
  return html`<div class="dialog ${kind ?? ''} ${wide ? 'wide' : ''}" role="dialog" aria-modal="true" aria-label=${title} tabindex="-1" ref=${box} onKeyDown=${keys}>
    ${!kind && html`<header><h2>${title}</h2>${onClose && html`<${IconButton} icon="x" label=${t('Kapat (Esc)')} onClick=${() => onClose()} />`}</header>`}
    <div class="dialog-body">${children}</div>
    ${footer && html`<footer>${footer}</footer>`}
  </div>`;
}

const KINDS = { info: ['info', 'info'], warning: ['triangle-alert', 'warn'], error: ['circle-x', 'danger'], question: ['circle-help', 'accent'], lock: ['lock', 'accent'] };

// metindeki https:// adresleri tıklanabilir olur
const linkify = (text) => text.split(/(https:\/\/\S+)/).map((p) => p.startsWith('https://')
  ? html`<a href=${p} onClick=${(e) => { e.preventDefault(); openLink(p); }}>${p}</a>` : p);

function Message({ kind, title, text, buttons, main, input, done }) {
  const [icon, color] = KINDS[kind];
  const [value, setValue] = useState(input?.value ?? '');
  const finish = (i) => done(input ? (i === main ? value : null) : i);
  const submit = (e) => {
    e.preventDefault();
    finish(main);
  };
  return html`<${Frame} title=${title} kind="msg ${color}" onClose=${() => finish(0)} footer=${buttons.map(([label, k], i) => html`<${Button}
      kind=${k} key=${i} autofocus=${i === main && !input} onClick=${() => finish(i)}>${label}</${Button}>`)}>
    <span class="seal"><${Icon} name=${icon} size=${22} /></span>
    <div class="grow"><h2>${title}</h2><p class="pre">${linkify(text)}</p>
      ${input && html`<form onSubmit=${submit}><input autofocus type=${input.type ?? 'text'} inputmode=${input.mode} autocomplete="off"
        aria-label=${title} value=${value} onInput=${(e) => setValue(e.target.value)} /></form>`}</div>
  </${Frame}>`;
}

/** Basılan düğmenin sırası; Esc ilk düğmedir. buttons: [[yazı, tür], …] */
export const choose = (kind, title, text, buttons, main = buttons.length - 1) =>
  show((done) => html`<${Message} ...${{ kind, title, text, buttons, main, done }} />`);
export const ask = async (title, text, { yes, no, danger } = {}) =>
  (await choose('question', title, text, [[no ?? t('Hayır'), 'ghost'], [yes ?? t('Evet'), danger ? 'danger' : 'primary']])) === 1;
export const info = (title, text) => choose('info', title, text, [[t('Tamam'), 'primary']]);
export const warn = (title, text) => choose('warning', title, text, [[t('Tamam'), 'primary']]);
export const error = (e) => choose('error', t('Hata'), e?.code === 'offline' ? t('Spypaper\'a ulaşılamıyor.') : String(e?.message ?? e), [[t('Tamam'), 'primary']]);
/** Yazılan metin; vazgeçilirse null. */
export const prompt = (title, text, input = {}) =>
  show((done) => html`<${Message} ...${{ kind: input.type === 'password' ? 'lock' : 'question', title, text, input, done, main: 1,
    buttons: [[t('İptal'), 'ghost'], [t('Tamam'), 'primary']] }} />`);
/** Özel pencere: make(kapat) bir <Frame> döndürür. */
export const open = show;
