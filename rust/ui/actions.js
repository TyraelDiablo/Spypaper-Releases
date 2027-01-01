// Birden çok ekranın kullandığı sunucu işlemleri.
import { call, native } from './api.js';
import { t } from './i18n.js';
import { go } from './state.js';
import { ask, choose, error, prompt, warn } from './dialogs.js';
import { javaManager } from './java.js';

/** `fn`i çalıştırır; sunucunun PIN'i gerekiyorsa sorup yineler. PIN girilmezse undefined. */
export async function unlocked(s, fn, why = '') {
  try {
    return await fn();
  } catch (e) {
    if (e.code !== 'pin') throw e;
  }
  let text = t("'{name}' PIN ile korunuyor.", { name: s.name }) + (why && '\n' + why);
  for (;;) {
    const pin = await prompt(t('PIN gerekli'), text, { type: 'password', mode: 'numeric' });
    if (pin === null) return undefined;
    try {
      await call('server.unlock', { server: s.id, pin });
      return await fn();
    } catch (e) {
      text = e.message;
    }
  }
}

export const openServer = (s) => unlocked(s, async () => {
  await call('server.open', { server: s.id });
  go(s.id);
}).catch(error);

/** Başlatır; EULA ve Java soruları yanıtlanınca yineler. Başladıysa true. */
export async function startServer(s, extra = {}) {
  const r = await call('server.start', { server: s.id, ...extra });
  if (r.need === 'eula') {
    const text = t("Sunucuyu çalıştırmak için Minecraft Son Kullanıcı Lisans Sözleşmesi'ni (EULA) kabul etmen gerekir.")
      + '\n\nhttps://aka.ms/MinecraftEULA\n\n' + t('Sözleşmeyi okudun ve kabul ediyor musun?');
    const yes = await choose('question', t('Minecraft EULA'), text, [[t('İptal'), 'ghost'], [t('Kabul Ediyorum'), 'primary']]);
    return yes === 1 && startServer(s, { ...extra, eula: true });
  }
  if (r.need === 'java') {
    const text = r.major == null ? t('Seçili Java ({path}) bulunamadı.', { path: r.path || 'java' })
      : t('Bu sunucu Java {req} ya da daha yenisini gerektiriyor ama seçili Java {n}. Sunucu büyük olasılıkla açılmayacak.', { req: r.required, n: r.major });
    const pick = await choose('warning', t('Java'), text, [[t('İptal'), 'ghost'], [t('Yine de Başlat'), 'ghost'], [t('Java Yöneticisini Aç'), 'primary']]);
    if (pick === 2) return (await javaManager(s)) && startServer(s, extra);
    return pick === 1 && startServer(s, { ...extra, any_java: true });
  }
  return true;
}

/** Sunucuya komut gönderen istek: güvenli mod gerekirse sorar. Yanıt; gönderilmediyse false. */
export async function command(s, method, params) {
  const title = t('Güvenli mod');
  try {
    let r = await call(method, { server: s.id, ...params });
    if ('block' in r) {
      await warn(title, t(r.block) + '\n\n' + r.cmd);
      return false;
    }
    if ('confirm' in r) {
      if (!(await ask(title, (r.confirm ? t(r.confirm) + '\n\n' : '') + t('Bu komut gönderilsin mi?') + '\n' + r.cmd))) return false;
      r = await call(method, { server: s.id, ...params, confirmed: true });
    }
    return r;
  } catch (e) {
    await error(e);
    return false;
  }
}

/** Kullanıcının yazdığı komut. Gönderildiyse true. */
export const sendCommand = async (s, cmd) => !!(await command(s, 'server.send', { cmd }));

/** Panoya kopyalar. Ağdaki başka cihazdan (http) açılan panelde tarayıcı panoyu kapatır; orada eski yöntem kullanılır. */
export async function copy(text) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const box = document.body.appendChild(Object.assign(document.createElement('textarea'), { value: text, className: 'offscreen' }));
    box.select();
    document.execCommand('copy');
    box.remove();
  }
}

/** Panelden çıkmadan önce (yalnızca masaüstü): çalışan sunucular sorulur. */
export async function confirmQuit(names, mustAsk) {
  if (names.length && mustAsk
    && !(await ask(t('Çıkış'), t('Çalışan sunucular durdurulup çıkılsın mı?\n{names}', { names: names.join(', ') })))) return false;
  native('quit');
  return true;
}
