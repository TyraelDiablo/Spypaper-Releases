// Sunucu Ayarları'nın ek kartları: yapı yüksekliği, lisanssız oyuncular, oyunculara giden mesajlar.
import { html, useEffect, useState } from './vendor/preact.js';
import { call, watch } from './api.js';
import { t } from './i18n.js';
import { running } from './state.js';
import { Button, Card, Progress, Select, Toggle } from './widgets.js';
import { ask, error, info } from './dialogs.js';

const AFTER = 'Değişiklik sunucu yeniden başlatılınca geçerli olur.';

/** Önerilen en az RAM (GB); çekirdekteki height::recommended_ram ile aynı. */
const ramFor = (lo, hi) => Math.max(4, Math.ceil(4 * (Math.max(16, hi - lo) / 384) ** 0.6));

function HeightCard({ s, h, done }) {
  const [f, setF] = useState({ lo: h.lo, hi: h.hi, deep: h.deep, nolava: !!h.lava });
  const put = (key) => (v) => setF((o) => ({ ...o, [key]: v }));
  const [lo, hi] = [Math.round(+f.lo || 0), Math.round(+f.hi || 0)];
  const preset = h.presets.findIndex(([, a, b]) => a === lo && b === hi);
  const rec = ramFor(lo, hi);
  const [normal, top] = h.presets[0].slice(1);
  const apply = async (sure) => {
    try {
      const r = await call('server.height', { server: s.id, lo, hi, deep: f.deep, nolava: f.nolava, world: h.world, sure });
      if (r.ask) {
        const text = r.ask.map((x) => `• ${x}`).join('\n') + '\n\n' + t('Önce dünya yedeği alman önerilir. Devam edilsin mi?');
        return (await ask(t('Yapı Yüksekliği'), text, { danger: true })) && apply(true);
      }
      done(r);
      info(t('Yapı Yüksekliği'), lo === normal && hi === top ? t('Yapı yüksekliği varsayılana döndü (veri paketi kaldırıldı).')
        : t('Yapı yüksekliği Y {lo} … {top} olarak ayarlandı. Sunucuyu başlatınca geçerli olur.', { lo, top: hi - 1 }));
    } catch (e) {
      error(e);
    }
  };
  const y = (key, label) => html`<label class="field">${label}<input type="number" step="16" min=${-h.limit} max=${h.limit} value=${f[key]} onInput=${(e) => put(key)(e.target.value)} /></label>`;
  return html`<${Card} title=${t('Yapı Yüksekliği')} sub=${t("Overworld'de blok koyulabilen en alt ve en üst Y. Değişiklik sunucu yeniden başlayınca geçerli olur; Spypaper bunun için dünyaya bir veri paketi ekler.")}>
    <div class="fields"><label class="field">${t('Hazır')}<${Select} value=${preset} options=${[...h.presets.map(([n, a, b], i) => [i, `${t(n)}  (${a} … ${b - 1})`]), [-1, t('Özel')]]}
        onChange=${(i) => h.presets[i] && setF((o) => ({ ...o, lo: h.presets[i][1], hi: h.presets[i][2] }))} /></label>
      ${y('lo', t('En alt Y'))}${y('hi', t('En üst Y'))}</div>
    ${lo < normal && html`<${Toggle} label=${t('Derinlerde de arazi üret (yalnızca yeni keşfedilen bölgeler)')} checked=${f.deep} onChange=${put('deep')}
      title=${t("Alt sınır -64'ün altındaysa ana kaya yeni tabana iner, aradaki bölge derin taşla dolar. Önceden oluşmuş bölgelerin altı boş kalır.")} />`}
    ${lo < normal && h.lava != null && html`<${Toggle} label=${t('Derin mağaralardaki lavı kaldır (tabanın 10 blok üstüne kadar)')} checked=${f.nolava} onChange=${put('nolava')}
      title=${t("Y -55'in altındaki mağara lavı yeni keşfedilen bölgelerde havaya çevrilir; tabana en yakın 10 blok olduğu gibi kalır. Paper, Purpur ve Folia'da eklentiyle; Fabric (Fabric API gerekir), NeoForge ve Forge'da 26.x sürümlerinde modla çalışır.")} />`}
    <p class="muted">${t('Yükseklik {h} blok (Y {lo} … {top}). Önerilen en az RAM: {rec} GB.', { h: hi - lo, lo, top: hi - 1, rec })}</p>
    ${h.ram != null && h.ram < rec && html`<p class="warn">${t("Bu sunucunun en fazla RAM'i {have} — bu yükseklik için en az {rec} GB önerilir. Uygulamadan önce RAM'i artır.", { have: `${h.ram}G`, rec })}</p>`}
    <div class="row"><${Button} kind="primary" disabled=${running(s)} title=${running(s) ? t('Yapı yüksekliğini değiştirmeden önce sunucuyu durdur.') : null} onClick=${() => apply(false)}>${t('Uygula')}</${Button}></div></${Card}>`;
}

function LoginCard({ s, l, done }) {
  const [job, setJob] = useState(null);
  const open = !l.online;
  const ready = open && l.installed;
  const text = ready ? t('Açık: {name} kurulu, sunucu lisanssız oyunculara açık. Oyuncular /register ve /login kullanır. Şifresini unutan oyuncunun şifresini Oyuncular sayfasından sıfırlayabilirsin.', { name: l.name })
    : l.installed ? t('{name} kurulu ama sunucu yalnızca lisanslı oyunculara açık (online-mode=true).', { name: l.name })
      : open ? t('Uyarı: sunucu korumasız modda (online-mode=false) ve giriş sistemi yok. Herkes istediği adla girebilir. Giriş sistemini kur ya da yalnızca lisanslıya kapat.')
        : t('Kapalı: yalnızca lisanslı Java hesapları (ve Geyser varsa Bedrock oyuncuları) girebilir.');
  const enable = async () => {
    setJob({});
    try {
      const file = await watch(await call('server.login', { server: s.id, on: true }), setJob);
      done(await call('server.cards', { server: s.id }));
      info(t('Lisanssız oyuncular'), t('{file} kuruldu ve sunucu lisanssız oyunculara açıldı. Sunucuyu yeniden başlatınca geçerli olur.', { file }));
    } catch (e) {
      error(e);
    }
    setJob(null);
  };
  const disable = async () => {
    const text = t('Lisanssız oyuncular kapatılsın mı? Sunucu yeniden yalnızca lisanslı hesaplara açılır ve giriş sistemi kaldırılır. Kayıtlı şifreler silinmez.');
    if (!(await ask(t('Onay'), text))) return;
    try {
      done(await call('server.login', { server: s.id, on: false }));
      info(t('Lisanssız oyuncular'), t('Sunucu yeniden yalnızca lisanslı oyunculara açık. Yeniden başlatınca geçerli olur.'));
    } catch (e) {
      error(e);
    }
  };
  return html`<${Card} title=${t('Lisanssız oyuncular')} sub=${t('Lisanssız (korsan) Java oyuncuları da girebilsin. Sunucu korumasız moda alınır, bunun yerine her oyuncu ilk girişte /register <şifre> ile kayıt olur, sonra /login <şifre> ile girer; giriş yapana kadar hiçbir şey yapamaz. Böylece kimse başkasının adıyla oynayamaz.')}>
    <p class=${open && !l.installed ? 'warn' : 'muted'}>${text}</p>${job && html`<${Progress} ...${job} />`}
    <div class="row wrap"><${Button} kind="primary" disabled=${!!job || ready} onClick=${enable}>${t('Giriş Sistemini Kur ve Aç')}</${Button}>
      <${Button} disabled=${!!job || (l.online && !l.installed)} onClick=${disable}>${t('Kapat (yalnızca lisanslı)')}</${Button}></div></${Card}>`;
}

function MessagesCard({ s, m, done }) {
  const toggle = () => call('server.messages', { server: s.id, on: !m.plugin }).then((r) => {
    done(r);
    if (running(s)) info(t('Oyunculara Giden Mesajlar'), t(AFTER));
  }, error);
  const refresh = async () => {
    try {
      const r = await call('server.content_build', { server: s.id });
      const text = r.problem ? `${r.problem.name}: ${r.problem.text}` : r.shared ? t('Kaynak paketi yenilendi ve paylaşılıyor.') : t("Paket hazır ama paylaşılmıyor. İçerik Editörü'nden paylaşımı aç.");
      await info(t('Oyunculara Giden Mesajlar'), text);
    } catch (e) {
      error(e);
    }
  };
  return html`<${Card} title=${t('Oyunculara Giden Mesajlar')} sub=${t('Uyarılar, geri sayımlar ve atma mesajları her oyuncunun kendi oyun dilinde')}>
    <p class="muted">${t("Paper, Purpur ve Folia'da SpypaperMessages eklentisi oyuncunun oyun dilini bilir ve uyarıları ve atma mesajlarını o dilde gönderir (16 dil ve Language Wizard'la yaptığın diller; olmayanlar İngilizce). Eklenti yoksa uyarılar sunucunun Spypaper kaynak paketinden çevrilir, atma mesajları panel dilinde ve İngilizce gider.")}</p>
    <p>${t('Kaynak paketi paylaşımı (eklentisiz uyarılar için): {s}', { s: m.pack ? t('açık') : t("kapalı (İçerik Editörü'nden açılır)") })}</p>
    <p>${m.plugin == null ? t('Atma mesajları: panel dilinde + İngilizce (bu sunucu türü eklenti yükleyemez).')
      : t('Uyarı ve atma mesajları: {s}', { s: m.plugin ? t('oyuncunun dilinde (SpypaperMessages eklentisi)') : t('panel dilinde + İngilizce. Oyuncunun dilinde olması için eklentiyi kur.') })}</p>
    <div class="row wrap">${m.plugin != null && html`<${Button} onClick=${toggle}>${m.plugin ? t('Eklentiyi Kaldır') : t('Eklentiyi Kur')}</${Button}>`}<${Button} onClick=${refresh}>${t('Kaynak Paketini Yenile')}</${Button}></div></${Card}>`;
}

/** Türe uymayan kartlar gösterilmez. */
export function ExtraCards({ s }) {
  const [d, setD] = useState(null);
  useEffect(() => { call('server.cards', { server: s.id }).then(setD, error); }, [s.id, s.state]);
  if (!d) return null;
  const key = `${d.height?.lo},${d.height?.hi},${d.height?.deep},${d.height?.lava}`;
  return html`${d.height && html`<${HeightCard} key=${key} s=${s} h=${d.height} done=${setD} />`}
    ${d.login && html`<${LoginCard} s=${s} l=${d.login} done=${setD} />`}
    ${d.messages && html`<${MessagesCard} s=${s} m=${d.messages} done=${setD} />`}`;
}
