# TODO

## 2.9

- [x] **İçerik Editörü → Bedrock (Geyser):** çözüldü (4 Aralık). İki neden: (1) Türkçe Windows'ta Java dili tr → Geyser "definition"ı "defınıtıon" okuyordu; sunucu artık `-Duser.language=en` ile başlıyor. (2) Bedrock paket sürüm parçası 65535'i aşıyordu (938722) → istemci "Bir hata oluştu"; sürüm artık iki küçük parçaya bölünüyor.
- [ ] **Bedrock haritası ile Java BlueMap port çakışması (8100):** başka sunucu başlarken Bedrock harita sunucusu artık kapatılıyor (test et). İkisi aynı anda açıksa Bedrock haritası açılmıyor → Bedrock haritasına ayrı port düşün.
- [ ] **Bilgisayardaki kaynak klasörde eski dosyalar:** 3 Aralık 20:26'da `src`'nin bir kısmının üstüne eski sürüm yazılmıştı (ör. Bedrock desteksiz `map.py`); tümü yeniden eşitlendi. Derlemeden önce emin ol.
- [x] Test edildi (4 Aralık): tanıtım turu, kılavuz, Bedrock haritası, Bedrock yapı işaretleri, giriş sistemi, derin lav modu (Fabric; Geyser ile Bedrock'ta da), İçerik Editörü → Bedrock.

## 3.0 (Major)

- [ ] **Yayınlarken:** sürüm etiketi "3.0", feature/3.0'ı main'e birleştir (README'deki yapay zeka uyarısı ana sayfada da görünsün).

- [ ] **Test: Panel Doğrulaması** (☰ → Panel Doğrulaması; daha önce hiç test edilmedi): şifre, güvenlik sorusu ("Şifremi unuttum"), doğrulama uygulaması (QR + 8 kurtarma kodu), şifre + uygulama birlikte (MFA), açılışta / uykudan çıkarken sorma, yanlış denemede bekleme.
- [x] **Geyser hata ayıklama satırlarını da çevir** (yapıldı, 74_geyser_debug; Fabric BlueMap satırları da) (SkinsRestorer hariç): "Adding … as an item that needs to be translated", "Unhandled level event", "Ignoring registry …", "Redirecting command …", "Spawned player at …" vb. Hata ayıklamayı açan da görür.
- [x] **Tünel ile Remote'taki playit'i birleştir:** yapıldı: tek anahtar araması (core.playit.read_secret), kurulu playit hizmeti varsa bağımsız ajan çalıştırılmaz ve hesap bağlama `playit setup` ile hizmete yapılır. Eski not: core/playit.py (Remote penceresi; kurulu playit servisi + elle açılan tünel) ile core/tunnel.py (bağımsız exe, API ile tünel) aynı bilgisayarda çakışabilir: tek playit modülü, tek anahtar, kurulu servis varsa onu kullan; Remote'un panel portu tüneli de Tünel sayfasından oluşsun.
- [~] **1. Port açmadan bağlanma (tünel):** KOD YAZILDI (core/tunnel.py, ui/pages/tunnel.py "Port Açmadan Bağlan"); buradan playit API'sine erişim yok → ilk gerçek test Serkan'ın bilgisayarında. playit.gg ajanı tek tıkla indirilip çalıştırılır; Java (TCP) ve Bedrock/Geyser (UDP) için genel adres verir. CGNAT'lı bağlantılarda port açma derdi biter. Hesap bağlama (claim) kullanıcıya tarayıcıda yaptırılır. TASARIM (playit-agent 2.1 kaynağından): (a) `playit-windows-x86_64.exe` (bağımsız sürüm, servis kurmaz) GitHub releases'tan Spypaper'ın araç klasörüne indirilir; (b) Spypaper rastgele claim kodu üretir (5 bayt hex), `POST https://api.playit.gg/claim/setup {code, agent_type:"self-managed", version}` → kullanıcıya `https://playit.gg/claim/<kod>` açılır (playit hesabı + şartlar kullanıcının onayı), `/claim/exchange` ile gizli anahtar alınır; (c) anahtar `Authorization: Agent-Key <anahtar>` ile `/v1/agents/rundata` (ajan kimliği), `/v1/tunnels/create` (tunnel-type: minecraft-java TCP; Geyser varsa minecraft-bedrock UDP; yerel port server.properties/Geyser'dan), `/v1/tunnels/list` (connect_addresses → oyunculara verilecek adres); (d) ajan `%LOCALAPPDATA%\playit_gg` altındaki anahtarla taşınabilir modda arka planda çalışır, sunucu başlarken başlar/durunca durur; (e) panelde "Arkadaşların bağlanacağı adres: xyz.joinmc.link" + kopyala. Yanıt zarfı: {"status":"success|fail|error","data":…}.
- [x] **2. Bot izleme paneli:** ÇALIŞIYOR (Serkan test etti, 1 Ocak). İLK SÜRÜM YAZILDI (core/botwatch.py + Botlar sayfasında Bot İzleme kartı; RCON ile data get entity). Test edilecek. Sonraki: botun bulunduğu chunk'ın yüklü olduğu, ölünce bildirim. botun canlı konumu (harita), can/açlık/envanter, şu anki işi ve ilerlemesi, son yaptıkları akışı; durdur / eve dön / işi değiştir. (Botun gözünden canlı görüntü şimdilik yok: oyunu çizen istemci gerekir.)
- [x] **3. Çoklu sunucu / ağ (Velocity):** ÇALIŞIYOR (Serkan test etti, 1 Ocak). Ağ Durumu kartı yazıldı (Velocity sayfası: durum, oyuncular, Tümünü Başlat/Durdur). Test edilecek. lobi, survival vb. sunucuları tek panelden bağlama, birlikte başlat/durdur, oyuncunun hangi sunucuda olduğu.
- [x] **4. Performans profilcisi (spark):** ÇALIŞIYOR (Serkan test etti, 1 Ocak). YAZILDI (core/spark.py, ui/spark_card.py; Gösterge Paneli'nde kart). Test edilecek. kasma nedenini grafikle gösterme (mod, chunk, varlık); Esplora sonucu sade dille yorumlar.
- [x] **5. Bulut yedekleme:** ÇALIŞIYOR (Serkan test etti, 1 Ocak); YAZILDI (core/gdrive.py; Bakım sayfası > Dünya Yedekleri). İstemci bilgileri depoda DEĞİL: src/gdrive_client.json (gitignore), build.bat varsa exe'ye ekler. Test edilecek. otomatik yedeklerin Google Drive / OneDrive'a da gitmesi. Aternos'taki gibi: panelde "Google Drive'ı bağla" → tarayıcıda Google girişi ve izin → Spypaper yalnızca kendi oluşturduğu klasöre yazar (`drive.file` izni). Durum (4 Aralık): Google Cloud'da "Spypaper" projesi açıldı, Google Drive API etkin (faturalandırma yok). Kalan: OAuth izin ekranı + masaüstü istemci kimliği.
- [ ] **Fikir (zor, sonra):** Çoklu yönetici — birden fazla kişinin kendi hesabı ve yetkisiyle paneli kullanması.
- [x] **Konsolda Ctrl+F (arama):** yapıldı (Günlük sayfasında Ctrl+F arama kutusuna gider). Geyser hata ayıklama modu gibi çok mesaj veren durumlarda konsolda metin arama, eşleşmeler arasında ileri/geri.
- [x] **Log çevirisi (7D logları):** Geyser, Floodgate, NetherNet, RakNet, EasyAuth, Simple Voice Chat, Veinminer, bStats, BlueMap ve vanilla uyarı satırları eklendi (73_mod_logs). Geyser hata ayıklama satırları ve SkinsRestorer (ANSI renkli) bilerek çevrilmedi.

- [ ] **Cevher Gizleme (anti-xray) Fabric/NeoForge için:** Hile Koruması → Cevher Gizleme şu an yalnızca Paper/Purpur'un yerleşik anti-xray'ini açıyor. Fabric ve NeoForge'da Modrinth'ten **Meow Anti-Xray** (26.3 için 1.7.x; Fabric: Loader ≥0.19.5 + Fabric API ≥0.161.0+26.3; NeoForge ≥26.3.0.16-beta; Java 25) tek tıkla kurulsun/kaldırılsın (Grim gibi). Fabric için alternatif: DrexHD AntiXray (26.3 desteği doğrulanmadı). Forge için 26.3'ü destekleyen bir mod bulunamadı.

## Minecraft 26.4 (Deep Freeze, 8 Aralık 2026)

- [x] Sunucu açılırken konsol komutları artık reddediliyor → panel açılış sırasında gönderilen komutları "Done" gelince sırayla gönderiyor (core/server.py).
- [x] Yeni server.properties anahtarları (allowed-connection-ids, status-contact-details, enable-legacy-status, key-rotation-period-seconds) Sunucu Ayarları'nda kendiliğinden görünür. Java 25 (değişmedi). Paket sürümleri: paketler geniş aralık bildiriyor.
- [ ] Paper 26.4 yalnızca ALPHA: panel yalnızca STABLE indirir; stable gelince "Güncelle" ile.
- [ ] Geyser/Floodgate ve Velocity henüz 26.4'ü desteklemiyor (giriş protokolü değişti) → Geyser'lı / Velocity ağlı sunucuları güncelleme.
- [ ] Paper config birleştirmesi (bukkit/spigot/paper tek dosya) 26.4'te bekleniyor → Hile Koruması (paper-world-defaults.yml anti-xray) ve Yapılandırma'yı Paper 26.4 stable gelince kontrol et.
- [ ] SpypaperNoDeepLava modunu Fabric 26.4'te test et (26.3 jarlarıyla derlendi).

## 3.0.1 (dal: feature/3.0.1)

- [x] level-name `world` değilse yedek alınamıyordu; Tehlikeli Bölge yedeksiz siliyordu.
- [x] Bozuk config.json sunucu listesini siliyordu; artık kopyası saklanıyor.
- [x] Sohbetteki "Stopping server" sunucu durumunu değiştiriyordu.
- [ ] Kullanıcılardan gelecek hatalar.

## 3.0.2 (dal: feature/3.0.2)

- [x] **Esplora + Anthropic (ÖNEMLİ):** varsayılan `claude-sonnet-5-5` ve sonrası, varsayılandan farklı `temperature` gönderilince 400 hatası veriyor; `core/ai.py` her istekte 0.4 gönderiyor. Çözüm: `temperature` hiç gönderilmesin. 3.1'de düzeltildi.
- [x] **dünya sınırı:** merkez tam sayı gönderildiği için Minecraft yarım blok kaydırıyor ("0" -> 0.5; "0.0" yazılmalı) ve 26.x'te kayıtlı sınır okunamıyor (`dimensions/minecraft/overworld/data/minecraft/world_border.dat`). 3.1'de düzeltildi.
- [x] **iletişim bilgisi:** "yalnızca PaperMC'ye gönderilir" deniyor ama `updater.user_agent(contact)` Mojang, Purpur, Forge, Fabric ve Adoptium isteklerinde de kullanılıyor. 3.1'de düzeltildi.
- [x] **süreli ban:** süreli bandan sonra verilen kalıcı ban, ilk süre dolunca kalkıyor (`core/sanctions.py` eski kaydı kapatmıyor). 3.1'de düzeltildi.
- [x] **dünya temizliği:** 26.x'te doğma noktası `spawn.pos`'a taşındığı için okunamıyor, sessizce 0,0 çevresi korunuyor; doğma noktası uzaktaysa orası silinebilir. 3.1'de düzeltildi (okunamazsa temizlik yapılmaz).
- [x] **görev tablosu:** "Açık" sütunu diğer dillerde açık tema anlamında çevriliyor (Light, Hell…); `Etkin` kullanılmalı. 3.1'de düzeltildi.
- [x] **tünel kaydı:** hesap bağlanınca playit'in yanıtı gizli anahtarla birlikte görünen kayda yazılıyor (`core/tunnel.py`, `/claim/exchange`). Ekran görüntüsü paylaşan anahtarı da paylaşır. 3.1'de anahtar hiç yazılmaz.
- [x] **Yapılandırma:** YAML'daki `<<` birleştirmesi hata sanılıyor. 3.1'de düzeltildi.
- [x] **Bedrock Bağlantısı:** sunucu adında `"`, `#` ya da `:` olunca Geyser'ın config.yml'si bozuluyor. 3.1'de düzeltildi.
- [x] **İçerik Editörü, canlı ekleme:** Fabric, NeoForge ve vanilla'da `minecraft:reload` diye bir komut yok (yalnızca Bukkit tanır); yeni içerik "canlı eklendi" denmesine rağmen yeniden başlatana kadar gelmiyor. `reload` gönderilmeli. 3.1'de düzeltildi.
- [x] **Mod Dil Dosyaları:** YAML'da sayı ya da `yes`/`on` gibi bir anahtar varsa kaydetme hata veriyor; sayı ve evet/hayır değerleri de çeviri dosyasından düşüyor. 3.1'de düzeltildi.
- [x] **Botlar (Fabric/Carpet):** getirilen botun işi (vur, sağ tıkla) uygulanmıyor: komut bot girmeden gidiyor ("Can only manipulate existing players"). İşi Uygula ile çalışıyor. 3.1'de düzeltildi.
- [x] **Botlar (Fabric/Carpet):** listeden silinen bot aynı adla yeniden eklenemiyor ("gerçek bir oyuncunun adı"): Carpet kimliği küçük harfli addan üretiyor. 3.1'de düzeltildi.
- [x] **Port Açmadan Bağlan:** playit, programı hiç bağlanmamış hesaba tünel vermiyor (AgentVersionTooOld); artık önce program başlıyor. 3.1'de ayrıca Linux/Termux'taki program yanlış seçenekle (`-s`) başlatıldığı için hiç çalışmıyordu; Android'de playit.gg adresini Spypaper çözüyor.
- [ ] Gerçek Anthropic anahtarıyla Esplora'yı dene (400 hatası yalnızca belgelerden biliniyor).

## 3.1 — Rust ile yeniden yazım (3.0 yayınlandıktan sonra)

Karar (8 Aralık; 1 Ocak'ta 4.0 yerine 3.1 oldu): 3.0 Python'da bitirilip yayınlanır; 3.1 ayrı bir dalda Rust + Tauri 2 ile (ADRİM'deki gibi) yazılır.
Rust sürümü Python sürümüyle aynı seviyeye gelene kadar kullanıcılar 3.0.x'i (Python) kullanır; hata düzeltmeleri 3.0.1, 3.0.2… olarak çıkar.

- [x] Hazırlık: 3.0'ın özellik listesi (rust/OZELLIKLER.md) ve Python'la karşılaştırma testleri (rust/tools/parity.py).
- [~] Aşama 1 — çekirdek (dal: feature/3.1, klasör: rust/):
  - [x] config.json (geriye uyumlu), sunucu algılama, başlat/durdur, konsol, RCON, açık sunucuya yeniden bağlanma, yedek alma, çeviri dosyaları.
  - [x] log izleme ve oyuncu olayları, güvenli mod/PIN, eklenti-mod klasörü, yedek geri yükleme ve Tehlikeli Bölge, zamanlanmış görevler, bakım, çökme bekçisi.
  - [x] log çevirisi, TPS ölçümü, oyuncu verileri (NBT), panel doğrulaması, yazılım indirme/güncelleme, Java bulma/kurma.
- [x] Aşama 2 — arayüz iskeleti (rust/ui + crates/panel + crates/desktop; Dashboard, Canlı Konsol ve Notlar da geldi): kenar çubuğu, gruplar, sekme açıklamaları, temalar, Panel Düzeni, açılış ekranı.
- [ ] Aşama 3 — sayfalar teker teker: Dashboard, Oyuncular, Eklentiler/Modlar (Modrinth), Ayarlar, Yapılandırma, Bakım, Görevler, Discord, Hile Koruması, Tehlikeli Bölge…
  - [x] Yeni Sunucu Oluştur (hazır haritalar hariç), Java Yöneticisi, Sunucu Ayarları (Yapı Yüksekliği, Oyunculara Giden Mesajlar, Lisanssız oyuncular kartları hariç), Günlük.
  - [x] Oyuncular (Skin Değiştir ve Şifresini Sıfırla hariç), Whitelist & Ban, Eklentiler/Modlar ve Modrinth (Kaynak Paketi ve Spypaper Modları hariç), uyumsuz mod denetimi.
  - [x] Bakım & Yedek (Google Drive ve harita dışa aktarma hariç), Chunky ile ön yükleme, Zamanlanmış Görevler (Esplora raporu hariç), Tehlikeli Bölge (Dünyayı Taslakla Değiştir hariç).
  - [x] Yapılandırma, Dosyalar, Takımlar, Discord.
  - [x] Bedrock Bağlantısı (Geyser), Port Açmadan Bağlan (playit; gerçek hesapla denenmedi), Velocity Ağı, Hile Koruması.
  - [x] Bedrock sayfaları: Sunucu Ayarları, Oyuncular (LevelDB), Add-on'lar ve CurseForge (gerçek anahtarla denenmedi).
  - [x] Canlı Harita (BlueMap, yapılar, Bedrock haritası: gerçek BlueMap/Chunker ile denenmedi) ve Botlar (gerçek Fabric 26.4.1 + Carpet ile denendi).
  - [x] Yapı yüksekliği, lisanssız oyuncu girişi, skin, spark, çökme suçlusu, yazılım güncelleme/değiştirme (kopyada deneme), uyku modu
  - [x] Konsol önerileri, sunucu kopyası ve şablonu, panel doğrulaması kurulumu, ayar dosyası dışa/içe aktarma, güncelleme, açılışta başlatma, kaldırma, Language Wizard (yapay zekâ düğmeleri Esplora ile), kılavuz, tur, yenilikler, yasal metinler
  - [x] Yayından önce: 3.1'in üçüncü taraf bildirimi (Rust paketleri, Preact, htm) ve gizlilik metni güncellenecek
  - [x] İçerik Editörü (doku ve 3B tasarım ekranı, ses dönüştürme, Java paketleri ve Bedrock add-on), Kaynak Paketi ve Spypaper Modları sekmeleri
  - [x] Mod Dil Dosyaları sayfası ve Oyun Dosyaları penceresi (dil dosyaları, 3B modelden çizilen ikonlar)
  - [x] Google Drive yedeği (bağlama, kaldığı yerden süren yükleme, eski yedekleri silme)
  - [x] Hazır haritalar: yeni sunucuda ve Tehlikeli Bölge'de seçme, kendi haritanı içe/dışa aktarma, harita yazılarının çevirisi
  - [x] Esplora: sohbet, veri izinleri, yetenekler, geçmiş, rapor, yapay zeka ayarları; oyun içi yapay zeka; konsoldan ve spark raporundan sorma
  - [x] Spypaper Remote: telefonda aynı arayüz, cihaz başına yetki; Language Wizard yapay zekâ düğmeleri; 3.1 gizlilik metni ve üçüncü taraf bildirimi (rust/legal, tools/notices.py)
- [ ] Aşama 4 — zor parçalar: NBT (fastnbt), Bedrock LevelDB (Mojang'ın zlib'li sürümü), botlar, Geyser/içerik paketi, BlueMap/Bedrock haritası, tünel, Google Drive, Esplora, Remote.
- [x] Android uygulaması (rust/android): Termux'ta tek dokunuşla başlatır, paneli kendi penceresinde gösterir, bildirimden durdurur; sanal telefonda denendi.
- [x] Android: Geyser'ın NetherNet kitaplığı Termux için derlenir ve programa eklenir (rust/android/webrtc). Geyser kitaplığı yenileyince COMMIT de yenilenmeli; `android` derlemesi uyarı verir.
- [ ] playit'in Bedrock tüneli eski türde (yalnızca UDP, RakNet); Bedrock 26.60+ için playit'in NetherNet türüne geç.
- [ ] Android uygulaması yayınlanmadan önce kalıcı imza anahtarı oluştur (GitHub gizli değeri `ANDROID_KEY`), gerçek telefonda dene.
- [ ] **Telefonda çalışma (Termux) / penceresiz mod:** çekirdek arayüzden ayrı bir program olarak da derlensin (`spypaper --headless` gibi); panel tarayıcıdan açılır (Tauri arayüzüyle aynı web arayüzü, telefonda dar ekran düzeni). Ekransız Linux sunucularda da aynı mod. Aşama 1'den itibaren çekirdek pencereye bağımlı yazılmasın. Erişim yalnızca eşleştirme/şifreyle, varsayılan olarak yalnızca cihazın kendisinden. Derleme hedefi: aarch64 Android (Termux) + Linux. Bakılacak: Termux'ta Java 25, Android'in arka plan programlarını kapatması (wake lock, düzgün kapanış, sık yedek), RAM önerisi. Telefonda yok: Bedrock Dedicated Server (ARM sürümü yok).
- [ ] Linux ve macOS sürümleri (Tauri zaten üç sistemde çalışır; Python sürümünde yapılmayacak). Dikkat: Windows'a özgü yerler — playit.exe/servis, Java bulma, %APPDATA%, Bedrock Dedicated Server (macOS sürümü yok), kısayollar, kaldırıcı.
- [ ] Aşama 5 — 3.0 ayarlarını içe aktarma, karşılaştırmalı test, 3.1 Build N sürümleri, sonra 3.1.

## Fikirler (README'nin eski yol haritasından; söz verilmiş değil)

- [ ] Eklenti mağazasına Hangar desteği
- [ ] Discord: kullanıcının kendi botunu bağlama, slash komutları, sohbet köprüsü
- [ ] Spypaper Remote: sohbet, oyuncu işlemleri ve bildirimler
