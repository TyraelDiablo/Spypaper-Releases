"""Port açmadan bağlanma: playit.gg tüneli (core.tunnel)."""
import threading
import webbrowser

from PySide6.QtCore import Signal
from PySide6.QtWidgets import QApplication, QCheckBox, QPlainTextEdit

from core import N_, tunnel as T
from .. import icons
from ..i18n import t
from ..widgets import Card, Page, ask, button, label, row


class TunnelPage(Page):
    scrollable = True
    title = N_("Port Açmadan Bağlan")
    done = Signal(object, str)
    logline = Signal(str)

    def __init__(self, app, bridge):
        super().__init__(app, bridge)
        self.busy = False
        self.stop_claim = threading.Event()
        self.addrs = {}

        intro = Card(N_("Arkadaşların port açmadan bağlansın"),
                     "Modemde port açamıyorsan (ör. CGNAT) ya da uğraşmak istemiyorsan, playit.gg ücretsiz bir tünelle "
                     "sunucuna genel bir adres verir. Java ve (Geyser kuruluysa) Bedrock oyuncuları bu adresle girer.")
        self.state = label("", "Muted", wrap=True)
        intro.add(self.state)
        self.btn_install = button("playit'i İndir", "primary", self.install)
        self.btn_claim = button("Hesabı Bağla", "primary", self.claim)
        self.btn_tunnels = button("Tünelleri Hazırla", "primary", self.tunnels)
        self.btn_start = button("Tüneli Başlat", "ghost", self.toggle)
        self.btn_unlink = button("Bağlantıyı Kes", "danger", self.unlink)
        intro.add(row(None, self.btn_unlink, self.btn_start, self.btn_tunnels, self.btn_claim, self.btn_install,
                      stretch_end=False))
        self.auto = QCheckBox(t("Sunucu başlarken tüneli de başlat"))
        self.auto.toggled.connect(self._auto)
        intro.add(self.auto)
        self.root.addWidget(intro)

        self.addr_card = Card(N_("Oyuncuların gireceği adres"), "")
        self.java_lbl = label("", wrap=True)
        self.be_lbl = label("", wrap=True)
        self.addr_card.add(row(self.java_lbl, None, button("Kopyala", "ghost", lambda: self.copy("java")),
                               stretch_end=False))
        self.addr_card.add(row(self.be_lbl, None, button("Kopyala", "ghost", lambda: self.copy("bedrock")),
                               stretch_end=False))
        self.premium = label(t("Adres ücretsiz sürümde rastgele verilir. Büyük ya da kalıcı bir sunucu için sabit, akılda kalan "
                               "bir adres istersen playit Premium ya da özel alan adı alıp playit.gg'de tünele bağlayabilirsin; "
                               "Spypaper yeni adresi kendisi gösterir."), "Muted", wrap=True)
        self.addr_card.add(self.premium)
        prem = button("playit Premium", "ghost", lambda: webbrowser.open("https://playit.gg/"))
        prem.setIcon(icons.icon("star", "#FFFFFF", 16))
        # playit'in kendi Premium düğme rengi (#13575c, playit.gg'den), her temada aynı: Spypaper'ın kendine ait bir Premium'u yok,
        # her özelliği ücretsiz; düğme yalnızca playit.gg'ye gider, Spypaper'ın renklerini taşımaz.
        prem.setStyleSheet("QPushButton { background:#13575C; color:#FFFFFF; border:none; border-radius:8px;"
                           " padding:6px 14px; font-weight:600; } QPushButton:hover { background:#1B737A; }")
        prem.setToolTip("https://playit.gg")
        self.addr_card.add(row(None, prem, stretch_end=False))
        self.root.addWidget(self.addr_card)

        logc = Card(N_("Tünel kaydı"), "playit'in çıktısı ve API yanıtları; bir sorun olursa buradan bakılır.")
        self.log = QPlainTextEdit()
        self.log.setReadOnly(True)
        self.log.setMaximumBlockCount(1000)
        self.log.setMinimumHeight(140)
        logc.add(self.log, 1)
        self.root.addWidget(logc, 1)

        self.done.connect(self._finished)
        self.logline.connect(self.log.appendPlainText)
        for line in T.agent.lines[-100:]:
            self.log.appendPlainText(line)

    # ------------------------------------------------------------------
    @property
    def path(self):
        return self.app.config.server_path

    def _soft(self):
        from core import software
        return software.current(self.path, self.app.config.get("jar_name") or "")[0]

    def _log(self, s):
        self.logline.emit(s)

    def on_show(self):
        inst, key, run = T.installed(), T.read_secret(), T.agent.running()
        if not inst:
            st = t("1. adım: playit programını indir (yaklaşık 10 MB, yönetici izni istemez).")
        elif not key:
            st = t("2. adım: playit hesabını bağla. Tarayıcıda playit.gg açılır; giriş yapıp (ya da ücretsiz hesap "
                   "açıp) bağlantıyı onayla. playit'in kullanım şartlarını orada sen kabul edersin.")
        elif not self.addrs:
            st = t("3. adım: tünelleri hazırla. Spypaper Java ve (Geyser kuruluysa) Bedrock için tünel oluşturur.")
        else:
            st = t("Tünel çalışıyor.") if run else t("Tünel hazır ama çalışmıyor. Başlat ya da sunucuyla birlikte başlasın.")
        self.state.setText(st)
        self.btn_install.setVisible(not inst)
        self.btn_claim.setVisible(inst and not key)
        self.btn_tunnels.setVisible(inst and bool(key))
        self.btn_start.setVisible(inst and bool(key))
        self.btn_start.setText(t("Tüneli Durdur") if run else t("Tüneli Başlat"))
        self.btn_unlink.setVisible(bool(key))
        self.auto.blockSignals(True)
        self.auto.setChecked(bool(self.app.config.get("tunnel_auto")))
        self.auto.blockSignals(False)
        self.auto.setVisible(bool(key))
        self.addr_card.setVisible(bool(self.addrs))
        ja, ba = self.addrs.get("java"), self.addrs.get("bedrock")
        self.java_lbl.setText(t("Java: {a}", a=ja or t("adres henüz atanmadı, biraz sonra Tünelleri Hazırla'ya tekrar bas")))
        self.be_lbl.setText(t("Bedrock: {a}", a=ba) if ba else t("Bedrock: Geyser kurulu değil"))
        self.java_lbl.setVisible("java" in self.addrs or not ba)
        for b in (self.btn_install, self.btn_claim, self.btn_tunnels, self.btn_start, self.btn_unlink):
            b.setEnabled(not self.busy and not self.read_only())

    def _run(self, what, fn):
        if self.busy:
            return
        self.busy = True
        self.on_show()

        def work():
            try:
                self.done.emit(fn(), what)
            except Exception as e:
                self.done.emit(e, what)
        threading.Thread(target=work, daemon=True).start()

    def _finished(self, res, what):
        self.busy = False
        if isinstance(res, Exception):
            msg = t(str(res)) if isinstance(res, T.TunnelError) else str(res)
            self._log(f"! {what}: {msg}")
            self.error(t("Tünel: {e}", e=msg))
        elif what == "install":
            self.info(t("playit {v} indirildi.", v=res))
        elif what == "claim" and res:
            self.info(t("playit hesabı bağlandı."))
            self.tunnels()
            return
        elif what == "tunnels":
            self.addrs = res or {}
            if not T.agent.running():
                self._start()
        self.on_show()

    # ------------------------------------------------------------------
    def install(self):
        self._run("install", lambda: T.install(log=self._log))

    def claim(self):
        svc = T.service_binary()
        if svc:                                      # kurulu playit hizmeti: anahtarı hizmetin kendisi alsın
            from core import playit as PL
            import time
            lk = PL.Linker(svc, webbrowser.open)
            lk.start()
            self.info(t("Tarayıcıda playit.gg açıldı. Giriş yapıp bağlantıyı onayla; Spypaper onayı kendisi algılar.\n\n"
                        "Açılmadıysa bu adresi kendin aç:\n{url}", url="https://playit.gg/claim"))

            def wait():
                while lk.state in ("wait", "url"):
                    time.sleep(1)
                if lk.state != "done":
                    raise T.TunnelError(lk.msg or "playit setup")
                return True
            self._run("claim", wait)
            return
        code, url = T.new_claim()
        self._log(f"claim: {url}")
        webbrowser.open(url)
        self.info(t("Tarayıcıda playit.gg açıldı. Giriş yapıp bağlantıyı onayla; Spypaper onayı kendisi algılar.\n\n"
                    "Açılmadıysa bu adresi kendin aç:\n{url}", url=url))
        self.stop_claim.clear()
        self._run("claim", lambda: T.claim_wait(code, self.stop_claim, log=self._log))

    def tunnels(self):
        ports = T.local_ports(self.path, self._soft())
        self._log(f"ports: {ports}")
        self._run("tunnels", lambda: T.ensure_tunnels(T.read_secret(), ports, log=self._log))

    def _start(self):
        try:
            T.agent.start(log=self._log)
        except T.TunnelError as e:
            self.error(t("Tünel: {e}", e=t(str(e))))

    def toggle(self):
        if T.agent.running():
            T.agent.stop()
        else:
            self._start()
        self.on_show()

    def unlink(self):
        if not ask(self, t("playit bağlantısı kesilsin mi? Tünel durur ve bu bilgisayardaki playit anahtarı silinir. "
                           "Tünelleri playit.gg hesabından ayrıca silebilirsin."), t("Onay")):
            return
        T.agent.stop()
        T.forget_secret()
        self.addrs = {}
        self.on_show()

    def _auto(self, on):
        self.app.config.set("tunnel_auto", bool(on))
        self.app.config.save()

    def copy(self, kind):
        a = self.addrs.get(kind)
        if a:
            QApplication.clipboard().setText(a)
            self.state.setText(t("Kopyalandı: {a}", a=a))
