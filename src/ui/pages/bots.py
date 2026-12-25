"""Botlar: AFK farmlar için panelden sahte oyuncu (core.bots)."""
import threading

from PySide6.QtCore import Qt, QTimer, Signal
from PySide6.QtWidgets import (QAbstractItemView, QCheckBox, QComboBox, QDoubleSpinBox, QHeaderView, QLineEdit,
                               QSpinBox, QTableWidget, QTableWidgetItem)

from core import N_, bots as B
from core.config import detect_version, is_modded
from .. import icons
from ..i18n import t
from ..theme import TOKENS
from ..widgets import Card, Page, button, label, row

DIMS = [("minecraft:overworld", N_("Overworld")), ("minecraft:the_nether", N_("Nether")),
        ("minecraft:the_end", N_("End"))]
ACTION_NAMES = {"none": N_("Sadece dursun (chunk'ları yüklü tutar)"), "attack": N_("Vursun (mob farmı)"),
                "use": N_("Sağ tıklasın (balık, ekin, sandık…)"), "sneak": N_("Eğilsin")}


class BotsPage(Page):
    scrollable = True
    title = "Botlar"
    install_done = Signal(object, object)

    def __init__(self, app, bridge):
        super().__init__(app, bridge)
        intro = Card("Botlar", "Oyuncuların yerine AFK farmlarda duran sahte oyuncular; gece nöbetine gerek kalmaz")
        intro.add(label("Bot gerçek bir oyuncu gibi sunucuya girer, verdiğin yerde durur ve çevresindeki chunk'ları "
                        "yüklü tutar; istersen sürekli ya da aralıklı vurur veya sağ tıklar. Hile koruması ve bakım "
                        "modu botları atmaz, oyuncu sayılarında ve raporlarda ayrı tutulurlar.", "Muted", wrap=True))
        self.prov_lbl = label("", wrap=True)
        self.btn_install = button("Kur", "primary", lambda: self.install())
        intro.add(self.prov_lbl)
        intro.add(row(self.btn_install))
        self.root.addWidget(intro)

        form = Card("Bot Ekle / Düzenle")
        self.name = QLineEdit()
        self.name.setPlaceholderText(t("Bot adı, ör. Bot_Farm"))
        self.name.setMaxLength(16)
        self.name.setFixedWidth(200)
        self.auto = QCheckBox(t("Sunucu açılınca otomatik gelsin"))
        self.auto.setChecked(True)
        form.add(row(label("Ad"), self.name, self.auto))

        self.from_player = QComboBox()
        self.from_player.setMinimumWidth(180)
        self.dim = QComboBox()
        for d, n in DIMS:
            self.dim.addItem(t(n), d)
        self.x, self.y, self.z = (QDoubleSpinBox() for _ in range(3))
        for sp in (self.x, self.z):
            sp.setRange(-30_000_000, 30_000_000)
        self.y.setRange(-2048, 4096)
        self.yaw, self.pitch = QDoubleSpinBox(), QDoubleSpinBox()
        self.yaw.setRange(-180, 180)
        self.pitch.setRange(-90, 90)
        for sp in (self.x, self.y, self.z, self.yaw, self.pitch):
            sp.setDecimals(1)
            sp.setFixedWidth(110)
        form.add(row(label("Konum"), self.from_player, button("Bu oyuncunun yerini al", "ghost", self.take_pos), None))
        form.add(row(self.dim, label("X"), self.x, label("Y"), self.y, label("Z"), self.z,
                     label("Bakış (yaw / pitch)"), self.yaw, self.pitch))
        self.action = QComboBox()
        for k in B.ACTIONS:
            self.action.addItem(t(ACTION_NAMES[k]), k)
        self.interval = QSpinBox()
        self.interval.setRange(0, 72000)
        self.interval.setSuffix(" " + t("tick"))
        self.interval.setSpecialValueText(t("sürekli"))
        self.interval.setToolTip(t("0: sürekli. 20 tick = 1 saniye. Mob farmında kılıç için 12–20 tick iyi çalışır."))
        form.add(row(label("İş"), self.action, label("Aralık"), self.interval))
        form.add(label("İpucu: kendin farmın vuracağı noktada dur, bakışını hedefe çevir, sonra 'Bu oyuncunun yerini "
                       "al'a bas. Konum, oyuncu verisi kaydedilince güncellenir (Spypaper önce kaydettirir).",
                       "Muted", wrap=True))
        form.add(row(None, button("Listeye Kaydet", "ghost", self.save),
                     button("Kaydet ve Getir", "primary", self.save_spawn), stretch_end=False))
        self.root.addWidget(form)

        self.root.addWidget(self._ai_card())

        lst = Card("Bot Listesi", "Seçili botla işlem yap")
        self.table = QTableWidget(0, 5)
        self.table.setHorizontalHeaderLabels([t("Ad"), t("Konum"), t("İş"), t("Otomatik"), t("Durum")])
        self.table.horizontalHeader().setSectionResizeMode(1, QHeaderView.Stretch)
        self.table.horizontalHeader().setSectionResizeMode(2, QHeaderView.ResizeToContents)
        self.table.verticalHeader().hide()
        self.table.setEditTriggers(QAbstractItemView.NoEditTriggers)
        self.table.setSelectionBehavior(QAbstractItemView.SelectRows)
        self.table.setSelectionMode(QAbstractItemView.SingleSelection)
        self.table.itemSelectionChanged.connect(self._pick)
        self.clash_lbl = label("", "Warn", wrap=True)
        self.clash_lbl.hide()
        lst.add(self.clash_lbl)
        lst.add(self.table, 1)
        lst.add(row(button("Getir", "primary", self.spawn_sel), button("İşi Uygula", "ghost", self.act_sel),
                    button("Sunucudan Çıkar", "warn", self.remove_sel), None,
                    button("Listeden Sil", "danger", self.delete_sel), stretch_end=False))
        self.root.addWidget(lst, 1)
        self.root.addWidget(self._watch_card())
        self.install_done.connect(self._installed)

    # ------------------------------------------------------------ bot izleme
    watched = Signal(str, object)

    def _watch_card(self):
        c = Card("Bot İzleme", "Listede seçili botun canlı durumu; sunucu açıkken birkaç saniyede bir yenilenir")
        self.w_head = label("", wrap=True)
        self.w_stats = label("", wrap=True)
        self.w_inv = label("", "Muted", wrap=True)
        self.w_events = label("", "Muted", wrap=True)
        for w in (self.w_head, self.w_stats, self.w_inv, self.w_events):
            w.setTextFormat(Qt.RichText)
            c.add(w)
        self.w_map = button("Haritada Göster", "ghost", self.watch_map)
        c.add(row(self.w_map, button("Yerine Döndür", "ghost", self.watch_home),
                  button("İşi Durdur", "warn", self.watch_stop), None, stretch_end=False))
        # bot adına komut: "execute as <bot> at <bot> run ..." (bot kendisi yazmış gibi; @s = bot)
        self.w_cmd = QLineEdit()
        self.w_cmd.setPlaceholderText(t("Bot olarak çalıştır, ör. give @s bread 16 · say merhaba · tp @s ~ ~10 ~"))
        self.w_cmd.returnPressed.connect(self.watch_cmd)
        self.w_cmd_mode = QComboBox()
        self.w_cmd_mode.addItem(t("Komut"), "cmd")
        self.w_cmd_mode.addItem(t("Sohbete yaz"), "chat")
        c.add(row(self.w_cmd_mode, self.w_cmd, button("Çalıştır", "primary", self.watch_cmd), stretch_end=False))
        c.add(label("Komut botun konumunda ve botun kendisi olarak çalışır (@s = bot). Komut kullanma yetkisi gerekmez; "
                    "sunucu konsolundan gönderilir.", "Muted", wrap=True))
        self._w_last = {}
        self._w_busy = False
        self.watched.connect(self._watch_show)
        self._w_timer = QTimer(self, interval=3000)
        self._w_timer.timeout.connect(self._watch_poll)
        self._w_timer.start()
        return c

    def _watch_poll(self):
        b = self._selected()
        if self._w_busy or not self.isVisible():
            return
        if not b:
            self.w_head.setText(t("İzlemek için listeden bir bot seç."))
            for w in (self.w_stats, self.w_inv, self.w_events):
                w.setText("")
            return
        if not self.app.server.is_running:
            self._watch_show(b["name"], {"online": False, "stopped": True})
            return
        self._w_busy = True
        path, name = self.app.config.server_path, b["name"]

        def work():
            from core import botwatch
            try:
                st = botwatch.status(path, name)
            except Exception as e:
                st = {"error": str(e)}
            self.watched.emit(name, st)
        threading.Thread(target=work, daemon=True).start()

    def _watch_show(self, name, st):
        self._w_busy = False
        b = self._selected()
        if not b or b["name"] != name:
            return
        self._w_last = st
        tr = self.app.players.translations
        if st.get("error"):
            self.w_head.setText(t("<b>{n}</b> · durum okunamadı (RCON: {e})", n=name, e=st["error"]))
            return
        if not st.get("online"):
            self.w_head.setText(t("<b>{n}</b> · sunucu kapalı", n=name) if st.get("stopped")
                                else t("<b>{n}</b> · sunucuda değil", n=name))
            for w in (self.w_stats, self.w_inv):
                w.setText("")
        else:
            dim = t(dict(DIMS).get(st.get("dim"), st.get("dim") or ""))
            x, y, z = st["pos"] or (0, 0, 0)
            act = t(ACTION_NAMES.get(b.get("action", "none"), "")).split(" (")[0]
            self.w_head.setText(t("<b>{n}</b> · sunucuda · {act}", n=name, act=act))
            hp, food = st.get("health"), st.get("food")
            full = max(0, min(10, int(round((hp or 0) / 2))))
            hearts = (icons.img_tag("heart", "#e5484d", 12) * full
                      + icons.img_tag("heart", TOKENS["text_muted"], 12) * (10 - full))
            hand = st.get("hand")
            hand_s = f"{tr.item_name(hand[0])} ×{hand[1]}" if hand else t("boş")
            self.w_stats.setText(t("{dim} · {x:.0f} {y:.0f} {z:.0f}<br>Can: <span style='color:#e5484d'>{hearts}</span> "
                                   "{hp:.0f}/20 · Açlık: {food:.0f}/20 · Seviye: {xp:.0f}<br>Elinde: {hand}",
                                   dim=dim, x=x, y=y, z=z, hearts=hearts, hp=hp or 0, food=food or 0,
                                   xp=st.get("xp") or 0, hand=hand_s))
            totals = {}
            for _s, iid, cnt in st.get("inventory") or []:
                totals[iid] = totals.get(iid, 0) + cnt
            top = sorted(totals.items(), key=lambda kv: -kv[1])[:8]
            self.w_inv.setText(t("Envanter: {list}", list=", ".join(f"{tr.item_name(i)} ×{n}" for i, n in top))
                               if top else t("Envanter boş"))
        evs = [e for e in self.app.logs.events if (e.player or "").lower() == name.lower()][-6:]
        from .dashboard import event_text
        self.w_events.setText(t("Son olaylar:") + "<br>" + "<br>".join(
            f"{e.time:%H:%M} · {event_text(e, self.app)}" for e in reversed(evs)) if evs else "")
        self.w_map.setEnabled(bool(st.get("online") and st.get("pos")))

    def watch_map(self):
        st = self._w_last
        if not st.get("pos"):
            return
        from core import bluemap, botwatch
        import webbrowser
        bm = bluemap.status(self.app.config.server_path, is_modded(self.app.config.server_path))
        if not bm.get("installed"):
            self.error(t("Haritada göstermek için Canlı Harita (BlueMap) kurulu olmalı."))
            return
        webbrowser.open(botwatch.map_url(bm["port"], st.get("dim"), st["pos"]))

    def watch_home(self):
        b = self._selected()
        if not b or not self.app.server.is_running:
            return
        self.send(f"execute in {b.get('dim', 'minecraft:overworld')} run tp {b['name']} "
                  f"{b['x']:.2f} {b['y']:.2f} {b['z']:.2f} {b.get('yaw', 0):.1f} {b.get('pitch', 0):.1f}")

    def watch_cmd(self):
        b = self._selected()
        cmd = self.w_cmd.text().strip().lstrip("/")
        if not b or not cmd:
            return
        if not self.app.server.is_running:
            self.error(t("Sunucu çalışmıyor."))
            return
        if self.w_cmd_mode.currentData() == "chat":
            import json
            msg = json.dumps({"text": f"<{b['name']}> {cmd}"}, ensure_ascii=False)
            self.send(f"tellraw @a {msg}")
        else:
            self.send(f"execute as {b['name']} at @s run {cmd}")
        self.w_cmd.clear()

    def watch_stop(self):
        b = self._selected()
        if not b or not self.app.server.is_running:
            return
        b = dict(b, action="none")
        self.app.bots.upsert(b)
        try:
            self.app.bots.act(b, self._soft()[1])
        except Exception as e:
            self._err(e)
        self._fill()

    # ------------------------------------------------------------ oyun içi yapay zeka
    def _ai_card(self):
        from core import ingame_ai as IA
        s = IA.settings_of(self.app.config)
        c = Card("Oyun İçi Yapay Zeka", "Oyuncular sohbetten Esplora'ya soru sorar, botlarla konuşur")
        c.add(label("Esplora'nın yapay zeka ayarlarını (☰ → Yapay Zeka Ayarları) kullanır. Her soru bir API çağrısıdır "
                    "ve ücretli olabilir; aşağıdaki sınırlar maliyeti tutar. Yapay zeka sunucuya komut gönderemez, "
                    "botlar yalnızca gel, dur, vur, sağ tıkla ve eğil işlerini yapabilir.", "Muted", wrap=True))
        self.ai_on = QCheckBox(t("Asistan: oyuncular sohbete şunu yazarak soru sorar:"))
        self.ai_on.setChecked(s["enabled"])
        self.ai_trig = QLineEdit(s["trigger"])
        self.ai_trig.setFixedWidth(140)
        c.add(row(self.ai_on, self.ai_trig, label("<soru>"), None))
        self.ai_bots = QCheckBox(t("Konuşan botlar: '@BotAdı mesaj' ya da 'BotAdı, mesaj' yazılınca bot cevap verir"))
        self.ai_bots.setChecked(s["bots"])
        self.ai_acts = QCheckBox(t("Botlar sohbetle iş değiştirebilsin (gel, dur, vur, sağ tıkla, eğil)"))
        self.ai_acts.setChecked(s["bot_actions"])
        c.add(self.ai_bots)
        c.add(self.ai_acts)
        self.ai_cool, self.ai_daily, self.ai_min = QSpinBox(), QSpinBox(), QSpinBox()
        self.ai_cool.setRange(0, 3600)
        self.ai_cool.setValue(int(s["cooldown"]))
        self.ai_cool.setSuffix(" " + t("sn"))
        self.ai_daily.setRange(1, 1000)
        self.ai_daily.setValue(int(s["daily"]))
        self.ai_min.setRange(1, 120)
        self.ai_min.setValue(int(s["per_minute"]))
        c.add(row(label("Oyuncu başına bekleme"), self.ai_cool, label("Oyuncu başına günlük"), self.ai_daily,
                  label("Sunucu geneli dakikada en çok"), self.ai_min, None))
        self.ai_warn = label("", "Muted", wrap=True)
        c.add(self.ai_warn)
        for w in (self.ai_on, self.ai_bots, self.ai_acts):
            w.toggled.connect(self._ai_save)
        for w in (self.ai_cool, self.ai_daily, self.ai_min):
            w.valueChanged.connect(self._ai_save)
        self.ai_trig.editingFinished.connect(self._ai_save)
        return c

    def _ai_save(self, *_):
        from core import ingame_ai as IA
        trig = self.ai_trig.text().strip().split()[0] if self.ai_trig.text().strip() else "@esplora"
        IA.save(self.app.config, enabled=self.ai_on.isChecked(), bots=self.ai_bots.isChecked(),
                bot_actions=self.ai_acts.isChecked(), trigger=trig[:24], cooldown=self.ai_cool.value(),
                daily=self.ai_daily.value(), per_minute=self.ai_min.value())
        self._ai_check()

    def _ai_check(self):
        from core import ai
        st = self.app.ingame_ai.settings
        need = (self.ai_on.isChecked() or self.ai_bots.isChecked()) and st is not None
        cfg = ai.get_cfg(st) if st is not None else None
        missing = need and cfg["provider"] in ("anthropic", "gemini") and not ai.api_key(cfg)
        self.ai_warn.setText(t("API anahtarı ayarlanmamış. ☰ menüsünden Yapay Zeka Ayarları'nı aç.") if missing else "")

    # ------------------------------------------------------------ yardımcılar
    def _soft(self):
        return detect_version(self.app.config.server_path)[:2]

    def _prov(self):
        return B.provider_for(self._soft()[1])

    def _level(self):
        from core.danger import level_name
        return level_name(self.app.properties)

    def on_show(self):
        prov = self._prov()
        if not prov:
            self.prov_lbl.setText(t("Bu sunucu türünde bot desteklenmiyor. Paper, Purpur ya da Fabric gerekir."))
            self.btn_install.hide()
        else:
            info = B.PROVIDERS[prov]
            ok = B.installed(self.app.config.server_path, prov)
            self.prov_lbl.setText(t("Bot altyapısı: {name} ({state})", name=info["name"],
                                    state=t("kurulu") if ok else t("kurulu değil")))
            self.btn_install.setVisible(not ok)
        online = self.app.real_players() if self.app.server.is_running else []
        names = sorted({p.name for p in self.app.players.list_players()} | set(online), key=str.lower)
        cur = self.from_player.currentText()
        self.from_player.clear()
        self.from_player.addItems(names)
        if cur in names:
            self.from_player.setCurrentText(cur)
        self._fill()
        self._ai_check()

    def _fill(self):
        online = {p.lower() for p in self.app.online_players()} if self.app.server.is_running else set()
        items = self.app.bots.entries()
        clash = [b["name"] for b in items if B.known_player(self.app.config.server_path, b["name"])]
        self.clash_lbl.setText(t("Dikkat: şu botların adı bu sunucudaki gerçek bir oyuncuyla aynı: {list}. Gerçek oyuncu "
                                 "bot sanılır (hile koruması ve bakım modu ona dokunmaz). Botu silip başka adla ekle.",
                                 list=", ".join(clash)) if clash else "")
        self.clash_lbl.setVisible(bool(clash))
        self.table.setRowCount(len(items))
        for r, b in enumerate(items):
            dim = dict(DIMS).get(b.get("dim"), b.get("dim", ""))
            pos = f"{t(dim)} · {b['x']:.0f} {b['y']:.0f} {b['z']:.0f}"
            act = t(ACTION_NAMES.get(b.get("action", "none"), "")).split(" (")[0]
            if b.get("action") in ("attack", "use"):
                act += " · " + (t("her {n} tick", n=b["interval"]) if b.get("interval") else t("sürekli"))
            vals = [b["name"], pos, act, "",
                    t("Sunucuda") if b["name"].lower() in online else t("Yok")]
            for c, v in enumerate(vals):
                it = QTableWidgetItem(v)
                if c == 3 and b.get("auto"):
                    it.setIcon(icons.icon("check", TOKENS["accent"], 16))
                if c == 4:
                    it.setForeground(Qt.green if v == t("Sunucuda") else Qt.gray)
                self.table.setItem(r, c, it)

    def _selected(self):
        r = self.table.currentRow()
        items = self.app.bots.entries()
        return items[r] if 0 <= r < len(items) else None

    def _pick(self):
        b = self._selected()
        if not b:
            return
        self.name.setText(b["name"])
        self.auto.setChecked(bool(b.get("auto")))
        self.dim.setCurrentIndex(max(0, self.dim.findData(b.get("dim", "minecraft:overworld"))))
        for sp, k in ((self.x, "x"), (self.y, "y"), (self.z, "z"), (self.yaw, "yaw"), (self.pitch, "pitch")):
            sp.setValue(float(b.get(k, 0)))
        self.action.setCurrentIndex(max(0, self.action.findData(b.get("action", "none"))))
        self.interval.setValue(int(b.get("interval", 0)))

    def _form(self):
        return {"name": self.name.text().strip(), "dim": self.dim.currentData(), "x": self.x.value(),
                "y": self.y.value(), "z": self.z.value(), "yaw": self.yaw.value(), "pitch": self.pitch.value(),
                "action": self.action.currentData(), "interval": self.interval.value(), "auto": self.auto.isChecked()}

    def _err(self, e):
        self.error(t(e.template, **e.kw) if hasattr(e, "template") else str(e))

    # ------------------------------------------------------------ işlemler
    def install(self, any_version=False):
        prov = self._prov()
        mc, soft = self._soft()
        sp = self.app.config.server_path
        self.btn_install.setEnabled(False)
        self.prov_lbl.setText(t("{name} indiriliyor…", name=B.PROVIDERS[prov]["name"]))

        def run():
            try:
                self.install_done.emit(B.install(sp, prov, soft, mc, is_modded(sp), any_version), None)
            except Exception as e:
                self.install_done.emit(None, e)
        threading.Thread(target=run, daemon=True).start()

    def _installed(self, name, err):
        self.btn_install.setEnabled(True)
        if err is not None and getattr(err, "no_version", False):
            from ..msgbox import ask
            if ask(self, t(err.template, **err.kw) + "\n\n" + t(
                    "Bu Minecraft sürümünü resmi olarak destekleyen bir sürüm henüz yok. En yeni sürümü yine de denemek "
                    "ister misin? Çalışmayabilir; çalışmazsa Eklentiler sayfasından kaldırabilirsin."), t("Onay")):
                self.install(any_version=True)
                return
            self.on_show()
            return
        if err:
            self._err(err)
        else:
            self.info(t("Kuruldu: {file}. Sunucuyu yeniden başlatınca botlar kullanılabilir.", file=name))
        self.on_show()

    def take_pos(self):
        name = self.from_player.currentText()
        if not name:
            return
        if self.app.server.is_running:
            try:
                self.app.server.send("save-all")
                import time
                time.sleep(1.5)
            except Exception:
                pass
        p = next((x for x in self.app.players.list_players() if x.name.lower() == name.lower()), None)
        d = self.app.players.details(p) if p else None
        if not d or not d.pos:
            self.error(t("{name} oyuncusunun konumu okunamadı.", name=name))
            return
        dim, x, y, z = d.pos
        self.dim.setCurrentIndex(max(0, self.dim.findData(dim)))
        self.x.setValue(x)
        self.y.setValue(y)
        self.z.setValue(z)
        self.yaw.setValue(d.rot[0])
        self.pitch.setValue(d.rot[1])

    def _name_ok(self, name):
        """Gerçek bir oyuncunun adıyla bot eklenmesini önler. Bu sunucudaki oyuncu: engelle. Yalnızca Mojang'da hesap
        var: Carpet'te engelle (bot o hesabın kimliği ve verisiyle girer), Spypaper motorunda uyar."""
        if self.app.bots.get(name):                  # var olan botu düzenleme
            return True
        src = B.known_player(self.app.config.server_path, name)
        if src:
            self.error(t("\"{name}\" bu sunucuya girmiş gerçek bir oyuncunun adı ({src}). Bota başka bir ad ver; "
                         "ör. Bot_{name}.", name=name, src=src))
            return False
        acc = B.mojang_account(name)
        if acc:
            if self._prov() == "carpet":
                self.error(t("\"{name}\" adında bir Minecraft hesabı var. Carpet, bu adla açılan botu o gerçek hesabın "
                             "kimliği ve verisiyle (envanter, konum) sokar; bu yüzden eklenemez. Ör. Bot_{name} kullan.",
                             name=name))
                return False
            return self.confirm(t("\"{name}\" adında bir Minecraft hesabı var. O kişi sunucuya girerse aynı adla iki "
                                  "oyuncu olur ve panel onu bot sanar (hile koruması ve bakım modu ona dokunmaz). Yine "
                                  "de bu adı kullanmak istiyor musun? Öneri: Bot_{name}", name=name))
        return True

    def save(self):
        if not self._name_ok(self.name.text().strip()):
            return False
        try:
            self.app.bots.upsert(self._form())
        except B.BotError as e:
            self._err(e)
            return False
        self._fill()
        return True

    def save_spawn(self):
        if self.save():
            self._spawn(self.app.bots.get(self.name.text().strip()))

    def _spawn(self, b):
        if not b:
            return
        if not self.app.server.is_running:
            self.info(t("Bot listeye kaydedildi; sunucu açılınca gelir."))
            return
        mc, soft = self._soft()
        try:
            self.app.bots.spawn(b, soft, self._level())
        except Exception as e:
            self._err(e)
            return
        self.info(t("{name} sunucuya getirildi.", name=b["name"]))
        self._fill_later()

    def spawn_sel(self):
        self._spawn(self._selected())

    def act_sel(self):
        b = self._selected()
        if b and self.app.server.is_running:
            try:
                self.app.bots.act(b, self._soft()[1])
            except Exception as e:
                self._err(e)

    def remove_sel(self):
        b = self._selected()
        if b and self.app.server.is_running:
            try:
                self.app.bots.remove(b["name"], self._soft()[1])
            except Exception as e:
                self._err(e)
            self._fill_later()

    def _fill_later(self):
        from PySide6.QtCore import QTimer
        QTimer.singleShot(2500, self._fill)   # giriş/çıkış satırı log'a düşünce durum yenilenir

    def delete_sel(self):
        b = self._selected()
        if not b:
            return
        if self.app.server.is_running:
            try:
                self.app.bots.remove(b["name"], self._soft()[1])
            except Exception:
                pass
        self.app.bots.delete(b["name"])
        self._fill()
