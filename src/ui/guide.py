"""Kullanım kılavuzu (aranabilir pencere) ve ilk açılış turu."""
from PySide6.QtCore import Qt
from PySide6.QtWidgets import QDialog, QHBoxLayout, QLineEdit, QListWidget, QListWidgetItem, QTextBrowser, QVBoxLayout

from core import N_
from .i18n import t
from .widgets import button, label, row

# (anahtar, başlık, [(alt başlık, metin)])  — anahtar: sayfa sınıfının adı ya da bölüm kimliği
SECTIONS = [
    ("start", N_("Başlarken"), [
        ("", N_("Spypaper, bilgisayarında Minecraft sunucusu kurup yönetmeni sağlar. Sol menüde sayfalar gruplanmıştır: "
                "Genel, Oyuncular, İçerik, Sunucu, Otomasyon ve Güvenlik. Bir sunucu seçince yalnızca o sunucuda "
                "kullanılabilen sayfalar görünür. Sayfa başlığının yanındaki ? düğmesi bu kılavuzun ilgili bölümünü açar.")),
    ]),
    ("general", N_("Genel"), [
        ("DashboardPage", N_("Sunucunun durumu, çevrimiçi oyuncular, TPS/MSPT, RAM ve işlemci kullanımı, son olaylar.")),
        ("ConsolePage", N_("Sunucu çıktısı çevrilmiş olarak görünür. Komut yazarken öneriler çıkar; tekrarlanan "
                           "satırlar tek satırda (×N) birleşir.")),
        ("LogsPage", N_("Eski log dosyalarını açar, arar ve çevirir.")),
        ("MapPage", N_("BlueMap ile dünyanın 3B haritası. Yapılar düğmesiyle oluşmuş köy, kale gibi yapıları "
                       "işaretleyebilirsin. Bedrock'ta harita yarım saatte bir yenilenir.")),
        ("EsploraPage", N_("Yapay zekâ yardımcısı. Hataları açıklar, çözüm önerir; / ile özel komutlar.")),
        ("NotesPage", N_("Sunucuya ait kendi notların.")),
    ]),
    ("players", N_("Oyuncular"), [
        ("PlayersPage", N_("Oyuncu listesi, envanter, zırh, Ender sandığı; can verme, ışınlama, oyun modu, operatör ve "
                           "izin listesi. Bedrock'tan Geyser ile gelen oyuncular · Bedrock etiketiyle görünür.")),
        ("BedrockPlayersPage", N_("Bedrock oyuncuları: Ziyaretçi, Üye, Operatör ve Özel yetki. Özel'de yetenekleri tek "
                                  "tek seçersin; dünyaya yazıldığı için sunucunun kapalı olması gerekir.")),
        ("TeamsPage", N_("Takım kurma ve renk, önek gibi ayarlar.")),
        ("AdminPage", N_("İzin listesi ve yasaklar; süreli yasak.")),
        ("BotsPage", N_("AFK çiftlikleri için sahte oyuncular; ölünce başladıkları yerde yeniden doğarlar.")),
    ]),
    ("content", N_("İçerik"), [
        ("PluginsPage", N_("Modrinth'ten eklenti ya da mod arayıp kur, güncelle, kapat. Uyumsuz olanlar uyarılır.")),
        ("BedrockAddonsPage", N_("Bedrock add-on'ları (davranış ve kaynak paketleri). CurseForge'dan kendi API anahtarınla "
                                 "indirebilirsin; Marketplace içerikleri şifreli olduğu için eklenemez.")),
        ("ModTransPage", N_("Modların dil dosyalarını çevir.")),
        ("ContentPage", N_("Kendi eşya, blok ve dokularını tasarla; 3B boyama ve kaynak paketi olarak dışa aktarma.")),
    ]),
    ("server", N_("Sunucu"), [
        ("SettingsPage", N_("server.properties açıklamalı bir form olarak; yapı yüksekliği, RAM, Java.")),
        ("BedrockSettingsPage", N_("Bedrock sunucusunun server.properties ayarları; zorluk, en fazla oyuncu ve izin "
                                   "listesi açıkken de hemen uygulanır.")),
        ("GeyserPage", N_("Geyser ve Floodgate'i tek tıkla kur; telefon, konsol ve Windows'taki Bedrock oyuncuları Java "
                          "sunucuna girebilsin. Bedrock portu (19132/UDP), giriş yöntemi ve isim öneki buradan ayarlanır.")),
        ("TunnelPage", N_("Modemde port açamıyorsan playit.gg tüneliyle arkadaşların genel bir adresle girer: playit'i indir, "
                          "hesabı tarayıcıda bağla, tünelleri hazırla, adresi kopyalayıp paylaş.")),
        ("ConfigsPage", N_("paper, purpur, bukkit gibi yapılandırma dosyalarını düzenle.")),
        ("FilesPage", N_("Sunucu klasöründe gez, dosya aç, düzenle.")),
        ("VelocityPage", N_("Velocity proxy'sine bağlı sunucuları yönet.")),
    ]),
    ("automation", N_("Otomasyon"), [
        ("MaintenancePage", N_("Yedek alma ve geri yükleme, bakım modu, haritayı dışa aktarma, chunk ön oluşturma.")),
        ("TasksPage", N_("Belirli saatlerde yeniden başlatma, yedek, duyuru ya da komut.")),
        ("DiscordPage", N_("Sunucu olaylarını Discord kanalına gönder, Discord'dan komut çalıştır.")),
    ]),
    ("security", N_("Güvenlik"), [
        ("GuardPage", N_("Şüpheli hareketleri izler ve işlem yapar.")),
        ("DangerPage", N_("Dünyayı sıfırlama, yedekten tam geri yükleme, sunucuyu silme. Kilitlidir; PIN ya da sunucu "
                          "adıyla açılır.")),
    ]),
    ("bedrock", N_("Java ile Bedrock farkları"), [
        ("", N_("Bedrock sunucusu yalnızca Vanilla'dır; mod ve eklenti yoktur, add-on vardır. Bedrock'ta Takımlar, "
                "Botlar, Eklentiler, Mod Dil Dosyaları, İçerik Editörü, Ayar Dosyaları ve Hile Koruması görünmez. "
                "Harita, dünyanın kopyası Java biçimine çevrilerek çizilir ve canlı değildir.")),
    ]),
    ("auth", N_("Panel girişi ve güvenlik"), [
        ("", N_("☰ menüsünden panel için şifre, güvenlik sorusu ya da kimlik doğrulama uygulaması (kurtarma kodlarıyla) "
                "açabilirsin. Uyku modu pencereyi PIN ile kilitler.")),
    ]),
    ("help", N_("Sorun mu var?"), [
        ("", N_("Esplora'ya sor ya da hatayı GitHub Issues'tan bildir.")),
    ]),
]


def _page_name(key):
    from .window import PAGES
    for cls in PAGES:
        if cls.__name__ == key:
            return t(cls.title) + (" (Bedrock)" if key.startswith("Bedrock") else "")
    return key


def section_of(page_cls_name):
    for sid, _title, items in SECTIONS:
        if any(k == page_cls_name for k, _ in items):
            return sid
    return "start"


def _html(sid):
    for s, title, items in SECTIONS:
        if s != sid:
            continue
        out = [f"<h2>{t(title)}</h2>"]
        for k, text in items:
            if k:
                out.append(f"<h3 id='{k}'>{_page_name(k)}</h3>")
            out.append(f"<p>{t(text)}</p>")
        return "".join(out)
    return ""


class GuideDialog(QDialog):
    def __init__(self, parent=None, page=None):
        super().__init__(parent)
        self.setWindowTitle(t("Kullanım Kılavuzu"))
        self.resize(860, 560)
        v = QVBoxLayout(self)
        v.addWidget(label("Kullanım Kılavuzu", "PageTitle"))
        self.search = QLineEdit()
        self.search.setPlaceholderText(t("Kılavuzda ara…"))
        self.search.textChanged.connect(self._filter)
        v.addWidget(self.search)
        h = QHBoxLayout()
        self.list = QListWidget()
        self.list.setFixedWidth(230)
        for sid, title, _ in SECTIONS:
            it = QListWidgetItem(t(title))
            it.setData(Qt.UserRole, sid)
            self.list.addItem(it)
        self.list.currentItemChanged.connect(lambda it, _p: it and self._show(it.data(Qt.UserRole)))
        self.view = QTextBrowser()
        self.view.setOpenExternalLinks(True)
        h.addWidget(self.list)
        h.addWidget(self.view, 1)
        v.addLayout(h, 1)
        v.addLayout(row(button("Turu Göster", "ghost", self._tour), None, button("Kapat", "primary", self.accept),
                        stretch_end=False))
        sid = section_of(page) if page else "start"
        for i in range(self.list.count()):
            if self.list.item(i).data(Qt.UserRole) == sid:
                self.list.setCurrentRow(i)
        if page:
            self.view.scrollToAnchor(page)

    def _show(self, sid):
        self.view.setHtml(_html(sid))

    def _filter(self, text):
        q = text.strip().lower()
        for i in range(self.list.count()):
            it = self.list.item(i)
            sid = it.data(Qt.UserRole)
            body = _html(sid).lower()
            it.setHidden(bool(q) and q not in body)
        if q:
            for i in range(self.list.count()):
                if not self.list.item(i).isHidden():
                    self.list.setCurrentRow(i)
                    break

    def _tour(self):
        TourDialog(self.parentWidget()).exec()


TOUR = [
    (N_("Sunucu ekle"), N_("\"Yeni Sunucu Oluştur\" ile sıfırdan bir sunucu kur (Paper, Purpur, Fabric, Forge, NeoForge, "
                           "Folia, Velocity ya da Bedrock) veya \"Var Olanı Ekle\" ile bilgisayarındaki bir sunucu "
                           "klasörünü seç.")),
    (N_("Başlat ve durdur"), N_("Üst çubuktaki düğmelerle sunucuyu açıp kapatırsın. Spypaper kapansa bile açık kalan "
                                "sunucuya sonra yeniden bağlanabilir.")),
    (N_("Canlı Konsol"), N_("Sunucunun yazdıkları burada, senin dilinde görünür. Alttaki kutuya komut yazarsın; Spypaper "
                            "yazarken komut önerir.")),
    (N_("Oyuncular"), N_("Çevrimiçi oyuncuları, envanterlerini ve konumlarını görürsün; operatör, izin listesi, atma ve "
                         "yasaklama buradan yapılır.")),
    (N_("Bakım ve Yedek"), N_("Dünyanın yedeğini al, zamanla otomatik yedekle, gerektiğinde geri yükle.")),
    (N_("Esplora"), N_("Takıldığın her şeyi sor. Esplora panelin tüm özelliklerini bilir; hataları açıklar ve çözüm "
                       "önerir. Kılavuza ☰ menüsünden ya da sayfa başlığındaki ? düğmesinden ulaşırsın.")),
]


class TourDialog(QDialog):
    def __init__(self, parent=None):
        super().__init__(parent)
        self.setWindowTitle(t("Spypaper'a hoş geldin"))
        self.setFixedWidth(520)
        self.i = 0
        v = QVBoxLayout(self)
        self.step = label("", "Muted")
        self.head = label("", "PageTitle")
        self.body = label("", wrap=True)
        self.body.setMinimumHeight(90)
        v.addWidget(self.step)
        v.addWidget(self.head)
        v.addWidget(self.body, 1)
        self.b_skip = button("Turu Atla", "flat", self.reject)
        self.b_back = button("Geri", "ghost", lambda: self._go(-1))
        self.b_next = button("İleri", "primary", lambda: self._go(1))
        v.addLayout(row(self.b_skip, None, self.b_back, self.b_next, stretch_end=False))
        self._render()

    def _go(self, d):
        if self.i + d >= len(TOUR):
            self.accept()
            return
        self.i = max(0, self.i + d)
        self._render()

    def _render(self):
        h, b = TOUR[self.i]
        self.step.setText(t("{n} / {total}", n=self.i + 1, total=len(TOUR)))
        self.head.setText(t(h))
        self.body.setText(t(b))
        self.b_back.setEnabled(self.i > 0)
        self.b_next.setText(t("Bitir") if self.i == len(TOUR) - 1 else t("İleri"))
