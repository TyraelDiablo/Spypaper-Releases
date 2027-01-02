// Arayüzün ortak durumu. Değiştirmek için update(); okuyan bileşen useS() ile yeniden çizilir.
import { useEffect, useLayoutEffect, useReducer, useState } from './vendor/preact.js';
import { call, on } from './api.js';
import { setStrings } from './i18n.js';
import { applyTheme } from './theme.js';

export const S = {
  boot: null,
  settings: {},
  servers: [],
  /** Ana ekran: null; sunucu paneli: { id, page } */
  view: null,
  drawer: false,
  /** Tarayıcının bağlantısı koptu mu? */
  offline: false,
};

const subs = new Set();
export function update(patch) {
  Object.assign(S, patch);
  subs.forEach((f) => f());
}
export function useS() {
  const [, redraw] = useReducer((n) => n + 1, 0);
  // useEffect değil: o bir sonraki kareyi bekler, arada gelen ilk cevap kaçar ve ekran boş kalırdı
  useLayoutEffect(() => {
    subs.add(redraw);
    return () => subs.delete(redraw);
  }, []);
  return S;
}

/** Olay geldikçe `fn` çalışır. */
export function useEvent(type, fn, deps = []) {
  useLayoutEffect(() => on(type, fn), deps);
}

/** `every` ms'de bir ve olay geldikçe yenilenen veri. Sayfa görünmüyorsa istek yapılmaz. */
export function usePoll(method, params, every, events = []) {
  const [data, set] = useState(null);
  const key = JSON.stringify(params);
  const load = () => !document.hidden && call(method, params).then(set, () => {});
  useEffect(() => {
    load();
    const timer = setInterval(load, every);
    return () => clearInterval(timer);
  }, [method, key]);
  const mine = (e) => (!e.s || e.s === params.server) && load();
  for (const type of ['log', 'state', 'sync']) useEvent(type, (e) => events.includes(type) && mine(e), [key]);
  return [data, load];
}

export const server = (id) => S.servers.find((s) => s.id === id);
/** Spypaper Remote ile girmiş, yetkisi sınırlı cihaz mı? Yetki: view | control | full */
export const limited = () => (S.boot?.role ?? 'full') !== 'full';
export const running = (s) => s && s.state !== 'stopped';

export async function loadServers() {
  update({ servers: await call('servers') });
}

export async function loadLanguage(code) {
  setStrings(code, await call('strings'));
}

/** Panel ayarı. Önce ekranda değişir, sonra kaydedilir; kaydedilemezse geri alınır. */
export async function setSetting(key, value) {
  const old = S.settings[key];
  if (JSON.stringify(old) === JSON.stringify(value)) return;
  const put = (v) => {
    update({ settings: { ...S.settings, [key]: v } });
    applyTheme(S.settings);
  };
  put(value);
  if (limited()) return; // yalnızca bu cihazda, sayfa yenilenene kadar
  try {
    await call('set', { key, value });
    if (key === 'language') {
      await loadLanguage(value);
      update({});
    }
  } catch (e) {
    put(old);
    throw e;
  }
}

// ---- gezinme: adres çubuğundaki #/s/<sunucu>/<sayfa>; tarayıcının ve telefonun geri tuşu da çalışır
export function go(id, page) {
  const hash = id ? `#/s/${id}/${page ?? ''}` : '#/';
  if (location.hash === hash) readRoute();
  else location.hash = hash;
}
export function readRoute() {
  const m = location.hash.match(/^#\/s\/([^/]+)\/(\w*)$/);
  const view = m && server(m[1]) ? { id: m[1], page: m[2] } : null;
  update({ view, drawer: false });
}
