// Ölçü birimleri: metrik ya da feet/mil. Minecraft'ta 1 blok = 1 metre.
import { S } from './state.js';

export const num = (v, digits = 0) => v.toLocaleString(document.documentElement.lang, { maximumFractionDigits: digits });
const imperial = () => S.settings.units === 'imperial';
/** Blok sayısının gerçek uzunluğu. */
export const length = (n) => (imperial() ? `${num(n * 3.28084)} ft` : n < 1000 ? `${num(n)} m` : `${num(n / 1000, 2)} km`);
/** Yürünen yol. */
export const distance = (m) => (imperial() ? (m >= 160.9344 ? `${num(m / 1609.344, 1)} mi` : `${num(m * 3.28084)} ft`) : m >= 1000 ? `${num(m / 1000, 1)} km` : `${num(m)} m`);
/** Dosya boyutu. */
export const bytes = (n) => (n < 1024 ? `${n} B` : n < 1048576 ? `${num(n / 1024)} KB` : n < 1073741824 ? `${num(n / 1048576, 1)} MB` : `${num(n / 1073741824, 2)} GB`);
