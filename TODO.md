# TODO

## 2.9 (yayından önce düzelt)

- [x] **İçerik Editörü → Bedrock (Geyser):** çözüldü (4 Aralık). İki neden: (1) Türkçe Windows'ta Java dili tr → Geyser "definition"ı "defınıtıon" okuyordu; sunucu artık `-Duser.language=en` ile başlıyor. (2) Bedrock paket sürüm parçası 65535'i aşıyordu (938722) → istemci "Bir hata oluştu"; sürüm artık iki küçük parçaya bölünüyor.
- [ ] **Bedrock haritası ile Java BlueMap port çakışması (8100):** başka sunucu başlarken Bedrock harita sunucusu artık kapatılıyor (test et). İkisi aynı anda açıksa Bedrock haritası açılmıyor → Bedrock haritasına ayrı port düşün.
- [ ] **Bilgisayardaki kaynak klasörde eski dosyalar:** 3 Aralık 20:26'da `src`'nin bir kısmının üstüne eski sürüm yazılmıştı (ör. Bedrock desteksiz `map.py`); tümü yeniden eşitlendi. Derlemeden önce emin ol.
- [x] Test edildi (4 Aralık): tanıtım turu, kılavuz, Bedrock haritası, Bedrock yapı işaretleri, giriş sistemi, derin lav modu (Fabric; Geyser ile Bedrock'ta da), İçerik Editörü → Bedrock.

## 3.0 (Major)

- [x] **Geyser hata ayıklama satırlarını da çevir** (yapıldı, 74_geyser_debug; Fabric BlueMap satırları da) (SkinsRestorer hariç): "Adding … as an item that needs to be translated", "Unhandled level event", "Ignoring registry …", "Redirecting command …", "Spawned player at …" vb. Hata ayıklamayı açan da görür.
- [ ] **1. Port açmadan bağlanma (tünel):** playit.gg ajanı tek tıkla indirilip çalıştırılır; Java (TCP) ve Bedrock/Geyser (UDP) için genel adres verir. CGNAT'lı bağlantılarda port açma derdi biter. Hesap bağlama (claim) kullanıcıya tarayıcıda yaptırılır.
- [ ] **2. Bot izleme paneli:** botun canlı konumu (harita), can/açlık/envanter, şu anki işi ve ilerlemesi, son yaptıkları akışı; durdur / eve dön / işi değiştir. (Botun gözünden canlı görüntü şimdilik yok: oyunu çizen istemci gerekir.)
- [ ] **3. Çoklu sunucu / ağ (Velocity):** lobi, survival vb. sunucuları tek panelden bağlama, birlikte başlat/durdur, oyuncunun hangi sunucuda olduğu.
- [ ] **4. Performans profilcisi (spark):** kasma nedenini grafikle gösterme (mod, chunk, varlık); Esplora sonucu sade dille yorumlar.
- [ ] **5. Bulut yedekleme:** otomatik yedeklerin Google Drive / OneDrive'a da gitmesi. Aternos'taki gibi: panelde "Google Drive'ı bağla" → tarayıcıda Google girişi ve izin → Spypaper yalnızca kendi oluşturduğu klasöre yazar (`drive.file` izni). Durum (4 Aralık): Google Cloud'da "Spypaper" projesi açıldı, Google Drive API etkin (faturalandırma yok). Kalan: OAuth izin ekranı + masaüstü istemci kimliği.
- [ ] **Fikir (zor, sonra):** Çoklu yönetici — birden fazla kişinin kendi hesabı ve yetkisiyle paneli kullanması.
- [x] **Konsolda Ctrl+F (arama):** yapıldı (Günlük sayfasında Ctrl+F arama kutusuna gider). Geyser hata ayıklama modu gibi çok mesaj veren durumlarda konsolda metin arama, eşleşmeler arasında ileri/geri.
- [x] **Log çevirisi (7D logları):** Geyser, Floodgate, NetherNet, RakNet, EasyAuth, Simple Voice Chat, Veinminer, bStats, BlueMap ve vanilla uyarı satırları eklendi (73_mod_logs). Geyser hata ayıklama satırları ve SkinsRestorer (ANSI renkli) bilerek çevrilmedi.

- [ ] **Cevher Gizleme (anti-xray) Fabric/NeoForge için:** Hile Koruması → Cevher Gizleme şu an yalnızca Paper/Purpur'un yerleşik anti-xray'ini açıyor. Fabric ve NeoForge'da Modrinth'ten **Meow Anti-Xray** (26.3 için 1.7.x; Fabric: Loader ≥0.19.5 + Fabric API ≥0.161.0+26.3; NeoForge ≥26.3.0.16-beta; Java 25) tek tıkla kurulsun/kaldırılsın (Grim gibi). Fabric için alternatif: DrexHD AntiXray (26.3 desteği doğrulanmadı). Forge için 26.3'ü destekleyen bir mod bulunamadı.
