// Zamanlanmış Görevler: liste, hazır görevler ve düzenleme penceresi.
import { html, useEffect, useState } from '../vendor/preact.js';
import { call } from '../api.js';
import { t } from '../i18n.js';
import { usePoll } from '../state.js';
import { Button, Card, Empty, MenuButton, Select, Toggle } from '../widgets.js';
import { Frame, ask, error, info, open } from '../dialogs.js';
import { DAYS, Days } from '../days.js';

const HINTS = {
  restart: 'Sunucu kapalıysa görev atlanır. Yeniden başlatma, çökme bekçisini tetiklemez.',
  stop: 'Sunucu kapalıysa görev atlanır.',
  start: 'Sunucu zaten açıksa görev atlanır.',
  backup: 'Sunucu açıksa önce dünya kaydedilir (save-all). Yedek sayısı sınırı burada da geçerlidir.',
  command: 'Komutlar güvenli moddan geçer: engellenen komut gönderilmez. Sunucu kapalıysa görev atlanır.',
  announce: 'Mesaj oyunculara /say ile gider. Sunucu kapalıysa görev atlanır.',
  report: 'Son çalışmadan bu yana performans, oyuncular, sicil, yedek ve disk özetlenir; Esplora sayfasında görünür, Discord açıksa oraya da gönderilir. Sunucu kapalıyken de çalışır.',
};
const timed = (action) => action === 'restart' || action === 'stop';

/** "Her gün 04:00", "Hafta içi 04:00", "Her 30 dakikada"… */
function when(k) {
  if (k.mode === 'interval') {
    if (k.every % 60) return t('Her {n} dakikada', { n: k.every });
    return k.every === 60 ? t('Her saat') : t('Her {n} saatte', { n: k.every / 60 });
  }
  const days = k.days.join();
  if (!days) return t('Gün seçilmedi');
  const name = { '0,1,2,3,4,5,6': 'Her gün', '0,1,2,3,4': 'Hafta içi', '5,6': 'Hafta sonu' }[days];
  return `${name ? t(name) : k.days.map((i) => t(DAYS[i])).join(', ')} ${k.time}`;
}

function detail(k) {
  if (k.action === 'announce') return k.message;
  if (timed(k.action)) return k.countdown ? t('geri sayımlı') : '';
  if (k.action !== 'command') return '';
  const lines = k.command.split('\n').map((c) => c.trim()).filter(Boolean);
  return lines.length ? `/${lines[0]}${lines.length > 1 ? ` (+${lines.length - 1})` : ''}` : '';
}

function TaskDialog({ s, task, fresh, actions, done }) {
  const [k, setK] = useState(task);
  const hours = task.every % 60 === 0;
  const [every, setEvery] = useState({ n: hours ? task.every / 60 : task.every, unit: hours ? 60 : 1 });
  const [problem, setProblem] = useState('');
  const put = (key) => (v) => setK((o) => ({ ...o, [key]: v?.target ? v.target.value : v }));
  const weekly = k.mode === 'weekly';
  const save = async (e) => {
    e.preventDefault();
    setProblem('');
    const args = { server: s.id, task: { ...k, name: k.name.trim(), message: k.message.trim(), command: k.command.trim(), every: Math.trunc(every.n * every.unit) } };
    try {
      let r = await call('server.task_save', args);
      if (r.risky) {
        const text = t('Bu komutlar tehlikeli olarak işaretli ve onay sorulmadan çalışacak:') + '\n' + r.risky.slice(0, 5).join('\n') + '\n\n' + t('Kaydedilsin mi?');
        if (!(await ask(t('Onay'), text, { danger: true }))) return;
        r = await call('server.task_save', { ...args, confirmed: true });
      }
      done(r);
    } catch (x) {
      setProblem(x.message || t("Spypaper'a ulaşılamıyor."));
    }
  };
  return html`<${Frame} title=${fresh ? t('Yeni Görev') : t('Görevi Düzenle')} onClose=${() => done(null)} footer=${html`<${Button} onClick=${() => done(null)}>${t('İptal')}</${Button}>
      <${Button} kind="primary" type="submit" form="task-form">${t('Kaydet')}</${Button}>`}>
    <form id="task-form" class="form" onSubmit=${save}>
      <label for="tk-action">${t('İşlem')}</label><${Select} id="tk-action" value=${k.action} options=${actions.filter(([a]) => a !== 'report' || task.action === a).map(([a, n]) => [a, t(n)])} onChange=${put('action')} />
      <label for="tk-name">${t('Ad')}</label><input id="tk-name" maxlength="60" value=${k.name} onInput=${put('name')} placeholder=${t('İsteğe bağlı, ör. Gece yeniden başlatması')} />
      <label for="tk-mode">${t('Zamanlama')}</label><${Select} id="tk-mode" value=${k.mode} options=${[['weekly', t('Belirli günlerde ve saatte')], ['interval', t('Belli aralıklarla')]]} onChange=${put('mode')} />
      ${weekly ? html`<span>${t('Günler')}</span><${Days} value=${k.days} onChange=${put('days')} />
        <label for="tk-time">${t('Saat')}</label><div class="row fit"><input id="tk-time" type="time" required value=${k.time} onInput=${put('time')} /></div>`
      : html`<label for="tk-every">${t('Aralık')}</label><div class="row fit"><span>${t('Her')}</span><input id="tk-every" type="number" min="1" max="999" required value=${every.n} onInput=${(e) => setEvery({ ...every, n: e.target.value })} />
          <${Select} aria-label=${t('Aralık')} value=${every.unit} options=${[[1, t('dakika')], [60, t('saat')]]} onChange=${(unit) => setEvery({ ...every, unit })} /></div>`}
      ${timed(k.action) && html`<div class="note plain"><${Toggle} label=${t('Oyunculara geri sayım duyurusu yap (10 dk, 5 dk, 1 dk, 10 sn önce)')} checked=${k.countdown} onChange=${put('countdown')} /></div>`}
      ${k.action === 'announce' && html`<label for="tk-message">${t('Mesaj')}</label><input id="tk-message" maxlength="256" value=${k.message} onInput=${put('message')} placeholder=${t('Oyunculara gidecek mesaj')} />`}
      ${k.action === 'command' && html`<label for="tk-command">${t('Komutlar')}</label><textarea id="tk-command" class="mono" rows="5" spellcheck=${false} value=${k.command} onInput=${put('command')} placeholder=${t('Her satıra bir komut, ör.\nweather clear\ntime set day')}></textarea>`}
      <div class="note plain"><${Toggle} label=${t('Görev açık')} checked=${k.enabled} onChange=${put('enabled')} /></div>
      <p class="note">${t(HINTS[k.action])} ${t('Görevler yalnızca Spypaper açıkken çalışır.')}</p>
      ${problem && html`<p class="note plain danger" role="alert">${problem}</p>`}</form></${Frame}>`;
}

export function TasksPage({ s }) {
  const [live] = usePoll('server.tasks', { server: s.id }, 5000, ['state']);
  const [d, setD] = useState(null);
  const [pick, setPick] = useState('');
  useEffect(() => { if (live) setD(live); }, [live]);
  if (!d) return html`<${Empty} icon="clock" title=${t('Yükleniyor…')} />`;
  const it = d.tasks.find((x) => x.task.id === pick);
  const edit = async (task, fresh) => {
    const r = await open((done) => html`<${TaskDialog} ...${{ s, task, fresh, actions: d.actions, done }} />`);
    if (!r) return;
    setD(r);
    setPick(task.id);
  };
  const act = (method, more) => call(method, { server: s.id, ...more }).then(setD, error);
  const run = async () => {
    if (timed(it.task.action) && !(await ask(t('Onay'), t("'{name}' şimdi çalıştırılsın mı? Geri sayım yapılmaz.", { name: it.title })))) return;
    try {
      const r = await call('server.task_run', { server: s.id, id: pick });
      setD(r.list);
      info(t('Zamanlanmış Görevler'), t("'{name}': {status}", { name: it.title, status: r.status }));
    } catch (e) {
      error(e);
    }
  };
  const remove = async () => (await ask(t('Onay'), t("'{name}' görevi silinsin mi?", { name: it.title }), { danger: true })) && act('server.task_remove', { id: pick });
  const menu = [{ icon: 'plus', text: t('Boş görev'), onClick: () => edit(d.blank, true) }, null,
    ...d.presets.map(([name, task]) => ({ icon: 'clock', text: t(name), onClick: () => edit(task, true) }))];
  return html`<${Card} class="fill" title=${t('Zamanlanmış Görevler')} sub=${t('Belirli saatte yeniden başlatma, yedek, komut ve duyurular. Görevler yalnızca Spypaper açıkken çalışır; Spypaper kapalıyken kaçan görevler sonradan çalıştırılmaz.')}
      actions=${html`<${MenuButton} kind="primary" icon="plus" items=${menu}>${t('Görev Ekle')}</${MenuButton}>`}>
    ${d.tasks.length ? html`<div class="table-box grow"><table class="table pick tasks"><thead><tr>${['Etkin', 'Görev', 'Zaman', 'Sonraki çalışma', 'Son durum'].map((h) => html`<th key=${h}>${t(h)}</th>`)}</tr></thead><tbody>
      ${d.tasks.map(({ task: k, title, next, last }) => html`<tr key=${k.id} class="${k.enabled ? '' : 'dim'} ${k.id === pick ? 'on' : ''}" onClick=${() => setPick(k.id)} onDblClick=${() => edit(k)}>
        <td onClick=${(e) => e.stopPropagation()} onDblClick=${(e) => e.stopPropagation()}><input type="checkbox" aria-label=${`${t('Etkin')}: ${title}`} checked=${k.enabled} onChange=${(e) => act('server.task_toggle', { id: k.id, on: e.target.checked })} /></td>
        <td class="name"><label><input type="radio" name="task" checked=${k.id === pick} onChange=${() => setPick(k.id)} /> ${title}</label>${detail(k) && html`<small class="muted clip">${detail(k)}</small>`}</td>
        <td>${when(k)}</td><td>${next ?? '–'}</td><td class="wide">${last}</td></tr>`)}</tbody></table></div>`
      : html`<p class="muted none">${t("Henüz görev yok. Görev Ekle'ye bas ya da hazır şablonlardan birini seç.")}</p>`}
    <div class="row wrap"><${Button} disabled=${!it} onClick=${() => edit(it.task)}>${t('Düzenle')}</${Button}><${Button} icon="play" disabled=${!it} onClick=${run}>${t('Şimdi Çalıştır')}</${Button}>
      <span class="grow"></span><${Button} kind="danger" disabled=${!it} onClick=${remove}>${t('Sil')}</${Button}></div></${Card}>`;
}
