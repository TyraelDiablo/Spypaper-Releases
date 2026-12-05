"""Gösterge Paneli: Kasma Analizi (spark) kartı."""
import threading
import webbrowser

from PySide6.QtCore import QTimer, Signal
from PySide6.QtWidgets import QApplication

from core import N_, spark as S
from .i18n import t
from .widgets import Card, button, label, row

PROFILE_SECONDS = 60


class SparkCard(Card):
    done = Signal(object)

    def __init__(self, page):
        super().__init__(N_("Kasma Analizi (spark)"),
                         N_("Sunucu neden kasıyor? spark 60 saniye ölçer; hangi mod, eklenti, varlık ya da chunk'ın zaman "
                         "yediğini gösteren bir rapor bağlantısı verir, Esplora da sonucu sade dille yorumlar."))
        self.page = page
        self.app = page.app
        self.state = label("", "Muted", wrap=True)
        self.add(self.state)
        self.btn_install = button("spark'ı Kur", "primary", self.install)
        self.btn_run = button("Kasmayı Ölç (60 sn)", "primary", self.run)
        self.btn_open = button("Raporu Aç", "ghost", lambda: self.url and webbrowser.open(self.url))
        self.btn_copy = button("Bağlantıyı Kopyala", "ghost", lambda: self.url and QApplication.clipboard().setText(self.url))
        self.btn_ask = button("Esplora'ya Yorumlat", "ghost", self.ask)
        self.add(row(self.btn_install, self.btn_run, self.btn_open, self.btn_copy, self.btn_ask, None, stretch_end=False))
        self.add(label(t("Not: spark raporu spark.lucko.me'ye yüklenir; bağlantıyı bilen görebilir. Raporda oyuncu "
                         "verisi değil, yalnızca performans verisi bulunur."), "Muted", wrap=True))
        self.url, self.health, self.busy, self._collect = "", [], False, None
        self.done.connect(self._installed)
        page.bridge.line.connect(self._line)
        self._t = QTimer(self, singleShot=True)
        self._t.timeout.connect(self._finish)
        self.refresh()

    def _soft(self):
        from core import software
        key, mc, _ = software.current(self.app.config.server_path, self.app.config.get("jar_name") or "")
        return key, mc

    def refresh(self):
        key, mc = self._soft()
        if not S.supported(key):
            self.state.setText(t("spark bu sunucu yazılımında yok (Paper, Purpur, Folia, Fabric, NeoForge ya da Forge gerekir)."))
            for b in (self.btn_install, self.btn_run, self.btn_open, self.btn_copy, self.btn_ask):
                b.hide()
            return
        inst = S.installed(self.app.config.server_path, key, mc)
        running = self.app.server.is_running
        self.btn_install.setVisible(not inst)
        self.btn_run.setVisible(inst)
        self.btn_run.setEnabled(inst and running and not self.busy)
        for b in (self.btn_open, self.btn_copy):
            b.setVisible(bool(self.url))
        self.btn_ask.setVisible(bool(self.health or self.url))
        if self.busy:
            return
        if not inst:
            self.state.setText(t("spark kurulu değil. Kurduktan sonra sunucuyu yeniden başlat."))
        elif not running:
            self.state.setText(t("Ölçüm için sunucu açık olmalı."))
        elif self.url:
            self.state.setText(t("Rapor hazır: {url}", url=self.url))
        else:
            self.state.setText(t("Hazır. Kasma olduğu bir anda ölçmek en iyi sonucu verir."))

    # --------------------------------------------------------------
    def install(self):
        if self.busy or self.page.read_only():
            return
        key, mc = self._soft()
        self.busy = True
        self.state.setText(t("spark indiriliyor…"))

        def work():
            try:
                self.done.emit(S.install(self.app.config.server_path, key, mc))
            except Exception as e:
                self.done.emit(e)
        threading.Thread(target=work, daemon=True).start()

    def _installed(self, res):
        self.busy = False
        if isinstance(res, Exception):
            msg = t(res.template, **res.kw) if isinstance(res, S.SparkError) else str(res)
            self.page.error(t("spark: {e}", e=msg))
        else:
            self.page.info(t("{file} kuruldu. Sunucuyu yeniden başlatınca kullanılabilir.", file=res))
        self.refresh()

    def run(self):
        if self.busy or not self.app.server.is_running:
            return
        self.busy, self.url, self.health = True, "", []
        self._collect = "health"
        self.page.send("spark health --memory")
        self.page.send(f"spark profiler start --timeout {PROFILE_SECONDS}")
        self.state.setText(t("Ölçülüyor… ({n} sn). Bu sırada sunucuyu normal kullanmaya devam et.", n=PROFILE_SECONDS))
        self._t.start((PROFILE_SECONDS + 30) * 1000)          # rapor yüklemesi için pay
        self.refresh()

    def _line(self, raw):
        if not self._collect:
            return
        line = S.clean(raw)
        m = S.URL_RE.search(line)
        if m:
            self.url = m.group(0)
            self._finish()
            return
        if line and (S.SPARK_LINE.search(raw) or self.health) and len(self.health) < 80:
            if "profiler" not in line.lower():
                self.health.append(line)

    def _finish(self):
        if not self._collect:
            return
        self._collect = None
        self._t.stop()
        self.busy = False
        if not self.url:
            self.page.warn(t("spark raporu gelmedi. Konsolda spark'ın ne dediğine bak; spark yeni kurulduysa sunucuyu "
                             "yeniden başlatmak gerekir."))
        self.refresh()

    def ask(self):
        from .pages.esplora import EsploraPage
        win = self.page.parentWidget()
        while win is not None and not (hasattr(win, "pages") and hasattr(win, "go")):
            win = win.parentWidget()
        for i, p in enumerate(getattr(win, "pages", [])):
            if isinstance(p, EsploraPage):
                win.go(i)
                text = "\n".join(self.health)[-3500:]
                prompt = t("Sunucum kasıyor mu, kasıyorsa neden? Aşağıda spark'ın 'spark health' çıktısı var. Sade bir "
                           "dille açıkla: TPS/MSPT sağlıklı mı, CPU ve bellek nasıl, en olası neden ne, ilk olarak neyi "
                           "denemeliyim? Ayrıntılı döküm için şu rapora bakacağım: {url}", url=self.url or "-")
                p.ask(prompt + "\n\n```\n" + text + "\n```", label="⚡ " + t("Kasma analizi"))
                return
