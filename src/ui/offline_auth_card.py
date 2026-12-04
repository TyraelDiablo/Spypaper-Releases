"""Sunucu Ayarları kartı: lisanssız (korsan) oyunculara güvenli izin — giriş sistemi (EasyAuth / AuthMeReloaded)."""
import threading

from PySide6.QtCore import Signal

from core import N_, offline_auth as OA
from .i18n import t
from .widgets import Card, ask, button, label, row


class OfflineAuthCard(Card):
    done = Signal(object, str)

    def __init__(self, page):
        super().__init__(N_("Lisanssız oyuncular"),
                         N_("Lisanssız (korsan) Java oyuncuları da girebilsin. Sunucu korumasız moda alınır, bunun yerine her oyuncu "
                         "ilk girişte /register <şifre> ile kayıt olur, sonra /login <şifre> ile girer; giriş yapana kadar "
                         "hiçbir şey yapamaz. Böylece kimse başkasının adıyla oynayamaz."))
        self.page = page
        self.state = label("", "Muted", wrap=True)
        self.btn_on = button("Giriş Sistemini Kur ve Aç", "primary", self.enable)
        self.btn_off = button("Kapat (yalnızca lisanslı)", "ghost", self.disable)
        self.add(self.state)
        self.add(row(None, self.btn_off, self.btn_on, stretch_end=False))
        self.done.connect(self._finished)
        self.busy = False

    @property
    def app(self):
        return self.page.app

    def _soft(self):
        from core import software
        key, mc, _ = software.current(self.app.config.server_path, self.app.config.get("jar_name") or "")
        return key, mc

    def load(self):
        key, _ = self._soft()
        st = OA.status(self.app.config.server_path, key)
        if not st.get("supported"):
            self.setVisible(False)
            return
        self.setVisible(True)
        if st["enabled"]:
            self.state.setText(t("Açık: {name} kurulu, sunucu lisanssız oyunculara açık. Oyuncular /register ve /login "
                                 "kullanır. Şifresini unutan oyuncunun şifresini Oyuncular sayfasından sıfırlayabilirsin.",
                                 name=st["name"]))
        elif st["jar"]:
            self.state.setText(t("{name} kurulu ama sunucu yalnızca lisanslı oyunculara açık (online-mode=true).",
                                 name=st["name"]))
        elif not st["online_mode"]:
            self.state.setText(t("Uyarı: sunucu korumasız modda (online-mode=false) ve giriş sistemi yok. Herkes istediği "
                                 "adla girebilir. Giriş sistemini kur ya da yalnızca lisanslıya kapat."))
        else:
            self.state.setText(t("Kapalı: yalnızca lisanslı Java hesapları (ve Geyser varsa Bedrock oyuncuları) girebilir."))
        self.btn_on.setEnabled(not self.busy and not st["enabled"])
        self.btn_off.setEnabled(not self.busy and (not st["online_mode"] or bool(st["jar"])))

    def enable(self):
        if self.page.read_only() or self.busy:
            return
        key, mc = self._soft()
        sp = self.app.config.server_path
        self.busy = True
        self.state.setText(t("Kuruluyor…"))

        def work():
            try:
                self.done.emit(OA.enable(sp, key, mc), "on")
            except Exception as e:
                self.done.emit(e, "on")
        threading.Thread(target=work, daemon=True).start()

    def disable(self):
        if self.page.read_only():
            return
        if not ask(self, t("Lisanssız oyuncular kapatılsın mı? Sunucu yeniden yalnızca lisanslı hesaplara açılır ve giriş "
                           "sistemi kaldırılır. Kayıtlı şifreler silinmez."), t("Onay")):
            return
        key, _ = self._soft()
        OA.disable(self.app.config.server_path, key)
        self._finished(None, "off")

    def _finished(self, res, what):
        self.busy = False
        if isinstance(res, Exception):
            msg = t(res.msg, **res.kw) if isinstance(res, OA.AuthError) else str(res)
            self.page.error(t("Giriş sistemi: {e}", e=msg))
        elif what == "on":
            self.page.info(t("{file} kuruldu ve sunucu lisanssız oyunculara açıldı. Sunucuyu yeniden başlatınca geçerli olur.",
                             file=res))
        else:
            self.page.info(t("Sunucu yeniden yalnızca lisanslı oyunculara açık. Yeniden başlatınca geçerli olur."))
        self.page.on_show()
