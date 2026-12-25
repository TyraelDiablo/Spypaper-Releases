"""Spypaper çekirdek katmanı — arayüzden bağımsız iş mantığı.

Kullanım:
    from core import Settings, App
    settings = Settings()
    app = App(settings.servers()[0])
    app.server.start()
"""
import os

from .config import N_, Settings, ServerProfile, get_base_dir, resource_dir, detect_jars, detect_version, is_modded
from .server import ServerProcess, ServerError, classify_log_line
from .players import PlayerService
from .files import PluginStore, ServerProperties, BackupManager
from .maintenance import Maintenance
from .logwatch import LogWatcher, ProcessMetrics
from .logtrans import LogTranslator


class App:
    """Tek bir sunucunun tüm servisleri; arayüz yalnızca bununla konuşur.
    config: ServerProfile (get/set/server_path)."""

    def __init__(self, profile):
        self.config = profile
        sp = profile.server_path
        self.server = ServerProcess(profile)
        self.players = PlayerService(sp)
        self.plugins = PluginStore(sp, profile)
        self.properties = ServerProperties(sp)
        self.backups = BackupManager(sp, keep=lambda: profile.get("backup_keep"))
        self.cloud_state = ("", "")       # (durum, ayrıntı): "uploading" / "ok" / "error"
        self.backups.after_create = self._cloud_upload
        self.logs = LogWatcher(sp)
        from .bots import Bots
        self.bots = Bots(profile, self.server)
        self.maintenance = Maintenance(profile, self.server, self.properties, self.backups, online=self.real_players)
        self.metrics = ProcessMetrics(self.server, profile)
        self.logtrans = LogTranslator(self.players.translations)
        from .guard import Guard
        self.guard = Guard(profile, self.server)
        self.guard.is_bot = self.bots.is_bot
        from .scheduler import Scheduler
        self.scheduler = Scheduler(profile, self.server, self.backups)
        def _bedrock_names(line, cfg=self.config):
            if "xuid" in line:
                from . import bedrock_players
                bedrock_players.on_line(cfg.server_path, line)
        self.server.hooks.append(_bedrock_names)
        from .ingame_ai import IngameAI
        self.ingame_ai = IngameAI(profile, self.server, self.bots, tr=lambda *a, **k: self.scheduler.tr(*a, **k))
        from .perf import PerfMonitor
        self.perf = PerfMonitor(profile, self.server)
        from .pregen import Pregen
        self.pregen = Pregen(self.server, self.real_players)
        from .sanctions import Sanctions
        self.sanctions = Sanctions(profile, self.server)
        from .perfhist import PerfHistory
        self.perfhist = PerfHistory(self)
        from .discord import Discord
        self.discord = Discord(profile, self.server)
        self.discord.logtrans = self.logtrans
        self.maintenance.notify = lambda started: self.discord.event("maintenance", started=started)
        self.scheduler.notify = lambda name, status: self.discord.event("task", name=name, status=status)
        self.player_locales = {}                     # oyuncu adı -> oyun dili (SpypaperMessages eklentisinden)
        self.server.line_filters.append(self._locale_line)
        try:
            from . import playermsg
            if playermsg.plugin_installed(sp):
                playermsg.write_plugin_texts(sp)
                if not self.server.is_running:
                    playermsg.refresh_plugin(sp)     # Spypaper güncellenince eklenti de (bot motoru vb.)     # yeni Spypaper sürümü / yeni dil: çeviriler güncel kalsın
        except OSError as e:
            print(f"[playermsg] {e}")
        self.server.state_hooks.append(self._bots_on_start)
        self.server.prestart_hooks.append(lambda path: __import__("core.playermsg", fromlist=["x"]).refresh_plugin(path))
        self.server.prestart_hooks.append(lambda path: __import__("core.bedrock_players", fromlist=["x"]).apply_pending(path))
        # Bedrock haritasının web sunucusu 8100'ü tutuyor olabilir: başka bir sunucu başlarken kapatılır
        # (yoksa o sunucudaki BlueMap "Address already in use" ile yüklenemez).
        self.server.prestart_hooks.append(lambda path: __import__("core.bedrock_map", fromlist=["x"]).web.release_for(path))
        self.server.prestart_hooks.append(self._tunnel_autostart)
        self.server.prestart_hooks.append(self._mod_compat)
        self.scheduler.reporter = self._report
        self.scheduler.on_report = lambda title, lines: self.discord.event("report", name=title, text="\n".join(__import__("core.report", fromlist=["x"]).plain(lines)))

    def _cloud_upload(self, zip_path):
        """Sunucu ayarında bulut yedekleme açıksa ve Google Drive bağlıysa yedeği arka planda yükler."""
        from . import gdrive
        if not (self.config.get("cloud_backup") and gdrive.linked() and gdrive.configured()):
            return
        self.cloud_state = ("uploading", os.path.basename(zip_path))
        try:
            keep = int(self.config.get("backup_keep") or 0)
        except (TypeError, ValueError):
            keep = 0

        def done(state, detail):
            self.cloud_state = (state, detail)
        gdrive.upload_async(zip_path, self.config.name, keep=keep, log=done)

    def _mod_compat(self, path):
        """Yeni Minecraft sürümünü desteklemediğini bildiren modları başlamadan önce kapatır (core.modcompat);
        panelin kapattığı modlardan yeniden uyumlu olanları açar. Fabric uyumsuz modla sunucuyu hiç açmaz."""
        from . import height, maps
        height.refresh_nolava(path)
        try:                                        # 26.x: dünya ayarları Paper ile diğerleri arasında farklı yerde
            from .danger import level_name
            maps.mirror_world_settings(os.path.join(path, level_name(self.properties)))
        except Exception:
            pass                 # Spypaper'ın kendi lav modu/eklentisi: güncel sürümü koy
        if not is_modded(path):
            return
        from . import modcompat, software
        mc = software.current(path, self.config.get("jar_name"))[1]
        off, on = modcompat.check(self.plugins.folder, mc)
        tr = self.scheduler.tr
        for name, rng in off:
            self.server.start_notes.append(tr("{name} Minecraft {mc} ile uyumsuz ({rng}); devre dışı bırakıldı.",
                                              name=name, mc=mc, rng=rng or "?"))
        if off:
            self.server.start_notes.append(tr("Uyumlu sürümleri bulmak için Modlar sayfasında \"Güncellemeleri "
                                              "denetle\"ye bas. Güncellenen mod kendiliğinden yeniden açılır."))
        for name, _rng in on:
            self.server.start_notes.append(tr("{name} artık Minecraft {mc} ile uyumlu; yeniden etkinleştirildi.",
                                              name=name, mc=mc))

    def _tunnel_autostart(self, path):
        """Sunucu başlarken playit tüneli (ayarlıysa ve hesap bağlıysa) arka planda başlar."""
        from . import tunnel
        if self.config.get("tunnel_auto") and tunnel.installed() and tunnel.read_secret():
            try:
                tunnel.agent.start()
            except tunnel.TunnelError:
                pass

    def attach(self):
        """Spypaper açılınca hâlâ çalışan sunucuya yeniden bağlanır (core.attach)."""
        return self.server.attach()

    def _locale_line(self, line):
        from .playermsg import parse_locale
        got = parse_locale(line)
        if got:
            self.player_locales[got[0].lower()] = got[1]
            return True                              # konsolda gösterilmez
        return False

    def _report(self, hours):
        from . import report
        title, lines = report.build(self, hours, tr=self.scheduler.tr)
        report.save(self.config.server_path, title, lines)
        return title, lines

    def online_players(self):
        """Log'daki giriş/çıkışlara göre şu an içerideki oyuncular (log'u panel okur, burada okunmaz:
        okunursa panelin olay akışı o satırları kaçırır)."""
        if not self.server.is_running:
            return []
        from .logwatch import online_timeline
        return sorted(online_timeline(self.logs.events)[1])

    def real_players(self):
        """Çevrimiçi oyuncular, bot oyuncular hariç (bakım, ön oluşturma, raporlar)."""
        return [p for p in self.online_players() if not self.bots.is_bot(p)]

    def _bots_on_start(self, state):
        if state != "running" or not any(b.get("auto") for b in self.bots.entries()):
            return
        import threading

        def go():
            from .danger import level_name
            mc, soft = detect_version(self.config.server_path)[:2]
            n = self.bots.autostart(soft, level_name(self.properties))
            if n:
                self.server.history.append("[Spypaper] " + self.scheduler.tr("{n} bot yerine kondu.", n=n))
        threading.Timer(5, go).start()                  # eklentiler tamamen hazır olsun

    @property
    def id(self):
        return self.config.id

    def set_server_path(self, path):
        if self.server.is_running:
            raise ServerError("Sunucu çalışırken klasör değiştirilemez!")
        self.config.set("server_path", path)
        for svc in (self.players, self.plugins, self.properties, self.backups, self.logs):
            svc.set_server_path(path)
