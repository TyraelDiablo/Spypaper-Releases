// Sunucu panelinin sekmeleri. Adlar 3.0'ın ayarlarıyla aynıdır (page_order, hidden_pages… oradan gelir).
import { t } from './i18n.js';
import { S, limited } from './state.js';

// [anahtar, başlık, [[sayfa, başlık, açıklama], …]]
export const GROUPS = [
  ['general', 'Genel', [
    ['DashboardPage', 'Dashboard', 'Sunucunun özeti: durum, oyuncular, bellek, TPS ve hızlı işlemler.'],
    ['ConsolePage', 'Canlı Konsol', 'Sunucu konsolunu canlı izle ve komut gönder. Ctrl+F ile ara.'],
    ['LogsPage', 'Günlük', 'Eski günlük dosyalarını aç, ara ve panel diline çevir.'],
    ['MapPage', 'Canlı Harita', 'Dünyayı tarayıcıda canlı harita olarak aç (BlueMap).'],
    ['EsploraPage', 'Esplora', 'Yapay zekâ asistanı: sunucuyla ilgili sor, hataları açıklat.'],
    ['NotesPage', 'Notlar', 'Bu sunucu için kendi notların.'],
  ]],
  ['players', 'Oyuncular', [
    ['PlayersPage', 'Oyuncular', 'Oyuncu listesi, envanter, konum, yetki ve atma/yasaklama.'],
    ['BedrockPlayersPage', 'Oyuncular', 'Bedrock oyuncuları: envanter, izin listesi ve yetkiler.'],
    ['TeamsPage', 'Takımlar', 'Takım kur, üye ekle/çıkar, takım ayarlarını değiştir.'],
    ['AdminPage', 'Whitelist & Ban', 'Beyaz liste, yasaklılar ve operatörler.'],
    ['BotsPage', 'Botlar', 'Sunucuya bot oyuncu sok, işler ver ve canlı izle.'],
  ]],
  ['content', 'İçerik', [
    ['PluginsPage', 'Eklentiler', 'Eklenti ya da mod ara, kur, güncelle ve kaldır.'],
    ['BedrockAddonsPage', "Add-on'lar", "Bedrock add-on'larını kur, sırala ve dünyada aç/kapat."],
    ['ModTransPage', 'Mod Dil Dosyaları', 'Mod ve eklentilerin dil dosyalarını yan yana gör ve çevir.'],
    ['ContentPage', 'İçerik Editörü', 'Kendi eşyalarını ekle: müzik diski, alet, yiyecek, tarif.'],
  ]],
  ['server', 'Sunucu', [
    ['VelocityPage', 'Velocity Ağı', "Velocity ağı: arka sunucuları ve proxy'yi birlikte yönet."],
    ['SettingsPage', 'Sunucu Ayarları', 'server.properties: oyun modu, zorluk, port, oyuncu sınırı…'],
    ['BedrockSettingsPage', 'Sunucu Ayarları', 'Bedrock sunucusunun ayarları.'],
    ['GeyserPage', 'Bedrock Bağlantısı', 'Bedrock (telefon, konsol) oyuncularının Java sunucuna girmesi.'],
    ['TunnelPage', 'Port Açmadan Bağlan', 'Modemde port açmadan arkadaşlarının bağlanması (playit.gg).'],
    ['ConfigsPage', 'Yapılandırma', 'Sunucunun ayar dosyalarını (YAML, TOML, JSON…) düzenle.'],
    ['FilesPage', 'Dosyalar', 'Sunucu klasöründeki dosyalara göz at.'],
  ]],
  ['automation', 'Otomasyon', [
    ['MaintenancePage', 'Bakım & Yedek', "Yedek al/geri yükle, Google Drive'a yedekle, dünya bakımı."],
    ['TasksPage', 'Zamanlanmış Görevler', 'Yeniden başlatma, yedek, duyuru gibi işleri saate bağla.'],
    ['DiscordPage', 'Discord', 'Sunucu olaylarını Discord kanalına bildir.'],
  ]],
  ['security', 'Güvenlik', [
    ['GuardPage', 'Hile Koruması', 'Cevher gizleme (anti-xray), yetki koruması ve anti-hile eklentisi.'],
    ['DangerPage', 'Tehlikeli Bölge', 'Geri alınamayan işlemler: dünyayı sıfırla, oyuncu verilerini sil, sunucuyu sil.'],
  ]],
];
export const PAGES = GROUPS.flatMap(([, , pages]) => pages.map(([id]) => id));
const INFO = Object.fromEntries(GROUPS.flatMap(([group, , pages]) => pages.map(([id, title, desc]) => [id, { group, title, desc }])));

export const NAV_WIDTH = { min: 160, max: 420, normal: 215 };

// Birlikte tek sekme olan sayfalar: görünen ilk üye kenar çubuğunda durur, diğerleri sayfanın üstündeki alt sekmelerdedir
const BUNDLES = [
  ['DashboardPage', 'NotesPage'], ['ConsolePage', 'LogsPage'],
  ['PlayersPage', 'BedrockPlayersPage', 'TeamsPage', 'AdminPage'],
  ['PluginsPage', 'BedrockAddonsPage', 'ModTransPage'],
  ['SettingsPage', 'BedrockSettingsPage', 'ConfigsPage', 'FilesPage'],
  ['GeyserPage', 'TunnelPage'], ['TasksPage', 'DiscordPage'], ['GuardPage', 'DangerPage'],
];
const BEDROCK_BUNDLES = [
  ['DashboardPage', 'NotesPage'], ['ConsolePage', 'LogsPage'], ['BedrockAddonsPage', 'ContentPage'],
  ['BedrockSettingsPage', 'TunnelPage', 'FilesPage'], ['MaintenancePage', 'TasksPage', 'DiscordPage'],
];

// O yazılımda anlamı olmayan sayfalar
const NOT_BEDROCK = ['PlayersPage', 'TeamsPage', 'AdminPage', 'BotsPage', 'ModTransPage', 'SettingsPage', 'PluginsPage',
  'VelocityPage', 'ConfigsPage', 'GuardPage', 'GeyserPage'];
const NOT_PROXY = ['MapPage', 'PlayersPage', 'TeamsPage', 'AdminPage', 'BotsPage', 'ModTransPage', 'ContentPage', 'SettingsPage',
  'MaintenancePage', 'BedrockAddonsPage', 'BedrockPlayersPage', 'BedrockSettingsPage'];
const NOT_JAVA = ['VelocityPage', 'BedrockAddonsPage', 'BedrockPlayersPage', 'BedrockSettingsPage'];

/** Kullanıcının sırası; yeni eklenen sayfalar grubunun sonuna gelir. Gruplar hep GROUPS sırasındadır. */
export function pageOrder(settings) {
  const mine = (settings.page_order ?? []).filter((p) => PAGES.includes(p));
  const all = [...new Set([...mine, ...PAGES])];
  const hidden = new Set((settings.hidden_pages ?? []).filter((p) => PAGES.includes(p)));
  return {
    groups: GROUPS.map(([key, title]) => ({ key, title, pages: all.filter((p) => INFO[p].group === key) })),
    hidden: hidden.size >= PAGES.length ? new Set() : hidden,
  };
}

const MODDED = ['Fabric', 'Quilt', 'Forge', 'NeoForge'];
export const defaultTitle = (page, srv) => t(page === 'PluginsPage' && MODDED.includes(srv?.software) ? 'Modlar' : INFO[page].title);
export const defaultDesc = (page) => t(INFO[page].desc);
export const pageTitle = (page, settings, srv) => settings.page_names?.[page] || defaultTitle(page, srv);
export const pageDesc = (page, settings) => settings.page_descs?.[page] || defaultDesc(page);
export const groupOf = (page) => INFO[page].group;

// Yetkisi sınırlı uzak cihazın görebildikleri (crates/panel/src/role.rs ile birlikte değişir)
const WATCH = ['DashboardPage', 'ConsolePage', 'LogsPage', 'PlayersPage', 'BedrockPlayersPage', 'MapPage'];

/** Bu sunucunun kenar çubuğu: gruplar, her sayfanın alt sekmeleri ve ilk sayfa. */
export function serverNav(srv, settings) {
  const { groups, hidden } = pageOrder(settings);
  const off = new Set(hidden);
  const drop = srv.bedrock ? NOT_BEDROCK : srv.proxy ? NOT_PROXY : NOT_JAVA;
  drop.forEach((p) => off.add(p));
  if (srv.software === 'Vanilla') ['PluginsPage', 'ModTransPage'].forEach((p) => off.add(p));
  if (limited()) PAGES.filter((p) => !(WATCH.includes(p) || (S.boot.role === 'control' && p === 'MaintenancePage'))).forEach((p) => off.add(p));
  const tabs = {};
  const inTabs = new Set();
  for (const b of srv.bedrock ? BEDROCK_BUNDLES : BUNDLES) {
    const seen = b.filter((p) => !off.has(p));
    seen.forEach((p) => { tabs[p] = seen; });
    seen.slice(1).forEach((p) => inTabs.add(p));
  }
  const shown = groups
    .map((g) => ({ ...g, pages: g.pages.filter((p) => !off.has(p) && !inTabs.has(p)) }))
    .filter((g) => g.pages.length);
  return { groups: shown, tabs, first: shown[0]?.pages[0], has: (p) => PAGES.includes(p) && !off.has(p) };
}
