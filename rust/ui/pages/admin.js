// Whitelist & Ban: ceza verme, listeler ve sicil.
import { html, useState } from '../vendor/preact.js';
import { fold, t } from '../i18n.js';
import { usePoll } from '../state.js';
import { Button, Card, Select } from '../widgets.js';
import { ask, info, warn } from '../dialogs.js';
import { command } from '../actions.js';

const DURATIONS = [[0, 'Kalıcı'], [3600, '1 saat'], [6 * 3600, '6 saat'], [86400, '1 gün'], [3 * 86400, '3 gün'], [7 * 86400, '7 gün'], [30 * 86400, '30 gün']];
const KINDS = { warn: ['Uyarı', 'warn'], kick: ['Atma', 'warn'], ban: ['Ban', 'danger'], tempban: ['Süreli ban', 'danger'], pardon: ['Ban kaldırma', 'info'] };
const LISTS = [['whitelist', 'Whitelist'], ['banned', 'Banlılar'], ['ops', 'Operatörler']];

const when = (iso, options) => {
  const d = new Date(iso);
  return isNaN(d) ? '?' : d.toLocaleString(document.documentElement.lang, options ?? { dateStyle: 'short', timeStyle: 'short' });
};
function state(e) {
  if (e.kind === 'tempban') return e.active ? t('bitiş {t}', { t: when(e.until, { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' }) }) : t('sona erdi');
  return e.kind === 'pardon' && e.reason === 'auto' ? t('süresi doldu') : '';
}

export function AdminPage({ s }) {
  const [d, reload] = usePoll('server.admin', { server: s.id }, 4000, ['log', 'state', 'sync']);
  const [name, setName] = useState('');
  const [reason, setReason] = useState('');
  const [seconds, setSeconds] = useState(0);
  const up = s.state === 'running';
  const title = t('Oyuncu İşlemi');
  const soon = () => setTimeout(reload, 700); // sunucu listeyi dosyaya yazsın
  const named = () => name.trim() || (warn(title, t('Lütfen bir oyuncu adı girin.')), '');

  const punish = async (kind) => {
    const n = named();
    if (!n) return;
    if (kind === 'warn' && !reason.trim()) return warn(title, t('Uyarı için bir neden yaz.'));
    if (kind === 'ban') {
      const text = seconds ? t('{name} {d} süreyle banlansın mı? Süre dolunca ban kendiliğinden kalkar.', { name: n, d: t(DURATIONS.find(([v]) => v === seconds)[1]) })
        : t('{name} banlansın mı?', { name: n });
      if (!(await ask(title, text, { danger: true }))) return;
    }
    const r = await command(s, 'server.punish', { kind, name: n, reason: reason.trim(), seconds: kind === 'ban' ? seconds : 0 });
    if (!r) return;
    setReason('');
    reload();
    soon();
    if (kind === 'warn' && r.warnings >= 3) info(title, t('{name} şimdiye kadar {n} kez uyarıldı.', { name: n, n: r.warnings }));
  };
  const access = async (what) => {
    const n = named();
    if (!n || !(await command(s, 'server.access', { what, name: n }))) return;
    setName('');
    soon();
  };
  const q = fold(name.trim());
  const log = (d?.log ?? []).filter((e) => fold(e.player ?? '').includes(q));
  const button = (text, kind, run) => html`<${Button} kind=${kind} disabled=${!up} onClick=${run}>${t(text)}</${Button}>`;
  return html`<div class="stack tall">
    <${Card} title=${title} sub=${t("Komutlar sunucu açıkken gönderilir; uyarı, atma ve banlar nedeniyle Sicil'e yazılır")}>
      <div class="row wrap"><input value=${name} onInput=${(e) => setName(e.target.value)} placeholder=${t('Oyuncu adı')} aria-label=${t('Oyuncu adı')} spellcheck=${false} autocapitalize="off" />
        <input class="grow" value=${reason} maxlength="200" onInput=${(e) => setReason(e.target.value)} placeholder=${t('Neden (isteğe bağlı)')} aria-label=${t('Neden (isteğe bağlı)')} />
        <label class="row muted">${t('Ban süresi')} <${Select} value=${seconds} options=${DURATIONS.map(([v, n]) => [v, t(n)])} onChange=${setSeconds} /></label></div>
      <div class="row wrap">${button('Uyar', 'warn', () => punish('warn'))}${button('At (Kick)', 'warn', () => punish('kick'))}${button('Banla', 'danger', () => punish('ban'))}${button('Banı Kaldır', 'info', () => punish('pardon'))}
        <span class="grow"></span>${button("Whitelist'e Ekle", 'primary', () => access('whitelist add'))}${button("Whitelist'ten Çıkar", 'ghost', () => access('whitelist remove'))}${button('OP Ver', 'purple', () => access('op'))}${button('OP Al', 'ghost', () => access('deop'))}</div></${Card}>
    <div class="grid three">${LISTS.map(([key, text]) => html`<${Card} key=${key} title=${t(text)}><ul class="names">${d?.[key].map((n) => html`<li key=${n}><button type="button" onClick=${() => setName(n)}>${n}</button></li>`)}
      ${d && !d[key].length && html`<li class="muted">${t('(boş)')}</li>`}</ul></${Card}>`)}</div>
    <${Card} class="fill" title=${t('Sicil')} sub=${t('Uyarı, atma ve banlar nedenleriyle; oyuncu adı yazınca o oyuncuya süzülür')}>
      <div class="table-box grow"><table class="table"><thead><tr><th>${t('Zaman')}</th><th>${t('Oyuncu')}</th><th>${t('İşlem')}</th><th>${t('Neden')}</th><th>${t('Durum')}</th></tr></thead><tbody>
        ${log.map((e, i) => html`<tr key=${i} onClick=${() => setName(e.player)}><td class="muted nowrap">${when(e.at)}</td><td>${e.player}</td><td><b class=${KINDS[e.kind]?.[1]}>${t(KINDS[e.kind]?.[0] ?? e.kind)}</b></td>
          <td class="wide">${e.reason === 'auto' ? '' : e.reason}</td><td class="nowrap">${state(e)}</td></tr>`)}</tbody></table></div></${Card}>
  </div>`;
}
