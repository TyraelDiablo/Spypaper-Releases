# Spypaper 3.1 (Rust)

Spypaper'ın Rust ile yeniden yazımı. Özellikleri 3.0 ile eşit; **gerçek bilgisayarlarda deneniyor, henüz yayınlanmadı**. Yayındaki sürüm Python ile yazılan 3.0.x'tir (`../src`).

| Crate | Ne |
|---|---|
| `crates/core` | Çekirdek: ayarlar, sunucu algılama, başlat/durdur, konsol, yedek, görevler, oyuncu verileri, TPS, yazılım ve Java indirme… Pencere bilmez. |
| `crates/panel` | Arayüzün istekleri (`call`) ve olayları; kilit, PIN ve güvenli mod denetimi. Arayüzü ve çevirileri içinde taşır. |
| `crates/desktop` | Masaüstü penceresi (Tauri). |
| `crates/headless` | Penceresiz sürüm: `serve` paneli tarayıcıda açar (ekransız Linux, Termux); ayrıca küçük bir komut satırı. |
| `ui` | Arayüz: düz HTML/CSS/JS (Preact + htm). Derleme adımı ve Node.js gerekmez; pencere ve tarayıcı aynısını kullanır. |

Nelerin bittiği: [OZELLIKLER.md](OZELLIKLER.md) · Plan: [../TODO.md](../TODO.md)

## Derleme ve deneme

Derlemek için bir C derleyicisi de gerekir (HTTPS kitaplığı için): Windows'ta Visual Studio Build Tools, Termux'ta `pkg install clang`.

```
cd rust
cargo test
cargo run -p spypaper-headless -- --config deneme.json add "C:\Sunucular\Deneme"
cargo run -p spypaper-headless -- --config deneme.json run Deneme
cargo run -p spypaper-headless -- serve              # panel tarayıcıda
cargo build --release -p spypaper-desktop            # target/release/Spypaper(.exe)
```

Linux'ta pencere için: `apt install libwebkit2gtk-4.1-dev librsvg2-dev`. Arayüz dosyası değişince yeniden derle (programa gömülüdür).

Geliştirme sürümü 3.0'ın `config.json`'ına yazmaz: yanında varsa ilk açılışta kopyasını alır (`config-3.1-dev.json`) ve onunla çalışır.

## Telefonda (Termux)

**Uygulamayla (`android/`):** Actions sayfasındaki `Spypaper-3.1-deneme-android` APK'sı Spypaper'ı Termux'ta başlatır ve panelini gösterir. Programı içinde
taşır, Termux'un ev klasörüne kopyalar; ayarlar ve sunucular orada kalır. Termux'tan komut çalıştırma iznini kullanıcı verir. `android/build.sh` Android SDK'nın
kendi araçlarıyla derler (Gradle yok), `android/test/run.sh` sanal telefonda gerçek Termux ile dener. Kalıcı imza için depo gizli değerleri: `ANDROID_KEY`
(base64 anahtar deposu) ve `ANDROID_KEY_PASS`; yoksa her derleme geçici anahtarla imzalanır ve öncekinin üstüne kurulmaz.

**Elle:**

Sunucunun kendisi de telefonda çalışır. Termux'ı F-Droid ya da GitHub'dan kur (Play Store'daki eski), sonra:

```
pkg upgrade -y
pkg install -y openjdk-25
chmod +x spypaper-headless        # Actions sayfasındaki Spypaper-3.1-deneme-termux (64 bit ARM)
termux-wake-lock                  # ekran kapanınca durmasın
./spypaper-headless serve         # ekrana yazılan adresi telefonun tarayıcısında aç
```

Satırları tek tek yapıştır. Kendin derlemek istersen: `pkg install -y rust clang git`, sonra `rust` klasöründe
`CARGO_PROFILE_RELEASE_LTO=off cargo build --release -j 2 -p spypaper-headless` (gerçek telefonda denendi).

## Tarayıcı sürümünün güvenliği (`serve`)

- Varsayılan olarak yalnızca aynı cihazdan erişilir (127.0.0.1:8767). `--host 0.0.0.0` ev ağına açar; bağlantı şifresizdir, internete açma.
- Her tarayıcı, programın ekrana yazdığı tek kullanımlık kodla bir kez giriş yapar; oturum 30 gün sürer. Ayarlarda çerezin kendisi değil özeti durur.
- Bilgisayardaki **Spypaper Remote** (☰) aynı sunucuyu 8765'te açar; kodu iki dakika geçerlidir ve her cihazın yetkisi ayrıdır.
- Panel Doğrulaması kuruluysa her açılışta ayrıca sorulur. PIN'li sunucunun konsolu, PIN'i girmemiş oturuma gönderilmez.

## Python sürümüyle aynı davranış

`tools/parity.py` (ve çağırdığı `parity2.py`, `parity3.py`…) aynı girdileri Python koduna verip sonuçlarını `crates/core/tests/parity.json`'a yazar; `cargo test` Rust'ta
aynı sonucu arar. `src/core` değişince yeniden çalıştır: `python3 rust/tools/parity.py`. Varsayılan ayarlar
`crates/core/src/defaults.json`'dadır; Python'dakinden ayrılırsa test hata verir. Log çevirisi tablosu `logtrans_table.py`'den üretilir:
`python3 rust/tools/gen_logtable.py`. Gerçek indirme siteleri CI'da ayrıca denenir (`cargo test --test net -- --ignored`).

Bilerek farklı olanlar:

- `config.json` var ama okunamıyorsa (kilitli, izin yok) açılmaz; boş ayarlarla üzerine yazmaz. Değişiklik yoksa dosyaya dokunmaz.
- Açılırken "Durdur"a basılırsa komut, sunucu hazır olunca yinelenir (26.4'ten beri açılırken komutlar reddediliyor).
- Süreç gerçekten kapanmadan "durdu" denmez; sunucunun arkada bıraktığı başka bir program da beklemeyi uzatmaz.
- Yedek `.part` adıyla yazılır, bitince adını alır. Okunamayan dosyalar sessizce atlanmaz, listelenir.
- Komuttaki satır sonları boşluğa çevrilir; baştaki `/` işaretlerinden yalnızca biri atılır (`//pos1` çalışır).
- `server.properties` UTF-8 değilse (eski sürümler) kodlaması korunur.
- 4 KB'tan uzun RCON yanıtları tam okunur.
- Tehlikeli Bölge'de hiçbir işlem yarıda kalmaz: silinecek klasörler önce kenara alınır (biri kullanımdaysa hepsi yerine döner),
  yedek önce geçici klasöre açılıp denetlenir, eski dünya en son silinir. Güvenlik yedeğine tek dosya bile giremezse işlem yapılmaz.
- Tehlikeli Bölge'nin kilidi ve ad onayı arayüzde değil programda denetlenir (tarayıcıdan gelen istek de geçemez). İşlem ya da yedek sürerken
  sunucu başlatılamaz, ikinci işlem başlamaz; görevlerin yedeği işlemin bitmesini bekler.
- Dünya temizliği doğma noktasını okuyamazsa çalışmaz; silinecekler önizlemeden sonra yeniden hesaplanır, bozuk bölge dosyasına dokunulmaz.
- Yapılandırma editörü sayfadan çıkınca kaydedilmemiş yazıyı saklar; başka kodlamadaki (latin-1) dosyanın kodlaması korunur. YAML birleştirme (`<<`) hata sayılmaz.
- Dosyalar sayfasında silinenler Windows'ta Geri Dönüşüm Kutusu'na, diğerlerinde sunucunun `spypaper_deleted_files` klasörüne gider.
- Adında "Discord" geçen sunucunun bildirimleri "Spypaper" adıyla gönderilir (Discord o adı reddediyor).
- Dünya alt klasördeyse (`worlds/ana`, Bedrock) geri yükleme yalnızca o dünyayı değiştirir, yanındakilere dokunmaz.
- Açık sunucunun yedeğinde otomatik kayıt durdurulur, "Saved the game" beklenir, sonra yeniden açılır (Python 3 saniye bekliyordu).
- Yeni sunucu kurulumu yarıda kalırsa (baştan boş olan) klasör yeniden boşaltılır; aynı yere yeniden denenebilir. Sürüme uyan Java bulunursa sunucuya kendiliğinden seçilir, kullanılmayan bir port önerilir.
- İletişim bilgisi yalnızca PaperMC'ye gönderilir (3.0 bütün indirme sitelerine gönderir).
- Modrinth'ten kurulan mod aynı projenin eski dosyasının yerine geçer, bağımlılıkların bağımlılıkları da kurulur, uygun sürümü olmayan bağımlılık söylenir.
- Uyumsuz diye kapatılan bir modu kullanıcı geri açarsa yalnızca o Minecraft sürümünde dokunulmaz (3.0 bir daha hiç bakmaz).
- Süreli bandan sonra verilen kalıcı ban, ilk sürenin dolmasıyla kalkmaz. Ceza komutları `@a` gibi seçicileri kabul etmez.
- Sunucu Ayarları yalnızca değişen değerleri yazar. Logo her boyutta seçilebilir, 64×64'e getirilir.
- Dünya sınırının merkezi tam verilen noktadadır (3.0 yarım blok kaydırır).
- Sunucu PIN'i arayüzde değil çekirdekte denetlenir: PIN girilmeden o sunucuya hiçbir istek geçmez.
- Oyunun panel dilindeki dosyası yoksa log satırı İngilizce kalmaz, hazır tablodan çevrilir.
- Güvenli mod Bedrock'un `allowlist` ve `permission` komutlarını da tehlikeli sayar.
- Çökme bekçisi çekirdektedir: pencere olmadan da çalışır.
- İndirilen dosya tamamlanıp doğrulanana kadar `.part` adıyla durur; eski sunucu dosyası ancak kurulum bitince yedeğe taşınır.
- Panel şifresinde her alfabenin harfi harf sayılır (Python yalnızca Latin harflerini sayıyordu).
- Java, Linux, macOS ve Termux klasörlerinde de aranır. Forge/NeoForge'un gereken Java'sı sunucu hiç açılmadan da bilinir.
- Boş sunucuda 0 ms tick süresi "ölçülemedi" değil 20 TPS sayılır. Bakır zırh ve aletlerin dayanıklılığı gösterilir.
- Bozuk ya da kötü niyetli NBT dosyası belleği doldurmaz: uzunluklar ve iç içe geçme sınırlıdır.
- Tünel kaydına playit anahtarı yazılmaz (3.0 bağlanma yanıtını olduğu gibi yazar). Geyser indirmeleri sitenin verdiği SHA-256 özetiyle denetlenir; ayarlardaki özel karakterler tırnaklanır.
- `velocity.toml` ve Paper ayarları değişirken yorumlar ve bilinmeyen anahtarlar korunur; bağlanan sunucunun dosyası yazılmadan önce yedeklenir.
- Bedrock dünyasının veritabanı kopyalanmadan okunur ve yalnızca oyuncuların bulunduğu bloklar açılır (Mojang'ın LevelDB'siyle karşılıklı denendi). Büyülerin adları ve zırhın doğru yuvası gösterilir.
- Bedrock paketi kurulurken önce içindeki her şey denetlenir: biri kurulamıyorsa hiçbiri kurulmaz. Yeniden kurulan paketin sırası değişmez.
- Bekleyen Özel yetki, oyuncuya başka yetki verilince silinir (3.0 sonradan yine uygular).
- Getirilen Carpet botunun işi, bot sunucuya girince verilir (3.0'da komut bot girmeden gidip kayboluyor).
- Bedrock haritası 8105 portunda yayınlanır; Java sunucusunun BlueMap'iyle (8100) aynı anda açık olabilir. Harita paneldeyken telefondan da açılır: "localhost" yerine panelin çalıştığı bilgisayarın adresi kullanılır.
- Uyku modu panel kilidi gibidir: PIN girilmeden çekirdek hiçbir veri vermez (3.0'da yalnızca ekranın üstüne örtü çekilir). Java değiştirmek gerekirse güncelleme onu da seçer ya da indirir.
- Kopyada deneme ve güncelleme sürerken sunucu başlatılamaz; asıl klasörün adı ve ayarları ancak kurulum bitince değişir.
- Sunucu şablonundaki dosyalar yalnızca plugins, config ve defaultconfigs klasörlerine yazılır. Ayarlar içe aktarılınca Spypaper'ı kapatıp açmak gerekmez.
- Panel doğrulaması kuruluyken her değişiklik (yalnızca var olan yöntem değil) önce geçerli doğrulamayı ister; beş dakika içinde yeniden sorulmaz.
- Bilgisayar açılınca başlatma Linux ve macOS'ta da var.
- İçerik Editörü'nde vazgeçilen düzenleme dosya bırakmaz; resimler ve model içerikle birlikte kaydedilir.
- Canlı ekleme Fabric, NeoForge ve vanilla'da da çalışır (3.0'da yalnızca Bukkit sunucularında çalışıyordu).
- Doku ekranında dokunmatik için Döndür ve Voksel Ekle araçları var; Oyundan Al yalnızca panelin çalıştığı bilgisayardaki Minecraft'ı okur.
- Mod Dil Dosyaları'nda yalnızca sunucunun kendi klasörlerindeki jar'lar açılır; çeviride olmayan sayı ve evet/hayır ayarları korunur.
- Oyun Dosyaları: dosyaların özeti (SHA-1) denetlenir, iptal edilebilir; bitince açık sunucular yeni adları hemen kullanır.
- Google Drive: kopan yükleme kaldığı yerden sürer. Panel telefondan ya da başka bir bilgisayardan kullanılırken girişin sonundaki adres yapıştırılarak bağlanılır. İstemci bilgileri depoda yoktur: derlerken src/gdrive_client.json programa eklenir, dosya programın yanında da durabilir.
- Harita değiştirilirken yeni dünya tamamen hazır olmadan eskisine dokunulmaz. İçe aktarılan zip tarayıcıdan gönderilebilir (en çok 512 MB) ya da panelin bilgisayarındaki klasör seçilir.
- Yapay zeka isteklerinde `temperature` gönderilmez (yeni Claude modelleri 400 verir).
- Esplora'nın ayar önerisi yalnızca sohbette gerçekten önerilen değerle uygulanır. Hiçbir pakete bağlı değildir: Anthropic, Gemini ve OpenAI uyumlu servislere doğrudan istek yapılır.
- Spypaper Remote ayrı bir telefon sayfası değil, panelin kendisidir; cihazın yetkisi (izler / başlatır, durdurur, bakıma alır / tam) eşlenirken seçilir ve sonra değiştirilebilir. Sınırlı cihaza IP adresi, ayar dosyası, not ve Esplora sohbeti gitmez. 3.0'daki UPnP ve Cloudflare/playit tüneli yoktur: bağlantı şifresiz olduğu için dışarıdan Tailscale önerilir.
