// Yeni Sunucu Oluştur: yazılım ve sürüm seç, temel ayarları gir, Spypaper indirip kursun.
import { html, useEffect, useRef, useState } from './vendor/preact.js';
import { call, openLink, watch } from './api.js';
import { t } from './i18n.js';
import { loadServers } from './state.js';
import { Button, Progress, Select, Tabs, Toggle } from './widgets.js';
import { Frame, ask, error, open } from './dialogs.js';
import { pickFolder } from './serverform.js';
import { MapPicker, mapArg } from './maps.js';

const MODES = [['survival', 'Hayatta Kalma'], ['creative', 'Yaratıcı'], ['adventure', 'Macera']];
const LEVELS = [['peaceful', 'Barışçıl'], ['easy', 'Kolay'], ['normal', 'Normal'], ['hard', 'Zor']];
const PORTS = { java: 25565, proxy: 25577, bedrock: 19132 };
const EULA = 'https://aka.ms/MinecraftEULA';

const named = (list) => list.map(([k, n]) => [k, t(n)]);
/** Klasör adı olamayacak karakterler atılır. */
const folderName = (name) => name.replace(/[<>:"/\\|?*\x00-\x1f]/g, '').trim().replace(/\.+$/, '') || 'Sunucu';
const randomSeed = () => String(BigInt.asIntN(64, crypto.getRandomValues(new BigUint64Array(1))[0]));
const typeOf = (k) => (k.proxy ? 'proxy' : k.bedrock ? 'bedrock' : 'java');

function freePort(type, used) {
  let p = PORTS[type];
  while (used.includes(String(p)) || (type === 'bedrock' && used.includes(String(p + 1)))) p += type === 'bedrock' ? 2 : 1;
  return p;
}

function Form({ info, done }) {
  const first = info.kinds[0];
  const [f, setF] = useState({
    name: t('Yeni Sunucu'), path: '', kind: first.key, version: '', ram: '4G', port: freePort('java', info.used_ports), max_players: 20,
    motd: 'A Minecraft Server', gamemode: 'survival', difficulty: 'normal', online_mode: true, whitelist: false,
    seed: '', level_type: info.level_types[0][0], structures: true, eula: false, experimental: false,
  });
  const [parent, setParent] = useState(info.parent);
  const [versions, setVersions] = useState(null); // [[sürüm, Java], …]; null: alınıyor
  const [problem, setProblem] = useState('');
  const [onlyBeta, setOnlyBeta] = useState(false);
  const [job, setJob] = useState(null);
  const [ready, setReady] = useState(false); // hazır harita mı, normal dünya mı?
  const [map, setMap] = useState(null);
  const set = (patch) => setF((o) => ({ ...o, ...patch }));
  const put = (key) => (e) => set({ [key]: e?.target ? e.target.value : e });
  const kind = info.kinds.find((k) => k.key === f.kind);
  const type = typeOf(kind);
  const path = f.path || parent.replace(/[\\/]$/, '') + info.sep + folderName(f.name);
  const java = versions?.find(([v]) => v === f.version)?.[1];

  const asked = useRef(0);
  const loadVersions = async () => {
    const mine = ++asked.current;
    setVersions(null);
    setProblem('');
    set({ version: '' });
    try {
      const list = await call('versions', { kind: f.kind });
      if (mine !== asked.current) return;
      setVersions(list);
      set({ version: list[0][0] });
    } catch (e) {
      if (mine !== asked.current) return;
      setVersions([]);
      setProblem(e.message || t("Spypaper'a ulaşılamıyor."));
    }
  };
  useEffect(() => { loadVersions(); }, [f.kind]);
  useEffect(() => { setOnlyBeta(false); set({ experimental: false }); }, [f.kind, f.version]);

  const choose = (key) => {
    const next = typeOf(info.kinds.find((k) => k.key === key));
    set(next === type ? { kind: key } : { kind: key, port: freePort(next, info.used_ports) });
  };
  const browse = async () => {
    const d = await pickFolder(parent, t('Sunucunun oluşturulacağı klasörü seç')).catch(error);
    if (typeof d !== 'string') return;
    setParent(d);
    set({ path: '' });
  };
  const create = async (e) => {
    e.preventDefault();
    if (type !== 'proxy' && !f.eula) return setProblem(t("Sunucuyu çalıştırabilmek için Minecraft EULA'sını kabul etmen gerekiyor."));
    const world = type === 'java' && ready;
    if (world && !map) return setProblem(t('Bir harita seç.'));
    setProblem('');
    setJob({});
    try {
      const id = await call('create', { ...f, path, port: +f.port, max_players: +f.max_players, map: world ? mapArg(map) : null });
      const r = await watch(id, (x) => setJob({ id, ...x }));
      if (r.server) {
        await loadServers();
        return done(r.server);
      }
      setOnlyBeta(true);
      setProblem(r.experimental + ' ' + t('İstersen aşağıdan deneysel sürümü seçip yeniden dene.'));
    } catch (x) {
      setProblem(x.message || t("Spypaper'a ulaşılamıyor."));
    }
    setJob(null);
  };
  const close = async () => {
    if (!job) return done(null);
    if (await ask(t('Yeni Sunucu Oluştur'), t('Kurulum iptal edilsin mi?'))) call('job_cancel', { id: job.id }).catch(error);
  };

  const toggle = (key, label) => html`<span></span><${Toggle} label=${label} checked=${f[key]} onChange=${put(key)} />`;
  return html`<${Frame} title=${t('Yeni Sunucu Oluştur')} wide onClose=${close} footer=${html`<${Button} onClick=${close}>${t('İptal')}</${Button}>
      <${Button} kind="primary" type="submit" form="new-server" disabled=${!!job || !f.version || !f.name.trim()}>${t('Oluştur')}</${Button}>`}>
    <p class="muted">${t('Spypaper seçtiğin sunucu yazılımını resmî kaynağından indirir, klasörü ve temel ayarları hazırlar.')}</p>
    <form id="new-server" class="form" onSubmit=${create}><fieldset disabled=${!!job}>
      <label for="ns-name">${t('Sunucu adı')}</label><input id="ns-name" autofocus value=${f.name} onInput=${put('name')} maxlength="80" />
      <label for="ns-path">${t('Klasör')}</label><div class="row"><input id="ns-path" class="grow mono" value=${path} onInput=${put('path')} spellcheck=${false} /><${Button} onClick=${browse}>${t('Gözat')}</${Button}></div>
      <label for="ns-kind">${t('Yazılım')}</label><div class="row wrap fit"><${Select} id="ns-kind" value=${f.kind} options=${info.kinds.map((k) => [k.key, k.name])} onChange=${choose} />
        <label for="ns-ver">${type === 'java' ? t('Minecraft sürümü') : t('Sürüm')}</label>
        ${versions?.length ? html`<${Select} id="ns-ver" value=${f.version} options=${versions.map(([v]) => [v, v])} onChange=${put('version')} />`
          : versions ? html`<${Button} onClick=${loadVersions}>${t('Yeniden dene')}</${Button}>` : html`<span class="muted">${t('{name} sürümleri alınıyor…', { name: kind.name })}</span>`}</div>
      ${java && html`<span></span><p class="muted">${type === 'proxy' ? t('Velocity için en az Java {n} gerekir.', { n: java }) : t('Bu sürüm için en az Java {n} gerekir.', { n: java })}</p>`}
      ${type === 'proxy' && html`<p class="note">${t("Velocity bir proxy'dir: dünyası yoktur, oyuncuları ağdaki Paper sunucularına yönlendirir. Oluşturduktan sonra bir kez başlat, ardından Velocity Ağı sekmesinden sunucularını ekle.")}</p>`}
      ${type === 'bedrock' && html`<p class="note">${t("Bedrock Dedicated Server: Mojang'ın resmi Bedrock sunucusu. Telefon, konsol ve Windows Bedrock oyuncuları bağlanır; Java oyuncuları bağlanamaz. Eklenti ve mod yoktur (Marketplace içerikleri hariç). Port UDP'dir (varsayılan 19132). Eklenti, harita, oyuncu verisi gibi Java'ya özel sayfalar bu sunucuda gizlenir.")}
        ${kind.preview && '\n\n' + t("Preview (beta): yalnızca Minecraft Preview uygulamasıyla girilir, hatalı olabilir. Preview'da açılan dünya normal sürüme geri dönmeyebilir.")}</p>`}
      <label for="ns-port">${t('Port')}</label><div class="row wrap fit"><input id="ns-port" type="number" min="1024" max="65535" required value=${f.port} onInput=${put('port')} />
        <label for="ns-max">${t('En fazla oyuncu')}</label><input id="ns-max" type="number" min="1" max="1000" required value=${f.max_players} onInput=${put('max_players')} />
        ${type !== 'bedrock' && html`<label for="ns-ram">${t('En fazla RAM')}</label><${Select} id="ns-ram" value=${f.ram} options=${info.ram.map((r) => [r, r])} onChange=${put('ram')} />`}</div>
      <label for="ns-motd">${t('MOTD')}</label><input id="ns-motd" value=${f.motd} onInput=${put('motd')} maxlength="200" />
      ${type !== 'proxy' && html`<label for="ns-mode">${t('Oyun modu')}</label><div class="row wrap fit"><${Select} id="ns-mode" value=${f.gamemode} options=${named(MODES)} onChange=${put('gamemode')} />
        <label for="ns-diff">${t('Zorluk')}</label><${Select} id="ns-diff" value=${f.difficulty} options=${named(LEVELS)} onChange=${put('difficulty')} /></div>`}
      ${toggle('online_mode', t('Yalnızca Minecraft hesabı olanlar girebilsin (online-mode)'))}
      ${type !== 'proxy' && toggle('whitelist', t('Whitelist açık olsun (yalnızca izin verilen oyuncular)'))}
      ${type !== 'proxy' && html`<h3>${t('Dünya')}</h3>`}
      ${type === 'java' && html`<div class="note plain"><${Tabs} value=${ready} onChange=${setReady} items=${[[false, t('Normal dünya')], [true, t('Taslak')]]} /></div>
        ${ready && html`<div class="note plain"><${MapPicker} mc=${f.version} value=${map} onChange=${setMap} /></div>`}`}
      ${type !== 'proxy' && !(type === 'java' && ready) && html`
        <label for="ns-seed">${t('Seed')}</label><div class="row"><input id="ns-seed" class="grow mono" value=${f.seed} onInput=${put('seed')} maxlength="64" pattern="\\S*" title=${t('Seed boşluk içeremez.')} placeholder=${t('Boş bırakırsan oyun rastgele seçer')} />
          <${Button} onClick=${() => set({ seed: randomSeed() })}>${t('Rastgele')}</${Button}></div>`}
      ${type === 'java' && !ready && html`<label for="ns-type">${t('Dünya türü')}</label><div class="row fit"><${Select} id="ns-type" value=${f.level_type} options=${named(info.level_types)} onChange=${put('level_type')} /></div>
        ${toggle('structures', t('Yapılar oluşsun (köy, kale, tapınak…)'))}`}
      ${type !== 'proxy' && html`<span></span><div class="row wrap"><${Toggle} label=${t("Minecraft EULA'sını okudum ve kabul ediyorum")} checked=${f.eula} onChange=${put('eula')} />
        <a href=${EULA} onClick=${(e) => { e.preventDefault(); openLink(EULA); }}>${EULA}</a></div>`}
      ${onlyBeta && toggle('experimental', t('Deneysel sürümü kur (alfa/beta: hata içerebilir, dünyayı bozabilir; önce yedek al)'))}
    </fieldset></form>
    ${job && html`<${Progress} ...${job} /><p class="muted path-end">${job.log || t('İndiriliyor…')}</p>`}
    ${problem && html`<p class="danger pre" role="alert">${problem}</p>`}
  </${Frame}>`;
}

/** Oluşturulan sunucunun özeti; vazgeçilirse null. */
export async function newServerForm() {
  const info = await call('new_server').catch(error);
  return info?.kinds ? open((done) => html`<${Form} info=${info} done=${done} />`) : null;
}
