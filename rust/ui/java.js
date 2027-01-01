// Java Yöneticisi: sunucunun Minecraft sürümüne uygun Java'yı seçer ya da Temurin'i indirir.
import { html, useEffect, useRef, useState } from './vendor/preact.js';
import { call, watch } from './api.js';
import { t } from './i18n.js';
import { Button, Progress } from './widgets.js';
import { Frame, ask, error, open, prompt } from './dialogs.js';

const SOURCES = { spypaper: 'Spypaper indirdi', system: 'Bilgisayarda kurulu', minecraft: 'Minecraft Launcher' };

function Manager({ s, done }) {
  const [d, setD] = useState(null);
  const [pick, setPick] = useState(null);
  const [job, setJob] = useState(null);
  const [msg, setMsg] = useState('');
  const changed = useRef(false);
  const alive = useRef(true);
  const args = { server: s.id };
  const load = async () => {
    const v = await call('server.javas', args);
    const now = v.javas.find((j) => j.current);
    const fits = now && (!v.required || now.major >= v.required);
    setD(v);
    setPick((fits ? now : v.javas.find((j) => j.best) ?? now)?.path ?? null);
  };
  useEffect(() => {
    load().catch(error);
    return () => { alive.current = false; };
  }, []);

  const use = async (path) => {
    try {
      let r = await call('server.use_java', { ...args, path });
      if ('old' in r) {
        const text = t('Java {n} bu sunucu için çok eski (Java {req} gerekir). Yine de seçilsin mi?', { n: r.old, req: r.required });
        if (!(await ask(t('Onay'), text))) return;
        r = await call('server.use_java', { ...args, path, anyway: true });
      }
      changed.current = true;
      setMsg(t('Sunucu artık bu Java ile başlatılacak: {path}', { path: r.path }));
      await load();
    } catch (e) {
      error(e);
    }
  };
  const other = async () => {
    const path = await prompt(t('Java'), t('java.exe dosyasını seç'), { value: d.current?.path ?? '' });
    if (path) use(path);
  };
  const download = async () => {
    setMsg(t('Java {n} indiriliyor (Eclipse Temurin, api.adoptium.net)…', { n: d.recommended }));
    try {
      const id = await call('server.get_java', args);
      setJob({ id });
      const r = await watch(id, (x) => setJob({ id, ...x }));
      changed.current = true;
      setMsg(t('Java indirildi ve bu sunucu için seçildi: {path}', { path: r.path }));
      await load();
    } catch (e) {
      setMsg('');
      if (alive.current) error(e);
    }
    setJob(null);
  };
  const cancel = () => call('job_cancel', { id: job.id }).catch(error);
  const close = () => {
    if (job) cancel();
    done(changed.current);
  };
  if (!d) return html`<${Frame} title=${t('Java Yöneticisi')} wide onClose=${close}><p class="muted">${t('Yükleniyor…')}</p></${Frame}>`;
  const old = d.current && d.required && d.current.major < d.required;
  return html`<${Frame} title=${t('Java Yöneticisi')} wide onClose=${close} footer=${html`
      ${job ? html`<${Button} onClick=${cancel}>${t('İptal')}</${Button}>` : html`<${Button} icon="circle-arrow-up" onClick=${download}>${t('Java {n} İndir (Temurin)', { n: d.recommended })}</${Button}>`}
      <${Button} disabled=${!!job} onClick=${other}>${t('Gözat…')}</${Button}><span class="grow"></span>
      <${Button} onClick=${close}>${t('Kapat')}</${Button}>
      <${Button} kind="primary" disabled=${!pick || !!job} onClick=${() => use(pick)}>${t("Bu Java'yı Kullan")}</${Button}>`}>
    <h3>${d.required ? t('Bu sunucu Minecraft {v}: Java {n} ya da daha yenisi gerekir.', { v: d.mc || s.version, n: d.required })
      : t('Sunucunun Minecraft sürümü bilinmiyor. Sunucuyu bir kez başlatınca belirlenir; en yeni sürümler için Java 25 önerilir.')}</h3>
    <p class=${!d.current || old ? 'danger' : 'muted'}>${!d.current ? t('Seçili Java ({path}) bulunamadı.', { path: d.selected || 'java' })
      : old ? t('Seçili Java {n} ({full}) bu sunucu için çok eski.', { n: d.current.major, full: d.current.version })
        : t('Seçili: Java {n} ({full}) · {path}', { n: d.current.major, full: d.current.version, path: d.current.path })}</p>
    ${d.javas.length ? html`<div class="table-box"><table class="table pick"><thead><tr><th>${t('Sürüm')}</th><th>${t('Kaynak')}</th><th>${t('Konum')}</th><th></th></tr></thead><tbody>
      ${d.javas.map((j) => {
        const low = d.required && j.major < d.required;
        const src = (SOURCES[j.source] ? t(SOURCES[j.source]) : j.source) + (j.vendor && j.source !== 'minecraft' ? ` · ${j.vendor}` : '');
        return html`<tr key=${j.path} class=${low ? 'dim' : ''} onClick=${() => setPick(j.path)} onDblClick=${() => use(j.path)}>
          <td><label><input type="radio" name="java" checked=${pick === j.path} onChange=${() => setPick(j.path)} /> Java ${j.major} <span class="muted">(${j.version})</span></label></td>
          <td>${src}</td><td class="path" title=${j.path}><bdi>${j.path}</bdi></td>
          <td>${j.current ? html`<b class="accent">${t('Seçili')}</b>` : j.best ? html`<b class="accent">${t('Önerilen')}</b>` : low && html`<b class="danger">${t('Çok eski')}</b>`}</td></tr>`;
      })}</tbody></table></div>` : html`<p class="danger">${t("Bu bilgisayarda Java bulunamadı. Java {n} İndir'e bas.", { n: d.recommended })}</p>`}
    ${job && html`<${Progress} ...${job} />`}
    ${msg && html`<p role="status">${msg}</p>`}
    <p class="muted">${t("Spypaper Java'yı sisteme kurmaz: indirilen Java, Spypaper'ın yanındaki java klasörüne açılır; PATH ve diğer programlar etkilenmez. Minecraft Launcher'ın kendi Java'ları da kullanılabilir.")}</p>
  </${Frame}>`;
}

/** Java değiştiyse true. */
export const javaManager = (s) => open((done) => html`<${Manager} s=${s} done=${done} />`);
