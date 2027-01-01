// Anahtar, Türkçe metnin kendisidir; tabloyu Rust verir (eksikler İngilizce).
let table = {};
let lang = 'tr';

export function setStrings(code, strings) {
  lang = code;
  table = strings;
  const root = document.documentElement;
  root.lang = code.replace('_', '-');
  root.dir = ['ar', 'he', 'fa', 'ur'].includes(code) ? 'rtl' : 'ltr';
}

export function t(text, args) {
  const s = table[text] ?? text;
  return args ? s.replace(/\{(\w+)\}/g, (m, k) => (k in args ? args[k] : m)) : s;
}

export const language = () => lang;

/** 75561 saniye -> "20sa 59dk" */
export function duration(sec) {
  const m = Math.floor(sec / 60);
  const h = Math.floor(m / 60);
  const d = Math.floor(h / 24);
  if (d) return t('{d}g {h}sa', { d, h: h % 24 });
  return h ? t('{h}sa {m}dk', { h, m: m % 60 }) : t('{m}dk', { m });
}

export function ago(iso) {
  if (!iso) return t('Hiç açılmadı');
  const then = new Date(iso);
  const sec = (Date.now() - then) / 1000;
  if (Number.isNaN(sec)) return '';
  if (sec < 60) return t('Az önce');
  if (sec < 3600) return t('{n} dk önce', { n: Math.floor(sec / 60) });
  if (sec < 86400) return t('{n} saat önce', { n: Math.floor(sec / 3600) });
  const two = (n) => String(n).padStart(2, '0');
  return `${two(then.getDate())}.${two(then.getMonth() + 1)}.${then.getFullYear()}`;
}

export function greeting() {
  const h = new Date().getHours();
  return h >= 5 && h < 12 ? t('Günaydın') : h >= 12 && h < 18 ? t('İyi günler') : t('İyi akşamlar');
}

/** Aramada büyük/küçük harf ve işaret farkı gözetilmez ("AYSE" ile "Ayşe" bulunur). */
export const fold = (text) => text.toLowerCase().normalize('NFD').replace(/\p{M}/gu, '').replace(/ı/g, 'i');
