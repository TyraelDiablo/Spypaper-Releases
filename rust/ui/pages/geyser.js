// Bedrock Bağlantısı: Geyser + Floodgate ile Bedrock oyuncularının Java sunucusuna girmesi.
import { html, useEffect, useState } from '../vendor/preact.js';
import { call, watch } from '../api.js';
import { t } from '../i18n.js';
import { useEvent } from '../state.js';
import { Button, Card, Empty, Progress, Select } from '../widgets.js';
import { ask, error, info } from '../dialogs.js';

const title = () => t('Bedrock Bağlantısı');
const pick = (d) => ({ port: d.port, auth: d.auths.some(([k]) => k === d.auth) ? d.auth : 'floodgate', motd1: d.motd1, motd2: d.motd2, prefix: d.prefix });

function Settings({ s, d, load }) {
  const [f, setF] = useState(pick(d));
  const put = (key) => (v) => setF((o) => ({ ...o, [key]: v?.target ? v.target.value : v }));
  const save = async (e) => {
    e.preventDefault();
    try {
      const r = await call('server.geyser_save', { server: s.id, ...f, port: Number(f.port) });
      load();
      info(title(), r.changed ? t('Kaydedildi. Değişiklikler sunucu yeniden başlayınca geçerli olur.') : t('Değişiklik yok.'));
    } catch (x) {
      error(x);
    }
  };
  const row = (key, label, desc, input) => html`<label for=${'ge-' + key}>${label}</label><div>${input ?? html`<input id=${'ge-' + key} maxlength="200" value=${f[key]} onInput=${put(key)} />`}<small class="muted">${desc}</small></div>`;
  return html`<${Card} title=${t('Ayarlar')} sub=${t('Geyser ve Floodgate ayarları ilk açılıştan sonra oluşur. Değişiklikler sunucu yeniden başlayınca geçerli olur.')}><form class="stack" onSubmit=${save}>
    <fieldset class="plain" disabled=${!d.config}><div class="form">
      ${row('port', t('Bedrock portu'), t("UDP portu; varsayılan 19132. Bir üstündeki port (ör. 19133) de yeni bağlantı yöntemi (NetherNet) için kullanılır. Modemde ya da Playit'te ikisini de UDP olarak aç."),
        html`<input id="ge-port" type="number" min="1" max="65534" required value=${f.port} onInput=${put('port')} />`)}
      ${row('auth', t('Giriş yöntemi'), t('Floodgate önerilir: Bedrock oyuncuları Java hesabı olmadan girer.'),
        html`<${Select} id="ge-auth" value=${f.auth} options=${d.auths.map(([k, n]) => [k, t(n)])} onChange=${put('auth')} />`)}
      ${row('motd1', t('Sunucu adı (1. satır)'), t("Bedrock'un sunucu listesinde görünen üst satır."))}
      ${row('motd2', t('Sunucu adı (2. satır)'), t("Bedrock'un sunucu listesinde görünen alt satır."))}
      ${row('prefix', t('Bedrock isim öneki'), t('Bedrock oyuncularının adının başına eklenir (ör. "."); Java oyuncularıyla aynı adı taşıyanlar karışmaz. İzin listesine ve yasaklara bu önekle yaz.'),
        html`<input id="ge-prefix" maxlength="16" disabled=${!d.floodgate_config} value=${f.prefix} onInput=${put('prefix')} />`)}</div>
    <div class="row end"><${Button} kind="primary" type="submit" disabled=${JSON.stringify(f) === JSON.stringify(pick(d))}>${t('Kaydet')}</${Button}></div></fieldset></form></${Card}>`;
}

export function GeyserPage({ s }) {
  const [d, setD] = useState(null);
  const [job, setJob] = useState(null);
  const load = () => call('server.geyser', { server: s.id }).then(setD, error);
  useEffect(() => { load(); }, [s.id]);
  useEvent('state', (e) => e.s === s.id && load(), [s.id]);
  if (!d) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;
  if (!d.supported) {
    return html`<${Empty} icon="smartphone" title=${title()}>${t('Geyser bu sunucu yazılımında çalışmaz. Paper, Purpur, Folia, Fabric, NeoForge ya da Velocity kullan.')}</${Empty}>`;
  }
  const off = s.state === 'stopped';
  const run = async (method, args, done) => {
    setJob({});
    try {
      done(await watch(await call(method, { server: s.id, ...args }), setJob));
    } catch (e) {
      error(e);
    }
    setJob(null);
    load();
  };
  const install = () => run('server.geyser_install', {}, (r) => info(title(), r.length
    ? t('Kuruldu: {list}. Sunucuyu yeniden başlatınca Bedrock oyuncuları girebilir.', { list: r.join(', ') }) : t('Geyser ve Floodgate zaten güncel.')));
  const openPort = () => run('server.geyser_port', { port: d.port }, (ip) => info(title(), t('Modemde {port}/UDP portu açıldı. Dış IP: {ip}', { port: d.port, ip: ip || '?' })));
  const remove = async () => {
    if (!(await ask(t('Onay'), t('Geyser ve Floodgate kaldırılsın mı? Ayar klasörleri silinmez.'), { danger: true }))) return;
    call('server.geyser_remove', { server: s.id }).then(setD, error);
  };
  const share = () => call('server.geyser_share', { server: s.id })
    .then((n) => info(title(), t('Anahtar {n} arka sunucuya kopyalandı. Arka sunuculara da Floodgate kurulu olmalı.', { n })), error);
  return html`<div class="stack"><${Card} title=${t('Bedrock oyuncuları bu sunucuya girebilsin')} sub=${t("GeyserMC, telefon, konsol ve Windows'taki Bedrock oyuncularının Java sunucusuna bağlanmasını sağlar. Floodgate ile Bedrock oyuncuları Java hesabı olmadan, Xbox hesaplarıyla girer.")}>
      ${d.geyser ? html`<p>${t('Kurulu: {f}', { f: d.geyser })}</p><p>${d.floodgate ? t('Floodgate: {f}', { f: d.floodgate }) : t('Floodgate kurulu değil.')}</p>
          ${!d.config && html`<p class="tint warn">${t('Ayarların oluşması için sunucuyu bir kez başlat.')}</p>`}`
        : html`<p>${t("Geyser kurulu değil. Kurulum GeyserMC'nin resmi sitesinden yapılır.")}</p>`}
      ${job && html`<${Progress} ...${job} />`}
      ${!off && html`<p class="muted">${t('Kurmak, güncellemek ya da kaldırmak için önce sunucuyu durdur.')}</p>`}
      <div class="row end">${d.geyser && html`<${Button} kind="danger" disabled=${!off || !!job} onClick=${remove}>${t('Kaldır')}</${Button}>`}
        <${Button} kind="primary" disabled=${!off || !!job} onClick=${install}>${d.geyser ? t('Güncelle') : t("Geyser'ı Kur")}</${Button}></div></${Card}>
    ${d.geyser && html`<${Settings} key=${JSON.stringify(pick(d)) + d.config} ...${{ s, d, load }} />
      ${d.velocity && html`<${Card} title=${t('Velocity ağı')} sub=${t("Proxy'de Floodgate varsa, arka sunucularda da aynı anahtar (key.pem) olmalı; yoksa Bedrock oyuncuları arka sunuculara giremez.")}>
        <div class="row end"><${Button} onClick=${share}>${t('Anahtarı Arka Sunuculara Kopyala')}</${Button}></div></${Card}>`}
      <${Card} title=${t('Bedrock oyuncuları nasıl bağlanır?')}><p>${t("Bedrock'ta Oyna > Sunucular > Sunucu Ekle'ye gir. Adres olarak bu bilgisayarın IP adresini (aynı ağdaysan yerel IP, dışarıdansa dış IP ya da Playit adresi), port olarak {port} yaz. Dışarıdan bağlanılacaksa {port} portunu modemde ya da Playit'te UDP olarak açman gerekir.", { port: d.port })}</p>
        <div class="row end"><${Button} disabled=${!!job} onClick=${openPort}>${t('Modemde UDP Portunu Aç (UPnP)')}</${Button}></div></${Card}>`}</div>`;
}
