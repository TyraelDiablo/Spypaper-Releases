"""Bedrock Bağlantısı: GeyserMC + Floodgate ile Bedrock oyuncularının Java sunucusuna girmesi."""
import os
import threading

from PySide6.QtCore import Signal
from PySide6.QtWidgets import QComboBox, QGridLayout, QLineEdit, QSpinBox

from core import N_, geyser as G
from ..i18n import t
from ..widgets import Card, Page, ask, button, label, row

AUTH = [("floodgate", N_("Floodgate (Xbox hesabıyla, Java hesabı gerekmez)")),
        ("online", N_("Java hesabı gerekli (Bedrock oyuncusu ayrıca Java hesabıyla giriş yapar)")),
        ("offline", N_("Doğrulama yok (yalnızca güvenli yerel ağlar için)"))]


class GeyserPage(Page):
    title = N_("Bedrock Bağlantısı")
    done = Signal(object, str)

    def __init__(self, app, bridge):
        super().__init__(app, bridge)
        intro = Card(N_("Bedrock oyuncuları bu sunucuya girebilsin"),
                     "GeyserMC, telefon, konsol ve Windows'taki Bedrock oyuncularının Java sunucusuna bağlanmasını sağlar. "
                     "Floodgate ile Bedrock oyuncuları Java hesabı olmadan, Xbox hesaplarıyla girer.")
        self.state = label("", "Muted", wrap=True)
        self.btn_install = button("Geyser'ı Kur", "primary", self.install)
        self.btn_remove = button("Kaldır", "danger", self.remove)
        intro.add(self.state)
        intro.add(row(None, self.btn_remove, self.btn_install, stretch_end=False))
        self.root.addWidget(intro)

        self.form = Card(N_("Ayarlar"), "Geyser ve Floodgate ayarları ilk açılıştan sonra oluşur. "
                                         "Değişiklikler sunucu yeniden başlayınca geçerli olur.")
        g = QGridLayout()
        g.setHorizontalSpacing(14)
        g.setVerticalSpacing(8)
        g.setColumnStretch(2, 1)
        self.port = QSpinBox()
        self.port.setRange(1, 65535)
        self.auth = QComboBox()
        for k, n in AUTH:
            self.auth.addItem(t(n), k)
        self.motd1, self.motd2, self.prefix = QLineEdit(), QLineEdit(), QLineEdit()
        self.prefix.setMaxLength(16)
        rows = [
            (N_("Bedrock portu"), self.port, N_("UDP portu; varsayılan 19132. Bir üstündeki port (ör. 19133) de yeni bağlantı yöntemi (NetherNet) için kullanılır. Modemde ya da Playit'te ikisini de UDP olarak aç.")),
            (N_("Giriş yöntemi"), self.auth, N_("Floodgate önerilir: Bedrock oyuncuları Java hesabı olmadan girer.")),
            (N_("Sunucu adı (1. satır)"), self.motd1, N_("Bedrock'un sunucu listesinde görünen üst satır.")),
            (N_("Sunucu adı (2. satır)"), self.motd2, N_("Bedrock'un sunucu listesinde görünen alt satır.")),
            (N_("Bedrock isim öneki"), self.prefix, N_("Bedrock oyuncularının adının başına eklenir (ör. \".\"); Java oyuncularıyla "
                                                 "aynı adı taşıyanlar karışmaz. İzin listesine ve yasaklara bu önekle yaz.")),
        ]
        for r, (name, w, desc) in enumerate(rows):
            g.addWidget(label(t(name)), r, 0)
            g.addWidget(w, r, 1)
            g.addWidget(label(t(desc), "Muted", wrap=True), r, 2)
        self.form.add(g)
        self.form.add(row(None, button("Kaydet", "primary", self.save), stretch_end=False))
        self.root.addWidget(self.form)

        self.net = Card(N_("Velocity ağı"), "Proxy'de Floodgate varsa, arka sunucularda da aynı anahtar (key.pem) olmalı; "
                                             "yoksa Bedrock oyuncuları arka sunuculara giremez.")
        self.net.add(row(None, button("Anahtarı Arka Sunuculara Kopyala", "ghost", self.share), stretch_end=False))
        self.root.addWidget(self.net)

        self.addr = Card(N_("Bedrock oyuncuları nasıl bağlanır?"), "")
        self.addr_label = label("", wrap=True)
        self.addr.add(self.addr_label)
        self.addr.add(row(None, button("Modemde UDP Portunu Aç (UPnP)", "ghost", self.open_port), stretch_end=False))
        self.root.addWidget(self.addr)
        self.root.addStretch(1)
        self.done.connect(self._finished)
        self.busy = False

    # ------------------------------------------------------------------
    @property
    def path(self):
        return self.app.config.server_path

    def _soft(self):
        from core import software
        key, mc, _ = software.current(self.path, self.app.config.get("jar_name") or "")
        return key, mc

    def on_show(self):
        key, mc = self._soft()
        st = G.status(self.path, key)
        if not st.get("supported"):
            self.state.setText(t("Geyser bu sunucu yazılımında çalışmaz. Paper, Purpur, Folia, Fabric, NeoForge ya da "
                                 "Velocity kullan."))
            for w in (self.btn_install, self.btn_remove, self.form, self.net, self.addr):
                w.setVisible(False)
            return
        installed = bool(st.get("geyser"))
        self.btn_install.setVisible(True)
        self.btn_install.setText(t("Güncelle") if installed else t("Geyser'ı Kur"))
        self.btn_install.setEnabled(not self.busy)
        self.btn_remove.setVisible(installed)
        parts = []
        if installed:
            parts.append(t("Kurulu: {f}", f=os.path.basename(st["geyser"])))
            parts.append(t("Floodgate: {f}", f=os.path.basename(st["floodgate"])) if st.get("floodgate")
                         else t("Floodgate kurulu değil."))
            if not st.get("geyser_config"):
                parts.append(t("Ayarların oluşması için sunucuyu bir kez başlat."))
        else:
            parts.append(t("Geyser kurulu değil. Kurulum GeyserMC'nin resmi sitesinden yapılır."))
        self.state.setText("\n".join(parts))
        self.form.setVisible(installed)
        has_cfg = bool(st.get("geyser_config"))
        self.form.setEnabled(has_cfg)
        self.port.setValue(int(st.get("port") or G.BEDROCK_PORT) if str(st.get("port") or "").isdigit() else G.BEDROCK_PORT)
        i = self.auth.findData(st.get("auth") or "floodgate")
        self.auth.setCurrentIndex(max(i, 0))
        self.motd1.setText(st.get("motd1") or "")
        self.motd2.setText(st.get("motd2") or "")
        self.prefix.setText(st.get("prefix") or "")
        self.prefix.setEnabled(bool(st.get("floodgate_config")))
        self.net.setVisible(installed and key == "velocity")
        self.addr.setVisible(installed)
        port = self.port.value()
        self.addr_label.setText(t(
            "Bedrock'ta Oyna > Sunucular > Sunucu Ekle'ye gir. Adres olarak bu bilgisayarın IP adresini (aynı ağdaysan yerel "
            "IP, dışarıdansa dış IP ya da Playit adresi), port olarak {port} yaz. Dışarıdan bağlanılacaksa {port} portunu "
            "modemde ya da Playit'te UDP olarak açman gerekir.", port=port))

    # ------------------------------------------------------------------
    def install(self):
        if self.read_only() or self.busy:
            return
        key, mc = self._soft()
        contact = self.app.config.settings.get("update_contact") or ""
        self.busy = True
        self.btn_install.setEnabled(False)
        self.state.setText(t("İndiriliyor…"))

        def work():
            try:
                self.done.emit(G.install(self.path, key, mc, contact), "install")
            except Exception as e:
                self.done.emit(e, "install")
        threading.Thread(target=work, daemon=True).start()

    def _finished(self, res, what):
        self.busy = False
        if isinstance(res, Exception):
            msg = t(res.msg, **res.kw) if isinstance(res, G.GeyserError) else str(res)
            self.error(t("Geyser: {e}", e=msg))
        elif what == "port":
            self.info(res)
        elif what == "install":
            if res:
                self.info(t("Kuruldu: {list}. Sunucuyu yeniden başlatınca Bedrock oyuncuları girebilir.", list=", ".join(res)))
            else:
                self.info(t("Geyser ve Floodgate zaten güncel."))
        self.on_show()

    def remove(self):
        if self.read_only():
            return
        if not ask(self, t("Geyser ve Floodgate kaldırılsın mı? Ayar klasörleri silinmez."), t("Onay")):
            return
        key, _ = self._soft()
        G.uninstall(self.path, key)
        self.on_show()

    def save(self):
        if self.read_only():
            return
        key, _ = self._soft()
        from ..i18n import current
        vals = {"port": str(self.port.value()), "auth": self.auth.currentData(),
                # Geyser 2.12 varsayılanı yalnızca NetherNet; elle eklenen sunucular (IP + port) RakNet ile de
                # girebilsin diye ikisi birden açılır, NetherNet ayrı bir UDP portu kullanır
                "transport": "both", "webrtc": str(self.port.value() + 1),
                "locale": G.LOCALES.get(current(), "system"),     # Geyser konsolu panel dilinde yazsın
                "motd1": self.motd1.text(), "motd2": self.motd2.text()}
        if self.prefix.isEnabled():
            vals["prefix"] = self.prefix.text()
        if G.write_settings(self.path, key, vals):
            self.info(t("Kaydedildi. Değişiklikler sunucu yeniden başlayınca geçerli olur."))
        else:
            self.info(t("Değişiklik yok."))
        self.on_show()

    def open_port(self):
        from core import portmap
        port = self.port.value()
        self.state.setText(t("Modemde {port}/UDP portu açılıyor…", port=port))

        def work():
            try:
                m = portmap.Mapping(port, protocol="UDP")
                m.add()
                self.done.emit(t("Modemde {port}/UDP portu açıldı. Dış IP: {ip}", port=port, ip=m.external_ip or "?"), "port")
            except Exception as e:
                self.done.emit(e, "port")
        threading.Thread(target=work, daemon=True).start()

    def share(self):
        from core import velocity as V
        from core.config import is_proxy
        try:
            addrs = set(V.load(self.path)["servers"].values())
        except Exception as e:
            self.error(str(e))
            return
        backends = []
        for p in self.window().settings.servers():
            if is_proxy(p.server_path):
                continue
            try:
                if f"127.0.0.1:{V.backend_port(p.server_path)}" in addrs:
                    backends.append(p.server_path)
            except Exception:
                pass
        if not backends:
            self.info(t("Ağda Spypaper'a kayıtlı arka sunucu bulunamadı."))
            return
        try:
            n = G.share_key(self.path, backends)
        except G.GeyserError as e:
            self.error(t(e.msg, **e.kw))
            return
        self.info(t("Anahtar {n} arka sunucuya kopyalandı. Arka sunuculara da Floodgate kurulu olmalı.", n=n))
