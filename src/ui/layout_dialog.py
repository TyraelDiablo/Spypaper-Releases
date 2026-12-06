"""Panel Düzeni: sunucu panelindeki sekmelerin sırası/görünürlüğü ve gösterge panelinin kartları."""
from PySide6.QtCore import Qt
from PySide6.QtWidgets import (
    QAbstractItemView, QCheckBox, QDialog, QGridLayout, QHBoxLayout, QLineEdit, QListWidget, QListWidgetItem, QSlider,
    QVBoxLayout,
)

from .i18n import t
from .widgets import button, label


class LayoutDialog(QDialog):
    def __init__(self, ctl, parent=None):
        super().__init__(parent)
        from .window import PAGES, page_order
        from .pages.dashboard import DASH_CARDS
        self.ctl, self.PAGES, self.DASH = ctl, PAGES, DASH_CARDS
        self.setWindowTitle(t("Panel Düzeni"))
        self.setMinimumWidth(620)
        v = QVBoxLayout(self)
        v.setContentsMargins(22, 18, 22, 16)
        v.setSpacing(10)
        v.addWidget(label("Panel Düzeni", "PageTitle"))

        cols = QHBoxLayout()
        cols.setSpacing(18)
        left = QVBoxLayout()
        left.addWidget(label("Sekmeler", "CardTitle"))
        left.addWidget(label("Sürükleyerek sırala, işareti kaldırarak gizle. Sekmeler kendi grupları içinde sıralanır; "
                             "ilk görünen sekme sunucu açılınca gelir. Bir sekmeyi seçip adını ve açıklamasını "
                             "değiştirebilirsin.", "Muted", wrap=True))
        self.pages = QListWidget()
        self.pages.setDragDropMode(QAbstractItemView.InternalMove)
        self.pages.setDefaultDropAction(Qt.MoveAction)
        self.pages.setMinimumHeight(300)
        self.pages.currentItemChanged.connect(self._select)
        left.addWidget(self.pages, 1)
        # seçili sekmenin adı ve açıklaması (boş bırakılırsa varsayılan)
        left.addWidget(label("Seçili sekmenin adı", "Muted"))
        self.name_edit = QLineEdit()
        self.name_edit.textEdited.connect(lambda txt: self._edit(self.names, txt))
        left.addWidget(self.name_edit)
        left.addWidget(label("Açıklama (sekmenin üzerine gelince görünür)", "Muted"))
        self.desc_edit = QLineEdit()
        self.desc_edit.textEdited.connect(lambda txt: self._edit(self.descs, txt))
        left.addWidget(self.desc_edit)
        cols.addLayout(left, 1)

        right = QVBoxLayout()
        right.addWidget(label("Gösterge paneli kartları", "CardTitle"))
        grid = QGridLayout()
        grid.setVerticalSpacing(6)
        self.cards = {}
        for i, (key, title) in enumerate(DASH_CARDS):
            cb = QCheckBox(t(title))
            cb.setCursor(Qt.PointingHandCursor)
            self.cards[key] = cb
            grid.addWidget(cb, i, 0)
        right.addLayout(grid)
        right.addSpacing(10)
        right.addWidget(label("Kenar çubuğu genişliği", "CardTitle"))
        right.addWidget(label("Kenar çubuğunun sağ kenarını fareyle sürükleyerek de değiştirebilirsin.", "Muted", wrap=True))
        from .window import NAV_WIDTH
        self.NAV_WIDTH = NAV_WIDTH
        self.nav_w = QSlider(Qt.Horizontal)
        self.nav_w.setRange(NAV_WIDTH[0], NAV_WIDTH[1])
        self.nav_w.setSingleStep(5)
        right.addWidget(self.nav_w)
        right.addStretch(1)
        cols.addLayout(right, 1)
        v.addLayout(cols, 1)

        bottom = QHBoxLayout()
        bottom.addWidget(button("Varsayılana Dön", "ghost", self.defaults))
        bottom.addStretch(1)
        bottom.addWidget(button("İptal", "ghost", self.reject))
        bottom.addWidget(button("Kaydet", "primary", self.save))
        v.addLayout(bottom)

        order, hidden = page_order(ctl.settings)
        self.names = dict(ctl.settings.get("page_names") or {})
        self.descs = dict(ctl.settings.get("page_descs") or {})
        try:
            self.nav_w.setValue(int(ctl.settings.get("nav_width") or NAV_WIDTH[2]))
        except (TypeError, ValueError):
            self.nav_w.setValue(NAV_WIDTH[2])
        self._fill(order, hidden, set(ctl.settings.get("dashboard_hidden") or []))

    def _fill(self, order, hidden, dash_hidden):
        from .window import GROUP_OF, GROUPS
        titles = {key: title for key, title, _ in GROUPS}
        self.pages.clear()
        for i in order:
            cls = self.PAGES[i]
            it = QListWidgetItem(self._text(cls, titles[GROUP_OF[cls]]))
            it.setData(Qt.UserRole, cls.__name__)
            it.setFlags(it.flags() | Qt.ItemIsUserCheckable | Qt.ItemIsDragEnabled)
            it.setCheckState(Qt.Unchecked if i in hidden else Qt.Checked)
            it.setData(Qt.UserRole + 1, titles[GROUP_OF[cls]])
            self.pages.addItem(it)
        for key, cb in self.cards.items():
            cb.setChecked(key not in dash_hidden)
        self.pages.setCurrentRow(0)

    def _text(self, cls, group):
        return "  ⋮⋮   " + t(group) + "  ·  " + (self.names.get(cls.__name__) or t(cls.title))

    def _cls(self, it):
        return next(c for c in self.PAGES if c.__name__ == it.data(Qt.UserRole))

    def _select(self, it, _prev=None):
        from .window import PAGE_DESC
        on = it is not None
        self.name_edit.setEnabled(on)
        self.desc_edit.setEnabled(on)
        if not on:
            return
        cls = self._cls(it)
        self.name_edit.setPlaceholderText(t(cls.title))
        self.name_edit.setText(self.names.get(cls.__name__, ""))
        self.desc_edit.setPlaceholderText(t(PAGE_DESC.get(cls.__name__, "")))
        self.desc_edit.setText(self.descs.get(cls.__name__, ""))

    def _edit(self, store, txt):
        it = self.pages.currentItem()
        if it is None:
            return
        key = it.data(Qt.UserRole)
        if txt.strip():
            store[key] = txt.strip()
        else:
            store.pop(key, None)
        it.setText(self._text(self._cls(it), it.data(Qt.UserRole + 1)))

    def defaults(self):
        self.names, self.descs = {}, {}
        self.nav_w.setValue(self.NAV_WIDTH[2])
        self._fill(list(range(len(self.PAGES))), set(), set())

    def save(self):
        items = [self.pages.item(i) for i in range(self.pages.count())]
        order = [it.data(Qt.UserRole) for it in items]
        hidden = [it.data(Qt.UserRole) for it in items if it.checkState() != Qt.Checked]
        if len(hidden) == len(order):
            from .msgbox import warning
            warning(self, t("Uyarı"), t("En az bir sekme görünür kalmalı."))
            return
        s = self.ctl.settings
        default = [c.__name__ for c in self.PAGES]
        s.set("page_order", [] if order == default else order)
        s.set("hidden_pages", hidden)
        s.set("dashboard_hidden", [k for k, cb in self.cards.items() if not cb.isChecked()])
        s.set("page_names", self.names)
        s.set("page_descs", self.descs)
        s.set("nav_width", self.nav_w.value())
        self.accept()
        self.ctl.rebuild_later()
