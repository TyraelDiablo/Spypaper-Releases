// Sunucu Yazılımı: güncelleme ve yazılım değiştirme.
import { html, useEffect, useRef, useState } from './vendor/preact.js';
import { call, watch } from './api.js';
import { t } from './i18n.js';
import { loadServers, running } from './state.js';
import { Button, Progress, Select, Toggle } from './widgets.js';
import { Frame, ask, error, open } from './dialogs.js';

const MODDED = ['fabric', 'forge', 'neoforge'];
const EXPERIMENTAL = ['paper', 'folia', 'velocity'];

function Form({ s, d, done }) {
  const [kind, setKind] = useState(d.kind);
  const [versions, setVersions] = useState(null);
  const [version, setVersion] = useState('');
  const [beta, setBeta] = useState(false); // deneysel sürüm kutusu gösteriliyor mu
  const [o, setO] = useState({ experimental: false, migrate: true, trial: false, backup: true });
  const [c, setC] = useState(null); // seçilen sürümün derlemesi
  const [msg, setMsg] = useState('');
  const [job, setJob] = useState(null);
  const [over, setOver] = useState(false);
  const put = (key) => (v) => setO((x) => ({ ...x, [key]: v }));
  const name = d.kinds.find(([k]) => k === kind)[1];

  const asked = useRef(0);
  useEffect(() => {
    const mine = ++asked.current;
    setVersions(null);
    setVersion('');
    setC(null);
    setMsg(t('{name} sürümleri alınıyor…', { name }));
    call('versions', { kind }).then((list) => {
      if (mine !== asked.current) return;
      const all = list.map(([v]) => v);
      setVersions(all);
      setVersion(all.includes(d.version) ? d.version : all[0]);
    }, (e) => mine === asked.current && setMsg(e.message));
  }, [kind]);
  useEffect(() => { setBeta(false); put('experimental')(false); }, [kind, version]);
  useEffect(() => {
    if (!version) return;
    let on = true;
    setC(null);
    setMsg(t('Kontrol ediliyor…'));
    call('server.software_check', { server: s.id, kind, version, experimental: o.experimental }).then((r) => {
      if (!on) return;
      if (r.experimental) {
        setBeta(true);
        return setMsg(r.experimental);
      }
      const tag = r.label ? ` #${r.label}` : '';
      setC(r);
      put('trial')(r.trial);
      setMsg(r.same ? t('Zaten güncel ({v}{tag}).', { v: r.version, tag }) : t('İndirilecek: {name} {v}{tag}', { name, v: r.version, tag }));
    }, (e) => on && setMsg(e.message));
    return () => { on = false; };
  }, [kind, version, o.experimental]);

  const install = async () => {
    if (c.warnings.length && !(await ask(t('Onay'), c.warnings.join('\n') + '\n\n' + t('Devam edilsin mi?')))) return;
    setJob({});
    try {
      const id = await call('server.software_install', { server: s.id, kind, version, ...o, trial: d.trial && o.trial, migrate: c.switch && o.migrate });
      const r = await watch(id, (x) => setJob({ id, ...x }));
      if (r.failed) {
        setMsg([t('Deneme başarısız: yeni yazılımla sunucu açılmadı. Asıl sunucuya dokunulmadı.'),
          r.suspects.length > 0 && t('Olası sebep: {names}', { names: r.suspects.join(', ') }), '', ...r.failed.map((l) => l.slice(-200))].filter((x) => x !== false).join('\n'));
      } else {
        setMsg([t('Kuruldu: {jar}', { jar: r.jar }),
          !c.installer && d.jar.endsWith('.jar') && !d.jar.includes('/') && d.jar !== r.jar && t('Eski jar backups/jars klasörüne taşındı.'),
          MODDED.includes(kind) && t('Modları Eklentiler sayfasından (mods klasörü) yönetebilirsin.'),
          r.moved && t('Eski eklenti/modlar ve boyut klasörleri şuraya taşındı: {path}', { path: r.moved })].filter(Boolean).join('\n'));
        setOver(true);
        await loadServers();
      }
    } catch (e) {
      setMsg(e.message);
    }
    setJob(null);
  };
  const close = async () => {
    if (!job) return done();
    if (await ask(t('Sunucu Yazılımı'), t('Kurulum iptal edilsin mi?'))) call('job_cancel', { id: job.id }).catch(error);
  };
  const up = running(s);
  const now = [d.name, d.version, d.label && `#${d.label}`].filter(Boolean).join(' ');
  return html`<${Frame} title=${t('Sunucu Yazılımı')} onClose=${close} footer=${html`<${Button} onClick=${close}>${job ? t('İptal') : t('Kapat')}</${Button}>
      ${!over && html`<${Button} kind="primary" disabled=${!c || !!job || up} onClick=${install}>${c?.same ? t('Yeniden indir') : c?.switch ? t('Kur') : t('Güncelle')}</${Button}>`}`}>
    <p class="muted">${t('Şu anki: {jar}  ({cur})', { jar: d.jar, cur: now })}</p>
    ${!over && html`<fieldset class="plain stack" disabled=${!!job}>
      <div class="fields"><label class="field">${t('Yazılım')}<${Select} value=${kind} options=${d.kinds} onChange=${setKind} /></label>
        <label class="field">${kind === 'velocity' || kind.startsWith('bedrock') ? t('Sürüm') : t('Minecraft sürümü')}<${Select} disabled=${!versions} value=${version} options=${(versions ?? []).map((v) => [v, v])} onChange=${setVersion} /></label></div>
      ${(beta || o.experimental) && EXPERIMENTAL.includes(kind) && html`<${Toggle} label=${t('Deneysel sürümü kur (alfa/beta: hata içerebilir, dünyayı bozabilir; önce yedek al)')} checked=${o.experimental} onChange=${put('experimental')} />`}
    </fieldset>`}
    ${!job && html`<p class="pre" role="status">${msg}</p>`}
    ${!over && !job && html`${c?.warnings.length > 0 && html`<p class="warn pre">${c.warnings.join('\n')}</p>`}
      ${c?.switch && !kind.startsWith('bedrock') && html`<${Toggle} label=${t('Klasörü yeni yazılıma hazırla (uyumsuz eklenti/modları yedeğe taşı, dünyayı dönüştür)')} checked=${o.migrate} onChange=${put('migrate')} />`}
      ${d.trial && html`<${Toggle} label=${t('Önce sunucunun bir kopyasında dene: kopya açılmazsa asıl sunucuya dokunulmaz')} checked=${o.trial} onChange=${put('trial')}
        title=${t('Sunucu klasörü (dünya dahil, yedekler hariç) geçici bir kopyaya alınır, yeni yazılım orada kurulup açılır. Diskte sunucu kadar boş yer ve birkaç dakika gerekir.')} />`}
      <${Toggle} label=${t('Önce dünya yedeği al')} checked=${o.backup} onChange=${put('backup')} />
      ${up && html`<p class="danger">${t('Önce sunucuyu durdur.')}</p>`}`}
    ${job && html`<p>${job.stage || t('İndiriliyor…')}</p><${Progress} ...${job} /><p class="muted path-end">${job.log}</p>`}
  </${Frame}>`;
}

export async function softwareForm(s) {
  const d = await call('server.software', { server: s.id }).catch(error);
  if (d?.kinds) await open((done) => html`<${Form} s=${s} d=${d} done=${done} />`);
}
