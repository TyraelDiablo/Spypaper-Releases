# TODO

## 2.9 (yayından önce düzelt)

- [ ] **İçerik Editörü → Bedrock (Geyser):** NEDEN BULUNDU (4 Aralık): Türkçe Windows'ta Java dili tr olduğu için Geyser eşleme dosyasındaki "definition" sözcüğünü "defınıtıon" diye okuyup reddediyor. Düzeltme: sunucu `-Duser.language=en -Duser.country=US` ile başlatılıyor — yeniden test et; testten sonra 7D Geyser `debug-mode`'u kapat. Eski not: Fabric Test + Geyser'da Bedrock oyuncusu özel diski kendi dokusu/sesiyle görmüyor (3 Aralık, güncel exe ile de olmadı). Kontrol: `config/Geyser-Fabric/packs/spypaper_content.mcpack` ve `custom_mappings/spypaper.json` oluşuyor mu; Geyser açılış logu (mapping/pack hataları); `format_version 2` eşleme biçimi ve `item_texture.json` simge adı; diskin `item_model` bileşeni.
- [ ] **Bedrock haritası ile Java BlueMap port çakışması (8100):** başka sunucu başlarken Bedrock harita sunucusu artık kapatılıyor (test et). İkisi aynı anda açıksa Bedrock haritası açılmıyor → Bedrock haritasına ayrı port düşün.
- [ ] **Bilgisayardaki kaynak klasörde eski dosyalar:** 3 Aralık 20:26'da `src`'nin bir kısmının üstüne eski sürüm yazılmıştı (ör. Bedrock desteksiz `map.py`); tümü yeniden eşitlendi. Derlemeden önce emin ol.
- [ ] Test edilenler: tanıtım turu ✓, kılavuz (?) ✓, Bedrock haritası açılıyor ✓. Kalanlar: giriş sistemi, derin lav modu, Bedrock yapı işaretleri.

## 3.0 (Major)

- [ ] **Konsolda Ctrl+F (arama):** Geyser hata ayıklama modu gibi çok mesaj veren durumlarda konsolda metin arama, eşleşmeler arasında ileri/geri.
- [ ] **latest.log çevirisi:** konsoldaki log çevirisi `logs/latest.log` (ve eski log dosyaları) açılırken de uygulansın.

- [ ] **Cevher Gizleme (anti-xray) Fabric/NeoForge için:** Hile Koruması → Cevher Gizleme şu an yalnızca Paper/Purpur'un yerleşik anti-xray'ini açıyor. Fabric ve NeoForge'da Modrinth'ten **Meow Anti-Xray** (26.3 için 1.7.x; Fabric: Loader ≥0.19.5 + Fabric API ≥0.161.0+26.3; NeoForge ≥26.3.0.16-beta; Java 25) tek tıkla kurulsun/kaldırılsın (Grim gibi). Fabric için alternatif: DrexHD AntiXray (26.3 desteği doğrulanmadı). Forge için 26.3'ü destekleyen bir mod bulunamadı.
