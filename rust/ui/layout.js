// Panel Düzeni: sekmelerin sırası, görünürlüğü, adı ve açıklaması; gösterge panelinin kartları; kenar çubuğu genişliği.
import { html, useRef, useState } from './vendor/preact.js';
import { t } from './i18n.js';
import { S, setSetting } from './state.js';
import { Button, Icon, IconButton, Toggle } from './widgets.js';
import { Frame, error, open, warn } from './dialogs.js';
import { GROUPS, NAV_WIDTH, PAGES, defaultDesc, defaultTitle, pageOrder } from './nav.js';
import { CARDS } from './pages/dashboard.js';

function Editor({ done }) {
  const s = S.settings;
  const first = pageOrder(s);
  const [groups, setGroups] = useState(first.groups);
  const [hidden, setHidden] = useState(first.hidden);
  const [names, setNames] = useState({ ...s.page_names });
  const [descs, setDescs] = useState({ ...s.page_descs });
  const [off, setOff] = useState(new Set(s.dashboard_hidden ?? []));
  const [width, setWidth] = useState(Number(s.nav_width) || NAV_WIDTH.normal);
  const [pick, setPick] = useState(first.groups[0].pages[0]);
  const list = useRef();
  const drag = useRef(null);

  const move = (key, page, to) => setGroups((all) => all.map((g) => {
    if (g.key !== key) return g;
    const pages = g.pages.filter((p) => p !== page);
    pages.splice(Math.max(0, Math.min(pages.length, to)), 0, page);
    return { ...g, pages };
  }));
  const flip = (set, key) => (on) => set((old) => {
    const next = new Set(old);
    on ? next.delete(key) : next.add(key);
    return next;
  });
  // Sürükleme fare, kalem ve dokunmayla çalışır; klavyeyle ↑ ↓ düğmeleri kullanılır
  const down = (key, page) => (e) => {
    setPick(page);
    drag.current = { key, page };
    e.currentTarget.setPointerCapture(e.pointerId);
    e.preventDefault();
  };
  const over = (e) => {
    if (!drag.current) return;
    const { key, page } = drag.current;
    const rows = [...list.current.querySelectorAll(`[data-group="${key}"]`)];
    const to = rows.findIndex((r) => {
      const b = r.getBoundingClientRect();
      return e.clientY < b.top + b.height / 2;
    });
    const now = rows.findIndex((r) => r.dataset.page === page);
    const at = to < 0 ? rows.length - 1 : to > now ? to - 1 : to;
    if (at !== now) move(key, page, at);
  };
  const edit = (set) => (e) => {
    const text = e.target.value;
    set((old) => {
      const { [pick]: _, ...rest } = old;
      return text.trim() ? { ...rest, [pick]: text } : rest;
    });
  };
  const defaults = () => {
    setGroups(pageOrder({}).groups);
    setHidden(new Set());
    setOff(new Set());
    setNames({});
    setDescs({});
    setWidth(NAV_WIDTH.normal);
  };
  const trim = (o) => Object.fromEntries(Object.entries(o).map(([k, v]) => [k, v.trim()]));
  const save = async () => {
    if (hidden.size >= PAGES.length) return warn(t('Uyarı'), t('En az bir sekme görünür kalmalı.'));
    const order = groups.flatMap((g) => g.pages);
    try {
      await setSetting('page_order', order.join() === PAGES.join() ? [] : order);
      await setSetting('hidden_pages', [...hidden]);
      await setSetting('dashboard_hidden', [...off]);
      await setSetting('page_names', trim(names));
      await setSetting('page_descs', trim(descs));
      await setSetting('nav_width', width);
      done();
    } catch (e) {
      error(e);
    }
  };
  return html`<${Frame} wide title=${t('Panel Düzeni')} onClose=${() => done()} footer=${html`<${Button} onClick=${defaults}>${t('Varsayılana Dön')}</${Button}><span class="grow"></span>
      <${Button} onClick=${() => done()}>${t('İptal')}</${Button}><${Button} kind="primary" onClick=${save}>${t('Kaydet')}</${Button}>`}>
    <div class="layout">
      <section><h3>${t('Sekmeler')}</h3>
        <p class="muted">${t('Sürükleyerek sırala, işareti kaldırarak gizle. Sekmeler kendi grupları içinde sıralanır; ilk görünen sekme sunucu açılınca gelir. Bir sekmeyi seçip adını ve açıklamasını değiştirebilirsin.')}</p>
        <div class="sortable" ref=${list} onPointerMove=${over} onPointerUp=${() => { drag.current = null; }} onPointerCancel=${() => { drag.current = null; }}>
          ${groups.map((g) => html`<h4 key=${g.key}>${t(g.title)}</h4>${g.pages.map((p, i) => html`<div key=${p} data-group=${g.key} data-page=${p} class="sort-row ${p === pick ? 'on' : ''} ${hidden.has(p) ? 'off' : ''}">
            <span class="handle" onPointerDown=${down(g.key, p)} aria-hidden="true">⋮⋮</span>
            <input type="checkbox" aria-label=${names[p] || defaultTitle(p)} checked=${!hidden.has(p)} onChange=${(e) => flip(setHidden, p)(e.target.checked)} />
            <button type="button" class="grow" aria-pressed=${p === pick} onClick=${() => setPick(p)}>${names[p] || defaultTitle(p)}</button>
            <${IconButton} icon="chevron-up" size=${14} label=${t('Yukarı taşı')} disabled=${i === 0} onClick=${() => move(g.key, p, i - 1)} />
            <${IconButton} icon="chevron-down" size=${14} label=${t('Aşağı taşı')} disabled=${i === g.pages.length - 1} onClick=${() => move(g.key, p, i + 1)} /></div>`)}`)}
        </div></section>
      <section>
        <h3>${t('Seçili sekme')}</h3>
        <label class="field">${t('Seçili sekmenin adı')}<input value=${names[pick] ?? ''} placeholder=${defaultTitle(pick)} onInput=${edit(setNames)} /></label>
        <label class="field">${t('Açıklama (sekmenin üzerine gelince görünür)')}<input value=${descs[pick] ?? ''} placeholder=${defaultDesc(pick)} onInput=${edit(setDescs)} /></label>
        <h3>${t('Gösterge paneli kartları')}</h3>
        <div class="checks">${CARDS.map(([key, title]) => html`<${Toggle} key=${key} label=${t(title)} checked=${!off.has(key)} onChange=${flip(setOff, key)} />`)}</div>
        <h3>${t('Kenar çubuğu genişliği')}</h3>
        <p class="muted">${t('Kenar çubuğunun sağ kenarını fareyle sürükleyerek de değiştirebilirsin.')}</p>
        <input type="range" aria-label=${t('Kenar çubuğu genişliği')} min=${NAV_WIDTH.min} max=${NAV_WIDTH.max} step="5" value=${width} onInput=${(e) => setWidth(+e.target.value)} />
      </section></div></${Frame}>`;
}

export const editLayout = () => open((done) => html`<${Editor} done=${done} />`);
