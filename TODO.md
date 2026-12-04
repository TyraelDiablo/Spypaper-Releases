# TODO

## 2.9 (yayından önce düzelt)

- [x] **İçerik Editörü → Bedrock (Geyser):** çözüldü (4 Aralık). İki neden: (1) Türkçe Windows'ta Java dili tr → Geyser "definition"ı "defınıtıon" okuyordu; sunucu artık `-Duser.language=en` ile başlıyor. (2) Bedrock paket sürüm parçası 65535'i aşıyordu (938722) → istemci "Bir hata oluştu"; sürüm artık iki küçük parçaya bölünüyor.
- [ ] **Bedrock haritası ile Java BlueMap port çakışması (8100):** başka sunucu başlarken Bedrock harita sunucusu artık kapatılıyor (test et). İkisi aynı anda açıksa Bedrock haritası açılmıyor → Bedrock haritasına ayrı port düşün.
- [ ] **Bilgisayardaki kaynak klasörde eski dosyalar:** 3 Aralık 20:26'da `src`'nin bir kısmının üstüne eski sürüm yazılmıştı (ör. Bedrock desteksiz `map.py`); tümü yeniden eşitlendi. Derlemeden önce emin ol.
- [x] Test edildi (4 Aralık): tanıtım turu, kılavuz, Bedrock haritası, Bedrock yapı işaretleri, giriş sistemi, derin lav modu (Fabric; Geyser ile Bedrock'ta da), İçerik Editörü → Bedrock.

## 3.0 (Major)

- [x] **Konsolda Ctrl+F (arama):** yapıldı (Günlük sayfasında Ctrl+F arama kutusuna gider). Geyser hata ayıklama modu gibi çok mesaj veren durumlarda konsolda metin arama, eşleşmeler arasında ileri/geri.
- [x] **Log çevirisi (7D logları):** Geyser, Floodgate, NetherNet, RakNet, EasyAuth, Simple Voice Chat, Veinminer, bStats, BlueMap ve vanilla uyarı satırları eklendi (73_mod_logs). Geyser hata ayıklama satırları ve SkinsRestorer (ANSI renkli) bilerek çevrilmedi.

- [ ] **Cevher Gizleme (anti-xray) Fabric/NeoForge için:** Hile Koruması → Cevher Gizleme şu an yalnızca Paper/Purpur'un yerleşik anti-xray'ini açıyor. Fabric ve NeoForge'da Modrinth'ten **Meow Anti-Xray** (26.3 için 1.7.x; Fabric: Loader ≥0.19.5 + Fabric API ≥0.161.0+26.3; NeoForge ≥26.3.0.16-beta; Java 25) tek tıkla kurulsun/kaldırılsın (Grim gibi). Fabric için alternatif: DrexHD AntiXray (26.3 desteği doğrulanmadı). Forge için 26.3'ü destekleyen bir mod bulunamadı.
