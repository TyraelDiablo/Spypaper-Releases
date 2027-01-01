# 3.0'dan 3.1'e taşınacaklar

Python sürümünün bütün parçaları ve Rust'taki durumu. ✅ bitti · 🟡 kısmen · ⬜ sırada. Bir satır, davranışı Python sürümüyle
karşılaştırılıp testi yazılınca ✅ olur. Rust sürümü bu listenin tamamı bitmeden 3.0.x'in yerine geçmez.

## Çekirdek (`src/core`)

| Python | Satır | Ne yapıyor | Rust |
|---|---:|---|---|
| `__init__` | 188 | Spypaper çekirdek katmanı — arayüzden bağımsız iş mantığı. | 🟡 `app`: servisler, saniyelik işler, çökme bekçisi |
| `ai` | 209 | Yapay zeka sağlayıcıları (Esplora). | ⬜ |
| `appupdate` | 146 | Spypaper'ın kendi güncellemesi: GitHub Releases'taki en son sürümü denetler, exe'yi indirip değiştirir. | ⬜ |
| `attach` | 257 | Spypaper dışında (ya da Spypaper kapanıp yeniden açılınca) hâlâ çalışan sunucuya yeniden bağlanma. | ✅ `attach`, `rcon` |
| `auth` | 209 | Panel doğrulaması: Spypaper'a erişim için şifre, güvenlik sorusu ve kimlik doğrulama uygulaması (TOTP). | ✅ `auth` |
| `autostart` | 40 | Windows açılınca Spypaper'ı başlatma (HKCU\...\Run). | ⬜ |
| `bedrock` | 181 | Bedrock Dedicated Server (BDS): Mojang'ın resmi Bedrock sunucusu. | ✅ `bedrock` (indirme/güncelleme dahil) |
| `bedrock_addon` | 247 | İçerik Editörü -> Bedrock Dedicated Server: kendi eşyaların ve bloklarınla bir add-on. | ⬜ |
| `bedrock_content` | 127 | İçerik Editörü -> Geyser: Bedrock oyuncuları da özel eşyaları (doku) ve müzik disklerini (ses) görsün. | ⬜ |
| `bedrock_map` | 255 | Bedrock için harita: dünyanın kopyası Chunker (The Hive, MIT) ile Java biçimine çevrilir, çevrilen dünyayı BlueMap CLI (MIT) çizer ve kendi web sunucusuyla gösterir. | ⬜ |
| `bedrock_packs` | 321 | Bedrock add-on'ları: davranış (behavior) ve kaynak (resource) paketleri. | ✅ |
| `bedrock_players` | 309 | Bedrock oyuncu verileri: dünya veritabanından (LevelDB) salt okunur oyuncu bilgisi, izin listesi ve yetkiler. | ✅ |
| `bedrock_props` | 128 | Bedrock server.properties: BDS dosyasındaki açıklamalardan (yorum satırları, "Allowed values") ayar formu üretir. | ✅ |
| `bedrock_structures` | 120 | Bedrock: yapı yerleri dünya dosyasına yazılmaz. | ⬜ |
| `blame` | 126 | Çökme ya da açılış hatasında suçlu eklenti/mod tahmini. | ⬜ |
| `bluemap` | 190 | BlueMap: algılama, Modrinth'ten otomatik kurulum ve yapılandırma. | ⬜ |
| `bots` | 274 | Bot oyuncular: panelden sunucuya sahte oyuncu (fake player) koymak. | ⬜ |
| `botwatch` | 99 | Bot izleme: çalışan sunucudaki bir botun canlı durumu. | ⬜ |
| `clone` | 146 | Sunucu klonlama: bir sunucunun klasörünü kopyalar ve yeni bir profil olarak ekler. | ⬜ |
| `commands` | 457 | Konsol komut önerileri: Minecraft (Java) sunucu komutlarının sözdizimi ve tamamlama motoru. | ⬜ |
| `config` | 446 | Uygulama ayarları ve kayıtlı sunucu profilleri (config.json). | ✅ `settings`, `detect` |
| `configedit` | 263 | Yapılandırma editörü: sunucu klasöründeki ayar dosyalarını (paper-global.yml, spigot.yml, config/*.toml, eklenti config.yml'leri…) bulur, biçimini denetler ve güvenle kay | ✅ `configs` |
| `content` | 493 | İçerik editörü: mod gerektirmeden veri paketi + kaynak paketiyle oyuna içerik ekler (Minecraft 1.21+). | ⬜ |
| `creator` | 108 | Sıfırdan sunucu oluşturma: klasör, sunucu yazılımı, server.properties ve (kullanıcı kabul ettiyse) eula.txt. | ✅ |
| `curseforge` | 113 | CurseForge'dan Bedrock add-on'u arama ve indirme (resmi CurseForge API'si, kullanıcının kendi API anahtarıyla). | ✅ |
| `danger` | 329 | Tehlikeli Bölge: geri alınamayan işlemler. | ✅ `danger` |
| `discord` | 257 | Discord bildirimleri (webhook): sunucu açıldı/kapandı/çöktü, oyuncu girdi/çıktı/öldü, başarım, sohbet, bakım ve zamanlanmış görevler. | ✅ `discord` |
| `esplora` | 331 | Esplora — Spypaper'ın yapay zeka asistanı. | ⬜ |
| `esplora_access` | 348 | Esplora veri izinleri: Esplora hangi verilere ulaşabilir, hangisi için sana sorar. | ⬜ |
| `esplora_chats` | 135 | Esplora sohbet geçmişi: sunucu başına, bu bilgisayarda JSON dosyaları. | ⬜ |
| `esplora_guide` | 34 | Esplora'nın Spypaper'ı tanıması için kısa kullanım kılavuzu. | ⬜ |
| `esplora_kb` | 147 | Esplora'nın uzman bilgi bankası: Minecraft (Java) sunucu yönetimi hakkında elle derlenmiş bilgiler. | ⬜ |
| `esplora_skills` | 281 | Esplora yetenekleri (skills) ve eğik çizgi komutları, samimiyet ayarları. | ⬜ |
| `explorer` | 171 | Dosyalar sekmesi: sunucu klasöründeki dosyaları kullanıcının düzenleyicisinde açma. | ✅ `explorer` |
| `files` | 232 | Eklentiler, server.properties, sunucu ikonu ve dünya yedekleri. | ✅ `properties`, `backup`, `plugins` |
| `gamefiles` | 240 | Minecraft'ın kendi dil dosyaları ve eşya ikonları (Translation/ ve Icons/ klasörleri). | ⬜ |
| `gdrive` | 380 | Bulut yedekleme: Google Drive. | ⬜ |
| `geyser` | 270 | GeyserMC + Floodgate: Bedrock oyuncularının Java sunucusuna bağlanması. | ✅ |
| `guard` | 488 | Hile Koruması: panelden yapılabilen korumalar. | ✅ |
| `height` | 239 | Yapı yüksekliği: Overworld'ün alt/üst sınırını bir veri paketiyle (dimension_type) değiştirir. | ⬜ |
| `homes` | 61 | Evler: her oyuncu için en fazla 10 kayıtlı konum (yalnızca panelden). | ✅ |
| `iconrender` | 262 | Minecraft eşya ikonlarını oyunun kendi model dosyalarından çizer (Oyun Dosyaları sırasında). | ⬜ |
| `ingame_ai` | 211 | Oyun içi yapay zeka. | ⬜ |
| `itemtex` | 66 | Oyundan Al: kullanıcının kendi Minecraft Java kurulumundan eşya dokusu okuma. | ⬜ |
| `javaargs` | 56 | Kullanıcının sunucu için yazdığı ek Java parametreleri (profil: java_args). | ✅ `javaargs` |
| `javamgr` | 325 | Java yöneticisi: bilgisayardaki Java kurulumlarını bulur, sunucunun Minecraft sürümüne uygun olanı önerir ve gerekirse Eclipse Temurin'i (Adoptium) indirir. | ✅ `java` |
| `langwizard` | 168 | Spypaper Language Wizard: kullanıcıların Spypaper arayüzünü kendi dillerine çevirmesi. | ⬜ |
| `leveldb_ro` | 180 | Salt okunur LevelDB okuyucu (Bedrock dünya veritabanı: worlds/<dünya>/db). | ✅ |
| `leveldb_write` | 146 | Bedrock dünya veritabanına (LevelDB) tek bir anahtar yazmak: güncel .log dosyasına yeni bir yazma grubu eklenir. | ✅ |
| `logtrans` | 201 | Sunucu log mesajlarını oyunun kendi dil dosyalarıyla çevirir (çevrimdışı, API gerekmez). | ✅ `logtrans`, `gamelang` |
| `logtrans_table` | 965 | Sunucunun (Paper/Spigot/vanilla) kendi log satırları için önceden hazırlanmış çeviriler. | ✅ `logtable.json` (tools/gen_logtable.py üretir) |
| `logwatch` | 408 | logs/latest.log takibi: olay ayrıştırma, çevrimiçi zaman çizgisi, geçmiş. | ✅ `logwatch`, `metrics` |
| `maintenance` | 311 | Bakım modu: MOTD, whitelist, oyuncuları atma, otomatik yedek ve haftalık plan. | ✅ `maintenance` |
| `maps` | 386 | Hazır harita taslakları (Skyblock, PvP arenaları...). | ⬜ |
| `maptext` | 194 | Hazır haritaların içindeki yazıları (tabelalar, veri paketi mesajları) kurulum sırasında panel diline çevirir. | ⬜ |
| `modcompat` | 279 | Mod uyumluluğu: sunucu yeni Minecraft sürümüne geçince, desteklemediğini açıkça bildiren modları devre dışı bırakır. | ✅ |
| `modrinth` | 299 | Modrinth: mod, eklenti ve kaynak paketi arama / indirme (https://api.modrinth.com/v2, giriş gerekmez). | ✅ |
| `modtrans` | 399 | Mod ve eklenti dil dosyaları: jar'ların içindeki İngilizce dil dosyalarını bulur, çeviriyi elle yapmak için yan yana açar ve kaydedilen çeviriyi jar'ın içine hedef dil do | ⬜ |
| `motd` | 67 | MOTD yaş etiketi: sunucu listesinde açıklamanın başına "[13+]" gibi renkli bir etiket koyar. | ✅ |
| `nbt_le` | 116 | Küçük-uçlu (little-endian) NBT okuyucu: Bedrock'un level.dat ve veritabanı kayıtları için. | 🟡 `nbt` iki bayt sırasını da okur; level.dat yazma kaldı |
| `newgrounds` | 78 | Newgrounds Audio Portal: ID'den parça adı, sanatçı ve MP3 indirme. | ⬜ |
| `offline_auth` | 91 | Lisanssız (korsan) oyuncular için giriş sistemi: sunucu online-mode=false çalışırken her oyuncu /register ve /login ile şifre koyar. | ⬜ |
| `packhost` | 102 | Kaynak paketi paylaşımı: içerik editörünün ürettiği paketi oyunculara Spypaper'ın kendisi sunar. | ✅ |
| `perf` | 226 | TPS / MSPT ölçümü. | ✅ `perf` |
| `perfhist` | 120 | Performans geçmişi: TPS, MSPT, RAM, CPU ve çevrimiçi oyuncu sayısı dakikada bir diske yazılır. | ✅ `perfhist` |
| `playermsg` | 197 | Oyunculara giden Spypaper mesajları, oyuncunun kendi oyun dilinde. | 🟡 iletiler, uyarı, atma (eklentinin kurulumu ve dil dosyaları kaldı) |
| `players` | 708 | Oyuncu verileri: UUID çözümleme, NBT okuma, envanter, istatistik. | 🟡 `players`, `gamelang` (eşya ikonu dosyaları arayüzle gelecek) |
| `playit` | 271 | Dış erişim: Playit.gg (isteğe bağlı). | ⬜ |
| `portmap` | 181 | Modem port yönlendirme (UPnP IGD). | ✅ |
| `pregen` | 109 | Dünya ön yükleme: Chunky eklentisi/modu ile bölgeleri önceden oluşturur. | ✅ `pregen` |
| `remote` | 988 | Spypaper Remote: telefondan sunucuları izleme ve başlat/durdur. | ⬜ |
| `report` | 179 | Esplora raporu: sunucunun belli bir dönemdeki durumunun kısa özeti (performans, oyuncular, sicil, yedekler, disk). | ⬜ |
| `safemode` | 75 | Güvenli mod: kullanıcının (ve Esplora'nın) gönderdiği komutları seviyeye göre denetler. | ✅ `safemode` |
| `sanctions` | 100 | Uyarı ve ceza kaydı (sicil): uyarı, atma, ban, süreli ban ve ban kaldırma nedenleriyle profilde saklanır. | ✅ |
| `scheduler` | 363 | Zamanlanmış görevler: belirli gün ve saatte ya da belli aralıklarla yeniden başlatma, durdurma, başlatma, yedek, komut ve duyuru. | ✅ `scheduler` (rapor içeriği `report` ile gelecek) |
| `secrets` | 64 | API anahtarlarını config.json'da düz metin tutmamak için. | ✅ `secrets` |
| `server` | 382 | Minecraft sunucu sürecini başlatma, durdurma ve komut gönderme. | ✅ `server`, `logline` |
| `skins` | 132 | Oyuncu kafaları: Mojang'dan skin indirip yüz (8x8 + şapka katmanı) çıkarır, diske önbellekler. | ✅ |
| `skinsr` | 89 | Oyuncu skin'i: SkinsRestorer eklentisi/modu üzerinden (yalnızca o sunucuda geçerli). | ⬜ |
| `software` | 357 | Sunucu yazılımı sağlayıcıları: Paper, Purpur, Vanilla, Fabric, Forge, NeoForge. | ✅ `software` |
| `spark` | 73 | Kasma analizi: spark profilcisi. | ⬜ |
| `spymods` | 271 | Spypaper Modları: Spypaper'ın hazır, tek tıkla kurulan küçük veri ve kaynak paketleri. | ⬜ |
| `spymods_rp` | 88 | Spypaper Modları için kaynak paketi parçaları (görseller burada üretilir, Mojang dosyası kullanılmaz). | ⬜ |
| `srvtemplate` | 196 | Sunucu şablonu (.spytemplate): bir sunucunun ayarlarını başka bir sunucuya taşımak için. | ⬜ |
| `structure_icons` | 39 | Yapı işaretleri için Spypaper'ın kendi çizdiği simgeler (32x32 SVG rozet: grup rengi + beyaz şekil). | ⬜ |
| `structures` | 230 | Oluşmuş yapıları (köy, kale, antik şehir…) Java dünyasının bölge dosyalarından okuyup BlueMap'e işaret olarak yazar. | ⬜ |
| `switch` | 111 | Sunucu yazılımını değiştirirken (ör. | ⬜ |
| `teams` | 172 | Takımlar (/team): <dünya>/data/scoreboard.dat'tan okur, değişiklikleri komutla yapar. | ✅ `teams` |
| `texture_templates` | 310 | Doku tasarım ekranının hazır şablonları (Spypaper'a ait basit 16×16 silüetler; oyunun dokuları kopyalanmaz). | ⬜ |
| `trial` | 128 | Güncellemeden önce deneme: sunucunun bir kopyasına yeni yazılımı kurup açar; sorunsuz açılırsa asıl sunucu güncellenir. | ⬜ |
| `trim` | 154 | Dünya temizliği: oyuncuların neredeyse hiç kalmadığı chunk'ları siler; dünya küçülür, o bölgeler yeniden üretilir. | ✅ `trim` |
| `tunnel` | 358 | Port açmadan bağlanma: playit.gg tüneli. | ✅ |
| `uninstall` | 162 | Spypaper'ı kaldırma (Ayarlar → Spypaper'ı kaldır). | ⬜ |
| `units` | 31 | Ölçü birimleri: metrik (m, km) ya da imparatorluk (ft, mi). | ✅ |
| `updater` | 162 | Paper sunucu jar'ını PaperMC Fill API (v3) üzerinden günceller. | ✅ `software`, `net` |
| `velocity` | 210 | Velocity proxy: velocity.toml okuma/düzenleme ve arka uç (Paper) sunucularını proxy'ye bağlama. | ✅ |
| `voxel` | 104 | 16×16×16 voksel (küçük küp) modeller: kaydetme ve Minecraft eşya modeline (elements) dönüştürme. | ⬜ |
| `worldborder` | 86 | Dünya sınırı: koordinatlardan /worldborder komutları. | ✅ |

## Arayüz (`src/ui`)

Tauri penceresi ve tarayıcı aynı web arayüzünü kullanır (`rust/ui`).

- Bitti ✅: `i18n`, `theme`, `icons`, `charts`, `findbar`, `intro`, `layout_dialog`, `msgbox`, `foreground`; `java_dialog`, `borderbox`, `units`; `heads`, `hud`; sayfalar: Dashboard, Canlı Konsol, Günlük, Notlar, Whitelist & Ban, Bakım & Yedek, Zamanlanmış Görevler, Tehlikeli Bölge, Yapılandırma, Dosyalar, Takımlar, Discord, Bedrock Bağlantısı, Port Açmadan Bağlan, Velocity Ağı, Hile Koruması, Bedrock: Sunucu Ayarları, Oyuncular, Add-on'lar.
- Kısmen: Oyuncular (Skin Değiştir ve Şifresini Sıfırla yok), Eklentiler/Modlar (`modrinth_view` ile kurma ve güncelleme var; Kaynak Paketi ve Spypaper Modları yok), `new_server_dialog` (hazır haritalar ve harita içe aktarma yok), Sunucu Ayarları (Yapı Yüksekliği, Oyunculara Giden Mesajlar, Lisanssız oyuncular kartları yok), `motion` (sayfa geçişi var, kayan gösterge yok), `splash` (güncelleme denetimi yok), `home` (kartlar ve ekleme var; sürükleyerek sıralama, kopyalama yok), `drawer` (hazır olmayan pencerelerin düğmeleri yok), `sleep` (kapanış ekranı var, uyku modu yok), `auth_dialog` (açma var, kurulum yok).
- Gerisi 3. ve 4. aşamada.

| Python | Satır | Ne yapıyor |
|---|---:|---|
| `access_dialog` | 122 | Esplora Veri İzinleri penceresi (sunucu profilinde "esplora_access"). |
| `ai_dialog` | 131 | Yapay zeka ayarları: sağlayıcı, model, API anahtarı, çevirmen. |
| `auth_dialog` | 302 | Panel doğrulaması: kurulum (☰ → Panel Doğrulaması) ve doğrulama penceresi (core.auth). |
| `borderbox` | 167 | Sunucu Ayarları → Dünya Sınırı kartı. |
| `charts` | 199 | Hafif grafik bileşenleri (QPainter). |
| `chat_history_dialog` | 108 | Esplora → Geçmiş: kayıtlı sohbetleri aç, sil. |
| `clone_dialog` | 99 | Sunucu kartı → Kopyasını oluştur. |
| `dialogs` | 159 |  |
| `drawer` | 400 | ☰ ile açılan ayarlar çekmecesi. |
| `findbar` | 149 | Ctrl+F arama çubuğu: bir QPlainTextEdit içinde metin arar, tüm eşleşmeleri boyar, ileri/geri gezer. |
| `foreground` | 40 | Pencereyi öne getirir. |
| `game_texture_dialog` | 117 | Oyundan Al: kullanıcının kendi Minecraft Java kurulumundaki eşya dokularından birini seçtirir. |
| `gamefiles_dialog` | 139 | Oyun Dosyaları: Minecraft'ın dil dosyalarını ve eşya ikonlarını kullanıcının kendi bilgisayarında hazırlar. |
| `guide` | 209 | Kullanım kılavuzu (aranabilir pencere) ve ilk açılış turu. |
| `heads` | 93 | Oyuncu kafası pikselleri: skin'den yüz + şapka katmanı; yoksa baş harfli yer tutucu. |
| `heightbox` | 151 | Sunucu Ayarları → Yapı Yüksekliği kartı. |
| `home` | 513 | Ana ekran: kayıtlı sunucular ve panel tasarımları. |
| `hud` | 183 | Minecraft tarzı can, zırh, açlık ve XP göstergesi. |
| `i18n` | 91 | Çok dil desteği. |
| `icons` | 138 | Arayüz ikonları: Lucide (ISC lisansı, ui/icons/LICENSE.txt) SVG'leri, tema rengine boyanarak. |
| `intro` | 155 | Karşılama ekranı: güncelleme denetiminden sonra, ana pencerenin üstünde kısa bir açılış. |
| `java_dialog` | 226 | Java Yöneticisi: sunucunun Minecraft sürümüne uygun Java'yı seçer ya da Temurin'i indirir (core.javamgr). |
| `knowledge_dialog` | 44 | Esplora'ya sunucu hakkında bilgi verme penceresi (sunucu profilinde "esplora_knowledge"). |
| `langwizard_dialog` | 320 | Spypaper Language Wizard penceresi: üstte kaynak metin, altta çevirisi. |
| `layout_dialog` | 157 | Panel Düzeni: sunucu panelindeki sekmelerin sırası/görünürlüğü ve gösterge panelinin kartları. |
| `legal_dialog` | 88 | Lisans (GNU GPL v3), gizlilik bildirimi ve üçüncü taraf bildirimleri penceresi (☰ menüsünden açılır). |
| `modrinth_view` | 457 | Modrinth tarayıcısı (mod / eklenti / kaynak paketi) ve sunucu kaynak paketi ayarı. |
| `motion` | 171 | Arayüz animasyonları: sayfa geçişi (solarak + hafif kayarak gelir) ve seçili sekmenin altında / yanında kayan gösterge çubuğu. |
| `msgbox` | 245 | Panele özel mesaj kutuları (Windows'un standart kutuları yerine). |
| `new_server_dialog` | 281 | Yeni Sunucu Oluştur penceresi: yazılım ve sürüm seç, temel ayarları gir, Spypaper indirip kursun. |
| `news` | 65 | Yeni sürümün ilk açılışında BİR KEZ gösterilen pencere: neler değişti + sorumluluk reddi. |
| `offline_auth_card` | 94 | Sunucu Ayarları kartı: lisanssız (korsan) oyunculara güvenli izin — giriş sistemi (EasyAuth / AuthMeReloaded). |
| `playermsgbox` | 67 | Sunucu Ayarları: Oyunculara giden mesajların dili (core.playermsg). |
| `remote_dialog` | 703 | Spypaper Remote: masaüstü tarafı. |
| `skill_dialog` | 201 | Esplora yetenek (SKILL.md) düzenleyici, yetenek listesi ve samimiyet (üslup) ayarları. |
| `skin_dialog` | 152 | Oyuncular → Skin Değiştir: SkinsRestorer ile seçili oyuncunun skin'ini bu sunucuda değiştirir. |
| `sleep` | 292 | Uyku modu ve kapanış ekranı. |
| `spark_card` | 144 | Gösterge Paneli: Kasma Analizi (spark) kartı. |
| `splash` | 214 | Açılış ekranı: logo + dönen halka + "Güncellemeler denetleniyor…". |
| `spymods_view` | 107 | Eklentiler/Modlar sayfasındaki "Spypaper Modları" sekmesi: hazır veri paketlerini kurar/kaldırır. |
| `template_dialog` | 38 | Tehlikeli Bölge → Dünyayı Taslakla Değiştir: harita seçimi. |
| `texture_designer` | 725 | Doku tasarım ekranı: piksel piksel renk boyama (kalem, silgi, kova, damlalık, ayna), hazır şablonlar ve önizleme. |
| `theme` | 298 | Tüm görünüm burada. |
| `uninstall_dialog` | 66 | Ayarlar → Spypaper'ı kaldır: ayarları saklama seçeneği, isteğe bağlı GitHub geri bildirimi, kaldırma. |
| `update_dialog` | 310 | Sunucu yazılımı kurma / güncelleme penceresi (Paper, Purpur, Vanilla, Fabric, Forge, NeoForge). |
| `viewport3d` | 337 | 3B boyama görünümü: modeli istediğin yönden çevirip doğrudan yüzeyine boya. |
| `wheelguard` | 40 | Kaydırırken ayarların kazara değişmesini engeller. |
| `widgets` | 269 | Ortak bileşenler ve yardımcılar. |
| `window` | 1195 |  |
| `world_picker` | 224 | Yeni Sunucu → Dünya: normal dünya oluşumu (seed, tür, yapılar) ya da hazır harita taslağı. |
| `pages/bedrock_addons` | 293 | Bedrock sunucuları için Add-on'lar sayfası: yüklü paketler (dünyada aç/kapat, sıra, sil) ve CurseForge araması. |
| `pages/bedrock_players` | 420 | Bedrock sunucuları için Oyuncular sayfası: Java'daki sayfayla aynı düzen (liste + özet + işlemler + envanter). |
| `pages/bedrock_settings` | 163 | Bedrock sunucuları için Sunucu Ayarları: server.properties, dosyadaki açıklamalardan üretilen formla. |
| `pages/bots` | 528 | Botlar: AFK farmlar için panelden sahte oyuncu (core.bots). |
| `pages/configs` | 458 | Yapılandırma: sunucunun ayar dosyalarını (YAML, TOML, JSON, properties…) panelin içinde düzenler. |
| `pages/console` | 282 |  |
| `pages/content` | 1189 | İçerik Editörü: tablo, müzik diski (Newgrounds), alet/silah ve yiyecek ekleme; 3x3 tarif; paket oluşturma ve kaynak paketini paylaşma. |
| `pages/danger` | 528 | Tehlikeli Bölge: PIN ile açılan, geri alınamayan işlemler. |
| `pages/dashboard` | 358 |  |
| `pages/discord` | 188 | Discord: sunucu olaylarını bir Discord kanalına webhook ile bildirir. |
| `pages/esplora` | 1028 | Esplora — yapay zeka asistanı sayfası (mesaj balonlu sohbet). |
| `pages/files` | 254 | Dosyalar: sunucu klasörünün tamamı ağaç halinde. |
| `pages/geyser` | 226 | Bedrock Bağlantısı: GeyserMC + Floodgate ile Bedrock oyuncularının Java sunucusuna girmesi. |
| `pages/guard` | 407 | Hile Koruması sayfası. |
| `pages/logs` | 168 |  |
| `pages/map` | 535 | Canlı Harita: BlueMap'i panelin içinde gösterir; yoksa Modrinth'ten kurar ve ayarlarını yapar. |
| `pages/modtrans` | 349 | Mod Dil Dosyaları — mod ve eklenti jar'larındaki İngilizce dil dosyalarını yan yana gösterir, çeviri elle yapılır. |
| `pages/notes` | 50 | Notlar: her sunucu için kullanıcının kendi notları (config.json'da, düz metin). |
| `pages/others` | 1041 | Eklentiler, Ayarlar, Whitelist & Ban, Bakım, Harita sayfaları. |
| `pages/players` | 687 |  |
| `pages/tasks` | 386 | Zamanlanmış Görevler: yeniden başlatma, durdurma, başlatma, yedek, komut ve duyuru planları. |
| `pages/teams` | 270 | Takımlar: /team ile takım oluşturma, silme, üye ekleme/çıkarma ve takım ayarları. |
| `pages/tunnel` | 215 | Port açmadan bağlanma: playit.gg tüneli (core.tunnel). |
| `pages/velocity` | 283 | Velocity proxy sayfası: proxy ayarları, bağlı sunucular ve Spypaper'daki sunucuları tek tıkla ağa ekleme. |
