// Spypaper'ın kendisi: ayar dosyası, güncelleme ve kaldırma.
import { html, useState } from './vendor/preact.js';
import { call, native, openLink, watch } from './api.js';
import { t } from './i18n.js';
import { S, setSetting } from './state.js';
import { Button, Toggle } from './widgets.js';
import { Frame, ask, choose, error, info, open, warn } from './dialogs.js';
import { pickFolder } from './serverform.js';
import { pickFile, waiting } from './copies.js';

const PRIVATE = "config.json'u internette, Discord'da, forumlarda veya destek kanallarında ASLA paylaşma. İçinde Windows kullanıcı adın, sunucu yolların, notların, oyuncu adları ile PIN ve kurtarma kodlarının özetleri var; kısa bir PIN özetinden bulunabilir. API anahtarların ve webhook adreslerin Windows'ta hesabına bağlı şifrelidir. Bu dosyayla kimse bilgisayarına uzaktan bağlanamaz, ama özel bilgilerin açığa çıkar.";

export async function exportConfig() {
  const title = t('Ayarları dışa aktar');
  const text = t(PRIVATE) + '\n\n' + t('Gizli bilgiler (şifre, PIN, doğrulama, API ve tünel anahtarları, webhook) dışa aktarılan dosyadan çıkarılsın mı? Önerilen: Evet.');
  const pick = await choose('warning', title, text, [[t('İptal'), 'ghost'], [t('Hayır, hepsini koru'), 'ghost'], [t('Evet, çıkar'), 'primary']]);
  if (!pick) return;
  const secrets = pick === 1;
  if (secrets && !(await ask(title, t('Dosya gizli bilgilerle birlikte kaydedilecek. Yalnızca kendi bilgisayarında yedek olarak sakla, kimseyle paylaşma. Devam edilsin mi?'), { danger: true }))) return;
  const folder = await pickFolder('', title);
  if (typeof folder !== 'string') return;
  const p = await call('config_export', { folder, secrets });
  await info(title, t('Ayarlar kaydedildi: {p}', { p }) + '\n\n' + t(PRIVATE));
}

export async function importConfig() {
  const title = t('Ayarları içe aktar');
  if (S.servers.some((s) => s.state !== 'stopped')) return info(title, t('İçe aktarmadan önce çalışan sunucuları durdur.'));
  const text = await (await pickFile('.json,application/json')).text();
  const sure = t("Geçerli tüm panel ayarlarının yerine bu dosya geçecek. Eski ayarlar config.json.bak olarak yedeklenir. Yalnızca kendi dışa aktardığın veya güvendiğin dosyaları içe aktar: başkasının config.json'u panelin şifresini ve sunucu yollarını değiştirebilir.");
  if (!(await ask(title, sure + '\n\n' + t('Devam edilsin mi?'), { danger: true }))) return;
  const n = await call('config_import', { text });
  await info(title, t('{n} sunucu içe aktarıldı.', { n }));
  location.reload();
}

/** Sürüm notlarındaki Markdown işaretleri atılır. */
function plain(notes) {
  const s = notes.replace(/\r/g, '').replace(/^#{1,6}\s*/gm, '').replace(/\*\*(.+?)\*\*|`(.+?)`/g, (_, a, b) => a ?? b)
    .replace(/^\s*[-*]\s+/gm, '• ').replace(/^-{3,}\s*$/gm, '').replace(/\n{3,}/g, '\n\n').trim();
  return s.length < 900 ? s : s.slice(0, 900) + '…';
}

/** Yeni sürüm varsa sorar. `quiet`: açılıştaki denetim; sonuç yoksa bir şey söylemez. */
export async function checkUpdate(quiet) {
  const title = t('Güncelleme');
  const r = await call('update', { quiet });
  if (!r) return quiet || info(title, t('Spypaper güncel (v{v}).', { v: S.boot.version }));
  const head = t('Spypaper {new} yayınlandı (şu an {cur}).', { new: r.version, cur: S.boot.version });
  const pick = await choose('info', t('Güncelleme var'), [head, plain(r.notes)].filter(Boolean).join('\n\n'),
    [[t('Sonra'), 'ghost'], [t('Bu sürümü atla'), 'ghost'], [t('Şimdi Güncelle'), 'primary']]);
  if (pick === 1) return setSetting('skip_version', r.version);
  if (pick !== 2) return null;
  if (!r.can_install) return openLink(r.page);
  if (S.servers.some((s) => s.state !== 'stopped')) return warn(title, t('Güncellemeden önce çalışan sunucuları durdur.'));
  const ok = await waiting(title, t('İndiriliyor…'), async (step) => {
    await watch(await call('update_install'), step);
    return true;
  });
  return ok && native('restart');
}

function Uninstall({ base, done }) {
  const [keep, setKeep] = useState(true);
  return html`<${Frame} title=${t("Spypaper'ı kaldır")} onClose=${() => done(null)} footer=${html`<${Button} onClick=${() => done(null)}>${t('İptal')}</${Button}><${Button} kind="danger" onClick=${() => done({ all: !keep })}>${t('Kaldır')}</${Button}>`}>
    <p>${t('Spypaper kapanır ve bu klasördeki kendi dosyaları silinir. Sunucu klasörlerine, dünyalara ve yedeklere dokunulmaz.')}</p><p class="muted path">${base}</p>
    <${Toggle} label=${t('Ayarlarımı sakla (config.json, sohbet geçmişi ve dil dosyaları)')} checked=${keep} onChange=${setKeep} />
    <p class="muted">${t("İleride Spypaper'ı aynı klasöre koyarsan sunucuların ve ayarların geri gelir. İşareti kaldırırsan API anahtarları dahil tüm ayarlar silinir.")}</p></${Frame}>`;
}
export async function uninstall(base) {
  const r = await open((done) => html`<${Uninstall} base=${base} done=${done} />`);
  if (!r) return;
  await call('uninstall', r);
  native('quit');
}
