// Kılavuz ve tur metinleri. Anahtar: sayfa adı ya da boş.
export const SECTIONS = [
  ['start', 'Başlarken', [
    ['', 'Spypaper, bilgisayarında Minecraft sunucusu kurup yönetmeni sağlar. Sol menüde sayfalar gruplanmıştır: Genel, Oyuncular, İçerik, Sunucu, Otomasyon ve Güvenlik. Bir sunucu seçince yalnızca o sunucuda kullanılabilen sayfalar görünür. Sayfa başlığının yanındaki ? düğmesi bu kılavuzun ilgili bölümünü açar.'],
  ]],
  ['general', 'Genel', [
    ['DashboardPage', 'Sunucunun durumu, çevrimiçi oyuncular, TPS/MSPT, RAM ve işlemci kullanımı, son olaylar.'],
    ['ConsolePage', 'Sunucu çıktısı çevrilmiş olarak görünür. Komut yazarken öneriler çıkar; tekrarlanan satırlar tek satırda (×N) birleşir.'],
    ['LogsPage', 'Eski log dosyalarını açar, arar ve çevirir.'],
    ['MapPage', "BlueMap ile dünyanın 3B haritası. Yapılar düğmesiyle oluşmuş köy, kale gibi yapıları işaretleyebilirsin. Bedrock'ta harita yarım saatte bir yenilenir."],
    ['EsploraPage', 'Yapay zekâ yardımcısı. Hataları açıklar, çözüm önerir; / ile özel komutlar.'],
    ['NotesPage', 'Sunucuya ait kendi notların.'],
  ]],
  ['players', 'Oyuncular', [
    ['PlayersPage', "Oyuncu listesi, envanter, zırh, Ender sandığı; can verme, ışınlama, oyun modu, operatör ve izin listesi. Bedrock'tan Geyser ile gelen oyuncular · Bedrock etiketiyle görünür."],
    ['BedrockPlayersPage', "Bedrock oyuncuları: Ziyaretçi, Üye, Operatör ve Özel yetki. Özel'de yetenekleri tek tek seçersin; dünyaya yazıldığı için sunucunun kapalı olması gerekir."],
    ['TeamsPage', 'Takım kurma ve renk, önek gibi ayarlar.'],
    ['AdminPage', 'İzin listesi ve yasaklar; süreli yasak.'],
    ['BotsPage', 'AFK çiftlikleri için sahte oyuncular; ölünce başladıkları yerde yeniden doğarlar.'],
  ]],
  ['content', 'İçerik', [
    ['PluginsPage', "Modrinth'ten eklenti ya da mod arayıp kur, güncelle, kapat. Uyumsuz olanlar uyarılır."],
    ['BedrockAddonsPage', "Bedrock add-on'ları (davranış ve kaynak paketleri). CurseForge'dan kendi API anahtarınla indirebilirsin; Marketplace içerikleri şifreli olduğu için eklenemez."],
    ['ModTransPage', 'Modların dil dosyalarını çevir.'],
    ['ContentPage', 'Kendi eşya, blok ve dokularını tasarla; 3B boyama ve kaynak paketi olarak dışa aktarma.'],
  ]],
  ['server', 'Sunucu', [
    ['SettingsPage', 'server.properties açıklamalı bir form olarak; yapı yüksekliği, RAM, Java.'],
    ['BedrockSettingsPage', 'Bedrock sunucusunun server.properties ayarları; zorluk, en fazla oyuncu ve izin listesi açıkken de hemen uygulanır.'],
    ['GeyserPage', "Geyser ve Floodgate'i tek tıkla kur; telefon, konsol ve Windows'taki Bedrock oyuncuları Java sunucuna girebilsin. Bedrock portu (19132/UDP), giriş yöntemi ve isim öneki buradan ayarlanır."],
    ['TunnelPage', "Modemde port açamıyorsan playit.gg tüneliyle arkadaşların genel bir adresle girer: playit'i indir, hesabı tarayıcıda bağla, tünelleri hazırla, adresi kopyalayıp paylaş."],
    ['ConfigsPage', 'paper, purpur, bukkit gibi yapılandırma dosyalarını düzenle.'],
    ['FilesPage', 'Sunucu klasöründe gez, dosya aç, düzenle.'],
    ['VelocityPage', "Velocity proxy'sine bağlı sunucuları yönet."],
  ]],
  ['automation', 'Otomasyon', [
    ['MaintenancePage', 'Yedek alma ve geri yükleme, bakım modu, haritayı dışa aktarma, chunk ön oluşturma.'],
    ['TasksPage', 'Belirli saatlerde yeniden başlatma, yedek, duyuru ya da komut.'],
    ['DiscordPage', "Sunucu olaylarını Discord kanalına gönder, Discord'dan komut çalıştır."],
  ]],
  ['security', 'Güvenlik', [
    ['GuardPage', 'Şüpheli hareketleri izler ve işlem yapar.'],
    ['DangerPage', 'Dünyayı sıfırlama, yedekten tam geri yükleme, sunucuyu silme. Kilitlidir; PIN ya da sunucu adıyla açılır.'],
  ]],
  ['bedrock', 'Java ile Bedrock farkları', [
    ['', "Bedrock sunucusu yalnızca Vanilla'dır; mod ve eklenti yoktur, add-on vardır. Bedrock'ta Takımlar, Botlar, Eklentiler, Mod Dil Dosyaları, İçerik Editörü, Ayar Dosyaları ve Hile Koruması görünmez. Harita, dünyanın kopyası Java biçimine çevrilerek çizilir ve canlı değildir."],
  ]],
  ['auth', 'Panel girişi ve güvenlik', [
    ['', '☰ menüsünden panel için şifre, güvenlik sorusu ya da kimlik doğrulama uygulaması (kurtarma kodlarıyla) açabilirsin. Uyku modu pencereyi PIN ile kilitler.'],
  ]],
  ['help', 'Sorun mu var?', [
    ['', "Esplora'ya sor ya da hatayı GitHub Issues'tan bildir."],
  ]],
];
export const TOUR = [
  ['Sunucu ekle', '"Yeni Sunucu Oluştur" ile sıfırdan bir sunucu kur (Paper, Purpur, Fabric, Forge, NeoForge, Folia, Velocity ya da Bedrock) veya "Var Olanı Ekle" ile bilgisayarındaki bir sunucu klasörünü seç.'],
  ['Başlat ve durdur', 'Üst çubuktaki düğmelerle sunucuyu açıp kapatırsın. Spypaper kapansa bile açık kalan sunucuya sonra yeniden bağlanabilir.'],
  ['Canlı Konsol', 'Sunucunun yazdıkları burada, senin dilinde görünür. Alttaki kutuya komut yazarsın; Spypaper yazarken komut önerir.'],
  ['Oyuncular', 'Çevrimiçi oyuncuları, envanterlerini ve konumlarını görürsün; operatör, izin listesi, atma ve yasaklama buradan yapılır.'],
  ['Bakım ve Yedek', 'Dünyanın yedeğini al, zamanla otomatik yedekle, gerektiğinde geri yükle.'],
  ['Esplora', 'Takıldığın her şeyi sor. Esplora panelin tüm özelliklerini bilir; hataları açıklar ve çözüm önerir. Kılavuza ☰ menüsünden ya da sayfa başlığındaki ? düğmesinden ulaşırsın.'],
];
