"""Android uygulamasının metinleri: src/locales -> res/values-*/strings.xml (derlerken çalışır, sonuç depoda durmaz)."""
import json
import sys
from pathlib import Path

TEXTS = {
    "install_title": "Önce Termux'ı kur",
    "install_text": "Spypaper telefonda Termux adlı ücretsiz uygulamanın içinde çalışır. Termux'ı F-Droid'den kur (Play Store'daki sürüm olmaz), sonra buraya dön.",
    "install_button": "Termux'ı İndir",
    "allow_title": "Termux'a izin ver",
    "allow_text": "Spypaper'ın Termux'ta komut çalıştırabilmesi gerekiyor. Açılan pencerede izin ver.",
    "allow_button": "İzin Ver",
    "setup_title": "Termux'ı hazırla",
    "setup_text": "Yalnızca ilk seferde: bu satırı kopyala, Termux'a yapıştır ve Enter'a bas. Java da kurulur; birkaç dakika sürebilir. Bitince buraya dön.",
    "setup_button": "Kopyala ve Termux'ı Aç",
    "battery_text": "Ekran kapanınca sunucunun durmaması için Termux'ın pil kısıtlamasını da kaldır.",
    "battery_button": "Termux'ın Ayarları",
    "starting": "Spypaper başlatılıyor…",
    "failed": "Spypaper açılamadı",
    "retry": "Yeniden Dene",
    "stopped": "Spypaper durdu",
    "start": "Başlat",
    "stop": "Durdur",
    "running": "Spypaper çalışıyor",
    "stopping": "Açık sunucular kaydedilip kapatılıyor…",
}
LOCALES = Path(__file__).resolve().parents[2] / "src" / "locales"


def xml(text):
    for a, b in (("\\", "\\\\"), ("&", "&amp;"), ("<", "&lt;"), ("'", "\\'"), ('"', '\\"')):
        text = text.replace(a, b)
    return text


def write(res, folder, texts):
    (res / folder).mkdir(parents=True, exist_ok=True)
    rows = "".join(f'    <string name="{k}">{xml(v)}</string>\n' for k, v in texts.items())
    (res / folder / "strings.xml").write_text(f'<?xml version="1.0" encoding="utf-8"?>\n<resources>\n{rows}</resources>\n', "utf-8")


def main(res):
    write(res, "values-tr", TEXTS)
    for path in sorted(LOCALES.glob("[a-z]*.json")):
        t = json.loads(path.read_text("utf-8"))
        texts = {k: t[v] for k, v in TEXTS.items()}  # çevirisi olmayan metin derlemeyi durdurur
        lang, _, region = path.stem.partition("_")
        write(res, f"values-{lang}" + (f"-r{region}" if region else ""), texts)
        if lang == "en":
            write(res, "values", texts)  # desteklenmeyen diller


main(Path(sys.argv[1]))
