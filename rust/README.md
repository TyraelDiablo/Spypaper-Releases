# Spypaper 3.1 (Rust)

Spypaper'ın Rust ile yeniden yazımı. **Henüz kullanıma hazır değil**; yayındaki sürüm Python ile yazılan 3.0.x'tir (`../src`).

| Crate | Ne |
|---|---|
| `crates/core` | Çekirdek: ayarlar, sunucu algılama, başlat/durdur, konsol, yedek, görevler, oyuncu verileri, TPS, yazılım ve Java indirme… Pencere bilmez. |
| `crates/headless` | Penceresiz sürüm. Şimdilik küçük bir komut satırı; web paneli sonraki aşamada (ekransız Linux, Termux). |

Nelerin bittiği: [OZELLIKLER.md](OZELLIKLER.md) · Plan: [../TODO.md](../TODO.md)

## Derleme ve deneme

Derlemek için bir C derleyicisi de gerekir (HTTPS kitaplığı için): Windows'ta Visual Studio Build Tools, Termux'ta `pkg install clang`.

```
cd rust
cargo test
cargo run -p spypaper-headless -- --config deneme.json add "C:\Sunucular\Deneme"
cargo run -p spypaper-headless -- --config deneme.json run Deneme
```

Denerken 3.0'ın `config.json`'ını değil ayrı bir dosya ver: iki sürüm aynı dosyaya aynı anda yazmasın.

## Python sürümüyle aynı davranış

`tools/parity.py` (ve çağırdığı `parity2.py`, `parity3.py`) aynı girdileri Python koduna verip sonuçlarını `crates/core/tests/parity.json`'a yazar; `cargo test` Rust'ta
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
- Dünya alt klasördeyse (`worlds/ana`, Bedrock) geri yükleme yalnızca o dünyayı değiştirir, yanındakilere dokunmaz.
- Açık sunucunun yedeğinde otomatik kayıt durdurulur, "Saved the game" beklenir, sonra yeniden açılır (Python 3 saniye bekliyordu).
- Güvenli mod Bedrock'un `allowlist` ve `permission` komutlarını da tehlikeli sayar.
- Çökme bekçisi çekirdektedir: pencere olmadan da çalışır.
- İndirilen dosya tamamlanıp doğrulanana kadar `.part` adıyla durur; eski sunucu dosyası ancak kurulum bitince yedeğe taşınır.
- Panel şifresinde her alfabenin harfi harf sayılır (Python yalnızca Latin harflerini sayıyordu).
- Java, Linux, macOS ve Termux klasörlerinde de aranır. Forge/NeoForge'un gereken Java'sı sunucu hiç açılmadan da bilinir.
- Boş sunucuda 0 ms tick süresi "ölçülemedi" değil 20 TPS sayılır. Bakır zırh ve aletlerin dayanıklılığı gösterilir.
- Bozuk ya da kötü niyetli NBT dosyası belleği doldurmaz: uzunluklar ve iç içe geçme sınırlıdır.
