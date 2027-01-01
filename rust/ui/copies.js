// Ana ekran kartı: sunucunun kopyası ve sunucu şablonu.
import { html, useState } from './vendor/preact.js';
import { call, upload, watch } from './api.js';
import { t } from './i18n.js';
import { loadServers } from './state.js';
import { Button, Progress, Toggle } from './widgets.js';
import { Frame, ask, error, info, open, warn } from './dialogs.js';
import { pickFolder } from './serverform.js';

function Clone({ s, d, done }) {
  const [f, setF] = useState({ name: t('{name} (kopya)', { name: s.name }), path: d.dest, world: true });
  const [job, setJob] = useState(null);
  const [msg, setMsg] = useState('');
  const put = (key) => (e) => setF((o) => ({ ...o, [key]: e?.target ? e.target.value : e }));
  const browse = async () => {
    const up = await pickFolder(f.path.replace(/[\\/][^\\/]*$/, ''), t('Kopyanın konacağı klasörün üst klasörünü seç')).catch(error);
    if (typeof up === 'string') put('path')(up.replace(/[\\/]$/, '') + (up.includes('\\') ? '\\' : '/') + f.path.split(/[\\/]/).at(-1));
  };
  const start = async (e) => {
    e.preventDefault();
    setMsg('');
    setJob({});
    try {
      const id = await call('server.clone', { server: s.id, ...f });
      const r = await watch(id, (x) => setJob({ id, ...x }));
      await loadServers();
      return done(r.server);
    } catch (x) {
      setMsg(x.message);
    }
    setJob(null);
  };
  const close = () => (job ? call('job_cancel', { id: job.id }).catch(error) : done(null));
  return html`<${Frame} title=${t('Kopyasını Oluştur: {name}', { name: s.name })} onClose=${close} footer=${html`<${Button} onClick=${close}>${t('İptal')}</${Button}>
      <${Button} kind="primary" type="submit" form="clone" disabled=${!!job}>${t('Kopyala')}</${Button}>`}>
    <p class="muted">${t('Sunucunun klasörü kopyalanır ve listeye yeni bir sunucu olarak eklenir. Loglar ve yedekler kopyalanmaz; yeni sunucunun portu otomatik değiştirilir.')}</p>
    <form id="clone" class="form" onSubmit=${start}><fieldset disabled=${!!job}>
      <label for="cl-name">${t('Ad')}</label><input id="cl-name" autofocus value=${f.name} maxlength="80" onInput=${put('name')} />
      <label for="cl-path">${t('Klasör')}</label><div class="row"><input id="cl-path" class="grow mono" spellcheck=${false} value=${f.path} onInput=${put('path')} /><${Button} onClick=${browse}>${t('Gözat')}</${Button}></div>
      <span></span><${Toggle} label=${t('Dünyayı da kopyala ({size})', { size: `${Math.round(d.world / 1048576)} MB` })} checked=${f.world} onChange=${put('world')} /></fieldset></form>
    <p class="muted">${t('İşareti kaldırırsan kopya sunucu ilk açılışta yeni bir dünya oluşturur (eklentiler ve ayarlar aynı kalır; eklenti test etmek için kullanışlı).')}</p>
    ${job && html`<p>${t('Kopyalanıyor…')}</p><${Progress} ...${job} />`}${msg && html`<p class="danger" role="alert">${msg}</p>`}
  </${Frame}>`;
}

export async function cloneServer(s) {
  const d = await call('server.clone_info', { server: s.id });
  return open((done) => html`<${Clone} s=${s} d=${d} done=${done} />`);
}

/** Bitene kadar kapanmayan küçük pencere. */
function Wait({ title, text, run, done }) {
  const [job, setJob] = useState(null);
  if (!job) {
    setJob({});
    run(setJob).then(done, (e) => { done(null); error(e); });
  }
  return html`<${Frame} title=${title}><p>${text}</p><${Progress} ...${job ?? {}} /></${Frame}>`;
}
export const waiting = (title, text, run) => open((done) => html`<${Wait} ...${{ title, text, run, done }} />`);

export async function exportTemplate(s) {
  const title = t('Şablon Olarak Dışa Aktar');
  const folder = await pickFolder('', title);
  if (typeof folder !== 'string') return;
  const r = await waiting(title, t('Şablon hazırlanıyor…'), async (step) => watch(await call('server.template_save', { server: s.id, folder }), step));
  if (r) {
    info(title, t("Şablon kaydedildi: {file}\n{p} eklenti/mod ({k} tanesi Modrinth'ten otomatik kurulabilir), {f} ayar dosyası.\nDünya, oyuncu verisi, oyun dosyaları, Discord adresi ve PIN'ler şablona girmez.",
      { file: r.file, p: r.plugins, k: r.known, f: r.files }));
  }
}

/** Kullanıcının seçtiği dosya; vazgeçilirse hiç dönmez. */
export const pickFile = (accept) => new Promise((done) => {
  const el = Object.assign(document.createElement('input'), { type: 'file', accept });
  el.onchange = () => done(el.files[0]);
  el.click();
});

export async function applyTemplate(s) {
  const title = t('Şablon Uygula');
  if (s.state !== 'stopped') return warn(title, t('Şablonu uygulamadan önce sunucuyu durdur.'));
  const file = await pickFile('.spytemplate');
  const { id, about: a, here } = await upload(s.id, file);
  let text = t("'{tpl}' şablonu '{name}' sunucusuna uygulansın mı?", { tpl: a.name, name: s.name }) + '\n\n'
    + t("{props} sunucu ayarı, {tasks} zamanlanmış görev, {plugins} eklenti/mod ({known} tanesi Modrinth'ten indirilecek). Aynı adlı ayar dosyalarının üzerine yazılır; dünya ve oyuncular değişmez.", a);
  if (a.software !== here[0] || a.mc !== here[1]) {
    text += '\n\n' + t('Dikkat: şablon {a} {b} için yapılmış, bu sunucu {c} {d}. Eklentiler uyumsuz olabilir.', { a: a.software, b: a.mc, c: here[0], d: here[1] });
  }
  if (!(await ask(title, text))) return;
  const r = await waiting(title, t('Şablon uygulanıyor…'), async (step) => watch(await call('server.template_apply', { server: s.id, id }), step));
  if (!r) return;
  const missing = r.missing.length ? '\n\n' + t("Modrinth'te bulunamadı, elle eklemen gerekiyor:") + '\n' + r.missing.slice(0, 20).join('\n') : '';
  info(title, t('Şablon uygulandı: {p} ayar, {f} dosya, {i} eklenti/mod kuruldu.', { p: r.props, f: r.files, i: r.installed }) + missing);
}
