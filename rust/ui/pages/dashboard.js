// Gösterge paneli.
import { html, useEffect, useState } from '../vendor/preact.js';
import { call, openLink, watch } from '../api.js';
import { duration, t } from '../i18n.js';
import { usePoll, useS } from '../state.js';
import { Button, Card, Progress, Tabs, Toggle } from '../widgets.js';
import { BarChart, LineChart } from '../charts.js';
import { error, info } from '../dialogs.js';
import { copy } from '../actions.js';
import { askEsplora } from '../esplora.js';

/** Panel Düzeni'nde gizlenebilen kartlar. */
export const CARDS = [
  ['online', 'Çevrimiçi'], ['joins', 'Bugün Giren'], ['deaths', 'Bugün Ölüm'], ['chat', 'Sohbet Mesajı'], ['lag', 'Gecikme Uyarısı'],
  ['uptime', 'Çalışma Süresi'], ['online_chart', 'Çevrimiçi Oyuncular'], ['feed', 'Son Olaylar'], ['hourly', 'Saatlik Etkinlik'],
  ['week', 'Son 7 Gün'], ['resources', 'Sunucu Kaynakları'], ['perf', 'Performans (TPS / MSPT)'], ['spark', 'Kasma Analizi (spark)'], ['top', 'En çok oynayanlar'],
];
const DAYS = ['Pzt', 'Sal', 'Çar', 'Per', 'Cum', 'Cmt', 'Paz'];
const two = (n) => String(Math.floor(n)).padStart(2, '0');
const clock = (ms, seconds) => new Date(ms).toTimeString().slice(0, seconds ? 8 : 5);

const Stat = ({ title, value, sub, color }) => html`<div class="card stat"><span class="muted">${title}</span>
  <b class=${color}>${value ?? '–'}</b><span class="muted">${sub}</span></div>`;

const VIEWS = {
  tps: { text: 'TPS', color: 'accent', min: 20, fmt: (v) => `${+v.toFixed(1)}` },
  mspt: { text: 'MSPT', color: 'info', min: 50, fmt: (v) => `${+v.toFixed(1)}ms` },
  ram: { text: 'RAM', color: 'warn', min: 1, fmt: (v) => `${+v.toFixed(2)}G` },
  cpu: { text: 'CPU', color: 'purple', min: 100, fmt: (v) => `%${+v.toFixed(0)}` },
  players: { text: 'Oyuncu', color: 'accent', min: 1, step: true, integer: true, fmt: (v) => `${+v.toFixed(1)}` },
};
const tpsColor = (v) => (v >= 19 ? 'accent' : v >= 15 ? 'warn' : 'danger');
const msptColor = (v) => (v < 40 ? 'accent' : v <= 50 ? 'warn' : 'danger');

function Performance({ s }) {
  const [key, setKey] = useState('tps');
  const [hours, setHours] = useState(1);
  const [d, reload] = usePoll('server.perf', { server: s.id, hours, key }, 5000, ['state', 'sync']);
  const v = VIEWS[key];
  const x = (m) => {
    const at = new Date((d.start ?? 0) + m * 60000);
    return (hours > 24 ? `${two(at.getDate())}.${two(at.getMonth() + 1)} ` : '') + clock(at);
  };
  const sum = d?.summary?.map((n) => n.toFixed(1));
  const toggle = (on) => call('server.perf_enabled', { server: s.id, on }).then(reload, error);
  return html`<${Card} class="perf" title=${t('Performans')} sub=${t('Dakikada bir · 8 gün')} tip=${t('20 TPS ve 50 ms altı MSPT sağlıklıdır. Geçmiş panel kapalıyken de kaydedilir.')}
    actions=${html`<div class="row wrap"><${Tabs} value=${hours} onChange=${setHours} items=${[[1, t('1 sa')], [24, t('24 sa')], [168, t('7 gün')]]} />
      <${Tabs} value=${key} onChange=${setKey} items=${Object.entries(VIEWS).map(([k, w]) => [k, t(w.text)])} /></div>`}>
    <${LineChart} label=${t('Performans')} points=${d?.points ?? []} range=${[0, hours * 60]} xLabel=${x} yLabel=${v.fmt} color=${v.color} min=${v.min} step=${v.step} integer=${v.integer} />
    <div class="row wrap"><p class="grow" title=${sum && t('Seçili aralıkta en düşük / ortalama / en yüksek: {a} / {b} / {c}', { a: sum[0], b: sum[1], c: sum[2] })}>
      ${d?.status ? html`<span class="muted">${t(d.status)}</span>` : d && html`${d.tps != null && html`<b class=${tpsColor(d.tps)}>TPS ${d.tps.toFixed(1)}</b>`}${d.tps != null && d.mspt != null && '  ·  '}${d.mspt != null && html`<b class=${msptColor(d.mspt)}>MSPT ${d.mspt.toFixed(1)} ms</b>`}`}</p>
      <${Toggle} label=${t('TPS ölçümü')} checked=${d?.enabled} disabled=${!d} onChange=${toggle}
        title=${t("Spypaper sunucuya 15 saniyede bir tps/mspt (ya da tick query) komutunu gönderir; yanıtlar konsolda gösterilmez ama sunucunun latest.log dosyasına yazılır.")} /></div></${Card}>`;
}

function Spark({ s }) {
  const [d, reload] = usePoll('server.spark', { server: s.id }, 3000, ['state', 'sync']);
  const [job, setJob] = useState(null);
  const title = t('Kasma Analizi (spark)');
  const r = d?.report ?? {};
  const up = s.state === 'running';
  const text = !d ? '' : !d.supported ? t('spark bu sunucu yazılımında yok (Paper, Purpur, Folia, Fabric, NeoForge ya da Forge gerekir).')
    : r.busy ? t('Ölçülüyor… ({n} sn). Bu sırada sunucuyu normal kullanmaya devam et.', { n: d.seconds })
      : !d.installed ? t('spark kurulu değil. Kurduktan sonra sunucuyu yeniden başlat.')
        : r.url ? t('Rapor hazır: {url}', { url: r.url })
          : r.failed ? t("spark raporu gelmedi. Konsolda spark'ın ne dediğine bak; spark yeni kurulduysa sunucuyu yeniden başlatmak gerekir.")
            : up ? t('Hazır. Kasma olduğu bir anda ölçmek en iyi sonucu verir.') : t('Ölçüm için sunucu açık olmalı.');
  const install = async () => {
    setJob({});
    try {
      const file = await watch(await call('server.spark_install', { server: s.id }), setJob);
      info(title, t('{file} kuruldu. Sunucuyu yeniden başlatınca kullanılabilir.', { file }));
      reload();
    } catch (e) {
      error(e);
    }
    setJob(null);
  };
  const explain = () => askEsplora(s, t("Sunucum kasıyor mu, kasıyorsa neden? Aşağıda spark'ın 'spark health' çıktısı var. Sade bir dille açıkla: TPS/MSPT sağlıklı mı, CPU ve bellek nasıl, en olası neden ne, ilk olarak neyi denemeliyim? Ayrıntılı döküm için şu rapora bakacağım: {url}", { url: r.url || '-' })
    + `\n\n\`\`\`\n${r.health.join('\n').slice(-3500)}\n\`\`\``, t('Kasma analizi'));
  return html`<${Card} title=${title} sub=${t("Sunucu neden kasıyor? spark 60 saniye ölçer; hangi mod, eklenti, varlık ya da chunk'ın zaman yediğini gösteren bir rapor bağlantısı verir.")}>
    <p class=${r.failed ? 'warn' : 'muted'} role="status">${text}</p>${job && html`<${Progress} ...${job} />`}
    ${d?.supported && html`<div class="row wrap">${d.installed ? html`<${Button} kind="primary" disabled=${!up || r.busy} onClick=${() => call('server.spark_run', { server: s.id }).then(reload, error)}>${t('Kasmayı Ölç (60 sn)')}</${Button}>`
      : html`<${Button} kind="primary" disabled=${!!job} onClick=${install}>${t("spark'ı Kur")}</${Button}>`}
      ${r.url && html`<${Button} onClick=${() => openLink(r.url)}>${t('Raporu Aç')}</${Button}><${Button} onClick=${() => copy(r.url)}>${t('Bağlantıyı Kopyala')}</${Button}>`}
      ${r.health?.length > 0 && html`<${Button} icon="sparkles" onClick=${explain}>${t("Esplora'ya Yorumlat")}</${Button}>`}</div>`}
    ${r.health?.length > 0 && html`<details><summary>spark health</summary><pre class="mono">${r.health.join('\n')}</pre></details>`}
    <p class="muted">${t("Not: spark raporu spark.lucko.me'ye yüklenir; bağlantıyı bilen görebilir. Raporda oyuncu verisi değil, yalnızca performans verisi bulunur.")}</p></${Card}>`;
}

export function DashboardPage({ s }) {
  const { settings } = useS();
  const off = new Set(settings.dashboard_hidden ?? []);
  const has = (k) => !off.has(k);
  const [d] = usePoll('server.dashboard', { server: s.id }, 30000, ['log', 'state', 'sync']);
  const [week] = usePoll('server.week', { server: s.id }, 300000, ['sync']);
  const [use] = usePoll('server.usage', { server: s.id }, 2000);
  const hour = new Date().getHours();
  const points = use?.points ?? [];
  const from = points[0]?.[0] ?? 0;
  const until = Math.max(from + 60000, points.at(-1)?.[0] ?? 0);
  return html`<div class="dash">
    <div class="stats">
      ${has('online') && html`<${Stat} title=${t('Çevrimiçi')} color="accent" value=${d?.online} sub=${d && t('Bugün en yüksek: {n}', { n: d.peak })} />`}
      ${has('joins') && html`<${Stat} title=${t('Bugün Giren')} value=${d?.players} sub=${d && t('{n} giriş', { n: d.joins })} />`}
      ${has('deaths') && html`<${Stat} title=${t('Bugün Ölüm')} color="danger" value=${d?.deaths} />`}
      ${has('chat') && html`<${Stat} title=${t('Sohbet Mesajı')} value=${d?.chat} sub=${d && t('{n} komut', { n: d.commands })} />`}
      ${has('lag') && html`<${Stat} title=${t('Gecikme Uyarısı')} color="warn" value=${d?.lags} sub=${d && (d.last_lag ? t('son: {time}', { time: d.last_lag }) : t('sorun yok'))} />`}
      ${has('uptime') && html`<${Stat} title=${t('Çalışma Süresi')} value=${d && (d.up_since ? duration(d.up_seconds) : t('Kapalı'))} sub=${d?.up_since && t('başlangıç {time}', { time: d.up_since })} />`}
    </div>
    <div class="grid two">
      ${has('online_chart') && html`<${Card} title=${t('Çevrimiçi Oyuncular')} sub=${t("Bugün · log'daki giriş/çıkışlardan")}>
        <${LineChart} label=${t('Çevrimiçi Oyuncular')} step integer points=${d?.timeline ?? []} range=${[0, Math.max(1, d?.timeline.at(-1)[0] ?? 1)]}
          xLabel=${(h) => `${two(h)}:${two((h % 1) * 60)}`} yLabel=${(v) => `${v}`} /></${Card}>`}
      ${has('feed') && html`<${Card} class="feed" title=${t('Son Olaylar')}><ul>${d?.feed.map(([time, kind, label, text], i) => html`<li key=${i} class="e-${kind}">
        <time>${time}</time><span>${t(label)}</span><span class="grow">${text}</span></li>`)}</ul>${d && !d.feed.length && html`<p class="muted">${t('Veri yok')}</p>`}</${Card}>`}
    </div>
    <div class="grid three">
      ${has('hourly') && html`<${Card} title=${t('Saatlik Etkinlik')} sub=${t('Giriş, sohbet, ölüm, başarım, komut')}>
        <${BarChart} label=${t('Saatlik Etkinlik')} mark=${hour} every=${3} bars=${(d?.hourly ?? []).map((n, h) => ({ label: two(h), value: n, tip: `${two(h)}:00 – ${two(h)}:59 · ${t('{n} olay', { n })}` }))} /></${Card}>`}
      ${has('week') && html`<${Card} title=${t('Son 7 Gün')} sub=${t('Tekil oyuncu sayısı')}>
        <${BarChart} label=${t('Son 7 Gün')} color="purple" mark=${6} bars=${(week ?? []).map((w) => ({ label: t(DAYS[w.weekday]), value: w.players, tip: `${w.date} · ${t('{u} oyuncu · {j} giriş · {dd} ölüm', { u: w.players, j: w.joins, dd: w.deaths })}` }))} /></${Card}>`}
      ${has('resources') && html`<${Card} title=${t('Sunucu Kaynakları')} sub=${t('Son 10 dakika · RAM')}>
        <${LineChart} label=${t('Sunucu Kaynakları')} color="warn" min=${1} points=${points} range=${[from, until]} xLabel=${(ms) => clock(ms, until - from < 300000)} yLabel=${(v) => `${+v.toFixed(2)}G`} />
        <p class="muted">${use?.ram != null ? `RAM ${use.ram.toFixed(2)} GB  ·  CPU %${use.cpu.toFixed(0)}` : t('Sunucu kapalı.')}</p></${Card}>`}
    </div>
    ${has('perf') && !s.bedrock && !s.proxy && html`<${Performance} s=${s} />`}
    ${has('spark') && !s.bedrock && !s.proxy && html`<${Spark} s=${s} />`}
    ${has('top') && d?.top.length > 0 && html`<p class="muted">${t('En çok oynayanlar (bugün):')} ${d.top.map(([name, sec], i) => html`${i > 0 && '   ·   '}<b class="text">${name}</b> ${duration(sec)}`)}</p>`}
  </div>`;
}
