// Bakım & Yedek: bakım modu, otomatik bakım planı, dünya yedekleri ve Chunky ile ön yükleme.
import { html, useEffect, useState } from '../vendor/preact.js';
import { call, desktop, native, watch } from '../api.js';
import { duration, t } from '../i18n.js';
import { limited, running, usePoll } from '../state.js';
import { Button, Card, Empty, Progress, Select, Toggle } from '../widgets.js';
import { ask, error, info, warn } from '../dialogs.js';
import { command, copy } from '../actions.js';
import { pickFolder } from '../serverform.js';
import { bytes, num } from '../units.js';
import { Days } from '../days.js';
import { Cloud } from '../cloud.js';

export const DIMS = [['overworld', 'Overworld'], ['nether', 'Nether'], ['end', 'End']];

function Status({ s, d, setD }) {
  const [busy, setBusy] = useState(false);
  const turn = async (on) => {
    if (on && !(await ask(t('Onay'), t('Bakım modu başlatılsın mı?\nWhitelist boşaltılacak, OP olmayan oyuncular atılacak ve yedek alınacak.'), { danger: true }))) return;
    setBusy(true);
    await call('server.maintenance', { server: s.id, on }).then(setD, error);
    setBusy(false);
  };
  return html`<${Card} title=${t('Durum')}><p class="big ${d.active ? 'danger' : 'accent'}">${d.active ? t('Bakım modu aktif') : t('Normal mod')}</p>
    <p class="muted">${d.active ? (d.until ? t('Otomatik bitiş: {time}', { time: d.until }) : t('Bakım elle bitirilene kadar sürer.'))
      : d.next ? t('Sonraki otomatik bakım: {when} ({left} kaldı)', { when: d.next, left: duration(Math.max(60, d.left)) }) : t('Otomatik bakım kapalı.')}</p>
    <div class="row wrap"><${Button} kind="danger" disabled=${busy || d.active} onClick=${() => turn(true)}>${t('Bakım Modunu Başlat')}</${Button}>
      <${Button} kind="primary" disabled=${busy || !d.active} onClick=${() => turn(false)}>${t('Bakım Modunu Bitir')}</${Button}></div>
    <p class="muted">${t('Bakımda whitelist yedeklenip boşaltılır ve açılır; OP olmayan oyuncular atılır, MOTD değişir ve yedek alınır. Bakım bitince whitelist ve eski ayarlar geri gelir.')}</p></${Card}>`;
}

function PlanCard({ s, d, setD }) {
  const [p, setP] = useState(d.plan);
  const put = (key) => (v) => setP((o) => ({ ...o, [key]: v?.target ? v.target.value : v }));
  const save = async (e) => {
    e.preventDefault();
    try {
      const r = await call('server.maintenance_plan', { server: s.id, plan: { ...p, duration: Number(p.duration) || 30 } });
      setD(r);
      setP(r.plan);
      info(t('Otomatik Bakım'), t('Plan kaydedildi.'));
    } catch (x) {
      error(x);
    }
  };
  return html`<${Card} title=${t('Otomatik Bakım')} sub=${t('Seçili günlerde, belirlenen saatte başlar; süre dolunca kendiliğinden biter')}><form class="stack" onSubmit=${save}>
    <${Toggle} label=${t('Otomatik bakımı aç')} checked=${p.enabled} onChange=${put('enabled')} />
    <${Days} value=${p.days} onChange=${put('days')} />
    <div class="fields"><label class="field">${t('Başlangıç saati')}<input type="time" required value=${p.time} onInput=${put('time')} /></label>
      <label class="field">${t('Süre')} (${t('dk')})<input type="number" min="5" max="1440" required value=${p.duration} onInput=${put('duration')} /></label></div>
    <${Toggle} label=${t('Bakım başlarken yedek al')} checked=${p.backup} onChange=${put('backup')} />
    <p class="muted">${t('Oyunculara 10 dk, 5 dk, 1 dk ve 10 sn önce uyarı gönderilir. Plan yalnızca Spypaper açıkken çalışır.')}</p>
    <div class="row end"><${Button} kind="primary" type="submit" disabled=${JSON.stringify(p) === JSON.stringify(d.plan)}>${t('Planı Kaydet')}</${Button}></div></form></${Card}>`;
}

function Backups({ s, d, load }) {
  const [job, setJob] = useState(null);
  const make = async () => {
    setJob({});
    try {
      const r = await watch(await call('server.backup', { server: s.id }), setJob);
      if (r.skipped) warn(t('Dünya Yedekleri'), t('Yedek alındı: {file}', { file: r.file }) + '\n\n' + t('{n} dosya okunamadığı için yedeğe girmedi.', { n: r.skipped }));
    } catch (e) {
      error(e);
    }
    setJob(null);
    load();
  };
  /** Dünyayı oyuncu verisi olmadan, paylaşılabilir harita zip'i olarak kaydeder. */
  const share = async () => {
    const title = t('Harita Olarak Dışa Aktar');
    if (running(s)) return warn(title, t('Dışa aktarmadan önce sunucuyu durdur (dünya yarım kaydedilmiş olabilir).'));
    const folder = await pickFolder('', t('Haritayı kaydet')).catch(error);
    if (typeof folder !== 'string') return;
    setJob({});
    try {
      const r = await watch(await call('server.map_export', { server: s.id, folder }), setJob);
      await copy(JSON.stringify(r.entry, null, 1));
      await info(title, t('Harita dışa aktarıldı: {zip} ({size}). Oyuncu verileri, istatistikler ve ilerlemeler çıkarıldı.', { zip: r.file, size: bytes(r.size) }) + '\n' + t('Taslak listesine (maps.json) eklenecek kayıt panoya kopyalandı.'));
    } catch (e) {
      error(e);
    }
    setJob(null);
  };
  return html`<${Card} class="fill" title=${t('Dünya Yedekleri')} sub=${d.bedrock ? t("worlds klasörü tek zip'te") : t("world, world_nether ve world_the_end tek zip'te")}
      actions=${html`<div class="row wrap">${desktop && html`<${Button} onClick=${() => native('open_folder', { path: d.folder }).catch(() => error(t('Klasör bulunamadı')))}>${t('Klasörü Aç')}</${Button}>`}
        ${!d.bedrock && html`<${Button} disabled=${!!job} onClick=${share}>${t('Harita Olarak Dışa Aktar')}</${Button}>`}
        <${Button} kind="primary" disabled=${!!job} onClick=${make}>${t('Şimdi Yedek Al')}</${Button}></div>`}>
    ${job && html`<${Progress} ...${job} />`}
    ${d.backups.length ? html`<div class="table-box grow backups"><table class="table"><thead><tr><th>${t('Yedek')}</th><th>${t('Boyut')}</th><th>${t('Tarih')}</th></tr></thead><tbody>
      ${d.backups.map((b) => html`<tr key=${b.name}><td class="name">${b.name.split(/(?<=_)/).flatMap((x, i) => (i ? [html`<wbr />`, x] : [x]))}</td><td class="nowrap">${bytes(b.size)}</td><td class="nowrap">${b.date}</td></tr>`)}</tbody></table></div>`
      : html`<p class="muted none">${t('Henüz yedek yok.')}</p>`}
  </${Card}>`;
}

function Pregen({ s, d, load }) {
  const [f, setF] = useState({ dim: 'overworld', x: 0, z: 0, radius: 3000 });
  const [job, setJob] = useState(null);
  const put = (key) => (v) => setF((o) => ({ ...o, [key]: v?.target ? v.target.value : v }));
  const p = d.pregen;
  const up = s.state === 'running';
  const r = Math.max(100, Math.min(100000, Number(f.radius) || 0));
  const act = async (what, more) => {
    if (what === 'cancel' && !(await ask(t('Onay'), t('Ön yükleme iptal edilsin mi? Üretilen bölgeler kalır.'), { danger: true }))) return;
    await command(s, 'server.pregen', { do: what, ...more });
    load();
  };
  const fromBorder = () => {
    if (!d.border) return warn(t('Dünyayı Önceden Oluştur'), t('Kayıtlı bir dünya sınırı yok.'));
    const [x, z, radius] = d.border.map(Math.trunc);
    setF((o) => ({ ...o, x, z, radius: Math.max(100, Math.min(100000, radius)) }));
  };
  const install = async () => {
    setJob({});
    try {
      const file = await watch(await call('server.pregen_install', { server: s.id }), setJob);
      info(t('Dünyayı Önceden Oluştur'), t('Chunky kuruldu: {file}. Sunucuyu yeniden başlatınca kullanılabilir.', { file }));
    } catch (e) {
      error(e);
    }
    setJob(null);
    load();
  };
  const at = num(p.percent, 1);
  const text = job ? t('Chunky indiriliyor…') : !p.has ? t("Chunky kurulu değil. Kur'a bas; Spypaper Modrinth'ten bu sunucuya uygun sürümü indirir.")
    : !up ? t('Başlatmak için sunucu açık olmalı.')
      : p.stage === 'running' ? t('Çalışıyor: %{p} · kalan {eta} · saniyede {r} chunk', { p: at, eta: p.eta || '?', r: num(p.rate) })
        : p.stage === 'paused' ? t('Duraklatıldı (%{p}).', { p: at }) + (p.waiting ? ' ' + t('Sunucu boşalınca kendiliğinden devam eder.') : '')
          : p.stage === 'done' ? t('Tamamlandı.') : t('Hazır. Yarıçap {r} blok ≈ {n} chunk.', { r: num(r), n: num(Math.floor(r / 8) ** 2) });
  const going = p.stage === 'running' || p.stage === 'paused';
  const field = (key, label, more) => html`<label class="field">${label}<input type="number" min="-30000000" max="30000000" value=${f[key]} onInput=${put(key)} ...${more} /></label>`;
  return html`<${Card} title=${t('Dünyayı Önceden Oluştur')} sub=${t('Bölgeler önceden üretilir; oyuncular yeni yerlere gidince kasma olmaz (Chunky eklentisi/modu ile)')}>
    <div class="fields"><label class="field">${t('Dünya')}<${Select} value=${f.dim} options=${DIMS.map(([k, n]) => [k, t(n)])} onChange=${put('dim')} /></label>
      ${field('x', t('Merkez X'))}${field('z', t('Merkez') + ' Z')}${field('radius', t('Yarıçap (blok)'), { min: 100, max: 100000, step: 100 })}</div>
    <${Toggle} label=${t('Oyuncu girince duraklat, sunucu boşalınca devam et')} checked=${p.auto} onChange=${(on) => act('auto', { on })} />
    ${going && html`<progress class="line" max="100" value=${p.percent}></progress>`}${job && html`<${Progress} ...${job} />`}
    <p class="muted" role="status">${text}</p>
    <div class="row wrap"><${Button} onClick=${fromBorder}>${t('Dünya sınırından al')}</${Button}><span class="grow"></span>
      ${!p.has && html`<${Button} kind="primary" disabled=${!!job} onClick=${install}>${t("Chunky'yi Kur")}</${Button}>`}
      <${Button} kind=${p.has ? 'primary' : 'ghost'} disabled=${!p.has || !up || going} onClick=${() => act('start', { dim: f.dim, x: Math.trunc(f.x) || 0, z: Math.trunc(f.z) || 0, radius: r })}>${t('Başlat')}</${Button}>
      <${Button} disabled=${!up || !going} onClick=${() => act(p.stage === 'paused' ? 'resume' : 'pause')}>${p.stage === 'paused' ? t('Devam Et') : t('Duraklat')}</${Button}>
      <${Button} disabled=${!up || !going} onClick=${() => act('cancel')}>${t('İptal')}</${Button}></div></${Card}>`;
}

export function MaintenancePage({ s }) {
  const [live, load] = usePoll('server.upkeep', { server: s.id }, 2000, ['state']);
  const [d, setD] = useState(null);
  useEffect(() => { if (live) setD(live); }, [live]);
  if (!d) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;
  if (limited()) return html`<${Status} ...${{ s, d, setD }} />`;
  return html`<div class="stack"><div class="halves"><div class="stack"><${Status} ...${{ s, d, setD }} /><${PlanCard} ...${{ s, d, setD }} /></div><div class="stack"><${Backups} ...${{ s, d, load }} /><${Cloud} s=${s} /></div></div>
    ${!d.bedrock && s.software !== 'Vanilla' && html`<${Pregen} ...${{ s, d, load }} />`}
  </div>`;
}
