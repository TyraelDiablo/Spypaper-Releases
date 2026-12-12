"""Oyundan Al: kullanıcının kendi Minecraft Java kurulumundaki eşya dokularından birini seçtirir."""
from PySide6.QtCore import QSize, Qt
from PySide6.QtGui import QColor, QIcon, QImage, QPixmap
from PySide6.QtWidgets import (QComboBox, QDialog, QFileDialog, QHBoxLayout, QLineEdit, QListView, QListWidget,
                               QListWidgetItem, QVBoxLayout)

from core import N_, itemtex as gamefiles
from .i18n import t
from .widgets import button, label

NOTICE = N_("Spypaper Minecraft'ın oyun dosyalarını içermez ve dağıtmaz. Orijinal dokular (ör. oyundaki plaklar) "
          "yalnızca bu bilgisayarda kurulu Minecraft Java'dan okunur; Minecraft'ı olmayan biri orijinal dokuları "
          "kullanamaz, Spypaper'ın kendi şablonlarını ya da kendi çizimini kullanabilir.")


def to_grid(png):
    """PNG -> 16×16 renk ızgarası (canlandırmalı dokularda ilk kare; yarı saydamlar eşikle)."""
    img = QImage.fromData(png)
    if img.isNull():
        return None
    w = img.width()
    if img.height() > w:                      # canlandırmalı doku: dikey kareler
        img = img.copy(0, 0, w, w)
    if w != 16:
        img = img.scaled(16, 16, Qt.IgnoreAspectRatio, Qt.FastTransformation)
    img = img.convertToFormat(QImage.Format_ARGB32)
    out = []
    for y in range(16):
        row = []
        for x in range(16):
            c = QColor(img.pixelColor(x, y))
            row.append(QColor(c.red(), c.green(), c.blue()).name() if c.alpha() >= 128 else None)
        out.append(row)
    return out


class GameTextureDialog(QDialog):
    def __init__(self, kind, parent=None):
        super().__init__(parent)
        self.kind, self.grid, self.items = kind, None, []
        self.setWindowTitle(t("Oyundan Al"))
        self.resize(560, 520)
        v = QVBoxLayout(self)
        v.addWidget(label(NOTICE, "Muted", wrap=True))
        h = QHBoxLayout()
        self.jar = QComboBox()
        for p in gamefiles.client_jars():
            self.jar.addItem(gamefiles.label(p), p)
        self.jar.currentIndexChanged.connect(self._load)
        h.addWidget(self.jar, 1)
        h.addWidget(button("Jar Seç...", "ghost", self._pick))
        v.addLayout(h)
        self.search = QLineEdit()
        self.search.setPlaceholderText(t("Ara (ör. music_disc, sword, apple)"))
        self.search.textChanged.connect(self._filter)
        v.addWidget(self.search)
        self.list = QListWidget()
        self.list.setViewMode(QListView.IconMode)
        self.list.setIconSize(QSize(48, 48))
        self.list.setGridSize(QSize(120, 78))
        self.list.setResizeMode(QListView.Adjust)
        self.list.setMovement(QListView.Static)
        self.list.itemDoubleClicked.connect(lambda _it: self._take())
        v.addWidget(self.list, 1)
        self.status = label("", "Muted", wrap=True)
        v.addWidget(self.status)
        b = QHBoxLayout()
        b.addStretch(1)
        b.addWidget(button("Vazgeç", "ghost", self.reject))
        b.addWidget(button("Taslak Olarak Yükle", "primary", self._take))
        v.addLayout(b)
        self._load()

    def _pick(self):
        p, _ = QFileDialog.getOpenFileName(self, t("Minecraft istemci jar'ını seç"), "", "Minecraft (*.jar)")
        if not p:
            return
        if not gamefiles.has_textures(p):
            self.status.setText(t("Bu jar'da eşya dokusu yok. .minecraft\\versions\\<sürüm>\\<sürüm>.jar dosyasını seç."))
            return
        self.jar.addItem(gamefiles.label(p), p)
        self.jar.setCurrentIndex(self.jar.count() - 1)

    def _load(self, *_):
        self.list.clear()
        jar = self.jar.currentData()
        if not jar:
            self.status.setText(t("Bu bilgisayarda Minecraft Java bulunamadı. Minecraft'ı bir kez açıp bir sürüm "
                                  "indirdiysen \"Jar Seç...\" ile istemci jar'ını gösterebilirsin."))
            return
        try:
            self.items = gamefiles.item_textures(jar, self.kind)
        except Exception as e:                       # bozuk/eksik jar
            self.status.setText(t("Jar okunamadı: {e}", e=str(e)))
            return
        for name, png in self.items:
            pm = QPixmap.fromImage(QImage.fromData(png).copy(0, 0, 16, 16).scaled(48, 48, Qt.KeepAspectRatio,
                                                                                  Qt.FastTransformation))
            it = QListWidgetItem(QIcon(pm), name)
            it.setData(Qt.UserRole, png)
            self.list.addItem(it)
        self.status.setText(t("{n} doku bulundu.", n=len(self.items)))
        self._filter(self.search.text())

    def _filter(self, text):
        q = text.strip().lower()
        for i in range(self.list.count()):
            it = self.list.item(i)
            it.setHidden(bool(q) and q not in it.text().lower())

    def _take(self):
        it = self.list.currentItem()
        if it is None:
            return
        self.grid = to_grid(it.data(Qt.UserRole))
        if self.grid is not None:
            self.accept()
