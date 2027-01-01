// Oyun Dosyaları: Minecraft'ın dil dosyaları ve eşya ikonları, kullanıcının kendi oyunundan.
import { html, useEffect, useState } from './vendor/preact.js';
import { call, emit, watch } from './api.js';
import { t } from './i18n.js';
import { Button, Progress, Select, Toggle } from './widgets.js';
import { Frame, ask, error, open } from './dialogs.js';
import { icons } from './pages/players.js';

const SURE = "Minecraft istemcisi Mojang'ın sunucularından geçici olarak indirilecek; yalnızca dil dosyaları ve ikonlar ayrılıp jar silinecek. Bu dosyalar Mojang'a aittir ve Minecraft EULA'sına tabidir; yalnızca kendi kullanımın içindir.\n\nDevam edilsin mi?";

function GameFiles({ server, d, lang, done }) {
  const local = d.local.length > 0;
  const [f, setF] = useState({ remote: !local, version: d.local.includes(d.mc) ? d.mc : d.local[0], langs: lang ? 'one' : 'panel', one: lang ?? '', icons: true });
  const [have, setHave] = useState(d.have);
  const [job, setJob] = useState(null);
  const [msg, setMsg] = useState(null);
  const put = (x) => setF((o) => ({ ...o, ...x }));
  const start = async () => {
    const langs = f.langs === 'one' ? f.one.trim().toLowerCase() : f.langs;
    if (!langs || (f.remote && !(await ask(t('Onay'), t(SURE))))) return;
    setMsg(null);
    setJob({});
    try {
      const id = await call('gamefiles_make', { remote: f.remote, version: f.remote ? d.mc : f.version, langs, icons: f.icons });
      const r = await watch(id, (x) => setJob({ id, ...x }));
      setMsg(['accent', t('Hazır: Minecraft {v} · {n} dil, {i} ikon.', { v: r.version, n: r.langs, i: r.icons }) + (r.missing.length ? ' ' + t('Bu sürümde olmayan diller: {l}', { l: r.missing.join(', ') }) : '')]);
      icons.clear();
      emit({ t: 'sync' });
      setHave((await call('gamefiles', { server })).have);
    } catch (e) {
      setMsg(['danger', e.message]);
    }
    setJob(null);
  };
  const close = () => (job ? job.id && call('job_cancel', { id: job.id }).catch(error) : done());
  const radio = (remote, text, off) => html`<label class="row"><input type="radio" name="from" disabled=${off || !!job} checked=${f.remote === remote} onChange=${() => put({ remote })} /> ${text}</label>`;
  return html`<${Frame} title=${t('Oyun Dosyaları')} onClose=${close} footer=${html`<${Button} onClick=${close}>${job ? t('İptal') : t('Kapat')}</${Button}><${Button} kind="primary" disabled=${!!job} onClick=${start}>${t('Dosyaları Hazırla')}</${Button}>`}>
    <p class="muted">${t("Eşya adlarının seçili dilde ve eşyaların ikonlarıyla görünmesi için Minecraft'ın kendi dil dosyaları ve dokuları gerekir. Bu dosyalar Mojang'a ait olduğu için Spypaper ile dağıtılmaz; burada senin bilgisayarında hazırlanır.")}</p>
    <h3>${have.langs.length || have.icons ? t('Şu an: {n} dil dosyası, {i} ikon', { n: have.langs.length, i: have.icons }) : t('Şu an hiç dil dosyası ya da ikon yok.')}</h3>
    ${radio(false, t('Bu bilgisayardaki Minecraft kurulumundan çıkar'), !local)}
    ${local ? html`<${Select} class="inset" aria-label=${t('Minecraft sürümü')} value=${f.version} disabled=${f.remote || !!job} options=${d.local.map((v) => [v, v])} onChange=${(version) => put({ version })} />` : html`<p class="muted inset">${t('Minecraft kurulumu bulunamadı')}</p>`}
    ${radio(true, t("Mojang'ın resmî sunucularından indir"))}
    <p class="muted inset">${t('Sürüm: {v} (sunucunun sürümü; Mojang listesinde yoksa en yeni sürüm)', { v: d.mc || '?' })}</p>
    <div class="row wrap"><label class="row">${t('Diller')} <${Select} value=${f.langs} disabled=${!!job} options=${[['panel', t('Panelin 16 dili')], ['all', t("Minecraft'taki tüm diller")], ['one', t('Yalnızca seçilen dil')]]} onChange=${(langs) => put({ langs })} /></label>
      ${f.langs === 'one' && html`<input class="mono short" maxlength="12" placeholder="de_at" title=${t('Minecraft dil kodu, ör. de_at, pt_pt, sv_se')} aria-label=${t('Minecraft dil kodu, ör. de_at, pt_pt, sv_se')} value=${f.one} onInput=${(e) => put({ one: e.target.value })} />`}
      <${Toggle} label=${t('Eşya ve blok ikonlarını da al')} checked=${f.icons} disabled=${!!job} onChange=${(x) => put({ icons: x })} /></div>
    ${job && html`<${Progress} ...${job} />${job.stage && html`<p class="muted">${job.stage}</p>`}`}${msg && html`<p class=${msg[0]} role="status">${msg[1]}</p>`}
  </${Frame}>`;
}

/** lang: önceden seçilecek Minecraft dil kodu. */
export async function gameFiles(server = '', lang) {
  const d = await call('gamefiles', { server }).catch(error);
  if (d?.have) await open((done) => html`<${GameFiles} ...${{ server, d, lang, done }} />`);
}
