// ☰ ile açılan ayarlar çekmecesi.
import { gameFiles } from './gamefiles.js';
import { html, useEffect, useRef, useState } from './vendor/preact.js';
import { call, desktop, emit, native, openLink } from './api.js';
import { t } from './i18n.js';
import { S, go, limited, running, setSetting, update, useS } from './state.js';
import { Icon, IconButton, Select, Toggle } from './widgets.js';
import { PRESETS } from './theme.js';
import { dialogOpen, error, info } from './dialogs.js';
import { addServer, newServer } from './home.js';
import { openServer } from './actions.js';
import { editLayout } from './layout.js';
import { sleep } from './sleep.js';
import { guide, legal } from './guide.js';
import { authSetup } from './authsetup.js';
import { languageWizard } from './wizard.js';
import { aiSettings } from './ai.js';
import { remoteForm } from './remote.js';
import { checkUpdate, exportConfig, importConfig, uninstall } from './program.js';

const LINKS = [['Paper belgeleri', 'https://docs.papermc.io/paper'], ['Fabric belgeleri', 'https://docs.fabricmc.net/'],
  ['NeoForge belgeleri', 'https://docs.neoforged.net/'], ['BlueMap belgeleri', 'https://bluemap.bluecolored.de/wiki/']];

const Item = ({ icon, children, onClick }) => html`<button type="button" class="drawer-item" onClick=${onClick}>
  ${typeof icon === 'string' ? html`<${Icon} name=${icon} />` : icon}<span>${children}</span></button>`;

const save = (key) => (value) => setSetting(key, value).catch(error);

function about() {
  info(t('Hakkında'), `Spypaper v${S.boot.version}\n${t('Minecraft sunucu yönetim paneli.')}\n\nRust · Tauri · Preact\n\n`
    + '© 2026-2027 Serkan Aynacı (TyraelDiablo) · GPL-3.0\n\n'
    + t('Resmi bir Minecraft ürünü değildir. Mojang ya da Microsoft tarafından onaylanmamıştır ve onlarla bağlantılı değildir.'));
}

export function Drawer() {
  const { settings: s, servers, boot, drawer } = useS();
  const box = useRef();
  const [fs, setFs] = useState(null);
  const [me, setMe] = useState({});
  useEffect(() => { drawer && call('program').then(setMe, () => {}); }, [drawer]);
  const run = (fn, arg) => () => { close(); Promise.resolve(fn(arg)).catch(error); };
  const close = () => update({ drawer: false });
  useEffect(() => {
    if (!drawer) return;
    const before = document.activeElement;
    box.current.querySelector('button')?.focus();
    const esc = (e) => e.key === 'Escape' && !dialogOpen() && close();
    addEventListener('keydown', esc);
    return () => {
      removeEventListener('keydown', esc);
      before?.focus?.();
    };
  }, [drawer]);
  const recent = [...servers].sort((a, b) => (b.last_opened || '').localeCompare(a.last_opened || '')).slice(0, 5);
  const toggle = (key, text, tip) => html`<${Toggle} label=${t(text)} title=${t(tip)} checked=${s[key]} onChange=${save(key)} />`;
  const size = fs ?? Math.round((Number(s.font_scale) || 1) * 100);
  const limits = [...new Set([1000, 2000, 5000, 10000, 20000, 50000, Number(s.console_max_lines)])].sort((a, b) => a - b);
  return html`<div class="drawer-wrap ${drawer ? 'open' : ''}" inert=${!drawer}>
    <div class="scrim" onClick=${close}></div>
    <aside class="drawer" ref=${box} aria-label=${t('Menü ve ayarlar (Ctrl+,)')}>
      <header><h2 class="grow">Spypaper</h2><${IconButton} icon="x" label=${t('Kapat (Esc)')} onClick=${close} /></header>
      <div class="drawer-body">
        <h4>${t('Gezinme')}</h4>
        <${Item} icon="house" onClick=${() => { close(); go(); }}>${t('Ana Ekran')}</${Item}>
        ${!limited() && html`<${Item} icon="circle-plus" onClick=${() => { close(); newServer(); }}>${t('Yeni Sunucu Oluştur')}</${Item}>
        <${Item} icon="folder-open" onClick=${() => { close(); addServer(); }}>${t('Var Olanı Ekle')}</${Item}>`}
        ${recent.map((x) => html`<${Item} key=${x.id} icon=${html`<i class="dot ${running(x) ? 'accent' : 'muted-c'}"></i>`} onClick=${() => { close(); openServer(x); }}>${x.name}</${Item}>`)}

        ${limited() && html`<p class="muted">${t("İzinler bilgisayardaki Spypaper'dan verilir: ☰ → Spypaper Remote → Eşli cihazlar.")}</p>`}
        <div class="full-only">
        <h4>${t('Dil')}</h4>
        <${Select} aria-label=${t('Dil')} value=${s.language} options=${boot.languages} onChange=${save('language')} />
        <p class="muted">${t('Çeviri eksikse İngilizce gösterilir. Languages klasörüne JSON ekleyerek dil ekleyebilirsin.')}</p>
        <${Item} icon="languages" onClick=${run(languageWizard)}>${t('Spypaper Language Wizard')}</${Item}>

        <h4>${t('Görünüm')}</h4>
        <label class="field">${t('Panel tasarımı')}<${Select} value=${s.theme} options=${Object.entries(PRESETS).map(([k, [n]]) => [k, t(n)])} onChange=${save('theme')} /></label>
        <label class="field">${t('Yazı boyutu: %{n}', { n: size })}<input type="range" min="80" max="160" step="5" value=${size}
          onInput=${(e) => setFs(+e.target.value)} onChange=${(e) => { setFs(null); save('font_scale')(e.target.value / 100); }} /></label>
        <label class="field">${t('Arayüz ölçeği (çözünürlük)')}<${Select} value=${Number(s.ui_scale) || 0} onChange=${save('ui_scale')}
          options=${[[0, t('Otomatik')], ...[75, 90, 100, 110, 125, 150, 175, 200].map((p) => [p / 100, `%${p}`])]} /></label>
        <label class="field">${t('Ölçü birimi')}<${Select} value=${s.units || 'metric'} options=${[['metric', t('Metrik (metre, km)')], ['imperial', t('Feet ve mil (ft, mi)')]]} onChange=${save('units')} /></label>
        <${Item} icon="settings" onClick=${editLayout}>${t('Panel Düzeni (sekmeler ve kartlar)')}</${Item}>

        <h4>${t('Erişilebilirlik')}</h4>
        ${toggle('high_contrast', 'Yüksek kontrast', 'Yazı ve kenarlıkları belirginleştirir')}
        ${toggle('reduce_motion', 'Animasyonları azalt', 'Sayfa geçişlerini ve açılış ekranını kapatır')}
        ${toggle('translate_logs', 'Sunucu loglarını çevir', 'Ölüm, giriş ve başarım mesajlarını oyunun dil dosyalarıyla panel diline çevirir')}
        <p class="muted">${t('Kısayollar: Ctrl+, menü · Esc kapat · ↑↓ konsol geçmişi')}</p>

        <h4>${t('Genel')}</h4>
        ${toggle('open_last_on_start', 'Açılışta son sunucuyu aç', 'Kapalıyken uygulama ana ekranla açılır')}
        ${desktop && toggle('confirm_on_close', 'Çıkarken çalışan sunucuları sor', 'Kapalıysa sunucular sormadan durdurulur')}
        ${toggle('show_intro', 'Açılış ekranını göster', 'Spypaper açılırken kısa bir karşılama gösterir')}
        ${me.autostart != null && html`<${Toggle} label=${t('Bilgisayar açılınca başlat')} checked=${me.autostart} onChange=${(on) => call('autostart', { on }).then(setMe, error)} />`}
        ${toggle('check_updates', 'Açılışta güncellemeleri denetle', "Spypaper açılırken GitHub'da yeni sürüm olup olmadığına bakar")}
        <label class="field">${t('Konsol satır sınırı')}<${Select} value=${s.console_max_lines} options=${limits.map((n) => [n, n.toLocaleString(document.documentElement.lang)])} onChange=${save('console_max_lines')} /></label>
        <label class="field" title=${t("PaperMC, indirme isteklerinde yazılımı kullananla iletişim kurulabilecek bir adres ister. Yalnızca PaperMC'ye gönderilir.")}>${t('Güncelleme iletişim bilgisi')}
          <input value=${s.update_contact} placeholder=${t('e-posta ya da site (PaperMC indirmeleri için)')} onChange=${(e) => save('update_contact')(e.target.value.trim())} /></label>

        <h4>${t('Diğer')}</h4>
        <${Item} icon="circle-help" onClick=${run(guide)}>${t('Kullanım Kılavuzu')}</${Item}>
        ${desktop && html`<${Item} icon="folder-open" onClick=${() => native('open_folder', { path: me.base }).catch(error)}>${t('Panel klasörünü aç')}</${Item}>`}
        ${LINKS.map(([text, url]) => html`<${Item} key=${url} icon="external-link" onClick=${() => openLink(url)}>${t(text)}</${Item}>`)}
        <${Item} icon="smartphone" onClick=${run(remoteForm)}>Spypaper Remote</${Item}>
        <${Item} icon="sparkles" onClick=${run(aiSettings)}>${t('Yapay Zeka Ayarları')}</${Item}>
        <${Item} icon="package" onClick=${run(gameFiles, servers[0]?.id)}>${t('Oyun Dosyaları (dil ve ikon)')}</${Item}>
        <${Item} icon="save" onClick=${run(exportConfig)}>${t('Ayarları dışa aktar (config.json)')}</${Item}>
        <${Item} icon="folder-open" onClick=${run(importConfig)}>${t('Ayarları içe aktar (config.json)')}</${Item}>
        <${Item} icon="circle-arrow-up" onClick=${run(checkUpdate, false)}>${t('Güncellemeleri şimdi denetle')}</${Item}>
        <${Item} icon="scale" onClick=${run(legal)}>${t('Lisans ve Gizlilik')}</${Item}>
        <${Item} icon="lock" onClick=${run(authSetup)}>${t('Panel Doğrulaması')}</${Item}>
        <${Item} icon="lock" onClick=${() => { close(); sleep().then((ok) => ok && emit({ t: 'sync' }), error); }}>${t('Uyku Modu')}</${Item}>
        <${Item} icon="info" onClick=${about}>${t('Hakkında')}</${Item}>
        ${desktop && html`<${Item} icon="x" onClick=${() => native('ask_quit')}>${t("Spypaper'ı Kapat")}</${Item}>`}
        ${me.uninstall && html`<${Item} icon="circle-x" onClick=${run(uninstall, me.base)}>${t("Spypaper'ı kaldır")}</${Item}>`}
        </div>
        <p class="muted">Spypaper v${boot.version}</p>
      </div></aside></div>`;
}
