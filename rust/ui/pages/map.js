// Canlı Harita: BlueMap sayfanın içinde gösterilir; yoksa kurulur. Bedrock'ta dünya çevrilip çizilir.
import { html, useEffect, useState } from '../vendor/preact.js';
import { call, desktop, openLink, watch } from '../api.js';
import { t } from '../i18n.js';
import { useEvent } from '../state.js';
import { Button, Card, Empty, Progress, Toggle } from '../widgets.js';
import { Frame, ask, error, info, open, prompt } from '../dialogs.js';
import { startServer } from '../actions.js';

const title = () => t('Canlı Harita');
/** Panel ağdaki başka bir cihazda açıksa "localhost" o cihazı gösterir; haritanın çalıştığı bilgisayarın adresi kullanılır. */
const here = (url) => (desktop ? url : url.replace(/^(https?:\/\/)localhost(?=[:/]|$)/, `$1${location.hostname}`)).replace(/\/$/, '');
/** Kurulu ve ayarlanmış haritanın adresi; yoksa null. */
export async function mapAddress(s) {
  const d = await call('server.map', { server: s.id }).catch(() => null);
  return d && (d.own || d.java?.configured || d.bedrock?.drawn) ? here(d.url) : null;
}

function Structures({ d, done }) {
  const [on, setOn] = useState(d.structures);
  const [groups, setGroups] = useState(new Set(d.groups.filter(([, , x]) => x).map(([k]) => k)));
  const flip = (k) => {
    const next = new Set(groups);
    if (!next.delete(k)) next.add(k);
    setGroups(next);
  };
  return html`<${Frame} title=${t('Yapılar')} onClose=${() => done(null)} footer=${html`<${Button} onClick=${() => done(null)}>${t('İptal')}</${Button}><${Button} kind="primary" onClick=${() => done({ on, groups: [...groups] })}>${on ? t('Şimdi güncelle') : t('Kaydet')}</${Button}>`}>
    <${Toggle} label=${t('Yapıları haritada göster')} checked=${on} onChange=${setOn} />
    <fieldset class="plain" disabled=${!on}><div class="checks boxes">${d.groups.map(([k, name]) => html`<label key=${k}><input type="checkbox" checked=${groups.has(k)} onChange=${() => flip(k)} /> ${t(name)}</label>`)}</div></fieldset>
    <p class="muted">${t('Yalnızca oluşmuş yerlerdeki yapılar gösterilir; keşfedilmemiş yerler ele verilmez.')}</p></${Frame}>`;
}

export function MapPage({ s }) {
  const [d, setD] = useState(null);
  const [live, setLive] = useState(null); // harita yanıt veriyor mu
  const [job, setJob] = useState(null);
  const [turn, setTurn] = useState(0);
  const load = () => call('server.map', { server: s.id }).then(setD, error);
  useEffect(() => { load(); }, [s.id]);
  useEvent('state', (e) => e.s === s.id && load(), [s.id]);
  const be = d?.bedrock;
  const ready = d && (d.own || (be ? be.drawn && be.java : d.java.configured && d.java.accepted && d.java.web));
  // harita sunucudan birkaç saniye sonra açılır: yanıt verene kadar yinelenir
  useEffect(() => {
    if (!ready) return setLive(null);
    let on = true;
    let timer;
    const probe = async () => {
      const ok = await call('server.map_probe', { server: s.id }).catch(() => false);
      if (!on) return;
      setLive(ok);
      timer = setTimeout(probe, ok ? 30000 : 5000);
    };
    probe();
    return () => { on = false; clearTimeout(timer); };
  }, [ready, d?.url, s.state, turn]);
  if (!d) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;

  const url = here(d.url);
  const run = async (method, args, done) => {
    setJob({});
    let r;
    try {
      r = await watch(await call(method, { server: s.id, ...args }), setJob);
    } catch (e) {
      setJob(null);
      load();
      return error(be ? t('Bedrock haritası: {e}', { e: e.message }) : e);
    }
    setJob(null);
    await load();
    setTurn((n) => n + 1);
    return done?.(r);
  };
  const install = (any) => run('server.map_install', { any }, async (r) => {
    if (r.file && !be) return info(title(), t('BlueMap kuruldu: {file}', { file: r.file }) + '\n\n' + t('Sunucuyu (yeniden) başlattığında BlueMap ayar dosyalarını oluşturur; sonra bu sayfadan doku indirme iznini verebilirsin.'));
    if (r.version && (await ask(t('Onay'), `BlueMap ${r.version}` + '\n\n' + t('Bu Minecraft sürümü için listelenmiş bir sürüm yok; en yeni sürüm ({games}) çalışmayabilir.', { games: r.games.join(', ') }) + '\n\n' + t('Devam edilsin mi?')))) install(true);
  });
  const accept = async () => {
    const text = t("BlueMap, Minecraft istemcisinin doku dosyalarını Mojang'ın sunucularından indirecek. Bu dosyalar Mojang'a aittir ve Minecraft EULA'sına tabidir.\n\nİzin verilsin mi?");
    if (await ask(t('Onay'), text)) run('server.map_accept', {}, () => !be && info(title(), t('İzin verildi. BlueMap dokuları indirip haritayı çizmeye başlayacak; ilk çizim birkaç dakika sürebilir.')));
  };
  const draw = () => run('server.map_update');
  const structures = async () => {
    const r = await open((done) => html`<${Structures} d=${d} done=${done} />`);
    if (!r) return;
    try {
      await call('server.map_structures', { server: s.id, ...r });
    } catch (e) {
      error(e);
      return;
    }
    if (be && !be.drawn) return load();
    run('server.map_update', {}, (n) => !be && info(t('Yapılar'), r.on ? t('{n} yapı işaretlendi.', { n }) : t('Yapı işaretleri kaldırıldı.')));
  };
  const address = async () => {
    const u = await prompt(title(), t('BlueMap adresi'), { value: d.url });
    if (u !== null) call('server.map_url', { server: s.id, url: u.trim() }).then(load, error);
  };
  const start = () => startServer(s).catch(error);
  const stopped = s.state === 'stopped';
  const textures = t("BlueMap haritayı çizebilmek için Minecraft'ın doku dosyalarını Mojang'dan indirmek istiyor. Bunun için BlueMap ayarlarında izin verilmesi gerekiyor.");
  const button = (text, fn) => html`<${Button} kind="primary" disabled=${!!job} onClick=${fn}>${text}</${Button}>`;
  const allow = button(t('Doku indirmeye izin ver'), accept);
  const go = stopped && button(t('Sunucuyu Başlat'), start);
  const [head, text, action] = ready ? (live === null ? [t('Bağlanılıyor…'), t('{url} adresindeki haritaya bağlanılıyor.', { url })]
      : [t('Harita yanıt vermiyor'), t('{url} adresine ulaşılamadı.', { url }) + ' ' + (be || !stopped ? t('Sunucu yeni açıldıysa BlueMap birkaç saniye içinde hazır olur; otomatik tekrar deneniyor.') : t('Harita, sunucu çalışırken açılır.')), !be && go])
    : be ? (!be.tools || !be.java ? [t('Bedrock haritası'), t('BlueMap Bedrock dünyalarını okuyamaz. Spypaper dünyanın bir kopyasını Chunker (The Hive) ile Java biçimine çevirir, BlueMap de onu çizer. Harita canlı değildir: sunucu kapanınca ve açıkken yarım saatte bir yenilenir. Araçlar ve gerekirse Java 21 GitHub\'dan indirilir.'), button(t("BlueMap'i Kur"), () => install())]
        : !be.accepted ? [t('Bir adım kaldı'), textures, allow] : [t('Harita henüz çizilmedi'), t('İlk çizim dünyanın büyüklüğüne göre birkaç dakika sürebilir.'), button(t('Haritayı Oluştur'), draw)])
      : !d.java.installed ? [t('BlueMap kurulu değil'), t("BlueMap, dünyanın 3D haritasını tarayıcıda gösteren ücretsiz bir eklentidir. Spypaper bu sunucunun yazılımına ve Minecraft sürümüne uygun sürümü Modrinth'ten indirip kurabilir."), button(t("BlueMap'i Kur"), () => install())]
        : !d.java.configured ? [t('BlueMap kuruldu'), t('Ayar dosyalarının oluşması için sunucuyu bir kez başlat. Ardından bu sayfaya dön.'), go]
          : !d.java.accepted ? [t('Bir adım kaldı'), textures, allow] : [t('Web sunucusu kapalı'), t("BlueMap'in webserver.conf dosyasında web sunucusu kapatılmış (enabled: false).")];
  const shown = ready && live && !job;
  return html`<div class="stack tall"><div class="row wrap"><span class="grow muted mono">${ready && url}</span>
      <${Button} class="full-only" disabled=${!!job || d.busy || !(be ? be.tools : d.java.configured)} title=${t('Oluşmuş yapıları (köy, kale, antik şehir…) haritada işaretle')} onClick=${structures}>${t('Yapılar')}</${Button}>
      ${be?.drawn && html`<${Button} disabled=${!!job || d.busy} title=${t('Bedrock dünyasını yeniden çevirip haritayı çizer')} onClick=${draw}>${t('Haritayı Güncelle')}</${Button}>`}
      <${Button} class="full-only" title=${t('BlueMap adresi')} onClick=${address}>${t('Adres')}</${Button}><${Button} onClick=${() => { load(); setLive(null); setTurn((n) => n + 1); }}>${t('Yenile')}</${Button}><${Button} icon="external-link" disabled=${!ready} onClick=${() => openLink(url)}>${t('Tarayıcıda Aç')}</${Button}></div>
    ${shown ? html`<iframe key=${turn} class="map" src=${url} title=${title()} allow="fullscreen"></iframe>`
      : html`<div class="center"><${Card}><p class="big">${job ? t('Bekleniyor…') : head}</p>${job ? html`<${Progress} ...${job} /><p class="muted map-log">${job.log}</p>` : html`<p class="muted">${text}</p>`}${!job && action && html`<div class="row">${action}</div>`}</${Card}></div>`}</div>`;
}
