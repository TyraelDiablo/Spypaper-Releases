"""Ctrl+F arama çubuğu: bir QPlainTextEdit içinde metin arar, tüm eşleşmeleri boyar, ileri/geri gezer.

Kullanım: bar = FindBar(editor, parent_page); layout'a eklenir (gizli başlar); Ctrl+F açar, Esc kapatır,
Enter sonraki, Shift+Enter önceki. Metin değiştikçe (yeni log satırı) sayaç güncellenir.
"""
from PySide6.QtCore import Qt, QTimer
from PySide6.QtGui import QColor, QKeySequence, QShortcut, QTextCharFormat, QTextCursor, QTextDocument
from PySide6.QtWidgets import QCheckBox, QHBoxLayout, QLabel, QLineEdit, QPushButton, QTextEdit, QWidget

from . import icons
from .i18n import t
from .theme import TOKENS

MAX_MARKS = 2000          # çok büyük konsolda boyama sınırı (sayım yine tam)


def _icon_btn(name, tip, slot):
    b = QPushButton()
    b.setIcon(icons.icon(name, None, 16))
    b.setObjectName("IconButton")
    b.setCursor(Qt.PointingHandCursor)
    b.setToolTip(tip)
    b.setFocusPolicy(Qt.NoFocus)
    b.clicked.connect(slot)
    return b


class _Edit(QLineEdit):
    def __init__(self, bar):
        super().__init__()
        self.bar = bar

    def keyPressEvent(self, e):
        if e.key() in (Qt.Key_Return, Qt.Key_Enter):
            self.bar.step(-1 if e.modifiers() & Qt.ShiftModifier else 1)
            return
        if e.key() == Qt.Key_Escape:
            self.bar.close_bar()
            return
        super().keyPressEvent(e)


class FindBar(QWidget):
    def __init__(self, editor, shortcut_parent=None):
        super().__init__()
        self.editor = editor
        self.matches, self.cur = [], -1
        lay = QHBoxLayout(self)
        lay.setContentsMargins(0, 0, 0, 0)
        lay.setSpacing(6)
        ic = QLabel()
        ic.setPixmap(icons.pixmap("search", TOKENS.get("text_muted", "#888"), 16))
        self.edit = _Edit(self)
        self.edit.setPlaceholderText(t("Konsolda ara…  (Enter: sonraki · Shift+Enter: önceki · Esc: kapat)"))
        self.edit.textChanged.connect(lambda _=None: self.refresh())
        self.case = QCheckBox(t("Büyük/küçük harf"))
        self.case.setFocusPolicy(Qt.NoFocus)
        self.case.toggled.connect(lambda _=None: self.refresh())
        self.count = QLabel("")
        self.count.setStyleSheet(f"color:{TOKENS['text_muted']};")
        self.count.setMinimumWidth(70)
        lay.addWidget(ic)
        lay.addWidget(self.edit, 1)
        lay.addWidget(self.count)
        lay.addWidget(self.case)
        lay.addWidget(_icon_btn("chevron-up", t("Önceki"), lambda: self.step(-1)))
        lay.addWidget(_icon_btn("chevron-down", t("Sonraki"), lambda: self.step(1)))
        lay.addWidget(_icon_btn("x", t("Kapat"), self.close_bar))
        self.hide()
        sc = QShortcut(QKeySequence.Find, shortcut_parent or editor)
        sc.setContext(Qt.WidgetWithChildrenShortcut)
        sc.activated.connect(self.open_bar)
        # Yeni satırlar gelince sayacı topluca güncelle (her satırda değil)
        self._t = QTimer(self, singleShot=True, interval=300)
        self._t.timeout.connect(lambda: self.refresh(keep=True))
        editor.document().contentsChanged.connect(lambda: self.isVisible() and self.edit.text() and self._t.start())

    def open_bar(self):
        sel = self.editor.textCursor().selectedText()
        if sel and " " not in sel:
            self.edit.setText(sel)
        self.show()
        self.edit.setFocus()
        self.edit.selectAll()
        self.refresh()

    def close_bar(self):
        self.hide()
        self.editor.setExtraSelections([])
        self.editor.setFocus()

    def _flags(self):
        return QTextDocument.FindCaseSensitively if self.case.isChecked() else QTextDocument.FindFlag(0)

    def refresh(self, keep=False):
        q = self.edit.text()
        doc = self.editor.document()
        old = self.matches[self.cur] if keep and 0 <= self.cur < len(self.matches) else None
        self.matches = []
        if q:
            c = QTextCursor(doc)
            while True:
                c = doc.find(q, c, self._flags())
                if c.isNull():
                    break
                self.matches.append((c.selectionStart(), c.selectionEnd()))
        if old in self.matches:
            self.cur = self.matches.index(old)
        elif self.matches:
            # en alttaki (en yeni) eşleşmeden başla: konsolda son olan genelde aranan
            self.cur = len(self.matches) - 1 if not keep else min(max(self.cur, 0), len(self.matches) - 1)
        else:
            self.cur = -1
        self._paint(move=not keep)

    def step(self, d):
        if not self.matches:
            self.refresh()
            return
        self.cur = (self.cur + d) % len(self.matches)
        self._paint(move=True)

    def _paint(self, move):
        q = self.edit.text()
        bad = bool(q) and not self.matches
        self.edit.setStyleSheet(f"color:{TOKENS.get('danger', '#e5484d')};" if bad else "")
        self.count.setText(f"{self.cur + 1}/{len(self.matches)}" if self.matches
                           else (t("Bulunamadı") if q else ""))
        doc = self.editor.document()
        sels = []
        allf = QTextCharFormat()
        allf.setBackground(QColor(TOKENS.get("accent", "#f5a623")).darker(160))
        curf = QTextCharFormat()
        curf.setBackground(QColor(TOKENS.get("accent", "#f5a623")))
        curf.setForeground(QColor(TOKENS.get("text_on_accent", "#000000")))
        lo = max(0, self.cur - MAX_MARKS // 2)
        for i, (a, b) in enumerate(self.matches[lo:lo + MAX_MARKS], lo):
            s = QTextEdit.ExtraSelection()
            s.cursor = QTextCursor(doc)
            s.cursor.setPosition(a)
            s.cursor.setPosition(b, QTextCursor.KeepAnchor)
            s.format = curf if i == self.cur else allf
            sels.append(s)
        self.editor.setExtraSelections(sels)
        if move and 0 <= self.cur < len(self.matches):
            c = QTextCursor(doc)
            c.setPosition(self.matches[self.cur][0])
            self.editor.setTextCursor(c)
            self.editor.centerCursor()
