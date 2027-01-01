// Başlangıç: ayarlar ve dil yüklenir, sonra ana ekran ya da sunucu paneli çizilir.
import { html, render, useEffect, useLayoutEffect, useRef, useState } from './vendor/preact.js';
import { call, desktop, listen, login, native, on } from './api.js';
import { greeting, setStrings, t } from './i18n.js';
import { S, go, loadLanguage, loadServers, readRoute, server, update, useS } from './state.js';
import { applyTheme } from './theme.js';
import { Button } from './widgets.js';
import { Dialogs, dialogOpen, error, info, warn } from './dialogs.js';
import { confirmQuit, openServer } from './actions.js';
import { Home } from './home.js';
import { ServerPanel } from './server.js';
import { Drawer } from './drawer.js';
import { SleepInfo } from './sleep.js';

/** Açılışta kısa karşılama; tıklama ya da bir tuş atlatır. */
function Intro({ done }) {
  const [out, setOut] = useState(false);
  useEffect(() => {
    const end = setTimeout(() => setOut(true), 2500);
    const skip = () => setOut(true);
    addEventListener('keydown', skip);
    return () => {
      clearTimeout(end);
      removeEventListener('keydown', skip);
    };
  }, []);
  useEffect(() => {
    if (!out) return;
    const gone = setTimeout(done, 400);
    return () => clearTimeout(gone);
  }, [out]);
  return html`<div class="intro ${out ? 'out' : ''}" onPointerDown=${() => setOut(true)}><img src="logo.svg" width="88" height="88" alt="" />
    <h1>Spypaper</h1><i></i><p>${greeting()}</p></div>`;
}

/** Spypaper kapanırken; sunucular bu sırada durdurulur. */
const Outro = () => html`<div class="intro outro"><p><span>Have fun with your </span><b>Minecraft server</b></p><small class="muted">${t('Sunucular kapatılıyor…')}</small></div>`;

/** Panel doğrulaması. */
function Lock({ lock }) {
  const [forgot, setForgot] = useState(!lock.password && !!lock.question);
  const [f, setF] = useState({ password: '', answer: '', code: '', pin: '' });
  const [msg, setMsg] = useState('');
  const box = useRef();
  useEffect(() => box.current.querySelector('input')?.focus(), [forgot]);
  const put = (k) => (e) => setF({ ...f, [k]: e.target.value });
  const submit = async (e) => {
    e.preventDefault();
    try {
      await call(lock.sleep ? 'wake' : 'unlock', forgot ? { ...f, password: '' } : { ...f, answer: '' });
      await begin();
    } catch (x) {
      setMsg(x.message);
    }
  };
  return html`<div class="gate" ref=${box}><form class="card" onSubmit=${submit}>${lock.sleep ? html`<${SleepInfo} />` : html`<img src="logo.svg" width="56" height="56" alt="" /><h1>Spypaper</h1>`}
    ${lock.pin && html`<label class="field">${t('Uyku modundan çıkmak için PIN gir.')}<input autofocus type="password" inputmode="numeric" autocomplete="off" value=${f.pin} onInput=${put('pin')} /></label>`}
    ${forgot ? html`<label class="field">${lock.question}<input autofocus value=${f.answer} autocomplete="off" onInput=${put('answer')} /></label>`
      : lock.password && html`<label class="field">${t('Şifre')}<input autofocus type="password" autocomplete="current-password" value=${f.password} onInput=${put('password')} /></label>`}
    ${lock.totp && html`<label class="field">${t('Doğrulama kodu')}<input autofocus=${!lock.password} inputmode="numeric" autocomplete="one-time-code" value=${f.code} onInput=${put('code')} /></label>`}
    ${msg && html`<p class="danger" role="alert">${msg}</p>`}
    <${Button} kind="primary" type="submit">${t('Aç')}</${Button}>
    ${lock.password && lock.question && html`<${Button} kind="flat" onClick=${() => setForgot(!forgot)}>${forgot ? t('Şifreyle aç') : t('Şifremi unuttum')}</${Button}>`}</form></div>`;
}

/** Tarayıcıdan ilk giriş: penceresiz sürümün ekrana yazdığı kod. */
function Login() {
  const [code, setCode] = useState('');
  const [msg, setMsg] = useState('');
  const submit = async (e) => {
    e?.preventDefault();
    try {
      await login(code.trim());
      await begin();
    } catch (x) {
      setMsg(x.code === 'login' ? 'Kod yanlış ya da süresi dolmuş. · Wrong or expired code.' : x.message);
    }
  };
  // dil ayarı girişten önce bilinmediği için iki dilde
  return html`<div class="gate"><form class="card" onSubmit=${submit}><img src="logo.svg" width="56" height="56" alt="" /><h1>Spypaper</h1>
    <p class="muted">Spypaper'ın çalıştığı ekrandaki giriş kodunu yaz.<br />Enter the login code shown where Spypaper is running.</p>
    <input autofocus class="mono code" aria-label="Kod · Code" autocomplete="off" autocapitalize="characters" value=${code} onInput=${(e) => setCode(e.target.value)} />
    ${msg && html`<p class="danger" role="alert">${msg}</p>`}<${Button} kind="primary" type="submit">OK</${Button}></form></div>`;
}

function App() {
  const s = useS();
  const [intro, setIntro] = useState(true);
  const [closing, setClosing] = useState(false);
  useLayoutEffect(() => on('closing', async (e) => {
    if (S.boot?.lock?.sleep) return info(t('Uyku Modu'), t('Uyku modundan çıkmak için PIN gir.'));
    setClosing(await confirmQuit(e.running, S.settings.confirm_on_close ?? true));
  }), []);
  if (s.stage === 'login') return html`<${Login} />`;
  if (!s.boot) return html`<div class="gate">${s.failed && html`<form class="card"><h1>Spypaper</h1><p>${s.failed}</p><${Button} kind="primary" onClick=${begin}>↻</${Button}></form>`}</div>`;
  if (s.boot.locked) return html`<${Lock} key=${s.boot.lock.sleep} lock=${s.boot.lock} /><${Dialogs} />${closing && html`<${Outro} />`}`;
  const greet = intro && s.settings.show_intro && !s.settings.reduce_motion && !sessionStorage.getItem('intro');
  return html`${s.view && server(s.view.id) ? html`<${ServerPanel} key=${s.view.id} ...${s.view} />` : html`<${Home} />`}<${Drawer} /><${Dialogs} />
    ${s.offline && html`<div class="offline" role="alert">${t("Spypaper'a bağlanılamıyor; yeniden deneniyor…")}</div>`}
    ${greet && html`<${Intro} done=${() => { sessionStorage.setItem('intro', '1'); setIntro(false); }} />`}${closing && html`<${Outro} />`}`;
}

let listening = false;
export async function begin() {
  try {
    const boot = await call('boot');
    setStrings(boot.language, await call('strings'));
    applyTheme(boot.settings ?? { theme: boot.theme });
    if (boot.locked) return update({ boot, stage: null });
    if (!listening) {
      listening = true;
      listen();
    }
    update({ settings: boot.settings, servers: await call('servers') });
    readRoute();
    update({ boot, stage: null, failed: null });
    if (boot.broken_config) {
      warn('config.json', t('Ayar dosyası (config.json) okunamadı, bu yüzden sunucu listen boş görünüyor. Dosyan silinmedi, kopyası burada:\n{path}\n\nDosyadaki hatayı düzeltip ☰ → "Ayarları içe aktar" ile geri yükleyebilirsin. Sunucu klasörlerine dokunulmadı.', { path: boot.broken_config }));
    }
    const last = S.servers.find((x) => x.id === boot.settings.last_server && x.exists);
    if (boot.settings.open_last_on_start && last && !location.hash) openServer(last);
  } catch (e) {
    update(e.code === 'login' ? { stage: 'login' } : { failed: e.code === 'offline' ? 'Spypaper çalışmıyor · Spypaper is not running' : e.message });
  }
}

on('state', (e) => {
  update({ servers: S.servers.map((s) => (s.id === e.s ? { ...s, state: e.v } : s)) });
  if (e.v === 'running') loadServers().catch(() => {}); // ilk açılışta yazılım ve sürüm log'dan öğrenilir
});
on('servers', () => loadServers().then(readRoute, () => {}));
on('sync', () => begin());
on('link', (e) => update({ offline: !e.up }));
on('notice', (e) => error(e.text));
// başka bir pencere ya da sekme ayarı değiştirdi
on('setting', (e) => {
  if (JSON.stringify(S.settings[e.key]) === JSON.stringify(e.value)) return;
  update({ settings: { ...S.settings, [e.key]: e.value } });
  applyTheme(S.settings);
  if (e.key === 'language') loadLanguage(e.value).then(() => update({}));
});

addEventListener('hashchange', () => S.boot && !S.boot.locked && readRoute());
addEventListener('keydown', (e) => {
  if (e.ctrlKey && e.key === ',' && S.boot && !S.boot.locked && !dialogOpen()) {
    e.preventDefault();
    update({ drawer: !S.drawer });
  }
});
if (desktop) addEventListener('contextmenu', (e) => !e.target.closest('input, textarea, .console') && !getSelection().toString() && e.preventDefault());

applyTheme({ theme: 'gece' }); // ayarlar gelene kadar
// giriş kodu adresle geldiyse (#k=…) kullanılır ve adresten silinir
const key = location.hash.match(/^#k=([\w-]+)$/);
if (key) history.replaceState(null, '', location.pathname);
render(html`<${App} />`, document.getElementById('app'));
(key ? login(key[1]).catch(() => {}) : Promise.resolve()).then(begin);
