// Uyku Modu: ekran kilitlenir, sunucular çalışmaya devam eder.
import { html, useEffect, useState } from './vendor/preact.js';
import { call } from './api.js';
import { language, t } from './i18n.js';
import { prompt, warn } from './dialogs.js';

/** Uykuya geçer; ilk kullanımda PIN belirletir. Geçildiyse true. */
export async function sleep() {
  const title = t('Uyku Modu');
  let r = await call('sleep');
  if (r.need === 'pin') {
    const ask = (text) => prompt(title, text, { type: 'password', mode: 'numeric' });
    const pin = await ask(t('Uyku modundan çıkmak için bir PIN belirle (4-12 rakam).'));
    if (pin === null) return false;
    if (!/^\d{4,12}$/.test(pin)) return void (await warn(title, t('PIN 4-12 rakamdan oluşmalı.')));
    const again = await ask(t('PIN tekrar'));
    if (again === null) return false;
    if (again !== pin) return void (await warn(title, t("PIN'ler eşleşmiyor.")));
    r = await call('sleep', { pin });
  }
  return true;
}

export function SleepInfo() {
  const [now, setNow] = useState(new Date());
  const [rows, setRows] = useState([]);
  useEffect(() => {
    const load = () => call('asleep').then(setRows, () => {});
    load();
    const clock = setInterval(() => setNow(new Date()), 1000);
    const data = setInterval(load, 5000);
    return () => { clearInterval(clock); clearInterval(data); };
  }, []);
  return html`<div class="sleep-info"><time>${now.toLocaleTimeString(language(), { hour: '2-digit', minute: '2-digit' })}</time>
    <p class="muted">${now.toLocaleDateString(language(), { weekday: 'long', day: 'numeric', month: 'long' })}</p>
    <ul>${rows.map(([name, on, n, tps], i) => html`<li key=${i}><i class="dot ${on ? 'accent' : 'muted-c'}"></i><span class="grow">${name}</span>
      <span class="muted">${on ? t('{n} oyuncu', { n }) + (tps != null ? ` · TPS ${tps.toFixed(1)}` : '') : t('Kapalı')}</span></li>`)}</ul></div>`;
}
