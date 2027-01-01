// Velocity Ağı: proxy ayarları, bağlı sunucular ve ağın durumu.
import { html, useEffect, useState } from '../vendor/preact.js';
import { call } from '../api.js';
import { t } from '../i18n.js';
import { S, server, useEvent, usePoll } from '../state.js';
import { Button, Card, Empty, IconButton, Select, StateBadge, Toggle } from '../widgets.js';
import { ask, error, info, prompt } from '../dialogs.js';
import { startServer, unlocked } from '../actions.js';

const FORWARD = [['modern', 'Modern (önerilen, Paper 1.13+)'], ['legacy', 'Eski (BungeeCord uyumlu)'], ['bungeeguard', null], ['none', 'Kapalı']];
const title = () => t('Velocity Ağı');

function Network({ s, network }) {
  const rows = [[t('Proxy'), s.id], ...network];
  const ids = rows.map(([, id]) => id).filter(Boolean);
  const [players] = usePoll('server.velocity_players', { server: s.id, ids }, 3000);
  const start = (x) => unlocked(x, () => startServer(x)).catch((e) => error(t('{name}: {e}', { name: x.name, e: e.message })));
  const stop = (x) => unlocked(x, () => call('server.stop', { server: x.id })).catch(error);
  const all = ids.map(server).filter(Boolean);
  const startAll = async () => {
    // önce arka sunucular, en son proxy
    for (const x of [...all.slice(1), all[0]]) if (x.state === 'stopped') await start(x);
  };
  const stopAll = async () => {
    for (const x of all) if (x.state !== 'stopped') await stop(x);
  };
  return html`<${Card} title=${t('Ağ Durumu')} sub=${t("Proxy ve bağlı Spypaper sunucuları: hangisi açık, kimler nerede. Tümünü Başlat önce arka sunucuları, sonra proxy'yi açar; Tümünü Durdur önce proxy'yi kapatır.")}>
    <div class="table-box"><table class="table backends"><thead><tr><th>${t('Sunucu')}</th><th>${t('Spypaper profili')}</th><th>${t('Durum')}</th><th>${t('Oyuncular')}</th><th></th></tr></thead><tbody>
      ${rows.map(([name, id], i) => {
        const x = id && server(id);
        return html`<tr key=${i}><td>${name}</td><td>${x ? x.name : html`<span class="muted">${t('(Spypaper dışında)')}</span>`}</td><td class="nowrap">${x ? html`<${StateBadge} state=${x.state} quiet />` : '?'}</td>
          <td>${players?.[id]?.join(', ')}</td><td class="act">${x && html`<${IconButton} icon=${x.state === 'stopped' ? 'play' : 'square'} label=${x.state === 'stopped' ? t('Başlat') : t('Durdur')} disabled=${x.state === 'stopping'} onClick=${() => (x.state === 'stopped' ? start(x) : stop(x))} />`}</td></tr>`;
      })}</tbody></table></div>
    <div class="row wrap"><${Button} kind="primary" disabled=${all.every((x) => x.state !== 'stopped')} onClick=${startAll}>${t('Tümünü Başlat')}</${Button}>
      <${Button} kind="warn" disabled=${all.every((x) => x.state === 'stopped')} onClick=${stopAll}>${t('Tümünü Durdur')}</${Button}></div></${Card}>`;
}

function Form({ s, d, load }) {
  const [c, setC] = useState(d.config);
  const [note, setNote] = useState(d.applied ? t("Oluştururken seçtiğin port ve MOTD velocity.toml'a yazıldı. Proxy'yi yeniden başlat.") : '');
  const put = (key) => (v) => setC((o) => ({ ...o, [key]: v?.target ? v.target.value : v }));
  const list = (fn) => setC((o) => ({ ...o, servers: fn(o.servers) }));
  const edit = (i, part) => list((all) => all.map((x, j) => (j === i ? { ...x, ...part } : x)));
  const move = (i, by) => list((all) => {
    const next = [...all];
    next.splice(i + by, 0, next.splice(i, 1)[0]);
    return next;
  });
  const add = (name, address) => list((all) => [...all, { name, address, entry: true }]);
  const manual = async () => {
    const name = (await prompt(t('Adres Ekle'), t('Sunucu adı (ör. lobi):')))?.trim();
    if (!name) return;
    const address = (await prompt(t('Adres Ekle'), t('Adres (ör. 127.0.0.1:25566):'), { value: '127.0.0.1:25566' }))?.trim();
    if (address) add(name, address);
  };
  const linked = new Set(d.network.map(([, id]) => id));
  const free = S.servers.filter((x) => x.id !== s.id && !linked.has(x.id) && !x.proxy && !x.bedrock);
  const [pick, setPick] = useState('');
  const link = async () => {
    const x = server(pick) ?? free[0];
    const text = t("{name} proxy'ye bağlansın mı?\n\nSunucunun paper-global.yml dosyasında Velocity desteği açılır, gizli anahtar yazılır ve server.properties'te online-mode=false yapılır (hesap doğrulamasını proxy üstlenir). Değişiklikler sunucu yeniden başlayınca geçerli olur.", { name: x.name });
    if (!(await ask(t('Spypaper Sunucusu Ekle'), text))) return;
    try {
      const r = await unlocked(x, () => call('server.velocity_link', { server: s.id, target: x.id, taken: c.servers.map((y) => y.name) }));
      if (!r) return;
      add(r.name, r.address);
      put('forwarding')('modern');
      setNote(t("{name} bağlandı. Kaydet'e basmayı unutma.", { name: x.name }));
    } catch (e) {
      error(e);
    }
  };
  const save = async (e) => {
    e.preventDefault();
    const servers = c.servers.map((x) => ({ ...x, name: x.name.trim(), address: x.address.trim() })).filter((x) => x.name && x.address);
    try {
      await call('server.velocity_save', { server: s.id, config: { ...c, servers, bind: c.bind.trim() || '0.0.0.0:25577' } });
      await load();
      info(title(), t("Kaydedildi. Proxy'yi yeniden başlatınca geçerli olur."));
    } catch (x) {
      error(t('Kaydedilemedi: {e}', { e: x.message }));
    }
  };
  return html`<form class="stack" onSubmit=${save}><${Card} title=${t('Proxy Ayarları')} sub=${t('velocity.toml içindeki temel ayarlar. Değişiklikler proxy yeniden başlayınca geçerli olur.')}><div class="form">
      <label for="ve-bind">${t('Adres:port')}</label><input id="ve-bind" class="mono" value=${c.bind} spellcheck=${false} placeholder="0.0.0.0:25577" onInput=${put('bind')} />
      <label for="ve-motd">MOTD</label><input id="ve-motd" value=${c.motd} onInput=${put('motd')} />
      <label for="ve-fwd">${t('Oyuncu bilgisi aktarımı')}</label><${Select} id="ve-fwd" value=${c.forwarding} options=${FORWARD.map(([k, n]) => [k, n ? t(n) : 'BungeeGuard'])} onChange=${put('forwarding')} /></div>
      <${Toggle} label=${t('Yalnızca Minecraft hesabı olanlar girebilsin (online-mode)')} checked=${c.online_mode} onChange=${put('online_mode')} /></${Card}>
    <${Card} title=${t('Bağlı Sunucular')} sub=${t('Oyuncular ilk sıradaki sunucuya bağlanır; o kapalıysa sıradakine geçer. Arka uç sunucuların portu dışarı açılmamalı, yalnızca proxy portu açılmalı.')}>
      <div class="table-box"><table class="table backends"><thead><tr><th>${t('Ad')}</th><th>${t('Adres')}</th><th>${t('Giriş sırası')}</th><th></th></tr></thead><tbody>
        ${c.servers.map((x, i) => html`<tr key=${i}><td><input aria-label=${t('Ad')} value=${x.name} spellcheck=${false} onInput=${(e) => edit(i, { name: e.target.value })} /></td>
          <td><input class="mono" aria-label=${t('Adres')} value=${x.address} spellcheck=${false} onInput=${(e) => edit(i, { address: e.target.value })} /></td>
          <td><input type="checkbox" aria-label=${t('Giriş sırası')} checked=${x.entry} onChange=${(e) => edit(i, { entry: e.target.checked })} /></td>
          <td class="act nowrap"><${IconButton} icon="chevron-up" label=${t('Yukarı')} disabled=${!i} onClick=${() => move(i, -1)} /><${IconButton} icon="chevron-down" label=${t('Aşağı')} disabled=${i === c.servers.length - 1} onClick=${() => move(i, 1)} />
            <${IconButton} icon="x" label=${t('Kaldır')} onClick=${() => list((all) => all.filter((_, j) => j !== i))} /></td></tr>`)}</tbody></table></div>
      <div class="row wrap">${free.length ? html`<${Select} aria-label=${t('Ağa eklenecek sunucu:')} value=${pick || free[0].id} options=${free.map((x) => [x.id, x.name])} onChange=${setPick} /><${Button} onClick=${link}>${t('Spypaper Sunucusu Ekle')}</${Button}>`
        : html`<p class="muted">${t('Eklenecek başka sunucu yok. Önce bir Paper sunucusu oluştur.')}</p>`}
        <${Button} onClick=${manual}>${t('Adres Ekle…')}</${Button}><span class="grow"></span>
        <${Button} kind="primary" type="submit">${t('Kaydet')}</${Button}></div>
      ${note && html`<p class="tint accent" role="status">${note}</p>`}</${Card}></form>`;
}

export function VelocityPage({ s }) {
  const [d, setD] = useState(null);
  const load = () => call('server.velocity', { server: s.id }).then(setD, error);
  useEffect(() => { load(); }, [s.id]);
  // ilk açılışta velocity.toml kendiliğinden oluşur
  useEvent('state', (e) => e.s === s.id && d?.error && load(), [s.id, d]);
  if (!d) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;
  return html`<div class="stack">${d.error ? html`<${Card} title=${title()}><p>${d.error}</p></${Card}>` : html`<${Form} key=${JSON.stringify(d.config)} ...${{ s, d, load }} />`}
    <${Network} ...${{ s, network: d.network }} /></div>`;
}
