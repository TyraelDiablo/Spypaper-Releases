// Spypaper Remote: paneli telefondan açma, eşli cihazlar ve yetkileri.
import { html, useEffect, useState } from './vendor/preact.js';
import { call } from './api.js';
import { ago, t } from './i18n.js';
import { Button, Icon, Select, Toggle } from './widgets.js';
import { Frame, ask, error, open } from './dialogs.js';

const ROLES = [['view', 'Yalnızca izler'], ['control', 'Başlatır, durdurur, bakıma alır'], ['full', 'Tam yetki (bu bilgisayardaki gibi)']];
const roles = () => ROLES.map(([k, n]) => [k, t(n)]);
const when = (sec) => (sec ? ago(new Date(sec * 1000).toISOString()) : '—');
const tailscale = (url) => /\/\/100\.(6[4-9]|[7-9]\d|1[01]\d|12[0-7])\./.test(url);

function Remote({ first, done }) {
  const [d, setD] = useState(first);
  const [role, setRole] = useState('control');
  const [address, setAddress] = useState('');
  const [code, setCode] = useState(null);
  useEffect(() => {
    const timer = setInterval(() => call('remote').then((r) => {
      setD(r);
      if (!r.code) setCode(null); // kullanıldı ya da süresi doldu
    }, () => {}), 1500);
    return () => clearInterval(timer);
  }, []);
  const set = (params) => call('remote_set', params).then((r) => { setD(r); setCode(null); }, (e) => { error(e); call('remote').then(setD, () => {}); });
  const device = (params) => call('remote_device', params).then(setD, error);
  const at = d.addresses.includes(address) ? address : d.addresses[0];
  const pair = () => call('remote_code', { role, address: at }).then(setCode, error);
  const remove = async (x) => (await ask(t('Onay'), t('Eşleşme kaldırılsın mı? Tekrar bağlanmak için yeni QR gerekir.'), { danger: true })) && device({ id: x.id, remove: true });
  return html`<${Frame} title="Spypaper Remote" wide onClose=${() => done()} footer=${html`<${Button} onClick=${() => done()}>${t('Kapat')}</${Button}>`}>
    <p class="muted">${t('Sunucularını telefondan izle; izin verdiğin cihazlardan başlat, durdur, bakıma al ve ayarlarını değiştir.')}</p>
    <div class="row wrap"><${Toggle} label=${t("Spypaper Remote'u aç")} checked=${d.on} onChange=${(on) => set({ on })} /><span class="grow"></span>
      <label class="row">${t('Port')}<input type="number" min="1024" max="65535" value=${d.port} onChange=${(e) => set({ port: Number(e.target.value) })} /></label></div>
    <p class=${d.on ? 'accent' : 'muted'}>${d.on ? t('Çalışıyor: {url}', { url: at ?? '' }) : t('Kapalı. Açınca telefon bu bilgisayardaki Spypaper\'a bağlanabilir.')}</p>
    ${d.on && html`<section class="card pair"><div class="qr">${code ? html`<span dangerouslySetInnerHTML=${{ __html: code.qr }} />` : html`<${Icon} name="smartphone" size=${44} />`}</div>
      <div class="stack tight"><h3>${t('Yeni Cihaz Eşle')}</h3><p class="muted pre">${t('1. Telefon bu bilgisayarla aynı Wi-Fi ağında olsun.\n2. Aşağıdaki düğmeye bas, telefonun kamerasıyla QR kodu okut.\n3. Açılan sayfayı ana ekrana ekleyince uygulama gibi açılır.')}</p>
        ${d.addresses.length > 1 && html`<label class="field">${t('Adres')}<${Select} value=${at} options=${d.addresses.map((a) => [a, tailscale(a) ? `${a} (Tailscale)` : a])} onChange=${(v) => { setAddress(v); setCode(null); }} /></label>`}
        <label class="field">${t('Bu cihaz ne yapabilsin?')}<${Select} value=${role} options=${roles()} onChange=${(v) => { setRole(v); setCode(null); }} /></label>
        <div><${Button} kind="primary" icon="smartphone" onClick=${pair}>${t('Yeni Cihaz Eşle')}</${Button}></div>
        ${code && html`<p class="mono select" dir="ltr">${code.url}</p><p class="muted">${t('Kod {n} saniye geçerli, bir kez kullanılabilir.', { n: d.code?.left ?? code.left })}</p>`}</div></section>`}
    <h3>${t('Eşli cihazlar')}</h3>
    ${d.devices.length ? html`<ul class="plain-list chats">${d.devices.map((x) => html`<li class="row wrap" key=${x.id}><${Icon} name="smartphone" /><div class="grow"><b>${x.name || t('Tarayıcı')}</b>
        <small class="muted">${t('Eşlendi: {a} · Son bağlantı: {b}', { a: when(x.since), b: when(x.seen) })}</small></div>
      <${Select} aria-label=${t('Bu cihaz ne yapabilsin?')} value=${x.role} options=${roles()} onChange=${(v) => device({ id: x.id, role: v })} /><${Button} kind="danger" onClick=${() => remove(x)}>${t('Kaldır')}</${Button}></li>`)}</ul>` : html`<p class="muted none">${t('Henüz eşli cihaz yok.')}</p>`}
    <p class="muted">${t("PIN'li sunucularda telefonda da PIN sorulur. Bağlantı şifresizdir (HTTP): modemde port açma.")} ${t('Dışarıdan (mobil veriyle) erişmek için bilgisayara ve telefona Tailscale kur; adres listesinde (Tailscale) yazanı seç. Modemde port açmana gerek kalmaz.')}</p></${Frame}>`;
}

export async function remoteForm() {
  const first = await call('remote').catch(error);
  if (first?.devices) await open((done) => html`<${Remote} first=${first} done=${done} />`);
}
