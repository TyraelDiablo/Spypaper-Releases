// Kod düzenleyici: satır numaraları, renklendirme, arama (Ctrl+F). CodeMirror yalnızca gerekince yüklenir.
import { html, useEffect, useLayoutEffect, useRef, useState } from './vendor/preact.js';
import { t } from './i18n.js';
import { IconButton } from './widgets.js';

let loading;
const load = () => (loading ??= import('./vendor/codemirror.js').catch((e) => {
  loading = null; // bağlantı koptuysa yeniden denensin
  throw e;
}));

const THEME = {
  '&': { height: '100%', color: 'var(--text)', fontSize: '.93rem', direction: 'ltr' },
  '&.cm-focused': { outline: 'none' },
  '.cm-scroller': { fontFamily: 'var(--mono)', lineHeight: '1.5', overflow: 'auto' },
  '.cm-content': { caretColor: 'var(--text)' },
  '.cm-gutters': { background: 'var(--surface-2)', color: 'var(--text-muted)', border: '0' },
  '.cm-lineNumbers .cm-gutterElement': { minWidth: '3.2ch', padding: '0 7px 0 5px' },
  '.cm-activeLine': { background: 'color-mix(in srgb, var(--surface-2) 60%, transparent)' },
  '.cm-activeLineGutter': { background: 'var(--surface-3)', color: 'var(--text)' },
  '.cm-cursor': { borderLeftColor: 'var(--text)' },
  '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground': { background: 'color-mix(in srgb, var(--accent) 30%, transparent)' },
  '.cm-bad': { background: 'color-mix(in srgb, var(--danger) 22%, transparent) !important' },
  '.cm-searchMatch': { background: 'color-mix(in srgb, var(--warn) 32%, transparent)' },
  '.cm-searchMatch-selected': { background: 'color-mix(in srgb, var(--warn) 65%, transparent)' },
};

/** Enter: önceki satırın girintisi korunur, "anahtar:" satırından sonra bir kademe artar. */
const newline = (view) => {
  const { state } = view;
  const indent = state.facet(view.cm.indentUnit);
  view.dispatch(state.changeByRange((r) => {
    const line = state.doc.lineAt(r.from);
    const before = line.text.slice(0, r.from - line.from);
    const text = state.lineBreak + before.match(/^ */)[0] + (view.kind !== 'json' && before.trimEnd().endsWith(':') ? indent : '');
    return { changes: { from: r.from, to: r.to, insert: text }, range: view.cm.EditorSelection.cursor(r.from + text.length) };
  }), { scrollIntoView: true, userEvent: 'input' });
  return true;
};

function create(cm, host, { text, kind, label, readOnly, onChange, onFind, onSave }) {
  const { EditorState, EditorView, StateEffect, StateField, Decoration, keymap, tags: g } = cm;
  // sayfanın stil kuralları (CSP) satır içi <style>'a izin vermez; gölge kökte CodeMirror hazır stil sayfası kullanır
  const root = host.shadowRoot ?? host.attachShadow({ mode: 'open' });
  const bad = StateEffect.define();
  const badLine = StateField.define({
    create: () => Decoration.none,
    update(deco, tr) {
      for (const e of tr.effects) {
        if (e.is(bad)) return e.value ? Decoration.set(Decoration.line({ class: 'cm-bad' }).range(tr.state.doc.line(Math.min(e.value, tr.state.doc.lines)).from)) : Decoration.none;
      }
      return deco.map(tr.changes);
    },
    provide: (f) => EditorView.decorations.from(f),
  });
  const color = (names, style) => ({ tag: names, ...style });
  const style = cm.HighlightStyle.define([
    color([g.comment], { color: 'var(--text-muted)', fontStyle: 'italic' }),
    color([g.definition(g.propertyName), g.propertyName, g.definition(g.variableName), g.attributeName, g.atom], { color: 'color-mix(in srgb, var(--info) var(--ink-mix, 100%), #000)' }),
    color([g.string, g.special(g.string), g.quote], { color: 'color-mix(in srgb, var(--warn) var(--ink-mix, 100%), #000)' }),
    color([g.number], { color: 'color-mix(in srgb, var(--purple) var(--ink-mix, 100%), #000)' }),
    color([g.keyword, g.bool, g.null, g.heading, g.meta], { color: 'color-mix(in srgb, var(--accent) var(--ink-mix, 100%), #000)', fontWeight: '600' }),
  ]);
  const mode = { yaml: cm.yaml, toml: cm.toml, json: cm.json, properties: cm.properties }[kind] ?? (/\.(conf|cfg|ini|hocon|json5|snbt|lang)$/i.test(label) && cm.properties);
  const unit = kind === 'json' ? '    ' : '  ';
  const keys = [
    { key: 'Mod-s', run: () => (onSave(), true), preventDefault: true },
    { key: 'Mod-f', run: () => (onFind(), true), preventDefault: true },
    { key: 'Enter', run: newline },
    // YAML sekme kabul etmez
    { key: 'Tab', run: (v) => (v.dispatch(v.state.replaceSelection(unit), { scrollIntoView: true, userEvent: 'input' }), true), shift: cm.indentLess },
  ];
  const view = new EditorView({
    root,
    parent: root,
    state: EditorState.create({
      doc: text,
      extensions: [cm.lineNumbers(), cm.highlightActiveLine(), cm.highlightActiveLineGutter(), cm.drawSelection(), cm.history(), cm.indentUnit.of(unit),
        mode ? cm.StreamLanguage.define(mode) : [], cm.syntaxHighlighting(style), cm.search({ createPanel: () => ({ dom: document.createElement('div') }) }), badLine,
        EditorView.theme(THEME), EditorView.contentAttributes.of({ 'aria-label': label, spellcheck: 'false', autocapitalize: 'off', autocorrect: 'off' }),
        EditorState.readOnly.of(!!readOnly), keymap.of([...keys, ...cm.defaultKeymap, ...cm.historyKeymap]),
        EditorView.updateListener.of((u) => u.docChanged && onChange(u.state.doc.toString()))],
    }),
  });
  Object.assign(view, { cm, kind });
  return {
    view,
    markLine: (n) => view.dispatch({ effects: bad.of(n) }),
    goto(line, col) {
      const l = view.state.doc.line(Math.max(1, Math.min(line, view.state.doc.lines)));
      const at = l.from + Math.max(0, Math.min(col - 1, l.length));
      view.dispatch({ selection: { anchor: at }, effects: EditorView.scrollIntoView(at, { y: 'center' }) });
      view.focus();
    },
    setText: (text2) => view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text2 } }),
    find(text2, back) {
      const q = new cm.SearchQuery({ search: text2, literal: true });
      view.dispatch({ effects: cm.setSearchQuery.of(q) });
      return q.valid && (back ? cm.findPrevious(view) : cm.findNext(view));
    },
    // eşleşmeler yalnızca arama paneli "açıkken" boyanır
    panel: (on) => (on ? cm.openSearchPanel(view) : cm.closeSearchPanel(view)),
  };
}

function Find({ editor, close }) {
  const [text, setText] = useState('');
  const [none, setNone] = useState(false);
  const box = useRef();
  useLayoutEffect(() => {
    editor.panel(true);
    box.current.focus();
    return () => editor.panel(false);
  }, []);
  const step = (back) => text && setNone(!editor.find(text, back));
  const keys = (e) => {
    if (e.key === 'Enter') step(e.shiftKey);
    else if (e.key === 'Escape') close();
    else return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === 'Enter') box.current.focus();
  };
  const input = (e) => {
    setText(e.target.value);
    setNone(!!e.target.value && !editor.find(e.target.value));
    box.current.focus();
  };
  return html`<div class="row find"><input class="grow ${none ? 'none-found' : ''}" ref=${box} value=${text} onInput=${input} onKeyDown=${keys} placeholder=${t('Ara…')} aria-label=${t('Ara')} />
    <${IconButton} icon="chevron-up" label=${t('Önceki')} onClick=${() => step(true)} /><${IconButton} icon="chevron-down" label=${t('Sonraki')} onClick=${() => step(false)} />
    <${IconButton} icon="x" label=${t('Kapat')} onClick=${close} /></div>`;
}

/**
 * `id` değişince yeni dosya açılır; aradaki `text` değişiklikleri yok sayılır (yazılan, düzenleyicinin kendisindedir).
 * `api`: bir ref; markLine, goto, setText işlevleri buraya konur.
 */
export function Editor({ id, text, kind, label, api, onChange, onSave }) {
  const host = useRef();
  const now = useRef();
  now.current = { onChange, onSave };
  const [editor, setEditor] = useState(null);
  const [find, setFind] = useState(false);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let made;
    let gone = false;
    setFailed(false);
    load().then((cm) => {
      if (gone) return;
      made = create(cm, host.current, { text, kind, label, onChange: (v) => now.current.onChange(v), onSave: () => now.current.onSave(), onFind: () => setFind(true) });
      api.current = made;
      setEditor(made);
    }, () => setFailed(true));
    return () => {
      gone = true;
      made?.view.destroy();
      api.current = null;
      setEditor(null);
      setFind(false);
    };
  }, [id]);
  const close = () => {
    setFind(false);
    editor.view.focus();
  };
  return html`${find && editor && html`<${Find} editor=${editor} close=${close} />`}
    ${failed && html`<p class="muted">${t("Spypaper'a ulaşılamıyor.")}</p>`}<div class="editor grow" ref=${host}></div>`;
}
