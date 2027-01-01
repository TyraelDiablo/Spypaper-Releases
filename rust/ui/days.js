// Haftanın günleri: seçilebilir düğmeler. 0 = Pazartesi … 6 = Pazar
import { html } from './vendor/preact.js';
import { t } from './i18n.js';

export const DAYS = ['Pzt', 'Sal', 'Çar', 'Per', 'Cum', 'Cmt', 'Paz'];

export const Days = ({ value, onChange }) => html`<div class="days" role="group" aria-label=${t('Günler')}>${DAYS.map((name, i) => html`<button type="button" key=${i}
  aria-pressed=${value.includes(i)} onClick=${() => onChange(value.includes(i) ? value.filter((d) => d !== i) : [...value, i].sort())}>${t(name)}</button>`)}</div>`;
