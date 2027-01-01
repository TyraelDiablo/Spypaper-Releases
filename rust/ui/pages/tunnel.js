// Port Açmadan Bağlan: playit.gg tüneli. Program ve hesap bütün sunucular için ortaktır.
import { html, useEffect, useRef, useState } from '../vendor/preact.js';
import { call, openLink, watch } from '../api.js';
import { t } from '../i18n.js';
import { usePoll } from '../state.js';
import { Button, Card, Empty, IconButton, Progress, Toggle } from '../widgets.js';
import { ask, error, info } from '../dialogs.js';
import { copy } from '../actions.js';

const SITE = 'https://playit.gg/';

const Address = ({ text, value }) => html`<div class="row address"><p class="grow">${text}</p>${value && html`<${IconButton} icon="copy" label=${t('Kopyala')} onClick=${() => copy(value)} />`}</div>`;

export function TunnelPage({ s }) {
  const [live, reload] = usePoll('server.tunnel', { server: s.id }, 2000);
  const [job, setJob] = useState(null); // { what, id, got, total, log }
  const opened = useRef('');
  const log = useRef();
  const d = live;
  useEffect(() => { if (log.current) log.current.scrollTop = log.current.scrollHeight; }, [d?.log.at(-1)]);
  if (!d) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;
  if (!d.supported) return html`<${Empty} icon="info" title=${t('Port Açmadan Bağlan')}>${t('playit bu sistem için bir program yayımlamıyor.')}</${Empty}>`;
  const title = t('Port Açmadan Bağlan');
  const run = async (what, method) => {
    try {
      const id = await call(method, { server: s.id });
      setJob({ what, id });
      const r = await watch(id, (x) => {
        setJob({ what, id, ...x });
        if (x.log && x.log !== opened.current) openLink((opened.current = x.log));
      });
      reload();
      return [r];
    } catch (e) {
      error(t('Tünel: {e}', { e: e.message }));
      return null;
    } finally {
      setJob(null);
    }
  };
  const act = (method, args) => call(method, { server: s.id, ...args }).then(reload, error);
  const install = async () => {
    const r = await run('install', 'server.tunnel_install');
    if (r) info(title, t('playit {v} indirildi.', { v: r[0] }));
  };
  const prepare = () => run('prepare', 'server.tunnel_prepare');
  const claim = async () => (await run('claim', 'server.tunnel_claim')) && prepare();
  const unlink = async () => {
    if (await ask(t('Onay'), t('playit bağlantısı kesilsin mi? Tünel durur ve bu bilgisayardaki playit anahtarı silinir. Tünelleri playit.gg hesabından ayrıca silebilirsin.'), { danger: true })) act('server.tunnel_unlink');
  };
  const state = !d.installed ? t('1. adım: playit programını indir (yaklaşık 10 MB, yönetici izni istemez).')
    : !d.linked ? t("2. adım: playit hesabını bağla. Tarayıcıda playit.gg açılır; giriş yapıp (ya da ücretsiz hesap açıp) bağlantıyı onayla. playit'in kullanım şartlarını orada sen kabul edersin.")
      : !d.ready ? t('3. adım: tünelleri hazırla. Spypaper Java ve (Geyser kuruluysa) Bedrock için tünel oluşturur.')
        : d.running ? t('Tünel çalışıyor.') : t('Tünel hazır ama çalışmıyor. Başlat ya da sunucuyla birlikte başlasın.');
  const waiting = t("adres henüz atanmadı, biraz sonra Tünelleri Hazırla'ya tekrar bas");
  const busy = !!job;
  return html`<div class="stack"><${Card} title=${t('Arkadaşların port açmadan bağlansın')} sub=${t('Modemde port açamıyorsan (ör. CGNAT) ya da uğraşmak istemiyorsan, playit.gg ücretsiz bir tünelle sunucuna genel bir adres verir. Java ve (Geyser kuruluysa) Bedrock oyuncuları bu adresle girer.')}>
      <p role="status">${state}</p>
      ${job?.what === 'claim' && job.log ? html`<div class="stack claim"><p>${t('Tarayıcıda playit.gg açıldı. Giriş yapıp bağlantıyı onayla; Spypaper onayı kendisi algılar.\n\nAçılmadıysa bu adresi kendin aç:\n{url}', { url: '' }).trim()}</p>
          <div class="row wrap"><a class="mono" href=${job.log} onClick=${(e) => { e.preventDefault(); openLink(job.log); }}>${job.log}</a><span class="grow"></span>
            <${Button} onClick=${() => call('job_cancel', { id: job.id })}>${t('İptal')}</${Button}></div></div>`
        : busy && html`<${Progress} ...${job} />`}
      ${d.service && html`<p class="muted">${t('Tünelleri bilgisayarında kurulu playit hizmeti taşıyor; Spypaper onu başlatıp durdurmaz.')}</p>`}
      <div class="row wrap end">${d.linked && html`<${Button} kind="danger" disabled=${busy} onClick=${unlink}>${t('Bağlantıyı Kes')}</${Button}>`}
        ${d.installed && d.linked && !d.service && html`<${Button} disabled=${busy} onClick=${() => act('server.tunnel_run', { on: !d.running })}>${d.running ? t('Tüneli Durdur') : t('Tüneli Başlat')}</${Button}>`}
        ${!d.installed ? html`<${Button} kind="primary" disabled=${busy} onClick=${install}>${t("playit'i İndir")}</${Button}>`
          : !d.linked ? html`<${Button} kind="primary" disabled=${busy} onClick=${claim}>${t('Hesabı Bağla')}</${Button}>`
            : html`<${Button} kind="primary" disabled=${busy} onClick=${prepare}>${t('Tünelleri Hazırla')}</${Button}>`}</div>
      ${d.linked && !d.service && html`<${Toggle} label=${t('Sunucu başlarken tüneli de başlat')} checked=${d.auto} onChange=${(on) => act('server.tunnel_auto', { on })} />`}</${Card}>
    ${d.ready && html`<${Card} title=${t('Oyuncuların gireceği adres')}>
      ${d.has_java && html`<${Address} text=${t('Java: {a}', { a: d.java ?? waiting })} value=${d.java} />`}
      <${Address} text=${d.has_bedrock ? t('Bedrock: {a}', { a: d.bedrock ?? waiting }) : t('Bedrock: Geyser kurulu değil')} value=${d.bedrock} />
      <p class="muted">${t("Adres ücretsiz sürümde rastgele verilir. Büyük ya da kalıcı bir sunucu için sabit, akılda kalan bir adres istersen playit Premium ya da özel alan adı alıp playit.gg'de tünele bağlayabilirsin; Spypaper yeni adresi kendisi gösterir.")}</p>
      <div class="row end"><button type="button" class="btn playit" title=${SITE} onClick=${() => openLink(SITE)}>playit Premium</button></div></${Card}>`}
    <${Card} title=${t('Tünel kaydı')} sub=${t("playit'in çıktısı ve API yanıtları; bir sorun olursa buradan bakılır.")}>
      <pre class="tunnel-log mono" tabindex="0" ref=${log}>${d.log.join('\n') || ' '}</pre></${Card}></div>`;
}
