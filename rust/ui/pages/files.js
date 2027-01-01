// Dosyalar: sunucu klasörünün tamamı ağaç hâlinde. Klasörler açıldıkça okunur.
import { html, useEffect, useState } from '../vendor/preact.js';
import { call, desktop, native } from '../api.js';
import { fold, t } from '../i18n.js';
import { S, go, running, setSetting, useS } from '../state.js';
import { Button, Card, Empty, Icon, Select } from '../widgets.js';
import { ask, error, warn } from '../dialogs.js';
import { copy } from '../actions.js';
import { bytes } from '../units.js';
import { openLater } from './configs.js';

const TRASH = 'spypaper_deleted_files';
const join = (dir, name) => (dir ? `${dir}/${name}` : name);
const when = (sec) => (sec ? new Date(sec * 1000).toLocaleString(document.documentElement.lang, { dateStyle: 'short', timeStyle: 'short' }) : '');

/** Açık klasörler sayfa değişince de açık kalır: sunucu -> Set(yol) */
const opened = new Map();

export function FilesPage({ s }) {
  const { settings } = useS();
  const [dirs, setDirs] = useState(null); // yol -> [{name, dir, size, time}]
  const [q, setQ] = useState('');
  const [pick, setPick] = useState('');
  const [sort, setSort] = useState(['name', 1]);
  const [editors, setEditors] = useState([]);
  const [note, setNote] = useState('');
  const open = opened.get(s.id) ?? opened.set(s.id, new Set()).get(s.id);

  const read = (dir) => call('server.files', { server: s.id, dir }).then((r) => [dir, r]);
  const refresh = async () => {
    try {
      const top = await read('');
      // bu arada silinmiş klasörler listeden düşer
      const rest = await Promise.all([...open].map((d) => read(d).catch(() => (open.delete(d), null))));
      setDirs(Object.fromEntries([top, ...rest.filter(Boolean)]));
    } catch (e) {
      error(e);
    }
  };
  useEffect(() => { refresh(); }, [s.id]);
  useEffect(() => { if (desktop) call('editors').then(setEditors, error); }, []);
  if (!dirs) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;

  const toggle = async (path) => {
    if (open.delete(path)) return setDirs({ ...dirs });
    try {
      const [, list] = await read(path);
      open.add(path);
      setDirs((o) => ({ ...o, [path]: list }));
    } catch (e) {
      error(e);
    }
  };
  const want = fold(q.trim());
  const [by, way] = sort;
  const order = (a, b) => b.dir - a.dir || way * (by === 'name' ? 0 : a[by] - b[by]) || (by === 'name' ? way : 1) * a.name.localeCompare(b.name, undefined, { numeric: true });
  const rows = [];
  const add = (dir, depth) => {
    for (const x of [...(dirs[dir] ?? [])].sort(order)) {
      const path = join(dir, x.name);
      const at = rows.push({ ...x, path, depth, open: x.dir && open.has(path) });
      if (x.dir && open.has(path)) add(path, depth + 1);
      // aranan ad ya da onu içeren açık klasör kalır
      if (want && rows.length === at && !fold(x.name).includes(want)) rows.pop();
    }
  };
  add('', 0);
  const it = rows.find((x) => x.path === pick);

  const edit = (x) => {
    openLater(s.id, x.path);
    go(s.id, 'ConfigsPage');
  };
  const external = async (x, reveal = false) => {
    try {
      const r = await native('open_file', { server: s.id, file: x.path, reveal });
      setNote(r === 'revealed' && !reveal ? t("'{name}' metin dosyası değil; Gezgin'de gösterildi.", { name: x.name }) : '');
    } catch (e) {
      error(e);
    }
  };
  const activate = (x) => (x.dir ? toggle(x.path) : desktop ? external(x) : edit(x));
  const copyPath = async () => {
    const sep = s.path.includes('\\') ? '\\' : '/';
    const full = s.path + sep + it.path.replaceAll('/', sep);
    await copy(full);
    setNote(full);
  };
  const remove = async () => {
    if (running(s)) return warn(t('Dosyalar'), t('Sunucu çalışırken dosya silinemez. Önce sunucuyu durdur.'));
    const name = it.name;
    const text = S.boot.os === 'windows' ? t("'{name}' Geri Dönüşüm Kutusu'na taşınsın mı?", { name })
      : it.path.split('/')[0] === TRASH ? t("'{name}' kalıcı olarak silinsin mi?", { name }) : t("'{name}' sunucu klasöründeki {dir} klasörüne taşınsın mı? İstersen oradan geri koyabilirsin.", { name, dir: TRASH });
    if (!(await ask(t('Onay'), text, { danger: true }))) return;
    await call('server.file_delete', { server: s.id, file: it.path }).catch(error);
    setPick('');
    refresh();
  };
  const head = (key, text) => html`<th aria-sort=${by === key ? (way > 0 ? 'ascending' : 'descending') : 'none'}><button type="button" class="sort" onClick=${() => setSort([key, by === key ? -way : 1])}>${text}${by === key && html`<${Icon} name=${way > 0 ? 'chevron-up' : 'chevron-down'} size=${12} />`}</button></th>`;
  const names = Object.fromEntries(editors);
  return html`<${Card} class="fill" title=${t('Sunucu Dosyaları')} sub=${desktop ? t("Sunucu klasöründeki tüm dosyalar. Çift tıklayınca dosya seçtiğin düzenleyicide açılır; jar, dünya ve oyuncu verisi gibi metin olmayan dosyalar Gezgin'de gösterilir.")
      : t("Sunucu klasöründeki tüm dosyalar. Çift tıklayınca metin dosyaları Spypaper'da düzenlenir.")}>
    <div class="row wrap"><input type="search" class="grow" value=${q} onInput=${(e) => setQ(e.target.value)} placeholder=${t('Dosya adında ara (açık klasörlerde)…')} aria-label=${t('Dosya adında ara (açık klasörlerde)…')} />
      ${editors.length > 0 && html`<label class="row muted">${t('Düzenleyici:')} <${Select} title=${t('Dosyaların açılacağı program')} value=${names[settings.file_editor] ? settings.file_editor : 'auto'} onChange=${(v) => setSetting('file_editor', v).catch(error)}
        options=${[['auto', `${t('Otomatik')} (${t(editors[0][1])})`], ...editors.map(([k, n]) => [k, t(n)])]} /></label>`}
      <${Button} icon="rotate-ccw" onClick=${refresh}>${t('Yenile')}</${Button}>${desktop && html`<${Button} icon="folder-open" onClick=${() => native('open_folder', { path: s.path }).catch(() => error(t('Klasör bulunamadı')))}>${t('Klasörü Aç')}</${Button}>`}</div>
    <div class="table-box grow"><table class="table pick files"><thead><tr>${head('name', t('Ad'))}${head('size', t('Boyut'))}${head('time', t('Değiştirilme'))}</tr></thead><tbody>
      ${rows.map((x) => html`<tr key=${x.path} class=${x.path === pick ? 'on' : ''} onClick=${() => setPick(x.path)} onDblClick=${() => activate(x)}>
        <td class="name"><span class="row" style=${{ paddingInlineStart: `${x.depth * 20}px` }}>${x.dir ? html`<button type="button" class="twist" aria-expanded=${x.open} aria-label=${x.name} onClick=${(e) => { e.stopPropagation(); setPick(x.path); toggle(x.path); }} onDblClick=${(e) => e.stopPropagation()}>
            <${Icon} name=${x.open ? 'chevron-down' : 'chevron-right'} size=${14} /></button>` : html`<span class="twist"></span>`}<${Icon} name=${x.dir ? 'folder' : 'file'} size=${15} />
          <button type="button" class="plain-button" aria-pressed=${x.path === pick}><bdi>${x.name}</bdi></button></span></td>
        <td>${x.dir ? '' : bytes(x.size)}</td><td>${when(x.time)}</td></tr>`)}</tbody></table></div>
    <div class="row wrap">${desktop && html`<${Button} icon="external-link" disabled=${!it} onClick=${() => (it.dir ? native('open_folder', { path: `${s.path}/${it.path}` }).catch(() => error(t('Klasör bulunamadı'))) : external(it))}>${t('Aç')}</${Button}>`}
      <${Button} icon="settings" disabled=${!it || it.dir} onClick=${() => edit(it)}>${t("Spypaper'da düzenle")}</${Button}>${desktop && html`<${Button} icon="folder-open" disabled=${!it || it.dir} onClick=${() => external(it, true)}>${t('Klasörde göster')}</${Button}>`}
      <${Button} icon="copy" disabled=${!it} onClick=${copyPath}>${t('Yolu kopyala')}</${Button}><span class="grow"></span><${Button} kind="danger" disabled=${!it} onClick=${remove}>${t('Sil')}</${Button}></div>
    ${(note || running(s)) && html`<p class="muted path-note" role="status"><bdi>${note || t('Sunucu açık: yapılandırma dosyalarındaki değişiklikler sunucu yeniden başlatılınca geçerli olur.')}</bdi></p>`}</${Card}>`;
}
