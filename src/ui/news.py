"""Yeni sürümün ilk açılışında BİR KEZ gösterilen pencere: neler değişti + sorumluluk reddi.

Kullanıcının onayına bağlı bir şey yoktur (GPL-3.0 programı çalıştırmak için kabul istemez);
pencere nasıl kapatılırsa kapatılsın bir daha açılmaz. Yeni sürümde NEWS_VERSION ve NEWS güncellenir.
"""
import webbrowser

from PySide6.QtWidgets import QDialog, QFrame, QVBoxLayout

from core import N_
from .i18n import t
from .theme import TOKENS, rgba
from .widgets import button, label, row

NEWS_VERSION = "3.0"
RELEASES_URL = "https://github.com/TyraelDiablo/Spypaper-Releases/releases"
NEWS = [
    N_("Port açmadan bağlanma: oyuncular modem ayarı olmadan, playit.gg tüneliyle girebilir."),
    N_("Google Drive yedeği: dünya yedekleri kendi Drive hesabına da yüklenebilir."),
    N_("Bot İzleme, Velocity Ağ Durumu ve Kasma Analizi (spark)."),
    N_("Bedrock İçerik Editörü: alet, yiyecek, tarif ve blok ekle."),
    N_("Yeni hazır haritalar: Parkur Merkezi ve 500 blokluk aşamalarıyla Tek Blok."),
    N_("Daha az sekme, düzenlenebilir kenar çubuğu ve ayarlanabilir arayüz ölçeği."),
    N_("Başlat, Durdur, Yeniden Başlat ve Güncelle artık simge. Adını görmek için imleci üzerine getir."),
]
DISCLAIMER = [
    N_("Spypaper olduğu gibi, hiçbir garanti verilmeden sunulur ve kullanımı kendi sorumluluğundadır. Yasaların izin "
       "verdiği ölçüde geliştirici; dünya kaybı, sunucu çökmesi ya da veri kaybından sorumlu tutulamaz. Önemli "
       "işlemlerden önce yedek al."),
    N_("Spypaper yapay zeka yardımıyla geliştirildi; kodda ve çevirilerde hata olabilir."),
]


def should_show(settings):
    return settings.get("news_seen") != NEWS_VERSION


class NewsDialog(QDialog):
    def __init__(self, parent=None):
        super().__init__(parent)
        self.setWindowTitle("Spypaper " + NEWS_VERSION)
        self.setFixedWidth(600)
        v = QVBoxLayout(self)
        v.setContentsMargins(24, 20, 24, 18)
        v.setSpacing(10)
        v.addWidget(label(t("Spypaper {v} ile gelenler", v=NEWS_VERSION), "PageTitle", raw=True))
        for n in NEWS:
            v.addWidget(label("•  " + t(n), wrap=True, raw=True))
        v.addSpacing(6)
        box = QFrame()
        box.setObjectName("NewsWarn")
        box.setStyleSheet(f"QFrame#NewsWarn {{ background: {rgba(TOKENS['warn'], 0.10)}; border-radius: 8px;"
                          f" border: 1px solid {rgba(TOKENS['warn'], 0.38)}; }}")
        b = QVBoxLayout(box)
        b.setContentsMargins(14, 12, 14, 12)
        b.setSpacing(6)
        b.addWidget(label("Sorumluluk reddi", "CardTitle"))
        for d in DISCLAIMER:
            b.addWidget(label(d, wrap=True))
        v.addWidget(box)
        v.addWidget(label("Devam ederek bu uyarıyı okuduğunu onaylarsın.", "Muted", wrap=True))
        ok = button("Devam", "primary", self.accept)
        ok.setDefault(True)
        v.addLayout(row(button("Sürüm notları", "flat", lambda: webbrowser.open(RELEASES_URL)), None, ok,
                        stretch_end=False))
