// Bakım sayfasındaki Google Drive kartı.
import { html, useState } from './vendor/preact.js';
import { call, openLink } from './api.js';
import { t } from './i18n.js';
import { usePoll } from './state.js';
import { Button, Card, Progress, Toggle } from './widgets.js';
import { ask, error } from './dialogs.js';

export function Cloud({ s }) {
  const [d, load] = usePoll('server.cloud', { server: s.id }, 2000, []);
  const [url, setUrl] = useState('');
  const [back, setBack] = useState('');
  if (!d) return null;
  const act = (what, more) => call('server.cloud_set', { server: s.id, do: what, ...more }).then((r) => { load(); return r; }, error);
  const linked = d.account != null;
  const link = async () => {
    setBack('');
    const r = await act('link');
    if (!r?.url) return;
    setUrl(r.url);
    openLink(r.url);
  };
  const unlink = async () => (await ask(t('Onay'), t("Google Drive bağlantısı kesilsin mi? Drive'daki yedekler silinmez."), { danger: true })) && act('unlink');
  const text = !d.configured ? t('Bu sürümde Google Drive bağlantısı yok.')
    : d.waiting ? t('Tarayıcıda Google girişi açıldı. Hesabını seçip izin ver; Spypaper onayı kendisi algılar.')
      : !linked ? t("Bağlanınca yedekler Drive'ında \"Spypaper Yedekleri/{name}\" klasörüne de gider. Spypaper yalnızca kendi oluşturduğu bu klasörü görebilir, diğer dosyalarına erişemez.", { name: s.name })
        : d.last?.state === 'uploading' ? t('Yükleniyor: {f}', { f: d.last.text })
          : d.last?.state === 'ok' ? t('Son yükleme tamam: {f}', { f: d.last.text })
            : d.last?.state === 'error' ? t('Son yükleme başarısız: {e}', { e: d.last.text })
              : t("Bağlı hesap: {a}. Drive'da yerel ayardaki kadar yedek saklanır.", { a: d.account || '?' });
  return html`<${Card} title="Google Drive">
    <p class=${linked && d.last?.state === 'error' ? 'danger' : 'muted'} role="status">${text}</p>
    ${d.error && !d.waiting && !linked && html`<p class="danger">${d.error}</p>`}
    ${d.last?.state === 'uploading' && d.last.total > 0 && html`<${Progress} got=${d.last.sent} total=${d.last.total} />`}
    ${d.waiting ? html`<form class="stack" onSubmit=${(e) => { e.preventDefault(); act('paste', { address: back }); }}>
        <p class="muted">${t("Panel başka bir cihazdaysa girişin sonunda 127.0.0.1 ile başlayan bir sayfa açılamaz. O sayfanın adresini kopyalayıp buraya yapıştır:")}</p>
        <div class="row wrap"><input class="grow mono" spellcheck=${false} autocomplete="off" placeholder="http://127.0.0.1:…/?state=…&code=…" aria-label=${t('Adres')} value=${back} onInput=${(e) => setBack(e.target.value)} /><${Button} type="submit" kind="primary" disabled=${!back.trim()}>${t('Tamam')}</${Button}></div>
        <div class="row"><${Button} icon="external-link" disabled=${!url} onClick=${() => openLink(url)}>${t('Google girişini aç')}</${Button}><${Button} onClick=${() => act('cancel')}>${t('Vazgeç')}</${Button}></div></form>`
      : d.configured && html`<div class="row wrap">${linked && html`<${Toggle} label=${t("Yedekleri Google Drive'a da yükle")} checked=${d.on} onChange=${(on) => act('on', { on })} />`}<span class="grow"></span>
        <${Button} kind=${linked ? 'ghost' : 'primary'} onClick=${linked ? unlink : link}>${linked ? t('Bağlantıyı Kes') : t("Google Drive'ı Bağla")}</${Button}></div>`}</${Card}>`;
}
