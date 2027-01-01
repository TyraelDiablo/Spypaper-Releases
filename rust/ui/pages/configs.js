// Yapılandırma: sunucunun ayar dosyaları (YAML, TOML, JSON, properties…). Kaydetmeden önce eski hâli yedeklenir.
import { html, useEffect, useRef, useState } from '../vendor/preact.js';
import { call, desktop, native } from '../api.js';
import { fold, t } from '../i18n.js';
import { running } from '../state.js';
import { Button, Card, Empty, Icon, MenuButton } from '../widgets.js';
import { ask, choose, error } from '../dialogs.js';
import { Editor } from '../editor.js';

/** Sunucu başına açık dosya ve kaydedilmemiş hâli; başka sayfaya geçince yazılan kaybolmasın. */
const memory = new Map();
/** Dosyalar sayfası: sonraki açılışta bu dosya gösterilir. */
export const openLater = (id, file) => memory.set(id, { ...memory.get(id), next: file });

const CHECKED = ['yaml', 'toml', 'json'];

export function ConfigsPage({ s }) {
  const [files, setFiles] = useState(null);
  const [q, setQ] = useState('');
  const [f, setF] = useState(null); // {id, file, start, saved, stamp, kind}
  const [dirty, setDirty] = useState(false);
  const [problem, setProblem] = useState(null);
  const [note, setNote] = useState('');
  const [backups, setBackups] = useState([]);
  const editor = useRef();
  const text = useRef('');
  const now = useRef();
  now.current = f;
  const args = { server: s.id };

  const list = () => call('server.configs', args).then(setFiles, error);
  const show = (next, value, bad) => {
    text.current = value;
    now.current = { ...next, id: Symbol(), start: value };
    setF(now.current);
    setDirty(value !== next.saved);
    setProblem(bad);
    setNote('');
    call('server.config_backups', { ...args, file: next.file }).then(setBackups, () => setBackups([]));
  };
  const open = async (file) => {
    try {
      const r = await call('server.config', { ...args, file });
      show({ file, saved: r.text, stamp: r.stamp, kind: r.kind }, r.text, r.problem);
    } catch (e) {
      error(e);
    }
  };
  useEffect(() => {
    list();
    const old = memory.get(s.id);
    memory.delete(s.id);
    if (old?.draft !== undefined && (!old.next || old.next === old.f.file)) show(old.f, old.draft, null);
    else if (old?.next || old?.f) leave(old).then((ok) => ok && open(old.next ?? old.f.file));
    return () => {
      const last = now.current;
      if (last) memory.set(s.id, { ...memory.get(s.id), f: last, draft: text.current === last.saved ? undefined : text.current });
    };
  }, [s.id]);
  /** Başka dosya istenirken öncekinde kaydedilmemiş yazı varsa: kaydet, at ya da vazgeç. */
  async function leave(old) {
    if (old.draft === undefined) return true;
    show(old.f, old.draft, null);
    return mayLeave(old.f);
  }

  // yazarken biçim denetimi
  const timer = useRef();
  const check = (value) => call('server.config_check', { ...args, file: now.current.file, text: value }).then((p) => text.current === value && setProblem(p), () => {});
  const change = (value) => {
    text.current = value;
    setDirty(value !== now.current.saved);
    clearTimeout(timer.current);
    if (CHECKED.includes(now.current.kind)) timer.current = setTimeout(() => check(value), 350);
  };
  useEffect(() => () => clearTimeout(timer.current), []);
  useEffect(() => { if (f && dirty && CHECKED.includes(f.kind)) check(text.current); }, [f?.id]);
  useEffect(() => { editor.current?.markLine(problem?.[0] || 0); }, [problem]);

  /** Kaydedildiyse true. */
  const save = async (force) => {
    const file = now.current;
    const value = text.current;
    try {
      const bad = CHECKED.includes(file.kind) && await call('server.config_check', { ...args, file: file.file, text: value });
      if (!force && bad && !(await ask(t('Onay'), t('Dosyada biçim hatası var; sunucu ya da eklenti bu dosyayı okuyamayabilir. Yine de kaydedilsin mi?'), { danger: true }))) return false;
      const stamp = await call('server.config_save', { ...args, file: file.file, text: value, stamp: force ? '' : file.stamp });
      if (!stamp) {
        const pick = await choose('warning', t('Dosya değişti'), t('Dosya sen açtıktan sonra değişti (sunucu ya da başka bir program yazmış olabilir).') + '\n\n'
          + t('Senin değişikliklerinle üzerine yazılsın mı, yoksa dosyanın yeni hali mi yüklensin?'), [[t('İptal'), 'ghost'], [t('Yeni Hali Yükle'), 'ghost'], [t('Üzerine Yaz'), 'danger']], 0);
        if (pick === 1) open(file.file);
        return pick === 2 && save(true);
      }
      now.current = { ...file, saved: value, stamp };
      setF(now.current);
      setDirty(text.current !== value);
      setNote(t('Kaydedildi. Eski hali backups/configs klasöründe.'));
      call('server.config_backups', { ...args, file: file.file }).then(setBackups, () => {});
      return true;
    } catch (e) {
      error(e);
      return false;
    }
  };
  async function mayLeave(file) {
    const pick = await choose('question', t('Kaydedilmemiş değişiklikler'), t("'{name}' dosyasında kaydedilmemiş değişiklikler var.", { name: file.file }),
      [[t('İptal'), 'ghost'], [t('Kaydetme'), 'ghost'], [t('Kaydet'), 'primary']]);
    return pick === 1 || (pick === 2 && save());
  }
  const pick = async (file) => file !== f?.file && (!dirty || (await mayLeave(f))) && open(file);
  const revert = async () => (!dirty || (await ask(t('Onay'), t('Kaydedilmemiş değişiklikler atılsın mı?'), { danger: true }))) && open(f.file);
  const load = async (when) => {
    try {
      editor.current.setText(await call('server.config_backup', { ...args, file: f.file, when }));
      setNote(t("Yedek editöre yüklendi. Geri yüklemek için Kaydet'e bas."));
    } catch (e) {
      error(e);
    }
  };

  if (!files) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;
  const want = fold(q.trim());
  const shown = files.filter((x) => fold(x).includes(want));
  const old = backups.map(([stamp, when]) => ({ icon: 'rotate-ccw', text: when, onClick: () => load(stamp) }));
  const words = problem && [problem[2], problem[3]].filter(Boolean).join(' — ');
  return html`<div class="configs"><${Card} class="player-list" title=${t('Ayar Dosyaları')} sub=${t('Sunucu klasöründeki YAML, TOML, JSON ve properties dosyaları')}>
      <input type="search" value=${q} onInput=${(e) => setQ(e.target.value)} placeholder=${t('Dosya ara…')} aria-label=${t('Dosya ara…')} />
      <ul>${shown.map((x) => {
        const cut = x.lastIndexOf('/');
        return html`<li key=${x}><button type="button" title=${x} aria-pressed=${x === f?.file} onClick=${() => pick(x)}><span class="grow"><bdi>${x.slice(cut + 1)}</bdi>${cut > 0 && html`<small class="muted"><bdi>${x.slice(0, cut)}</bdi></small>`}</span></button></li>`;
      })}</ul>${!shown.length && html`<p class="muted">${t('Ayar dosyası bulunamadı.')}</p>`}
      <div class="row"><${Button} icon="rotate-ccw" onClick=${list}>${t('Yenile')}</${Button}></div></${Card}>
    <${Card} class="fill">${!f ? html`<${Empty} icon="settings" title=${t('Bir dosya seç')} />` : html`
      <div class="row wrap"><div class="grow"><h3 class="path-title"><bdi>${f.file}</bdi></h3></div>
        <${Button} title=${t('Kaydedilmemiş değişiklikleri at ve dosyayı yeniden yükle')} onClick=${revert}>${t('Geri Al')}</${Button}>
        <${MenuButton} items=${old.length ? old : [{ text: t('Bu dosyanın yedeği yok.'), disabled: true, onClick() {} }]} title=${t('Bu dosyanın önceki hallerinden birini geri yükle')}>${t('Yedekler')}</${MenuButton}>
        ${desktop && html`<${Button} icon="external-link" title=${t('Dosyayı Dosyalar sekmesinde seçili düzenleyicide aç')} onClick=${() => native('open_file', { server: s.id, file: f.file, reveal: false }).catch(error)}>${t('Dışarıda Aç')}</${Button}>`}
        <${Button} kind="primary" title="Ctrl+S" disabled=${!dirty} onClick=${() => save()}>${t('Kaydet')}</${Button}></div>
      <p class="status" role="status">${dirty && html`<b class="warn">● ${t('Kaydedilmedi')}</b> `}${problem ? html`<span class="danger"><${Icon} name="circle-x" size=${14} /> ${problem[0] > 0 && html`<button type="button" class="link" onClick=${() => editor.current?.goto(problem[0], problem[1])}>${t('Satır {line}, sütun {col}', { line: problem[0], col: problem[1] })}</button>: `}${words}</span>`
        : CHECKED.includes(f.kind) ? html`<span class="accent"><${Icon} name="circle-check" size=${14} /> ${t('Biçim geçerli ({kind})', { kind: f.kind.toUpperCase() })}</span>` : html`<span class="muted">${t('Bu dosya türünün biçimi denetlenmez.')}</span>`}</p>
      <${Editor} id=${f.id} text=${f.start} kind=${f.kind} label=${f.file} api=${editor} onChange=${change} onSave=${() => text.current !== now.current.saved && save()} />
      <p class="muted">${note || (running(s) ? t('Sunucu açık: yapılandırma dosyalarındaki değişiklikler sunucu yeniden başlatılınca geçerli olur.') : t('Kaydetmeden önce dosyanın eski hali backups/configs klasörüne kopyalanır.'))}</p>`}</${Card}></div>`;
}
