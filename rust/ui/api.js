// Rust ile konuşan tek dosya. Masaüstünde Tauri, tarayıcıda HTTP; gerisi ikisinde de aynı.
const tauri = window.__TAURI__;
export const desktop = !!tauri;

export class ApiError extends Error {
  constructor(text, code) {
    super(text);
    this.code = code; // error | locked | pin | login | offline
  }
}

async function post(path, body) {
  let r;
  try {
    r = await fetch(path, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', 'X-Spypaper': '1' },
      body: JSON.stringify(body),
    });
  } catch {
    throw new ApiError('', 'offline');
  }
  if (r.status === 401) throw new ApiError('', 'login');
  if (!r.ok) throw new ApiError(`HTTP ${r.status}`, 'error');
  return r.json();
}

export async function call(method, params = {}) {
  const r = desktop ? await tauri.core.invoke('call', { method, params }) : await post('/api/' + method, params);
  if ('ok' in r) return r.ok;
  throw new ApiError(r.err, r.code);
}

/** Eklenti/mod dosyasını sunucuya gönderir; yanıt yeni liste. */
export async function upload(server, file) {
  const name = encodeURIComponent(file.name);
  let r;
  if (desktop) {
    r = await tauri.core.invoke('upload', await file.arrayBuffer(), { headers: { 'x-server': server, 'x-name': name } });
  } else {
    const a = await fetch(`/upload/${server}/${name}`, { method: 'POST', headers: { 'X-Spypaper': '1' }, body: file }).catch(() => null);
    if (!a) throw new ApiError('', 'offline');
    if (!a.ok) throw new ApiError(`HTTP ${a.status}`, a.status === 401 ? 'login' : 'error');
    r = await a.json();
  }
  if ('ok' in r) return r.ok;
  throw new ApiError(r.err, r.code);
}

/** Uzun işi izler (indirme, kurulum): bitince sonucunu döndürür, başarısızsa hata fırlatır. Bağlantı koparsa bekler. */
export async function watch(id, step) {
  for (;;) {
    try {
      const r = await call('job', { id });
      if ('done' in r) return r.done;
      step(r);
    } catch (e) {
      if (e.code !== 'offline') throw e;
    }
    await new Promise((f) => setTimeout(f, 400));
  }
}

/** Tarayıcı oturumu: penceresiz sürümün ekrana yazdığı tek kullanımlık kod. */
export const login = (code) => post('/login', { code });

/** Yalnızca masaüstünde olan işler (klasör seçme, bağlantı açma, çıkış). */
export const native = (name, args = {}) => tauri.core.invoke(name, args);

export function setTitle(text) {
  document.title = text;
  if (desktop) native('set_title', { text });
}

export function openLink(url) {
  if (desktop) native('open_link', { url });
  else window.open(url, '_blank', 'noopener');
}

const handlers = new Map();
/** Olay dinler (lines, state, log, servers, setting, notice, sync); dönen işlev dinlemeyi bırakır. */
export function on(type, fn) {
  if (!handlers.has(type)) handlers.set(type, new Set());
  handlers.get(type).add(fn);
  return () => handlers.get(type).delete(fn);
}
export const emit = (e) => handlers.get(e.t)?.forEach((fn) => fn(e));

let source;
export function listen() {
  if (desktop) {
    tauri.event.listen('spy', (e) => emit(JSON.parse(e.payload)));
    tauri.event.listen('closing', (e) => emit({ t: 'closing', running: e.payload }));
    return;
  }
  source?.close();
  source = new EventSource('/events');
  let dropped = false;
  source.onmessage = (m) => emit(JSON.parse(m.data));
  source.onerror = () => {
    dropped = true;
    emit({ t: 'link', up: false });
  };
  // kopukken kaçan olaylar için her şey yeniden okunur
  source.onopen = () => {
    emit({ t: 'link', up: true });
    if (dropped) emit({ t: 'sync' });
    dropped = false;
  };
}
