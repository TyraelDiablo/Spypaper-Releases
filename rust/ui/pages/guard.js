// Hile Koruması: cevher gizleme, yetki koruması, anti-hile eklentisi ve bot doğrulaması.
import { html, useEffect, useRef, useState } from '../vendor/preact.js';
import { call, watch } from '../api.js';
import { t } from '../i18n.js';
import { usePoll } from '../state.js';
import { Button, Card, Empty, IconButton, Progress, Select, Toggle } from '../widgets.js';
import { error, info } from '../dialogs.js';

const ENGINES = [[1, 'Hafif: taşın içindeki cevherleri gizler'], [2, 'Güçlü: her yere sahte cevher koyar']];
const title = () => t('Hile Koruması');
const onOff = (on) => (on ? t('açık') : t('kapalı'));

const Names = ({ names, label, onRemove }) => (names.length ? html`<ul class="members">${names.map((n) => html`<li key=${n}><span class="grow">${n}</span><${IconButton} icon="x" label=${label} onClick=${() => onRemove(n)} /></li>`)}</ul>`
  : html`<p class="muted none">${t('(boş)')}</p>`);

function Add({ label, onAdd }) {
  const [name, setName] = useState('');
  const go = async (e) => {
    e.preventDefault();
    if (name.trim() && (await onAdd(name.trim()))) setName('');
  };
  return html`<form class="row" onSubmit=${go}><input class="grow" value=${name} spellcheck=${false} maxlength="17" placeholder=${t('Oyuncu adı')} aria-label=${t('Oyuncu adı')} onInput=${(e) => setName(e.target.value)} /><${Button} type="submit" disabled=${!name.trim()}>${label}</${Button}></form>`;
}

function Xray({ d, act }) {
  const [on, setOn] = useState(d.xray.on);
  const [engine, setEngine] = useState(d.xray.engine);
  const f = d.xray.file;
  const apply = async () => {
    if (await act('guard_xray', { on, engine })) info(title(), t('Kaydedildi. Değişiklik sunucu yeniden başlatılınca geçerli olur.'));
  };
  return html`<${Card} title=${t('Cevher Gizleme')} sub=${t("X-Ray paketlerini işe yaramaz hâle getirir (Paper ve Purpur'un yerleşik anti-xray'i).")}><${Toggle} label=${t('Etkin')} checked=${on} disabled=${!f} onChange=${setOn} />
    <${Select} aria-label=${t('Cevher Gizleme')} value=${engine} disabled=${!f} options=${ENGINES.map(([k, n]) => [k, t(n)])} onChange=${setEngine} />
    <p>${!f ? t('Bu sunucuda yok: yalnızca Paper ve Purpur. Sunucu hiç başlatılmadıysa bir kez başlatıp kapat.') : t('Şu an ayar dosyasında: {state}', { state: onOff(f[0]) })}</p>
    ${f?.[2] && html`<p class="tint warn">${t("Eski ve dar ayarla açılmış: Uygula'ya basıp sunucuyu yeniden başlat.")}</p>`}
    <p class="muted">${t("Hafif, bütün yüksekliklerde ve Nether'de çalışır; mağara duvarında ya da su kenarında açıkta duran cevherler yine görünür. Güçlü onları da sahte cevherlerin arasına karıştırır ama Nether'i kapsamaz ve ağı daha çok yorar.")}</p>
    <p class="muted">${t('Fullbright ve kaynak paketinin kendisi oyuncunun bilgisayarında çalışır; hiçbir sunucu bunları göremez.')}</p>
    <div class="row end"><${Button} kind="primary" disabled=${!f} onClick=${apply}>${t('Uygula')}</${Button}></div></${Card}>`;
}

function Ops({ d, act }) {
  const toggle = async (on) => {
    const r = await act('guard_op', { on });
    if (r && on && r.allowed.length) info(title(), t("Şu anki OP'lar izinli listeye eklendi: {names}", { names: r.allowed.join(', ') }));
  };
  return html`<${Card} title=${t('Yetki Koruması (OP)')} sub=${t('İzinli listede olmayan biri OP olursa yetkisini geri alır ve oyuncuyu atar.')}><${Toggle} label=${t('Etkin')} checked=${d.op} onChange=${toggle} />
    <h4>${t("İzinli OP'lar")}</h4><${Names} names=${d.allowed} label=${t('Kaldır')} onRemove=${(name) => act('guard_ops', { do: 'remove', name })} />
    <${Add} label=${t('Ekle')} onAdd=${(name) => act('guard_ops', { do: 'add', name })} />
    <div><${Button} onClick=${() => act('guard_ops', { do: 'current' })}>${t("Şu anki OP'ları ekle")}</${Button}></div>
    <p class="muted">${t('Panelden (konsol, Oyuncular, telefon) verilen OP kendiliğinden izinli listeye girer. Oyun içinden /op ile, eklentiyle ya da komut bloğuyla verilen yetki geri alınır.')}</p></${Card}>`;
}

function Combat({ s, d, act, reload }) {
  const [job, setJob] = useState(null);
  const off = s.state === 'stopped';
  const a = d.anticheat;
  const install = async () => {
    setJob({});
    try {
      const r = await watch(await call('server.guard_install', { server: s.id }), setJob);
      info(title(), t('Kuruldu: {files}', { files: r.files.join(', ') }) + '\n' + t('Değişiklik sunucu yeniden başlatılınca geçerli olur.'));
    } catch (e) {
      error(e);
    }
    setJob(null);
    reload();
  };
  return html`<${Card} title=${t('Savaş Hilesi Denetimi')} sub=${t('Killaura, uzaktan vurma, uçma ve hız hilelerini yakalar.')}>
    <p role="status">${job ? t("Modrinth'ten indiriliyor…") : d.modded ? t('Modlu sunucularda kullanılamaz (yalnızca Paper, Purpur ve Spigot).') : a ? t('Kurulu: {file} · {state}', { file: a[0], state: onOff(a[1]) }) : t('Kurulu değil.')}</p>
    ${job && html`<${Progress} ...${job} />`}
    ${!off && !d.modded && html`<p class="muted">${t('Bu değişiklik için önce sunucuyu durdur (Windows çalışan eklenti dosyasını kilitler).')}</p>`}
    ${!d.modded && html`<div>${a ? html`<${Button} disabled=${!off} onClick=${() => act('guard_toggle')}>${a[1] ? t('Kapat') : t('Aç')}</${Button}>`
      : html`<${Button} kind="primary" disabled=${!off || !!job} onClick=${install}>${t('Kur (Modrinth: GrimAC)')}</${Button}>`}</div>`}
    <p class="muted">${t("Vuruş hızını ve açısını ölçmek için oyuncuların ağ paketlerini görmek gerekir; bunu sunucuya kurulan açık kaynak bir anti-hile eklentisi (GrimAC, GPL-3.0) yapar. Spypaper yalnızca kurar, açar ve kapatır. Yalnızca Paper, Purpur ve Spigot'ta çalışır; ayarları plugins/GrimAC klasöründedir.")}</p></${Card}>`;
}

function Captcha({ d, act }) {
  const c = d.captcha;
  const toggle = async (on) => {
    if (!(await act('guard_captcha', { on }))) return;
    info(title(), on ? t('Bot doğrulaması açıldı. Kaynak paketi artık zorunlu ve paket yenilendi: her oyuncu bir kez yeniden indirecek.') + '\n' + t('Değişiklik sunucu yeniden başlatılınca geçerli olur.')
      : t('Kaydedildi. Değişiklik sunucu yeniden başlatılınca geçerli olur.'));
  };
  const put = (part) => act('guard_options', { grace: c.grace, skip_bedrock: c.skip_bedrock, ...part });
  return html`<${Card} title=${t('Bot Doğrulaması (Kaynak Paketi)')} sub=${t('Giren oyuncu sunucunun kaynak paketini gerçekten indirmezse atılır.')}><${Toggle} label=${t('Etkin')} checked=${c.on} disabled=${!c.ready && !c.on} onChange=${toggle} />
    <p class=${c.ready ? 'tint accent' : 'muted'}>${c.ready ? t('Hazır: paket Spypaper tarafından paylaşılıyor.') : t("Önce İçerik Editörü'nde paketleri oluştur ve Paylaşım'ı aç.")}</p>
    <label class="row">${t('Bekleme süresi')}<input class="short" type="number" min="5" max="120" value=${c.grace} onChange=${(e) => put({ grace: Number(e.target.value) })} />${t('sn')}</label>
    <${Toggle} label=${t('Bedrock (Geyser) oyuncularını denetleme')} checked=${c.skip_bedrock} onChange=${(on) => put({ skip_bedrock: on })} />
    <h4>${t('Doğrulanan oyuncular (spypaper_guard/verified.json)')}</h4><${Names} names=${d.verified} label=${t('Doğrulamayı kaldır')} onRemove=${(name) => act('guard_verify', { name, on: false })} />
    <${Add} label=${t('Elle doğrula')} onAdd=${(name) => act('guard_verify', { name, on: true })} />
    <p class="muted">${t("Yalnızca kaynak paketini Spypaper paylaşırken çalışır (İçerik Editörü → Paylaşım). Panel, giren oyuncunun IP'sinden paketin tamamının indirilip indirilmediğine bakar; bir indirme yalnızca bir girişi doğrular. Doğrulanan oyuncu bir daha denetlenmez. Proxy (Velocity/BungeeCord) arkasında çalışmaz.")}</p></${Card}>`;
}

export function GuardPage({ s }) {
  const [live, reload] = usePoll('server.guard', { server: s.id }, 3000, ['state']);
  const [d, setD] = useState(null);
  const box = useRef();
  useEffect(() => { if (live) setD(live); }, [live]);
  useEffect(() => { if (box.current) box.current.scrollTop = box.current.scrollHeight; }, [d?.events.at(-1)]);
  if (!d) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;
  const act = async (method, args) => {
    try {
      const r = await call('server.' + method, { server: s.id, ...args });
      setD(r);
      return r;
    } catch (e) {
      error(e);
      setD({ ...d }); // anahtar eski yerine döner
      return null;
    }
  };
  const p = { s, d, act, reload };
  return html`<div class="stack"><${Card} title=${title()} sub=${t('Spypaper sunucunun dışında çalışır: oyuncuların ağ paketlerini göremez, yalnızca konsolu ve sunucu dosyalarını görür. Her modül yapabildiği kadarını yapar.')}>
      <${Toggle} label=${t('Bu sunucuda hilelere izin ver (tüm korumaları kapatır)')} checked=${d.allow} onChange=${(on) => act('guard_allow', { on })} />
      <p class="muted">${d.allow ? t('Tüm korumalar kapalı. Anti-xray ve anti-hile eklentisi de kapatıldı.') : t('Değişen ayar dosyaları sunucu yeniden başlatılınca geçerli olur.')}</p></${Card}>
    <fieldset class="plain halves guard" disabled=${d.allow}><${Xray} key=${d.xray.on + '' + d.xray.engine} ...${p} /><${Ops} ...${p} /><${Combat} ...${p} /><${Captcha} ...${p} /></fieldset>
    <${Card} title=${t('Olaylar')} sub="spypaper_guard/guard.log"><pre class="tunnel-log mono" tabindex="0" ref=${box}>${d.events.join('\n') || ' '}</pre></${Card}></div>`;
}
