// Tehlikeli Bölge: geri alınamayan işlemler. Kilit ve ad onayı Rust tarafında da denetlenir.
import { html, useEffect, useRef, useState } from '../vendor/preact.js';
import { call, watch } from '../api.js';
import { t } from '../i18n.js';
import { go, running } from '../state.js';
import { Button, Card, Empty, Icon, Progress, Select, Toggle } from '../widgets.js';
import { ask, error, info, prompt, warn } from '../dialogs.js';
import { bytes, num } from '../units.js';
import { DIMS } from './maintenance.js';
import { mapArg, pickMap } from '../maps.js';

const PARTS = [...DIMS, ['players', 'Oyuncu verisi']];
const MODES = [['all', 'Tüm dünya'], ['parts', 'Seçilen parçalar'], ['area', 'Yalnızca bir bölge']];
const HINTS = {
  all: 'Şu anki dünyanın tamamı silinir, yedekteki yerine konur.',
  parts: 'Yalnızca işaretlediğin parçalar yedektekiyle değiştirilir; geri kalan her şey olduğu gibi kalır. Oyuncu verisi: envanter, konum, ender sandığı, istatistik ve ilerlemeler.',
  area: "Seçilen noktanın çevresindeki bölge dosyaları (512×512 bloklık parçalar) yedektekiyle değiştirilir. Yarıçap 512'ye yuvarlanır; çevredeki birkaç yüz blok da geri dönebilir.",
};
const names = (keys) => PARTS.filter(([k]) => keys.includes(k)).map(([, n]) => t(n)).join(', ');

const Checks = ({ options, value, onChange }) => html`<div class="row wrap boxes">${options.map(([k, n]) => html`<label key=${k}><input type="checkbox" checked=${value.includes(k)}
  onChange=${(e) => onChange(e.target.checked ? [...value, k] : value.filter((x) => x !== k))} /> ${t(n)}</label>`)}</div>`;

function Reset({ d, off, run }) {
  const [dims, setDims] = useState(['overworld']);
  const [mode, setMode] = useState('random');
  const [seed, setSeed] = useState('');
  const [backup, setBackup] = useState(true);
  const go = () => {
    const title = t('Dünyayı Sıfırla');
    if (!dims.length) return warn(title, t('En az bir boyut seç.'));
    if (mode === 'custom' && !seed.trim()) return warn(title, t('Seed yaz ya da Rastgele seed seç.'));
    run(t('Şu boyutlar silinecek: {dims}', { dims: names(dims) }), { op: 'reset', dims, seed_mode: mode, seed, backup },
      (r) => [t('Dünya sıfırlandı ({n} klasör silindi).', { n: r.n }), r.backup && t('Yedek: {file}', { file: r.backup })]);
  };
  return html`<${Card} class="red" title=${t('Dünyayı Sıfırla')} sub=${t('Seçilen boyutlar silinir; sunucu bir sonraki açılışta yenilerini oluşturur')}>
    ${!d.bedrock && html`<${Checks} options=${DIMS} value=${dims} onChange=${setDims} />`}
    <p class="muted">${d.bedrock ? t("Bedrock'ta Overworld, Nether, End ve oyuncu verileri tek dünya klasöründedir; hepsi birlikte silinir.")
      : t("Vanilla, Fabric ve Forge'da Nether ve End dünya klasörünün içindedir; Overworld silinince onlar ve oyuncuların envanterleri de gider.")}</p>
    <div class="row wrap"><${Select} aria-label=${t('Seed')} value=${mode} options=${[['random', t('Rastgele seed')], ['keep', t('Aynı seed')], ['custom', t('Belirli seed')]]} onChange=${setMode} />
      ${mode === 'custom' && html`<input class="grow" spellcheck=${false} value=${seed} placeholder=${t('Seed')} aria-label=${t('Seed')} onInput=${(e) => setSeed(e.target.value)} />`}</div>
    <div class="row wrap"><${Toggle} label=${t('Silmeden önce yedek al')} checked=${backup} onChange=${setBackup} /><span class="grow"></span>
      <${Button} kind="danger" disabled=${off} onClick=${go}>${t('Dünyayı Sıfırla')}</${Button}></div></${Card}>`;
}

function Swap({ s, off, run }) {
  const go = async () => {
    const m = await pickMap(s.version);
    if (!m) return;
    run(t("Dünya '{map}' haritasıyla değiştirilecek.", { map: m.name }) + '\n' + t('Şu anki dünya silinmez; adının sonuna "-yedek-tarih" eklenerek sunucu klasöründe saklanır.'), { op: 'map', map: mapArg(m) },
      (r) => [t('Harita kuruldu.'), r.moved.length > 0 && t('Önceki dünya: {dirs}', { dirs: r.moved.join(', ') }), r.settings.length > 0 && t('Değiştirilen ayarlar: {props}', { props: r.settings.map((x) => x.join('=')).join(', ') })]);
  };
  return html`<${Card} class="red" title=${t('Dünyayı Taslakla Değiştir')} sub=${t('Hazır bir harita (Skyblock, PvP arenası…) şu anki dünyanın yerine konur')} actions=${html`<${Button} kind="danger" disabled=${off} onClick=${go}>${t('Harita Seç')}</${Button}>`} />`;
}

function Restore({ s, d, off, run }) {
  const [file, setFile] = useState('');
  const [mode, setMode] = useState('all');
  const [parts, setParts] = useState([]);
  const [players, setPlayers] = useState([]);
  const [player, setPlayer] = useState('');
  const [area, setArea] = useState({ dim: 'overworld', x: 0, z: 0, radius: 200 });
  const [backup, setBackup] = useState(true);
  const name = d.backups.some((b) => b.name === file) ? file : d.backups[0]?.name ?? '';
  const one = mode === 'parts' && parts.includes('players');
  useEffect(() => {
    setPlayers([]);
    setPlayer('');
    if (!one || !name) return;
    let on = true;
    call('server.danger_players', { server: s.id, file: name }).then((r) => on && setPlayers(r), error);
    return () => { on = false; };
  }, [name, one]);
  const put = (key) => (v) => setArea((o) => ({ ...o, [key]: v?.target ? v.target.value : v }));
  const go = () => {
    const more = (r) => r.backup && t('Önceki dünyanın yedeği: {file}', { file: r.backup });
    if (mode === 'all') {
      return run(t("Şu anki dünya silinip '{file}' geri yüklenecek.", { file: name }), { op: 'restore', mode, file: name, backup },
        (r) => [t('Yedek geri yüklendi: {dirs}', { dirs: r.dirs.join(', ') }), more(r)]);
    }
    if (mode === 'parts' && !parts.length) return warn(t('Yedekten Geri Yükle'), t('En az bir parça seç.'));
    const at = { dim: area.dim, x: Math.trunc(area.x) || 0, z: Math.trunc(area.z) || 0, radius: Math.max(16, Math.min(20000, Math.trunc(area.radius) || 0)) };
    const what = mode === 'parts' ? names(parts) + (one && player ? ` (${players.find(([u]) => u === player)[1]})` : '')
      : t('{dim} · X {x}, Z {z} çevresi ({r} blok)', { dim: names([at.dim]), x: at.x, z: at.z, r: at.radius });
    const args = mode === 'parts' ? { dims: parts.filter((p) => p !== 'players'), players: one, player } : at;
    run(t("'{file}' yedeğinden geri yüklenecek: {what}", { file: name, what }), { op: 'restore', mode, file: name, backup, ...args },
      (r) => [t('{n} dosya yedekten geri yüklendi.', { n: r.n }), more(r)]);
  };
  const field = (key, label, extra) => html`<label class="field">${label}<input type="number" min="-30000000" max="30000000" value=${area[key]} onInput=${put(key)} ...${extra} /></label>`;
  return html`<${Card} class="red" title=${t('Yedekten Geri Yükle')} sub=${t('Tüm dünyayı ya da yalnızca seçtiğin parçaları yedekten geri al')}>
    ${!d.backups.length ? html`<p class="muted">${t('(yedek yok)')}</p>` : html`
    <div class="fields two"><label class="field">${t('Yedek')}<${Select} value=${name} options=${d.backups.map((b) => [b.name, `${b.name}  ·  ${bytes(b.size)}  ·  ${b.date}`])} onChange=${setFile} /></label>
      <label class="field">${t('Ne geri yüklensin?')}<${Select} value=${mode} options=${MODES.filter(([k]) => !d.bedrock || k === 'all').map(([k, n]) => [k, t(n)])} onChange=${setMode} /></label></div>
    ${mode === 'parts' && html`<div class="row wrap"><${Checks} options=${PARTS} value=${parts} onChange=${setParts} />
      ${one && html`<${Select} aria-label=${t('Oyuncu verisi')} value=${player} options=${[['', t('Tüm oyuncular')], ...players]} onChange=${setPlayer} />`}</div>`}
    ${mode === 'area' && html`<div class="fields"><label class="field">${t('Boyut')}<${Select} value=${area.dim} options=${DIMS.map(([k, n]) => [k, t(n)])} onChange=${put('dim')} /></label>
      ${field('x', 'X')}${field('z', 'Z')}${field('radius', t('Yarıçap'), { min: 16, max: 20000 })}</div>`}
    <p class="muted">${t(HINTS[mode])}</p>
    <div class="row wrap"><${Toggle} label=${t('Önce şu anki dünyanın yedeğini al')} checked=${backup} onChange=${setBackup} /><span class="grow"></span>
      <${Button} kind="danger" disabled=${off} onClick=${go}>${t('Geri Yükle')}</${Button}></div>`}</${Card}>`;
}

function Trim({ off, run }) {
  const [f, setF] = useState({ minutes: 5, radius: 500 });
  const [plan, setPlan] = useState(null);
  const [backup, setBackup] = useState(true);
  const put = (key) => (e) => { setPlan(null); setF((o) => ({ ...o, [key]: e.target.value })); };
  const args = { minutes: Math.max(1, Math.trunc(f.minutes) || 5), radius: Math.max(0, Math.trunc(f.radius) || 0) };
  const mb = (n) => num(n / 1048576);
  const preview = () => run(null, { op: 'trim_preview', ...args }, (r) => { setPlan(r); });
  const clean = () => run(t('{n} chunk silinecek (yaklaşık {mb} MB).', { n: num(plan.n), mb: mb(plan.free) }), { op: 'trim', ...args, backup }, (r) => {
    setPlan(null);
    return [t('Dünya temizlendi; {mb} MB yer açıldı.', { mb: mb(r.free) }), r.backup && t('Yedek: {file}', { file: r.backup })];
  });
  return html`<${Card} class="red" title=${t('Dünya Temizliği')} sub=${t("Oyuncuların neredeyse hiç kalmadığı chunk'lar silinir; dünya küçülür, o bölgeler gidildiğinde yeniden oluşur")}>
    <div class="form nums"><label for="tr-min">${t("Oyuncuların toplam kaldığı süre bundan az olan chunk'lar:")}</label><div class="row fit"><input id="tr-min" type="number" min="1" max="600" value=${f.minutes} onInput=${put('minutes')} /><span class="muted">${t('dk')}</span></div>
      <label for="tr-keep">${t('Doğma noktası çevresinde korunacak yarıçap (blok):')}</label><div class="row fit"><input id="tr-keep" type="number" min="0" max="100000" step="50" value=${f.radius} onInput=${put('radius')} /></div></div>
    ${plan && html`<p role="status">${plan.n ? t("{n} / {total} chunk silinecek; yaklaşık {mb} MB yer açılır. Temizle'ye bas.", { n: num(plan.n), total: num(plan.total), mb: mb(plan.free) })
      : t('Silinecek chunk yok ({total} chunk incelendi).', { total: num(plan.total) })}</p>`}
    <div class="row wrap"><${Toggle} label=${t('Önce dünya yedeği al')} checked=${backup} onChange=${setBackup} /><span class="grow"></span>
      <${Button} disabled=${off} onClick=${preview}>${t('Önizle')}</${Button}><${Button} kind="danger" disabled=${off || !plan?.n} onClick=${clean}>${t('Temizle')}</${Button}></div></${Card}>`;
}

function Locked({ s, pin, load }) {
  const unlock = async () => {
    const need = pin ? t("Tehlikeli Bölge'ye girmek için PIN gerekli.") : t('Girmek için sunucunun adını yaz: {name}', { name: s.name });
    let text = need;
    for (;;) {
      const answer = await prompt(pin ? t('PIN gerekli') : t('Kilidi Aç'), text, pin ? { type: 'password', mode: 'numeric' } : {});
      if (answer === null) return;
      try {
        await call('server.danger_unlock', { server: s.id, answer });
        return load();
      } catch (e) {
        text = (e.message || t("Spypaper'a ulaşılamıyor.")) + '\n' + need;
      }
    }
  };
  return html`<div class="empty locked"><${Icon} name="triangle-alert" size=${56} color="var(--danger)" /><h2>${t('Tehlikeli Bölge')}</h2>
    <p class="muted">${pin ? t('Dünyayı sıfırlama, yedekten geri yükleme ve sunucuyu silme gibi geri alınamayan işlemler burada. Girmek için PIN gerekli.')
      : t('Dünyayı sıfırlama, yedekten geri yükleme ve sunucuyu silme gibi geri alınamayan işlemler burada. Bu sunucuda PIN yok; girmek için sunucunun adını yaz.')}</p>
    <${Button} kind="danger" icon="lock" onClick=${unlock}>${t('Kilidi Aç')}</${Button}></div>`;
}

export function DangerPage({ s }) {
  const [d, setD] = useState(null);
  const [job, setJob] = useState(null);
  const alive = useRef(true);
  const load = () => call('server.danger', { server: s.id }).then((r) => alive.current && setD(r), error);
  const lock = () => call('server.danger_lock', { server: s.id }).then(load, error);
  useEffect(() => {
    alive.current = true;
    lock(); // sekme kapatılıp yeniden açıldıysa da kilitli başlar
    return () => {
      alive.current = false;
      call('server.danger_lock', { server: s.id }).catch(() => {}); // sayfadan çıkınca kilitlenir
    };
  }, [s.id]);
  // 5 dakika dokunulmazsa kilitlenir; süre her işlemde yeniden başlar
  useEffect(() => {
    if (!d?.open || job) return;
    const timer = setTimeout(lock, 5 * 60 * 1000);
    return () => clearTimeout(timer);
  }, [d, job]);

  /** `what`: onayda ne olacağı; null ise sorulmaz. `say` sonucun iletisini (satırlar) döndürür. */
  const run = async (what, args, say) => {
    let name = '';
    if (what) {
      name = await prompt(t('Onay'), what + '\n\n' + t('Onaylamak için sunucunun adını yaz: {name}', { name: s.name }));
      if (name === null) return;
    }
    setJob({});
    try {
      const r = await watch(await call('server.danger_act', { server: s.id, ...args, name }), setJob);
      const lines = say(r);
      if (args.op === 'delete') go(null);
      if (lines) info(t('Tehlikeli Bölge'), lines.filter(Boolean).join('\n'));
      if (args.op === 'delete') return;
    } catch (e) {
      await error(e);
    }
    if (!alive.current) return;
    setJob(null);
    load();
  };
  if (!d) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;
  if (!d.open && !job) return html`<${Locked} s=${s} pin=${d.pin} load=${load} />`;
  const off = running(s) || !!job;
  const java = !d.bedrock && !s.proxy;
  const more = { s, d, off, run };
  return html`<div class="stack"><${Card}><div class="row"><b class="grow danger">${t('Buradaki işlemler geri alınamaz. Her işlemden önce sunucunun adını yazarak onaylaman istenir.')}</b><${Button} icon="lock" disabled=${!!job} onClick=${lock}>${t('Kilitle')}</${Button}></div>
      ${running(s) && html`<p class="muted">${t('Sunucu çalışıyor: bu işlemler için önce sunucuyu durdur.')}</p>`}${job && html`<${Progress} ...${job} />`}</${Card}>
    ${!s.proxy && html`<${Reset} ...${more} />${java && html`<${Swap} ...${more} />`}<${Restore} ...${more} />`}
    ${java && html`<${Card} class="red" title=${t('Oyuncu Verilerini Sıfırla')} sub=${t('Envanterler, konumlar, istatistikler ve ilerlemeler silinir; dünya kalır')}
        actions=${html`<${Button} kind="danger" disabled=${off} onClick=${() => run(t('Tüm oyuncuların envanteri, konumu, istatistikleri ve ilerlemeleri silinecek.'), { op: 'players' }, (r) => [t('Oyuncu verileri silindi ({n} klasör).', { n: r.n })])}>${t('Oyuncu Verilerini Sil')}</${Button}>`} />
      <${Trim} ...${more} />`}
    <${Card} class="red" title=${t('Sunucuyu Sil')} sub=${d.recycle ? t("Sunucu klasörü Geri Dönüşüm Kutusu'na taşınır ve sunucu listeden kaldırılır") : t('Sunucu klasörü kalıcı olarak silinir ve sunucu listeden kaldırılır')}
      actions=${html`<${Button} kind="danger" disabled=${off} onClick=${() => run(d.recycle ? t("'{path}' klasörü Geri Dönüşüm Kutusu'na taşınacak ve sunucu listeden kaldırılacak.", { path: s.path })
        : t("'{path}' klasörü yedekleriyle birlikte kalıcı olarak silinecek ve sunucu listeden kaldırılacak.", { path: s.path }), { op: 'delete' }, (r) => [r.recycled ? t("Sunucu klasörü Geri Dönüşüm Kutusu'na taşındı.") : t('Sunucu silindi.')])}>${t('Sunucuyu Sil')}</${Button}>`} />
    </div>`;
}
