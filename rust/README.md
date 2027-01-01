# Spypaper 3.1 (Rust)

Spypaper'ın Rust ile yeniden yazımı. **Henüz kullanıma hazır değil**; yayındaki sürüm Python ile yazılan 3.0.x'tir (`../src`).

| Crate | Ne |
|---|---|
| `crates/core` | Çekirdek: ayarlar, sunucu algılama, başlat/durdur, konsol, RCON, yedek, çeviri. Pencere bilmez. |
| `crates/headless` | Penceresiz sürüm. Şimdilik küçük bir komut satırı; web paneli sonraki aşamada (ekransız Linux, Termux). |

Nelerin bittiği: [OZELLIKLER.md](OZELLIKLER.md) · Plan: [../TODO.md](../TODO.md)

## Derleme ve deneme

```
cd rust
cargo test
cargo run -p spypaper-headless -- --config deneme.json add "C:\Sunucular\Deneme"
cargo run -p spypaper-headless -- --config deneme.json run Deneme
```

Denerken 3.0'ın `config.json`'ını değil ayrı bir dosya ver: iki sürüm aynı dosyaya aynı anda yazmasın.

## Python sürümüyle aynı davranış

`tools/parity.py` (ve çağırdığı `parity2.py`) aynı girdileri Python koduna verip sonuçlarını `crates/core/tests/parity.json`'a yazar; `cargo test` Rust'ta
aynı sonucu arar. `src/core` değişince yeniden çalıştır: `python3 rust/tools/parity.py`. Varsayılan ayarlar
`crates/core/src/defaults.json`'dadır; Python'dakinden ayrılırsa test hata verir.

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
- Güvenli mod ad alanlı komutları da tanır (`bukkit:reload`), Bedrock'un `allowlist` ve `permission` komutlarını da tehlikeli sayar.
- whitelist.json okunamıyorsa bakım başlamaz; boş sanılıp üzerine yazılmaz.
- Çökme bekçisi çekirdektedir: pencere olmadan da çalışır.
