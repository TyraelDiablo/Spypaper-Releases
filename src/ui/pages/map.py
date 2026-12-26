"""Canlı Harita: BlueMap'i panelin içinde gösterir; yoksa Modrinth'ten kurar ve ayarlarını yapar."""
import threading
import webbrowser

from PySide6.QtCore import Qt, QTimer, QUrl, Signal
from PySide6.QtWidgets import QLineEdit, QProgressBar, QStackedWidget, QVBoxLayout, QWidget

from core import N_, bedrock_map, bluemap, software, structures
from core.config import detect_version
from ..i18n import t
from ..widgets import Card, Page, ask, button, label, row

try:                                          # derlemede WebEngine yoksa tarayıcıya düşer
    from PySide6.QtWebEngineWidgets import QWebEngineView
    HAS_WEB = True
except Exception:
    HAS_WEB = False

DEFAULT_URL = "http://localhost:8100"


class MapPage(Page):
    title = "Canlı Harita"
    no_fade = True                 # gömülü tarayıcı opaklık efektiyle bozuk çizilir
    probed = Signal(bool, str)
    found = Signal(dict, bool, str)
    progress = Signal(int, int)
    installed = Signal(str, str)
    marked = Signal(object, str)
    be_done = Signal(object, str)       # Bedrock haritası: (sonuç ya da hata, iş adı)
    be_log = Signal(str)

    def __init__(self, app, bridge):
        super().__init__(app, bridge)
        self.root.setContentsMargins(16, 12, 16, 16)
        self.root.setSpacing(10)
        self.st = {}
        self.loaded_url = ""

        # üst çubuk: durum + adres + işlemler
        self.state = label("", "CardTitle")
        self.addr = QLineEdit()
        self.addr.setObjectName("Mono")
        self.addr.setPlaceholderText(DEFAULT_URL)
        self.addr.returnPressed.connect(self._addr_changed)
        self.addr.setMaximumWidth(280)
        self.btn_reload = button("Yenile", "ghost", self.refresh)
        self.btn_browser = button("Tarayıcıda Aç", "ghost", lambda: webbrowser.open(self.url()))
        self.btn_struct = button("Yapılar", "ghost", self._struct_menu,
                                 tooltip=t("Oluşmuş yapıları (köy, kale, antik şehir…) haritada işaretle"))
        self.btn_render = button("Haritayı Güncelle", "ghost", lambda: self.be_update(),
                                 tooltip=t("Bedrock dünyasını yeniden çevirip haritayı çizer"))
        self.root.addLayout(row(self.state, None, self.addr, self.btn_struct, self.btn_render, self.btn_reload,
                                self.btn_browser, stretch_end=False))

        self.stack = QStackedWidget()
        self.root.addWidget(self.stack, 1)

        # 0: bilgi / kurulum kartı
        info = QWidget()
        iv = QVBoxLayout(info)
        iv.addStretch(1)
        card = Card()
        card.setMaximumWidth(620)
        self.info_title = label("", "BigValue")
        self.info_title.setAlignment(Qt.AlignCenter)
        self.info_text = label("", "Muted", wrap=True)
        self.info_text.setAlignment(Qt.AlignCenter)
        self.bar = QProgressBar()
        self.bar.hide()
        self.btn_install = button("BlueMap'i Kur", "primary", self.install)
        self.btn_accept = button("Doku indirmeye izin ver", "primary", self.accept)
        self.btn_start = button("Sunucuyu Başlat", "primary", self._start_server)
        card.add(self.info_title)
        card.add(self.info_text)
        card.add(self.bar)
        for b in (self.btn_install, self.btn_accept, self.btn_start):
            b.hide()                      # durum belli olana kadar hiçbiri görünmesin
        card.add(row(None, self.btn_install, self.btn_accept, self.btn_start, stretch_end=True))
        iv.addLayout(row(None, card, stretch_end=True))
        iv.addStretch(2)
        self.stack.addWidget(info)

        # 1: gömülü harita
        if HAS_WEB:
            self.web = QWebEngineView()
            self.web.loadFinished.connect(self._load_finished)
            self.stack.addWidget(self.web)
        else:
            self.web = None

        self.probed.connect(self._on_probe)
        self.found.connect(self._on_found)
        self.progress.connect(lambda a, b: (self.bar.setMaximum(max(b, 1)), self.bar.setValue(a)))
        self.installed.connect(self._on_installed)
        self.marked.connect(self._on_marked)
        self.be_done.connect(self._be_finished)
        self.be_log.connect(lambda line: self.be_busy and self.info_text.setText(line[-160:]))
        self.be_busy = False
        bridge.state.connect(lambda s: s == "stopped" and self._bedrock() and self.be_update(quiet=True))
        self.marking = False
        # yapı işaretleri: sunucu kapanınca (bölge dosyaları tam yazılmışken) ve açıkken yarım saatte bir yenilenir
        bridge.state.connect(lambda s: s == "stopped" and self.update_structures(quiet=True))
        self.struct_timer = QTimer(self)
        self.struct_timer.setInterval(30 * 60 * 1000)
        self.struct_timer.timeout.connect(lambda: self.app.server.is_running and (
            self.be_update(quiet=True) if self._bedrock() else self.update_structures(quiet=True)))
        self.struct_timer.start()
        # sunucu açılınca BlueMap'in web sunucusu birkaç saniye sonra hazır olur: kısa aralıklarla tekrar dene
        self.reload_timer = QTimer(self)
        self.reload_timer.setInterval(3000)
        self.reload_timer.timeout.connect(self._reload_tick)
        self._reload_tries = 0
        self.retry = QTimer(self)
        self.retry.setInterval(5000)
        self.retry.timeout.connect(self._probe)

    # ---------------------------------------------------------------- durum
    def _modded(self):
        return self.app.plugins.modded

    def url(self):
        u = (self.app.config.get("bluemap_url") or "").strip()
        if not u or u == DEFAULT_URL:
            return f"http://localhost:{self.st.get('port', 8100)}"
        return u

    def _addr_changed(self):
        u = self.addr.text().strip()
        self.app.config.set("bluemap_url", u or DEFAULT_URL)
        self.loaded_url = ""
        self.refresh()

    def on_show(self):
        self.refresh()

    def hideEvent(self, e):
        self.retry.stop()
        super().hideEvent(e)

    def _bedrock(self):
        from core.bedrock import is_bedrock
        return is_bedrock(self.app.config.server_path)

    def refresh(self):
        be = self._bedrock()
        self.btn_render.setVisible(be)
        if be:
            return self._be_refresh()
        self.st = bluemap.status(self.app.config.server_path, self._modded())
        self.addr.setText(self.url())
        self.addr.setCursorPosition(0)
        if not self.st["installed"] and not self._custom_url():
            self._show_info(N_("BlueMap kurulu değil"),
                            t("BlueMap, dünyanın 3D haritasını tarayıcıda gösteren ücretsiz bir eklentidir. "
                              "Spypaper bu sunucunun yazılımına ve Minecraft sürümüne uygun sürümü Modrinth'ten indirip kurabilir."),
                            install=True)
            return
        if self.st["config"] and self.st["accepted"] is False:
            self._show_info(N_("Bir adım kaldı"),
                            t("BlueMap haritayı çizebilmek için Minecraft'ın doku dosyalarını Mojang'dan indirmek istiyor. "
                              "Bunun için BlueMap ayarlarında izin verilmesi gerekiyor."), accept=True)
            return
        if self.st["installed"] and not self.st["config"]:
            self._show_info(N_("BlueMap kuruldu"),
                            t("Ayar dosyalarının oluşması için sunucuyu bir kez başlat. Ardından bu sayfaya dön."),
                            start=not self.app.server.is_running)
            return
        if not self.st["web_enabled"] and not self._custom_url():
            self._show_info(N_("Web sunucusu kapalı"),
                            t("BlueMap'in webserver.conf dosyasında web sunucusu kapatılmış (enabled: false)."))
            return
        # bağlantı denenirken kart boş kalmasın; harita zaten yüklüyse onu göstermeye devam et
        if self.stack.currentIndex() == 0 or not self.loaded_url:
            self._show_info(N_("Bağlanılıyor…"), t("{url} adresindeki haritaya bağlanılıyor.", url=self.url()))
        else:
            self.state.setText(t("Bağlanılıyor…"))
        self._probe()

    def _custom_url(self):
        u = (self.app.config.get("bluemap_url") or "").strip()
        return bool(u) and u != DEFAULT_URL

    def _show_info(self, title, text, install=False, accept=False, start=False):
        self.retry.stop()
        self.state.setText(t(title))
        self.info_title.setText(t(title))
        self.info_text.setText(text)
        self.btn_install.setVisible(install)
        self.btn_accept.setVisible(accept)
        self.btn_start.setVisible(start)
        if not self._bedrock():
            self.btn_start.setText(t("Sunucuyu Başlat"))
        self.stack.setCurrentIndex(0)

    def _probe(self):
        url = self.url()

        def work():
            self.probed.emit(bluemap.reachable(url), url)
        threading.Thread(target=work, daemon=True).start()

    def _on_probe(self, ok, url):
        if url != self.url():
            return
        if not ok:
            running = self.app.server.is_running or self.app.server.state in ("starting", "running")
            self._show_info(N_("Harita yanıt vermiyor"),
                            t("{url} adresine ulaşılamadı.", url=url) + " " +
                            (t("Sunucu yeni açıldıysa BlueMap birkaç saniye içinde hazır olur; otomatik tekrar deneniyor.")
                             if running else t("Harita, sunucu çalışırken açılır.")),
                            start=not running)
            if running:
                self.retry.start()
            return
        self.retry.stop()
        if not self.web:
            self._show_info(N_("Harita hazır"),
                            t("Bu derlemede gömülü tarayıcı yok; haritayı Tarayıcıda Aç ile açabilirsin."))
            return
        self.state.setText(t("BlueMap · {url}", url=url))
        self.stack.setCurrentIndex(1)
        if self.loaded_url != url:
            self.loaded_url = url
            self.web.setUrl(QUrl(url))

    def _load_finished(self, ok):
        if not ok:
            self.loaded_url = ""
            self.state.setText(t("Harita yüklenemedi"))

    # ---------------------------------------------------------------- yapı işaretleri
    def _struct_menu(self):
        from PySide6.QtWidgets import QMenu

        class StickyMenu(QMenu):
            """İşaretlenebilir seçeneklere tıklayınca kapanmaz; dışarı tıklayınca ya da Esc ile kapanır."""
            def mouseReleaseEvent(self, e):
                a = self.activeAction()
                if a is not None and a.isCheckable() and a.isEnabled():
                    a.trigger()
                    return
                super().mouseReleaseEvent(e)

        c = self.app.config
        m = StickyMenu(self)
        changed = {"v": False}
        on = m.addAction(t("Yapıları haritada göster"))
        on.setCheckable(True)
        on.setChecked(bool(c.get("map_structures")))
        m.addSeparator()
        groups = set(c.get("map_structure_groups") or [])
        acts = []
        for key, name in structures.GROUPS:
            a = m.addAction(t(name))
            a.setCheckable(True)
            a.setChecked(key in groups)
            a.setEnabled(bool(c.get("map_structures")))
            acts.append(a)

            def flip(v, key=key):
                g = set(c.get("map_structure_groups") or [])
                g.add(key) if v else g.discard(key)
                c.set("map_structure_groups", sorted(g))
                changed["v"] = True
            a.toggled.connect(flip)

        def toggle_all(v):
            c.set("map_structures", v)
            for a in acts:
                a.setEnabled(v)
            up.setEnabled(v)
            changed["v"] = True
        on.toggled.connect(toggle_all)
        m.addSeparator()
        up = m.addAction(t("Şimdi güncelle"))
        up.setEnabled(bool(c.get("map_structures")))
        up.triggered.connect(lambda: changed.update(v=True))
        hint = m.addAction(t("Yalnızca oluşmuş yerlerdeki yapılar gösterilir; keşfedilmemiş yerler ele verilmez."))
        hint.setEnabled(False)
        m.exec(self.btn_struct.mapToGlobal(self.btn_struct.rect().bottomLeft()))
        if changed["v"]:                      # tarama bir kez, menü kapanınca
            self.update_structures()

    def update_structures(self, quiet=False):
        c = self.app.config
        from core.bedrock import is_bedrock
        enabled = bool(c.get("map_structures"))
        sp = c.server_path
        if is_bedrock(sp or ""):
            # Bedrock: işaretler çizimle birlikte yazılır; açık/kapalı değişince haritayı yeniden çiz
            if not quiet:
                self.be_update()
            return
        if self.marking or not sp or not bluemap.config_dir(sp) or (quiet and not enabled):
            return
        self.marking = True
        groups = set(c.get("map_structure_groups") or [])
        seen = set(c.get("map_structure_seen") or [])
        if set(structures.NEW_GROUPS) - seen:       # yeni sürümle gelen gruplar (ör. 26.3 kampları) bir kez açılır
            groups |= set(structures.NEW_GROUPS) - seen
            c.set("map_structure_groups", sorted(groups))
            c.set("map_structure_seen", sorted(seen | set(structures.NEW_GROUPS)))
        label_ = t("Yapılar")

        def work():
            try:
                self.marked.emit(structures.update(sp, groups, t, label_, enabled), "quiet" if quiet else "")
            except Exception as e:
                self.marked.emit(e, "quiet" if quiet else "")
        threading.Thread(target=work, daemon=True).start()

    def _reload_when_ready(self):
        """"bluemap reload" gönderir; sunucu açılıyor ya da BlueMap yükleniyorsa bitmesini bekler."""
        self._reload_tries = 0
        if not self.reload_timer.isActive():
            self._reload_tick()

    def _reload_tick(self):
        srv = self.app.server
        self._reload_tries += 1
        if not srv.is_running or self._reload_tries > 200:          # kapandı ya da 10 dakikada bitmedi
            self.reload_timer.stop()
            return
        st = bluemap.loading_state(srv.history) if srv.state == "running" else "loading"
        # iz yoksa BlueMap az sonra başlayabilir (ya da satırları konsol geçmişinden düşmüştür): bir süre bekle
        if st == "idle" or (not st and self._reload_tries > 20):
            self.reload_timer.stop()
            srv.try_send("bluemap reload")
        elif not self.reload_timer.isActive():
            self.reload_timer.start()

    def _on_marked(self, res, mode):
        self.marking = False
        if isinstance(res, Exception):
            if not mode:
                from ..widgets import err_text
                self.error(t("Yapılar okunamadı: {e}", e=err_text(res)))
            return
        if self.app.server.is_running:
            self._reload_when_ready()                      # BlueMap ayarları yeniden okuyup işaretleri günceller
        if not mode:
            if not self.app.config.get("map_structures"):
                self.info(t("Yapı işaretleri kaldırıldı."))
            else:
                self.info(t("{n} yapı işaretlendi.", n=sum(res.values())))

    # ---------------------------------------------------------------- Bedrock haritası (Chunker + BlueMap CLI)
    def _be_refresh(self):
        sp = self.app.config.server_path
        st = bedrock_map.status(sp)
        self.st = {"port": st["port"]}
        self.addr.setText(self.url())
        self.btn_render.setEnabled(not self.be_busy and bool(st["chunker"] and st["bluemap"] and st["accepted"]))
        if self.be_busy:
            return
        if not (st["chunker"] and st["bluemap"]) or not bedrock_map.java_path():
            self._show_info(N_("Bedrock haritası"),
                            t("BlueMap Bedrock dünyalarını okuyamaz. Spypaper dünyanın bir kopyasını Chunker (The Hive) ile "
                              "Java biçimine çevirir, BlueMap de onu çizer. Harita canlı değildir: sunucu kapanınca ve "
                              "açıkken yarım saatte bir yenilenir. Araçlar ve gerekirse Java 21 GitHub'dan indirilir."),
                            install=True)
            return
        if not st["accepted"]:
            self._show_info(N_("Bir adım kaldı"),
                            t("BlueMap haritayı çizebilmek için Minecraft'ın doku dosyalarını Mojang'dan indirmek istiyor. "
                              "Bunun için BlueMap ayarlarında izin verilmesi gerekiyor."), accept=True)
            return
        if not st["converted"]:
            self._show_info(N_("Harita henüz çizilmedi"),
                            t("İlk çizim dünyanın büyüklüğüne göre birkaç dakika sürebilir."))
            self.btn_start.setText(t("Haritayı Oluştur"))
            self.btn_start.setVisible(True)
            return
        bedrock_map.web.start(sp)
        self._show_info(N_("Bağlanılıyor…"), t("{url} adresindeki haritaya bağlanılıyor.", url=self.url()))
        self.retry.start()
        self._probe()

    def be_update(self, quiet=False):
        sp = self.app.config.server_path
        st = bedrock_map.status(sp)
        if self.be_busy or not (st["chunker"] and st["bluemap"] and st["accepted"]):
            return
        if quiet and not st["converted"]:
            return
        self._be_job("update", lambda log: bedrock_map.update(sp, self.app.server, log, self._be_structures(log)), quiet)

    def _be_structures(self, log=None):
        """Bedrock: açık sunucuda oyuncuların çevresindeki yapıları sorar; çizimden önce işaretleri yazar."""
        from core import bedrock_structures as BS
        c, sp, server = self.app.config, self.app.config.server_path, self.app.server
        enabled = bool(c.get("map_structures"))
        groups = set(c.get("map_structure_groups") or [])
        players = self.app.real_players() if server.is_running else []
        label_ = t("Yapılar")
        if enabled and players:
            if log:
                log(t("Oyuncuların çevresindeki yapılar aranıyor…"))
            BS.scan(server, sp, players, groups)

        def write():
            BS.write(sp, groups, t, label_, enabled)
        return write

    def _be_job(self, name, fn, quiet=False):
        self.be_busy = True
        self.btn_render.setEnabled(False)
        if not quiet:
            self._show_info({"install": N_("Araçlar indiriliyor…"), "accept": N_("BlueMap hazırlanıyor…"),
                             "update": N_("Harita çiziliyor…")}[name], "")

        def work():
            try:
                self.be_done.emit(fn(self.be_log.emit), name + ("|quiet" if quiet else ""))
            except Exception as e:
                self.be_done.emit(e, name + ("|quiet" if quiet else ""))
        threading.Thread(target=work, daemon=True).start()

    def _be_finished(self, res, name):
        self.be_busy = False
        name, _, quiet = name.partition("|")
        if isinstance(res, Exception):
            if not quiet:
                msg = t(res.msg, **res.kw) if isinstance(res, bedrock_map.MapError) else str(res)
                self.error(t("Bedrock haritası: {e}", e=msg))
        elif name == "update" and res:
            bedrock_map.web.start(self.app.config.server_path)
            self.loaded_url = ""                     # yeni çizimi yeniden yükle
        if self.isVisible() or not quiet:
            self.refresh()

    def _be_install(self):
        sp = self.app.config.server_path
        contact = self.app.config.settings.get("update_contact")

        def fn(log):
            if not bedrock_map.java_path():
                from core import javamgr
                log(t("Java 21 indiriliyor…"))
                javamgr.download(21, contact or "")
            bedrock_map.install_tools(sp, contact or "",
                                      lambda k, a, b: log(f"{k}: {a // 1048576} / {max(b, 1) // 1048576} MB"))
            bedrock_map.prepare_bluemap(sp, bedrock_map.java_path(), log=log)
            return True
        self._be_job("install", fn)

    def _be_accept(self):
        if not ask(self, t("BlueMap, Minecraft istemcisinin doku dosyalarını Mojang'ın sunucularından indirecek. "
                           "Bu dosyalar Mojang'a aittir ve Minecraft EULA'sına tabidir.\n\nİzin verilsin mi?"), t("Onay")):
            return
        sp = self.app.config.server_path
        self._be_job("accept", lambda log: bedrock_map.prepare_bluemap(sp, bedrock_map.java_path(), accept=True, log=log))

    # ---------------------------------------------------------------- işlemler
    def _start_server(self):
        if self._bedrock():
            return self.be_update()
        p = self.window()
        panel = getattr(p, "current_panel", lambda: None)()
        if panel:
            panel.start()
        QTimer.singleShot(4000, self.refresh)

    def accept(self):
        if self.read_only():
            return
        if self._bedrock():
            return self._be_accept()
        if not ask(self, t("BlueMap, Minecraft istemcisinin doku dosyalarını Mojang'ın sunucularından indirecek. "
                           "Bu dosyalar Mojang'a aittir ve Minecraft EULA'sına tabidir.\n\nİzin verilsin mi?"), t("Onay")):
            return
        if not bluemap.accept_download(self.app.config.server_path):
            self.error("BlueMap ayar dosyası (core.conf) güncellenemedi.")
            return
        if self.app.server.is_running:
            self._reload_when_ready()
        self.info("İzin verildi. BlueMap dokuları indirip haritayı çizmeye başlayacak; ilk çizim birkaç dakika sürebilir.")
        self.refresh()

    def install(self):
        if self.read_only():
            return
        if self._bedrock():
            return self._be_install()
        key, ver, _ = software.current(self.app.config.server_path, self.app.config.get("jar_name"))
        ver = ver or detect_version(self.app.config.server_path)[0]
        self.btn_install.setEnabled(False)
        self.state.setText(t("Modrinth'te aranıyor…"))
        contact = self.app.config.settings.get("update_contact")

        def work():
            try:
                info, exact = bluemap.find_release(key, ver, contact)
                self.found.emit(info, exact, "")
            except Exception as e:
                self.found.emit({}, False, t(e.template, **e.kw) if hasattr(e, "template") else str(e))
        threading.Thread(target=work, daemon=True).start()

    def _on_found(self, info, exact, err):
        self.btn_install.setEnabled(True)
        if err:
            self.state.setText(t("Kurulamadı"))
            self.error(err)
            return
        msg = t("BlueMap {v} indirilecek ({file}).", v=info["version"], file=info["name"])
        if not exact:
            msg += "\n\n" + t("Bu Minecraft sürümü için listelenmiş bir sürüm yok; en yeni sürüm ({games}) çalışmayabilir.",
                              games=", ".join(info["game_versions"][-3:]))
        if self.app.server.is_running:
            msg += "\n\n" + t("Sunucu çalışıyor; BlueMap yeniden başlatınca yüklenir.")
        if not ask(self, msg + "\n\n" + t("Devam edilsin mi?"), t("Onay")):
            return
        self.btn_install.setEnabled(False)
        self.bar.show()
        sp, modded = self.app.config.server_path, self._modded()
        contact = self.app.config.settings.get("update_contact")

        def work():
            try:
                self.installed.emit(bluemap.install(info, sp, modded, contact,
                                                    progress=lambda a, b: self.progress.emit(a, b)), "")
            except Exception as e:
                self.installed.emit("", t(e.template, **e.kw) if hasattr(e, "template") else str(e))
        threading.Thread(target=work, daemon=True).start()

    def _on_installed(self, name, err):
        self.bar.hide()
        self.btn_install.setEnabled(True)
        if err:
            self.error(err)
            return
        self.info(t("BlueMap kuruldu: {file}", file=name) + "\n\n" +
                  t("Sunucuyu (yeniden) başlattığında BlueMap ayar dosyalarını oluşturur; sonra bu sayfadan doku indirme iznini verebilirsin."))
        self.refresh()
