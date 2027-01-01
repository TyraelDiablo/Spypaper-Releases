// Panel tasarımları (src/ui/theme.py ile aynı renkler). Yeni tasarım: PRESETS'e bir girdi ekle.
const BASE = {
  bg: '#101010', sidebar: '#161616', surface: '#1a1a1a', surface_alt: '#1d1d1d', surface_2: '#232323', surface_3: '#2c2c2c',
  border: '#2a2a2a', scroll: '#3a3a3a', text: '#e8e8e8', text_muted: '#8a8a8a', text_on_accent: '#0b0b0b',
  accent: '#5cda60', accent_hover: '#6fe673', danger: '#f44336', warn: '#ffb703', info: '#2196f3', purple: '#9c6cf0',
};

// anahtar: [ad, açıklama, değişen renkler]
export const PRESETS = {
  gece: ['Gece', 'Varsayılan koyu tema, yeşil vurgu', {}],
  okyanus: ['Okyanus', 'Lacivert yüzeyler, mavi vurgu', {
    bg: '#0b1220', sidebar: '#0f182a', surface: '#121c30', surface_alt: '#15203a', surface_2: '#1a2640', surface_3: '#22304f',
    border: '#1f2b45', scroll: '#2c3c60', accent: '#4aa8ff', accent_hover: '#6cb9ff', text_on_accent: '#06101f',
  }],
  mor: ['Gece Moru', 'Koyu mor tonlar', {
    bg: '#110d18', sidebar: '#161020', surface: '#1b1426', surface_alt: '#1f182c', surface_2: '#251c33', surface_3: '#30243f',
    border: '#2b2138', scroll: '#43325a', accent: '#b48cff', accent_hover: '#c4a3ff', text_on_accent: '#130b20',
  }],
  amber: ['Kehribar', 'Sıcak koyu tema, turuncu vurgu', {
    bg: '#14110d', sidebar: '#1a1611', surface: '#1f1a14', surface_alt: '#231d16', surface_2: '#2a231a', surface_3: '#352c21',
    border: '#2f271d', scroll: '#4a3d2c', accent: '#ffb347', accent_hover: '#ffc46b', text_on_accent: '#1a1206',
  }],
  grafit: ['Grafit', 'Nötr gri, düşük doygunluk', {
    bg: '#17181a', sidebar: '#1c1d20', surface: '#212226', surface_alt: '#242529', surface_2: '#2a2b30', surface_3: '#33353b',
    border: '#2e3035', scroll: '#44464d', accent: '#d6d9df', accent_hover: '#eceef2', text_on_accent: '#121316',
  }],
  acik: ['Açık', 'Aydınlık ortamlar için açık tema', {
    bg: '#f3f4f6', sidebar: '#ffffff', surface: '#ffffff', surface_alt: '#f8f9fb', surface_2: '#eef0f3', surface_3: '#e2e6eb',
    border: '#dde1e6', scroll: '#c5cad2', text: '#16181d', text_muted: '#646b78', text_on_accent: '#ffffff',
    accent: '#1f9d4c', accent_hover: '#22b057',
  }],
  kontrast: ['Yüksek Kontrast', 'Siyah zemin, en yüksek okunabilirlik', {
    bg: '#000000', sidebar: '#000000', surface: '#000000', surface_alt: '#0a0a0a', surface_2: '#111111', surface_3: '#222222',
    border: '#ffffff', scroll: '#ffffff', text: '#ffffff', text_muted: '#d0d0d0', text_on_accent: '#000000',
    accent: '#00ff7f', accent_hover: '#66ffb2', danger: '#ff5c5c', warn: '#ffd400', info: '#5cc8ff', purple: '#d0a8ff',
  }],
};

export const tokens = (key) => ({ ...BASE, ...(PRESETS[key] ?? PRESETS.gece)[2] });

export function applyTheme(s) {
  const key = s.theme in PRESETS ? s.theme : 'gece';
  const c = tokens(key);
  const light = key === 'acik';
  if (s.high_contrast && key !== 'kontrast') {
    Object.assign(c, light
      ? { text: '#000000', text_muted: '#30343b', border: '#5b616b' }
      : { text: '#ffffff', text_muted: '#cfcfcf', border: '#6a6a6a' });
  }
  const root = document.documentElement;
  for (const [k, v] of Object.entries(c)) root.style.setProperty('--' + k.replaceAll('_', '-'), v);
  root.style.setProperty('--fs', Math.min(1.6, Math.max(0.8, Number(s.font_scale) || 1)));
  root.style.zoom = Number(s.ui_scale) || 1;
  root.style.colorScheme = light ? 'light' : 'dark';
  root.classList.toggle('light', light);
  root.classList.toggle('solid', !!s.high_contrast || key === 'kontrast');
  root.classList.toggle('still', !!s.reduce_motion);
}
