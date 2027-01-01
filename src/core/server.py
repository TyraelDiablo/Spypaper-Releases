"""Minecraft sunucu sürecini başlatma, durdurma ve komut gönderme.

Arayüzden bağımsızdır: olaylar callback ile bildirilir. Callback'ler
okuma thread'inden çağrılır; arayüz katmanı bunları kendi ana
thread'ine taşımalıdır (Qt'de sinyal ile).
"""
import os
import re
import subprocess
import threading
from collections import deque

STOPPED, STARTING, RUNNING, STOPPING = "stopped", "starting", "running", "stopping"


class ServerError(Exception):
    """template: çevrilebilir metin (Türkçe kaynak), kw: yer tutucular.
    Arayüz t(e.template, **e.kw) ile kullanıcının dilinde gösterir."""

    def __init__(self, template, **kw):
        self.template, self.kw = template, kw
        super().__init__(template.format(**kw) if kw else template)


class ServerProcess:
    def __init__(self, config):
        self.config = config
        self.process = None
        self.state = STOPPED
        self._lock = threading.Lock()
        self.on_line = None   # fn(str)
        self.on_state = None  # fn(state)
        self.hooks = []       # fn(str): her satırda, arayüzden bağımsız (ör. core.guard)
        self.send_hooks = []  # fn(str): gönderilen her komutta
        self.state_hooks = [] # fn(state): her durum değişiminde, arayüzden bağımsız (ör. core.discord)
        self.prestart_hooks = []  # fn(server_path): java başlamadan hemen önce
        self.start_notes = []     # prestart kancalarının konsola yazdırmak istediği satırlar (başlangıçta gösterilir)
        self.line_filters = []  # fn(str) -> True: satır panelin kendi sorgusunun yanıtı, gösterilmez (core.perf)
        self.history = deque(maxlen=5000)   # arayüz yeniden kurulunca konsol buradan dolar
        self.stop_requested = False
        self.crashed = False                # son kapanış beklenmedik miydi (durdurulmadan kapandı)
        self.exit_code = None
        self.run_id = 0                     # her başlatmada artar
        self.ended_run = 0                  # sona eren son çalıştırmanın numarası (çökme bekçisi için)
        self.external = False               # Spypaper dışında açık kalmış sunucuya yeniden bağlanıldı (core.attach)

    # --- durum ---
    @property
    def is_running(self):
        return self.process is not None and self.process.poll() is None

    def _set_state(self, state):
        self.state = state
        if state == RUNNING:
            self._flush_pending()
        elif state == STOPPED:
            self._pending = []
        for hook in list(self.state_hooks):
            try:
                hook(state)
            except Exception as e:
                print(f"[hook] {e}")
        if self.on_state:
            self.on_state(state)

    # --- kontrol ---
    def start(self):
        if self.is_running:
            raise ServerError("Sunucu zaten çalışıyor!")
        path = self.config.server_path
        jar = self.config.get("jar_name")
        if not os.path.exists(os.path.join(path, jar)):
            raise ServerError("Klasörde '{jar}' bulunamadı:\n{path}", jar=jar, path=path)

        self.start_notes = []
        for hook in list(self.prestart_hooks):     # ör. paketle gelen eklentiyi güncelle (core.playermsg)
            try:
                hook(path)
            except Exception as e:
                print(f"[prestart] {e}")
        from . import bedrock
        self.bedrock = bedrock.is_bedrock(path)
        if self.bedrock:
            return self._start_bedrock(path)
        cmd = [
            self.config.get("java_path"),
            f"-Xmx{self.config.get('ram_max')}",
            f"-Xms{self.config.get('ram_min')}",
            # Windows'ta Java konsol çıktısını yerel kod sayfasıyla (ör. cp1254) yazar; panel UTF-8 okur.
            # Bunlar olmadan sohbetteki ş, ğ, ı gibi harfler bozulur, gönderilen komutlardaki harfler de.
            "-Dfile.encoding=UTF-8", "-Dstdout.encoding=UTF-8", "-Dstderr.encoding=UTF-8",
            # Türkçe Windows'ta Java'nın varsayılan dili tr olur; "definition".upper() gibi dönüşümler noktasız ı/İ
            # üretip mod/eklentileri bozar (ör. Geyser özel eşya eşlemesi: "defınıtıon"). Sunucu süreci İngilizce
            # yerel ayarla çalışır; oyuncuya giden diller (Geyser default-locale vb.) kendi ayarlarından gelir.
            "-Duser.language=en", "-Duser.country=US",
        ]
        from .javaargs import JavaArgsError, parse
        try:
            cmd += parse(self.config.get("java_args"))
        except JavaArgsError as e:
            raise ServerError(e.template, **e.kw)
        if jar.endswith("_args.txt"):
            # Forge 1.17+ / NeoForge: jar yok, argüman dosyalarıyla başlatılır
            if os.path.exists(os.path.join(path, "user_jvm_args.txt")):
                cmd.append("@user_jvm_args.txt")
            cmd += [f"@{jar}", "nogui"]
        else:
            cmd += ["-jar", jar, "nogui"]
        if self.config.get("rcon_attach") is not False:
            try:
                from .attach import ensure_rcon
                ensure_rcon(path)               # Spypaper kapansa da sonra yeniden bağlanılabilsin
            except Exception as e:
                print(f"[attach] {e}")
        kwargs = {}
        if os.name == "nt":
            kwargs["creationflags"] = subprocess.CREATE_NO_WINDOW
        try:
            self.process = subprocess.Popen(
                cmd, cwd=path,
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                text=True, encoding="utf-8", errors="replace", bufsize=1, **kwargs,
            )
        except Exception as e:
            raise ServerError("Sunucu başlatılamadı:\n{e}", e=e)

        self.history.clear()
        self._show_notes()
        self.external = False
        self.stop_requested = False
        self.crashed = False
        self.exit_code = None
        self.run_id += 1
        self._set_state(STARTING)
        threading.Thread(target=self._read_output, daemon=True).start()

    def _start_bedrock(self, path):
        """Bedrock Dedicated Server: Java yok, kendi exe'si; konsolu stdin/stdout."""
        from . import bedrock
        exe = os.path.join(path, bedrock.exe_name())
        if not os.path.isfile(exe):
            raise ServerError("Klasörde '{jar}' bulunamadı:\n{path}", jar=bedrock.exe_name(), path=path)
        kwargs = {"creationflags": subprocess.CREATE_NO_WINDOW} if os.name == "nt" else {}
        env = dict(os.environ)
        if os.name != "nt":
            env["LD_LIBRARY_PATH"] = path
        try:
            self.process = subprocess.Popen(
                [exe], cwd=path, env=env,
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                text=True, encoding="utf-8", errors="replace", bufsize=1, **kwargs,
            )
        except Exception as e:
            raise ServerError("Sunucu başlatılamadı:\n{e}", e=e)
        self.history.clear()
        self.external = False
        self.stop_requested = False
        self.crashed = False
        self.exit_code = None
        self.run_id += 1
        try:                     # BDS log dosyası yazmaz: panelin log izleyicisi için konsolu logs/latest.log'a yazar
            os.makedirs(os.path.join(path, "logs"), exist_ok=True)
            _archive_latest(os.path.join(path, "logs"))       # Java gibi: eskisi tarih-n.log.gz olur (geçmiş kaybolmaz)
            self._blog = open(os.path.join(path, "logs", "latest.log"), "w", encoding="utf-8")
        except OSError:
            self._blog = None
        self._set_state(STARTING)
        threading.Thread(target=self._read_output, daemon=True).start()

    def attach(self):
        """Sunucu klasöründe hâlâ çalışan bir java süreci varsa ona bağlanır. True: bağlandı."""
        if self.is_running:
            return False
        try:
            from .attach import ExternalProcess, find_process
            ps = find_process(self.config.server_path)
            if not ps:
                return False
            proc = ExternalProcess(ps, self.config.server_path)
        except Exception as e:
            print(f"[attach] {e}")
            return False
        self.history.clear()
        try:                                    # bağlamı göstermek için log'un son satırları
            with open(os.path.join(self.config.server_path, "logs", "latest.log"), encoding="utf-8",
                      errors="replace") as f:
                from .attach import normalize
                from .perf import HIDE, _msg
                for ln in f.readlines()[-300:]:
                    ln = normalize(ln)
                    if ln and not HIDE.match(_msg(ln)) and not self._filtered(ln):   # TPS sorguları gizli
                        self.history.append(ln)
        except OSError:
            pass
        self.process = proc
        self.external = True
        self.stop_requested = False
        self.crashed = False
        self.exit_code = None
        self.run_id += 1
        self._set_state(RUNNING)
        threading.Thread(target=self._read_output, daemon=True).start()
        return True

    @property
    def can_send(self):
        return self.is_running and (not self.external or self.process.writable)

    def stop(self):
        if self.is_running:
            self.stop_requested = True
            self.send("stop")
            self._set_state(STOPPING)

    def send(self, command):
        """Komut gönderir. Sunucu kapalıysa ServerError fırlatır."""
        if not self.is_running:
            raise ServerError("Sunucu kapalı iken komut gönderilemez!")
        command = command.strip().lstrip("/")
        if not command:
            return
        if getattr(self, "bedrock", False) and command.split()[0].lower() == "save-all":
            # Bedrock'ta save-all yok: yedek için yazmayı durdurur, bir dakika sonra sürdürür
            command = "save hold"
            t = threading.Timer(60, lambda: self.try_send("save resume"))
            t.daemon = True
            t.start()
        if self.external and not self.process.writable:
            raise ServerError("Bu sunucu Spypaper kapalıyken açık kaldı ve RCON kapalı; konsol yalnızca okunabilir. "
                              "Komut gönderebilmek için sunucuyu bir kez Spypaper'dan yeniden başlat.")
        if getattr(self, "state", None) == STARTING and command.split()[0].lower() not in ("stop", "end"):
            # 26.4'ten beri sunucu açılırken konsol komutlarını reddediyor: "Done" gelince sırayla gönderilir
            pending = getattr(self, "_pending", None)
            if pending is None:
                pending = self._pending = []
            pending.append(command)
            return
        for hook in list(self.send_hooks):
            try:
                hook(command)
            except Exception as e:
                print(f"[hook] {e}")
        with self._lock:
            try:
                self.process.stdin.write(command + "\n")
                self.process.stdin.flush()
            except Exception as e:
                raise ServerError("Komut gönderilemedi: {e}", e=e)

    def _show_notes(self):
        for note in self.start_notes:
            line = "[Spypaper] " + note
            self.history.append(line)
            if self.on_line:
                self.on_line(line)
        self.start_notes = []

    def _flush_pending(self):
        pending, self._pending = getattr(self, "_pending", None) or [], []
        for cmd in pending:
            try:
                self.send(cmd)
            except ServerError:
                pass

    def try_send(self, command):
        """Sunucu kapalıysa sessizce geçer."""
        try:
            self.send(command)
            return True
        except ServerError:
            return False

    def _filtered(self, line):
        for f in list(self.line_filters):
            try:
                if f(line):
                    return True
            except Exception as e:
                print(f"[filter] {e}")
        return False

    def _read_output(self):
        proc = self.process
        run = self.run_id
        while proc.poll() is None:
            line = proc.stdout.readline()
            if not line:
                break
            clean = line.rstrip()
            blog = getattr(self, "_blog", None)
            if blog:
                try:
                    blog.write(clean + "\n")
                    blog.flush()
                except (OSError, ValueError):
                    pass
            phase = line_phase(clean)
            if phase == RUNNING:
                self._set_state(RUNNING)
            elif phase == STOPPING:
                self.stop_requested = True          # konsoldan /stop da isteyerek durdurmadır
                self._set_state(STOPPING)
            if self._filtered(clean):
                continue
            self.history.append(clean)
            for hook in list(self.hooks):
                try:
                    hook(clean)
                except Exception as e:
                    print(f"[hook] {e}")
            if self.on_line:
                self.on_line(clean)
        blog, self._blog = getattr(self, "_blog", None), None
        if blog:
            try:
                blog.close()
            except OSError:
                pass
        try:
            self.exit_code = proc.wait(timeout=10)
        except Exception:
            self.exit_code = None
        self.crashed = not self.stop_requested
        self.ended_run = run
        self._set_state(STOPPED)


# "[12:00:00 INFO]: ", "[12:00:00] [Server thread/INFO] [minecraft/…]: " | Bedrock "[2026-12-04 14:00:00:123 INFO] "
_PREFIX_RE = re.compile(r"^(?:NO LOG FILE! - )?[\d\-: ]*(?:(?:\[[^\]]*\]\s*)+:\s+|\[[^\]]*\]\s+)")
_ANSI_RE = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")


def line_phase(line):
    """Satır sunucunun açıldığını (RUNNING) ya da durduğunu (STOPPING) mu bildiriyor; değilse None.
    Yalnızca iletinin başına bakılır: sohbete "Stopping server" yazan oyuncu durumu değiştiremez."""
    line = _ANSI_RE.sub("", line)
    m = _PREFIX_RE.match(line)
    msg = line[m.end():] if m else line
    if msg.startswith(("Done (", "For help, type", "Server started.")):
        return RUNNING
    if msg.startswith(("Stopping server", "Stopping the server", "Server stop requested")):
        return STOPPING
    return None


_LEVEL_RE = __import__("re").compile(r"[\[/ ](INFO|WARN|ERROR|FATAL|SEVERE)\]")


def classify_log_line(text):
    """Log satırının türü: error / warn / cmd / info / plain.
    Hem '[12:00:00] [Server thread/WARN]:' hem Paper konsolu '[12:00:00 WARN]:' tanınır."""
    m = _LEVEL_RE.search(text[:60])
    level = m.group(1) if m else ""
    if level in ("ERROR", "FATAL", "SEVERE") or "Exception" in text:
        return "error"
    if level == "WARN":
        return "warn"
    if "issued server command:" in text:
        return "cmd"
    if level == "INFO":
        return "info"
    return "plain"


def _archive_latest(logs):
    """logs/latest.log -> logs/YYYY-MM-DD-n.log.gz (Java sunucularının yaptığı gibi)."""
    import gzip
    import shutil
    from datetime import datetime
    src = os.path.join(logs, "latest.log")
    try:
        if not os.path.isfile(src) or os.path.getsize(src) == 0:
            return
        day = datetime.fromtimestamp(os.path.getmtime(src)).strftime("%Y-%m-%d")
        n = 1
        while os.path.exists(os.path.join(logs, f"{day}-{n}.log.gz")):
            n += 1
        with open(src, "rb") as fi, gzip.open(os.path.join(logs, f"{day}-{n}.log.gz"), "wb") as fo:
            shutil.copyfileobj(fi, fo)
    except OSError:
        pass
