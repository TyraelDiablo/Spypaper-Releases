// Discord: sunucu olayları, kullanıcının kendi kanalındaki webhook'a gönderilir.
import { html, useEffect, useState } from '../vendor/preact.js';
import { call, openLink, watch } from '../api.js';
import { t } from '../i18n.js';
import { usePoll } from '../state.js';
import { Button, Card, Empty, Toggle } from '../widgets.js';
import { error, info } from '../dialogs.js';

const HELP = 'https://support.discord.com/hc/articles/228383668';
const WEBHOOK = /^https:\/\/(?:(?:ptb|canary)\.)?discord(?:app)?\.com\/api\/webhooks\/\d{5,25}\/[\w-]{20,100}\/?$/;

function Form({ s, d, setD }) {
  const [on, setOn] = useState(d.enabled);
  const [events, setEvents] = useState(Object.fromEntries(d.events.map(([k, , v]) => [k, v])));
  const [url, setUrl] = useState('');
  const [shown, setShown] = useState(false);
  const [test, setTest] = useState(null); // ['', yazı] | ['accent' | 'danger', yazı]
  const typed = url.trim();
  const good = WEBHOOK.test(typed);
  const save = async (e) => {
    e.preventDefault();
    try {
      setD(await call('server.discord_save', { server: s.id, enabled: on, events, url: typed }));
      setUrl('');
      info('Discord', t('Discord ayarları kaydedildi.'));
    } catch (x) {
      error(x);
    }
  };
  const send = async () => {
    setTest(['', t('Gönderiliyor…')]);
    try {
      await watch(await call('server.discord_test', { server: s.id, url: typed }), () => {});
      setTest(['accent', t('Test mesajı gönderildi. Discord kanalını kontrol et.') + (typed ? ' ' + t("Adresi saklamak için Kaydet'e bas.") : '')]);
    } catch (x) {
      setTest(['danger', t('Test başarısız: {error}', { error: x.message || t("Spypaper'a ulaşılamıyor.") })]);
    }
  };
  const state = !typed ? ['', d.has_url ? t('Webhook adresi kayıtlı.') : t('Henüz webhook adresi yok.')] : good ? ['accent', t('Geçerli bir Discord webhook adresi.')]
    : ['danger', t('Bu bir Discord webhook adresine benzemiyor (https://discord.com/api/webhooks/… olmalı).')];
  const [kind, text] = test ?? (d.error ? ['danger', t('Son gönderim başarısız: {error}', { error: d.error })] : ['', d.sent ? t('Son mesaj gönderildi: {time}', { time: d.sent }) : '']);
  const tint = (k) => (k ? `tint ${k}` : 'muted');
  return html`<form class="halves" onSubmit=${save}><${Card} title=${t('Discord Bildirimleri')} sub=${t('Sunucu açıldı, kapandı, çöktü ya da oyuncu girdi gibi olaylar seçtiğin Discord kanalına gider. Bot ya da hesap gerekmez: kanalın webhook adresini buraya yapıştırman yeterli.')}>
      <${Toggle} label=${t('Discord bildirimlerini aç')} checked=${on} onChange=${setOn} />
      <label class="field" for="dc-url">${t('Webhook adresi')}</label><div class="row"><input id="dc-url" class="grow mono" type=${shown ? 'text' : 'password'} autocomplete="off" spellcheck=${false} value=${url} onInput=${(e) => { setUrl(e.target.value); setTest(null); }}
          placeholder=${d.has_url ? t('Kayıtlı (değiştirmek için yeni adresi yapıştır)') : 'https://discord.com/api/webhooks/…'} /><${Button} onClick=${() => setShown(!shown)}>${shown ? t('Gizle') : t('Göster')}</${Button}></div>
      <p class=${tint(state[0])}>${state[1]}</p>
      <p class="muted">${t("Nasıl alınır: Discord'da kanalın ayarları → Entegrasyonlar → Webhook'lar → Yeni Webhook → Webhook URL'sini Kopyala. Adresi bilen herkes o kanala yazabilir; kimseyle paylaşma. Spypaper adresi bu bilgisayarda şifreli saklar.")}</p>
      <div class="row wrap"><${Button} kind="flat" icon="external-link" onClick=${() => openLink(HELP)}>${t('Discord yardım sayfası')}</${Button}><span class="grow"></span>
        <${Button} disabled=${test?.[0] === '' || (typed ? !good : !d.has_url)} onClick=${send}>${t('Test Mesajı Gönder')}</${Button}><${Button} kind="primary" type="submit" disabled=${!!typed && !good}>${t('Kaydet')}</${Button}></div>
      ${text && html`<p class=${tint(kind)} role="status">${text}</p>`}</${Card}>
    <${Card} title=${t('Bildirilecek Olaylar')} sub=${t('Her olay ayrı bir mesaj olarak gönderilir.')}><div class="checks boxes">${d.events.filter(([k]) => k !== 'report').map(([k, name]) => html`<label key=${k}><input type="checkbox" checked=${events[k]} onChange=${(e) => setEvents({ ...events, [k]: e.target.checked })} /> ${t(name)}</label>`)}</div>
      <p class="muted">${t("Oyuncu olayları ve sohbet sunucunun konsolundan okunur; yalnızca Spypaper'ın başlattığı sunucularda çalışır. Sohbet mesajları Discord'a gönderilir, oyuncularını bilgilendir. Mesajlarda @everyone ve etiketler çalışmaz.")}</p></${Card}></form>`;
}

export function DiscordPage({ s }) {
  const [live] = usePoll('server.discord', { server: s.id }, 3000);
  const [d, setD] = useState(null);
  useEffect(() => { if (live) setD(live); }, [live]);
  return d ? html`<${Form} ...${{ s, d, setD }} />` : html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;
}
