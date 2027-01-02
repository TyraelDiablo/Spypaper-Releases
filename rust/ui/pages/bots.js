// Botlar: AFK çiftliklerde duran sahte oyuncular.
import { html, useEffect, useState } from '../vendor/preact.js';
import { call, openLink, watch } from '../api.js';
import { t } from '../i18n.js';
import { useEvent, usePoll } from '../state.js';
import { Button, Card, Empty, Icon, Progress, Select, Toggle } from '../widgets.js';
import { ask, error, info } from '../dialogs.js';
import { command } from '../actions.js';
import { mapAddress } from './map.js';
import { aiSettings } from '../ai.js';

const DIMS = { 'minecraft:overworld': 'Overworld', 'minecraft:the_nether': 'Nether', 'minecraft:the_end': 'End' };
const ACTIONS = [['none', "Sadece dursun (chunk'ları yüklü tutar)"], ['attack', 'Vursun (mob farmı)'], ['use', 'Sağ tıklasın (balık, ekin, sandık…)'], ['sneak', 'Eğilsin']];
const EMPTY = { name: '', dim: 'minecraft:overworld', x: 0, y: 64, z: 0, yaw: 0, pitch: 0, action: 'none', interval: 0, auto: true };
const title = () => t('Botlar');
const word = (a) => t(ACTIONS.find(([k]) => k === a)?.[1] ?? '').split(' (')[0];
const act = (s, name, what, text) => command(s, 'server.bot_act', { name, do: what, text });

function Form({ s, d, f, setF, load }) {
  const [who, setWho] = useState('');
  const [busy, setBusy] = useState(false);
  const put = (key) => (v) => setF((o) => ({ ...o, [key]: v?.target ? v.target.value : v }));
  const num = (key, min, max, label) => html`<label class="field">${label}<input type="number" step="any" required min=${min} max=${max} value=${f[key]} onInput=${put(key)} /></label>`;
  const take = async () => {
    setBusy(true);
    try {
      const p = await call('server.bot_at', { server: s.id, name: who || d.players[0] });
      setF((o) => ({ ...o, ...p }));
    } catch (e) {
      error(e);
    }
    setBusy(false);
  };
  const save = async (spawn, sure) => {
    const bot = { ...f, name: f.name.trim(), interval: Math.max(0, Math.trunc(f.interval) || 0) };
    for (const k of ['x', 'y', 'z', 'yaw', 'pitch']) bot[k] = Number(f[k]) || 0;
    setBusy(true);
    try {
      const r = await call('server.bot_save', { server: s.id, bot, sure });
      if (r.ask) {
        const text = t('"{name}" adında bir Minecraft hesabı var. O kişi sunucuya girerse aynı adla iki oyuncu olur ve panel onu bot sanar (hile koruması ve bakım modu ona dokunmaz). Yine de bu adı kullanmak istiyor musun? Öneri: Bot_{name}', { name: bot.name });
        if (await ask(title(), text)) await save(spawn, true);
      } else {
        load();
        if (spawn && s.state !== 'running') info(title(), t('Bot listeye kaydedildi; sunucu açılınca gelir.'));
        else if (spawn && (await act(s, bot.name, 'spawn'))) info(title(), t('{name} sunucuya getirildi.', { name: bot.name }));
      }
    } catch (e) {
      error(e);
    }
    setBusy(false);
  };
  return html`<${Card} title=${t('Bot Ekle / Düzenle')}><form class="stack" onSubmit=${(e) => { e.preventDefault(); save(true); }}>
    <div class="row wrap"><input aria-label=${t('Ad')} required minlength="3" maxlength="16" pattern="[A-Za-z0-9_]+" spellcheck=${false} placeholder=${t('Bot adı, ör. Bot_Farm')} value=${f.name} onInput=${put('name')} />
      <${Toggle} label=${t('Sunucu açılınca otomatik gelsin')} checked=${f.auto} onChange=${put('auto')} /></div>
    ${d.players.length > 0 && html`<div class="row wrap"><${Select} aria-label=${t('Oyuncu adı')} value=${who || d.players[0]} options=${d.players.map((n) => [n, n])} onChange=${setWho} /><${Button} disabled=${busy} onClick=${take}>${t('Bu oyuncunun yerini al')}</${Button}></div>`}
    <div class="fields"><label class="field">${t('Dünya')}<${Select} value=${f.dim} options=${[...new Set([...Object.keys(DIMS), f.dim])].map((k) => [k, DIMS[k] ? t(DIMS[k]) : k])} onChange=${put('dim')} /></label>
      ${num('x', -3e7, 3e7, 'X')}${num('y', -2048, 4096, 'Y')}${num('z', -3e7, 3e7, 'Z')}${num('yaw', -180, 180, 'Yaw')}${num('pitch', -90, 90, 'Pitch')}</div>
    <div class="fields"><label class="field">${t('İş')}<${Select} value=${f.action} options=${ACTIONS.map(([k, n]) => [k, t(n)])} onChange=${put('action')} /></label>
      <label class="field" title=${t('0: sürekli. 20 tick = 1 saniye. Mob farmında kılıç için 12–20 tick iyi çalışır.')}>${t('Aralık')} (${t('tick')})<input type="number" min="0" max="72000" value=${f.interval} onInput=${put('interval')} /></label></div>
    <p class="muted">${t('0: sürekli. 20 tick = 1 saniye. Mob farmında kılıç için 12–20 tick iyi çalışır.')}</p>
    <p class="muted">${t("İpucu: kendin farmın vuracağı noktada dur, bakışını hedefe çevir, sonra 'Bu oyuncunun yerini al'a bas. Konum, oyuncu verisi kaydedilince güncellenir (Spypaper önce kaydettirir).")}</p>
    <div class="row wrap end"><${Button} disabled=${busy || f.name.trim().length < 3} onClick=${() => save(false)}>${t('Listeye Kaydet')}</${Button}><${Button} kind="primary" type="submit" disabled=${busy || !d.installed}>${t('Kaydet ve Getir')}</${Button}></div></form></${Card}>`;
}

function Hearts({ hp }) {
  return html`<span class="hearts" role="img" aria-label=${`${Math.round(hp)}/20`}>${[...Array(10)].map((_, i) => html`<${Icon} key=${i} name="heart" size=${12} color=${i < Math.round(hp / 2) ? '#e5484d' : 'var(--text-muted)'} />`)}</span>`;
}

function Watch({ s, b, load }) {
  const up = s.state === 'running';
  const [w] = usePoll('server.bot_watch', { server: s.id, name: b.name }, 3000, ['state']);
  const [mode, setMode] = useState('run');
  const [text, setText] = useState('');
  const st = w?.status;
  const list = (items) => items.map(([n, c]) => `${n} ×${c}`).join(', ');
  const go = async (e) => {
    e.preventDefault();
    if (await act(s, b.name, mode, text.trim())) setText('');
  };
  const show = async () => {
    const at = await mapAddress(s);
    if (at) openLink(`${at}/#${{ 'minecraft:the_nether': 'world_the_nether', 'minecraft:the_end': 'world_the_end' }[st.dim] ?? 'world'}:${st.pos.map(Math.round).join(':')}:60:0:0.6:0:0:perspective`);
    else error(t('Haritada göstermek için Canlı Harita (BlueMap) kurulu olmalı.'));
  };
  return html`<${Card} title=${t('Bot İzleme')} sub=${t('Listede seçili botun canlı durumu; sunucu açıkken birkaç saniyede bir yenilenir')}>
    <p><b>${b.name}</b> · ${!up ? t('Kapalı') : st ? `${t('Sunucuda')} · ${word(b.action)}` : t('Çevrimdışı')}</p>
    ${st && html`<p>${DIMS[st.dim] ? t(DIMS[st.dim]) : st.dim} · ${st.pos?.map(Math.round).join(' ')}</p><p><${Hearts} hp=${st.health} /> ${t('Can {hp}/20 · Açlık {food}/20 · Seviye {lvl}', { hp: Math.round(st.health), food: Math.round(st.food), lvl: Math.round(st.xp) })}</p>
      <p>${t('Elinde: {hand}', { hand: st.hand ? list([st.hand]) : t('boş') })}</p><p class="muted">${st.items.length ? t('Envanter: {list}', { list: list(st.items) }) : t('Envanter boş')}</p>`}
    ${w?.events.length > 0 && html`<h4>${t('Son olaylar:')}</h4><ul class="muted plain-list">${w.events.map(([time, what], i) => html`<li key=${i}>${time} · ${what}</li>`)}</ul>`}
    <div class="row wrap"><${Button} disabled=${!st?.pos} onClick=${show}>${t('Haritada Göster')}</${Button}><${Button} disabled=${!st} onClick=${() => act(s, b.name, 'home')}>${t('Yerine Döndür')}</${Button}>
      <${Button} kind="warn" disabled=${!st || b.action === 'none'} onClick=${async () => (await act(s, b.name, 'stop')) && load()}>${t('İşi Durdur')}</${Button}></div>
    <form class="row wrap" onSubmit=${go}><${Select} aria-label=${t('Komut')} value=${mode} options=${[['run', t('Komut')], ['chat', t('Sohbete yaz')]]} onChange=${setMode} />
      <input class="grow" value=${text} spellcheck=${false} aria-label=${t('Komut')} placeholder=${t('Bot olarak çalıştır, ör. give @s bread 16 · say merhaba · tp @s ~ ~10 ~')} onInput=${(e) => setText(e.target.value)} /><${Button} kind="primary" type="submit" disabled=${!st || !text.trim()}>${t('Çalıştır')}</${Button}></form>
    <p class="muted">${t('Komut botun konumunda ve botun kendisi olarak çalışır (@s = bot). Komut kullanma yetkisi gerekmez; sunucu konsolundan gönderilir.')}</p></${Card}>`;
}

/** Oyuncular sohbetten Esplora'ya soru sorar, botlarla konuşur. */
function Ingame({ s, bots }) {
  const [d, setD] = useState(null);
  const load = () => call('server.ingame', { server: s.id }).then(setD, error);
  useEffect(() => { load(); }, [s.id]);
  if (!d) return null;
  const save = (key) => (v) => call('server.ingame_save', { server: s.id, [key]: v }).then(setD, error);
  const number = (key, max) => html`<input type="number" min=${key === 'cooldown' ? 0 : 1} max=${max} value=${d[key]} onChange=${(e) => save(key)(Math.max(key === 'cooldown' ? 0 : 1, Math.min(max, Math.round(Number(e.target.value)) || 0)))} />`;
  return html`<${Card} title=${t('Oyun İçi Yapay Zeka')} sub=${t("Oyuncular sohbetten Esplora'ya soru sorar, botlarla konuşur")}>
    <p class="muted">${t("Esplora'nın yapay zeka ayarlarını (☰ → Yapay Zeka Ayarları) kullanır. Her soru bir API çağrısıdır ve ücretli olabilir; aşağıdaki sınırlar maliyeti tutar. Yapay zeka sunucuya komut gönderemez, botlar yalnızca gel, dur, vur, sağ tıkla ve eğil işlerini yapabilir.")}</p>
    <div class="row wrap"><${Toggle} label=${t('Asistan: oyuncular sohbete şunu yazarak soru sorar:')} checked=${d.enabled} onChange=${save('enabled')} /><input class="mono" size="12" maxlength="24" spellcheck=${false} aria-label=${t('Asistan: oyuncular sohbete şunu yazarak soru sorar:')} value=${d.trigger} onChange=${(e) => save('trigger')(e.target.value)} /><span class="muted">${t('<soru>')}</span></div>
    ${bots && html`<${Toggle} label=${t("Konuşan botlar: '@BotAdı mesaj' ya da 'BotAdı, mesaj' yazılınca bot cevap verir")} checked=${d.bots} onChange=${save('bots')} />
    <${Toggle} label=${t('Botlar sohbetle iş değiştirebilsin (gel, dur, vur, sağ tıkla, eğil)')} checked=${d.bot_actions} disabled=${!d.bots} onChange=${save('bot_actions')} />`}
    <div class="fields"><label class="field">${t('Oyuncu başına bekleme')} (${t('sn')})${number('cooldown', 3600)}</label><label class="field">${t('Oyuncu başına günlük')}${number('daily', 1000)}</label><label class="field">${t('Sunucu geneli dakikada en çok')}${number('per_minute', 120)}</label></div>
    ${!d.ready && (d.enabled || d.bots) && html`<div class="row wrap"><p class="warn">${t("API anahtarı ayarlanmamış. ☰ menüsünden Yapay Zeka Ayarları'nı aç.")}</p><${Button} kind="primary" onClick=${() => aiSettings().then(load)}>${t('Yapay Zeka Ayarları')}</${Button}></div>`}</${Card}>`;
}

export function BotsPage({ s }) {
  const [d, setD] = useState(null);
  const [f, setF] = useState(EMPTY);
  const [name, setName] = useState('');
  const [job, setJob] = useState(null);
  const load = () => call('server.bots', { server: s.id }).then(setD, error);
  useEffect(() => { load(); }, [s.id]);
  useEvent('log', (e) => e.s === s.id && load(), [s.id]);
  useEvent('state', (e) => e.s === s.id && load(), [s.id]);
  if (!d) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;
  if (!d.engine) return html`<div class="stack"><${Empty} icon="users" title=${title()}>${t('Bu sunucu türünde bot desteklenmiyor. Paper, Purpur ya da Fabric gerekir.')}</${Empty}><${Ingame} s=${s} /></div>`;
  const engine = d.engine === 'carpet' ? 'Carpet' : 'Origami';
  const install = async (any) => {
    setJob({});
    let file;
    try {
      file = await watch(await call('server.bot_install', { server: s.id, any }), setJob);
    } catch (e) {
      error(e);
    }
    setJob(null);
    load();
    if (file) info(title(), t('Kuruldu: {file}. Sunucuyu yeniden başlatınca botlar kullanılabilir.', { file }));
    else if (file === null && any) error(t('Modrinth\'te bulunamadı.'));
    else if (file === null && (await ask(title(), t('Bu Minecraft sürümünü resmi olarak destekleyen bir sürüm henüz yok. En yeni sürümü yine de denemek ister misin? Çalışmayabilir; çalışmazsa Eklentiler sayfasından kaldırabilirsin.')))) install(true);
  };
  const b = d.list.find((x) => x.name === name);
  const pick = (x) => {
    setName(x.name);
    setF(Object.fromEntries(Object.keys(EMPTY).map((k) => [k, x[k]])));
  };
  const up = s.state === 'running' && d.installed;
  const clash = d.list.filter((x) => x.clash).map((x) => x.name);
  const remove = async () => {
    if (!(await ask(t('Onay'), t("'{name}' silinsin mi?", { name: b.name }), { danger: true }))) return;
    call('server.bot_delete', { server: s.id, name: b.name }).then(setD, error);
  };
  return html`<div class="stack"><${Card} title=${title()} sub=${t('Oyuncuların yerine AFK farmlarda duran sahte oyuncular; gece nöbetine gerek kalmaz')}>
      <p class="muted">${t("Bot gerçek bir oyuncu gibi sunucuya girer, verdiğin yerde durur ve çevresindeki chunk'ları yüklü tutar; istersen sürekli ya da aralıklı vurur veya sağ tıklar. Hile koruması ve bakım modu botları atmaz, oyuncu sayılarında ve raporlarda ayrı tutulurlar.")}</p>
      <div class="row wrap"><p class="grow" title=${d.engine === 'carpet' ? '' : t('Spypaper bot motoru')}>${t('Bot altyapısı: {name} ({state})', { name: engine, state: d.installed ? t('kurulu') : t('kurulu değil') })}</p>${!d.installed && html`<${Button} kind="primary" disabled=${!!job || s.state !== 'stopped'} onClick=${() => install()}>${t('Kur')}</${Button}>`}</div>
      ${!d.installed && s.state !== 'stopped' && html`<p class="muted">${t('Kurmak, güncellemek ya da kaldırmak için önce sunucuyu durdur.')}</p>`}${job && html`<${Progress} ...${job} />`}</${Card}>
    <${Form} ...${{ s, d, f, setF, load }} />
    <${Card} title=${t('Bot Listesi')} sub=${t('Seçili botla işlem yap')}>
      ${clash.length > 0 && html`<p class="tint warn">${t('Dikkat: şu botların adı bu sunucudaki gerçek bir oyuncuyla aynı: {list}. Gerçek oyuncu bot sanılır (hile koruması ve bakım modu ona dokunmaz). Botu silip başka adla ekle.', { list: clash.join(', ') })}</p>`}
      ${d.list.length ? html`<div class="table-box"><table class="table pick"><thead><tr><th>${t('Ad')}</th><th>${t('Konum')}</th><th>${t('İş')}</th><th>${t('Otomatik')}</th><th>${t('Durum')}</th></tr></thead><tbody>
        ${d.list.map((x) => html`<tr key=${x.name} class=${x.name === name ? 'on' : ''} onClick=${() => pick(x)}><td><button type="button" class="plain-pick" aria-pressed=${x.name === name}>${x.name}</button></td><td>${DIMS[x.dim] ? t(DIMS[x.dim]) : x.dim} · ${[x.x, x.y, x.z].map(Math.round).join(' ')}</td>
          <td>${word(x.action)}${['attack', 'use'].includes(x.action) && ` · ${x.interval ? t('her {n} tick', { n: x.interval }) : t('sürekli')}`}</td><td>${x.auto && html`<${Icon} name="check" color="var(--accent)" />`}</td><td>${x.online ? html`<b class="accent">${t('Sunucuda')}</b>` : html`<span class="muted">${t('Yok')}</span>`}</td></tr>`)}</tbody></table></div>` : html`<p class="muted none">${t('(boş)')}</p>`}
      <div class="row wrap"><${Button} kind="primary" disabled=${!b || !up} onClick=${() => act(s, name, 'spawn')}>${t('Getir')}</${Button}><${Button} disabled=${!b?.online || !up} onClick=${() => act(s, name, 'act')}>${t('İşi Uygula')}</${Button}>
        <${Button} kind="warn" disabled=${!b?.online || !up} onClick=${() => act(s, name, 'remove')}>${t('Sunucudan Çıkar')}</${Button}><span class="grow"></span><${Button} kind="danger" disabled=${!b} onClick=${remove}>${t('Listeden Sil')}</${Button}></div></${Card}>
    ${b && html`<${Watch} key=${b.name} ...${{ s, b, load }} />`}
    <${Ingame} s=${s} bots /></div>`;
}
