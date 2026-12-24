"""Bulut yedekleme: Google Drive.

Bağlama (OAuth 2.0, masaüstü uygulaması, PKCE + yerel geri dönüş adresi):
  tarayıcıda Google girişi -> kullanıcı "Spypaper Drive'a dosya yazabilsin" iznini verir -> Google tarayıcıyı
  http://127.0.0.1:<port>/ adresine geri yollar -> Spypaper kodu alır -> /token ile yenileme anahtarı.
İzin yalnızca `drive.file`: Spypaper yalnızca kendi oluşturduğu dosya/klasörleri görür; kullanıcının diğer
Drive dosyalarına erişemez. Yenileme anahtarı Spypaper klasöründeki gdrive_token.json'da tutulur (config.json'dan
ayrı: ayar paylaşılırken anahtar gitmesin).

Yedek akışı: BackupManager.create() bir zip ürettikten sonra (sunucu ayarında "cloud_backup" açıksa) zip
"Spypaper Yedekleri/<sunucu adı>/" klasörüne sürdürülebilir (resumable) yüklemeyle gönderilir; klasörde
yerel "saklanacak yedek sayısı" kadar en yeni dosya kalır.

Masaüstü istemcilerinde istemci kimliği ve "secret" gizli sayılmaz (Google exe'ye gömülmelerini bekler).
"""
import base64
import hashlib
import http.server
import json
import os
import secrets
import socketserver
import threading
import time
import urllib.error
import urllib.parse
import urllib.request

from . import N_

CLIENT_FILE = "gdrive_client.json"   # {"client_id": ..., "client_secret": ...}; depoda tutulmaz (.gitignore)


def _client():
    """İstemci bilgileri: exe'ye gömülü (build.bat --add-data) ya da Spypaper klasöründeki gdrive_client.json."""
    from .config import get_base_dir, resource_dir
    for base in (resource_dir(), get_base_dir()):
        try:
            with open(os.path.join(base, CLIENT_FILE), encoding="utf-8") as f:
                d = json.load(f)
            d = d.get("installed", d)                 # Google'ın indirdiği client_secret_*.json biçimi de olur
            if d.get("client_id") and d.get("client_secret"):
                return d["client_id"], d["client_secret"]
        except (OSError, ValueError):
            continue
    return "", ""
SCOPE = "https://www.googleapis.com/auth/drive.file openid email"
AUTH_URL = "https://accounts.google.com/o/oauth2/v2/auth"
TOKEN_URL = "https://oauth2.googleapis.com/token"
API = "https://www.googleapis.com/drive/v3"
UPLOAD = "https://www.googleapis.com/upload/drive/v3/files"
ROOT_FOLDER = "Spypaper Yedekleri"
FOLDER_MIME = "application/vnd.google-apps.folder"
CHUNK = 8 * 1024 * 1024


class DriveError(Exception):
    def __init__(self, template, **kw):
        super().__init__(template.format(**kw) if kw else template)
        self.template, self.kw = template, kw


# ---------------- anahtar dosyası ----------------
def token_file():
    from .config import get_base_dir
    return os.path.join(get_base_dir(), "gdrive_token.json")


SECRET_KEYS = ("refresh_token", "access_token")      # diskte Windows hesabına bağlı şifreli (DPAPI) durur


def _load():
    from .config import hide_file
    from .secrets import unprotect
    try:
        with open(token_file(), encoding="utf-8") as f:
            d = json.load(f)
        if not isinstance(d, dict):
            return {}
    except (OSError, ValueError):
        return {}
    plain = any(d.get(k) and not str(d[k]).startswith(("dpapi:", "b64:")) for k in SECRET_KEYS)
    for k in SECRET_KEYS:
        if d.get(k):
            d[k] = unprotect(d[k])
    try:
        if plain:                        # eski sürümden kalan düz metin dosya: şifreleyip yeniden yaz
            _save(d)
        else:
            hide_file(token_file(), system=True)
    except OSError:
        pass
    return d


def _save(d):
    from .config import hide_file
    from .secrets import protect
    d = {k: (protect(v) if k in SECRET_KEYS and v else v) for k, v in d.items()}
    p = token_file()
    tmp = p + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(d, f, indent=2)
    hide_file(p, False)
    os.replace(tmp, p)
    hide_file(p, system=True)


def secure_file():
    """Açılışta: anahtar dosyası varsa şifreli ve gizli olduğundan emin olur (Drive sayfası hiç açılmasa da)."""
    if os.path.isfile(token_file()):
        _load()


def linked():
    d = _load()
    if d.get("scope") is not None and "auth/drive.file" not in d["scope"]:
        return False
    return bool(d.get("refresh_token"))


def account():
    return _load().get("email", "")


def unlink():
    d = _load()
    tok = d.get("refresh_token")
    if tok:
        try:
            _post("https://oauth2.googleapis.com/revoke", {"token": tok})
        except Exception:
            pass
    try:
        os.remove(token_file())
    except OSError:
        pass


def configured():
    return all(_client())


# ---------------- HTTP ----------------
def _post(url, form):
    req = urllib.request.Request(url, data=urllib.parse.urlencode(form).encode(),
                                 headers={"Content-Type": "application/x-www-form-urlencoded"})
    with urllib.request.urlopen(req, timeout=30) as r:
        return json.loads(r.read() or b"{}")


def _request(method, url, token, body=None, headers=None, raw=None, timeout=60):
    h = {"Authorization": f"Bearer {token}"}
    h.update(headers or {})
    data = raw
    if body is not None:
        data = json.dumps(body).encode()
        h["Content-Type"] = "application/json; charset=UTF-8"
    req = urllib.request.Request(url, data=data, headers=h, method=method)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            txt = r.read()
            return r.status, dict(r.headers), (json.loads(txt) if txt and txt[:1] in b"{[" else txt)
    except urllib.error.HTTPError as e:
        txt = e.read().decode("utf-8", "replace")
        if e.code == 308:                           # sürdürülebilir yükleme: devam
            return 308, dict(e.headers), None
        if e.code == 403 and ("insufficientPermissions" in txt or "insufficient authentication scopes" in txt):
            # Drive kutusu işaretlenmeden bağlanmış eski bağlantı: geçersiz say, yeniden bağlansın
            unlink()
            raise DriveError(N_("Google Drive izni verilmedi. Yeniden bağlan ve izin ekranında Google Drive kutusunu işaretle."))
        raise DriveError(N_("Google Drive hatası ({code}): {msg}"), code=e.code, msg=txt[:300])


def access_token():
    d = _load()
    if not d.get("refresh_token"):
        raise DriveError(N_("Google Drive bağlı değil."))
    if d.get("access_token") and d.get("expires", 0) > time.time() + 60:
        return d["access_token"]
    cid, csec = _client()
    try:
        r = _post(TOKEN_URL, {"client_id": cid, "client_secret": csec,
                              "refresh_token": d["refresh_token"], "grant_type": "refresh_token"})
    except urllib.error.HTTPError as e:
        if e.code in (400, 401):
            raise DriveError(N_("Google Drive izni geri alınmış ya da süresi dolmuş. Yeniden bağla."))
        raise
    d["access_token"] = r["access_token"]
    d["expires"] = time.time() + int(r.get("expires_in", 3600))
    _save(d)
    return d["access_token"]


# ---------------- bağlama (OAuth) ----------------
def _page(ok, msg):
    """Tarayıcıya dönen sayfa: Spypaper renkleri, animasyonlu onay/çarpı simgesi."""
    color = "#3ddc84" if ok else "#e5484d"
    mark = ('<path class="m" d="M30 52 l14 14 l28 -30"/>' if ok
            else '<path class="m" d="M34 34 L66 66 M66 34 L34 66"/>')
    return f"""<!doctype html><html><head><meta charset="utf-8"><title>Spypaper</title><style>
body{{margin:0;height:100vh;display:flex;align-items:center;justify-content:center;flex-direction:column;
background:radial-gradient(circle at 50% 35%,#1d2230,#0d0f14 70%);color:#e9edf5;
font-family:"Segoe UI Variable","Segoe UI",system-ui,-apple-system,sans-serif}}
svg{{width:120px;height:120px}}
.c{{fill:none;stroke:{color};stroke-width:5;stroke-dasharray:283;stroke-dashoffset:283;
animation:d .7s ease-out forwards;transform-origin:50% 50%}}
.m{{fill:none;stroke:{color};stroke-width:7;stroke-linecap:round;stroke-linejoin:round;
stroke-dasharray:80;stroke-dashoffset:80;animation:d .45s .6s ease-out forwards}}
@keyframes d{{to{{stroke-dashoffset:0}}}}
h1{{font-weight:600;font-size:26px;margin:22px 0 6px;opacity:0;animation:f .5s .9s forwards}}
p{{color:#9aa3b5;margin:0;opacity:0;animation:f .5s 1.1s forwards}}
.b{{margin-top:34px;font-size:13px;letter-spacing:.12em;color:#5f6778;opacity:0;animation:f .5s 1.3s forwards}}
@keyframes f{{to{{opacity:1}}}}
</style></head><body>
<svg viewBox="0 0 100 100"><circle class="c" cx="50" cy="50" r="45"/>{mark}</svg>
<h1>{msg}</h1><p>Spypaper · Google Drive</p><div class="b">SPYPAPER</div>
</body></html>"""


class _Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        q = urllib.parse.parse_qs(urllib.parse.urlparse(self.path).query)
        if not q:                                   # favicon vb.
            self.send_response(404)
            self.end_headers()
            return
        self.server.result = {k: v[0] for k, v in q.items()}
        ok = "code" in self.server.result
        msg = self.server.texts[0 if ok else 1]
        body = _page(ok, msg).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *a):
        pass


def link(open_url, texts=("Spypaper bağlandı. Bu sekmeyi kapatabilirsin.", "Bağlantı iptal edildi."),
         timeout=300, stop=None):
    """Tarayıcıda Google izin sayfasını açar, geri dönüşü bekler, anahtarı kaydeder. Hesap e-postasını döndürür."""
    if not configured():
        raise DriveError(N_("Google Drive istemci bilgileri eksik."))
    CLIENT_ID, CLIENT_SECRET = _client()
    verifier = secrets.token_urlsafe(64)
    challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).rstrip(b"=").decode()
    state = secrets.token_urlsafe(16)
    srv = socketserver.TCPServer(("127.0.0.1", 0), _Handler)
    srv.timeout = 1
    srv.result, srv.texts = None, texts
    redirect = f"http://127.0.0.1:{srv.server_address[1]}/"
    url = AUTH_URL + "?" + urllib.parse.urlencode({
        "client_id": CLIENT_ID, "redirect_uri": redirect, "response_type": "code", "scope": SCOPE,
        "code_challenge": challenge, "code_challenge_method": "S256", "state": state,
        "access_type": "offline", "prompt": "consent"})
    open_url(url)
    end = time.time() + timeout
    try:
        while srv.result is None and time.time() < end and not (stop and stop.is_set()):
            srv.handle_request()
    finally:
        srv.server_close()
    res = srv.result or {}
    if not res:
        raise DriveError(N_("Google'dan yanıt gelmedi (süre doldu ya da iptal edildi)."))
    if res.get("state") != state or "code" not in res:
        raise DriveError(N_("Google izni verilmedi: {e}"), e=res.get("error", "?"))
    tok = _post(TOKEN_URL, {"client_id": CLIENT_ID, "client_secret": CLIENT_SECRET, "code": res["code"],
                            "code_verifier": verifier, "grant_type": "authorization_code", "redirect_uri": redirect})
    if "auth/drive.file" not in (tok.get("scope") or res.get("scope") or ""):
        # Google'ın izin ekranında "Drive" kutusu işaretlenmeden onaylanmış: yalnızca e-posta izni gelir.
        try:
            _post("https://oauth2.googleapis.com/revoke", {"token": tok.get("refresh_token") or tok.get("access_token", "")})
        except Exception:
            pass
        raise DriveError(N_("Google Drive izni verilmedi. Yeniden bağlan ve izin ekranında Google Drive kutusunu işaretle."))
    if not tok.get("refresh_token"):
        raise DriveError(N_("Google yenileme anahtarı vermedi. Bağlantıyı kesip yeniden dene."))
    email = ""
    try:
        payload = tok.get("id_token", "").split(".")[1]
        email = json.loads(base64.urlsafe_b64decode(payload + "=" * (-len(payload) % 4))).get("email", "")
    except Exception:
        pass
    _save({"refresh_token": tok["refresh_token"], "access_token": tok.get("access_token"),
           "expires": time.time() + int(tok.get("expires_in", 3600)), "email": email,
           "scope": tok.get("scope") or res.get("scope") or ""})
    return email


# ---------------- klasörler / dosyalar ----------------
def _q(s):
    return s.replace("\\", "\\\\").replace("'", "\\'")


def _find_folder(token, name, parent=None):
    q = f"mimeType='{FOLDER_MIME}' and name='{_q(name)}' and trashed=false"
    if parent:
        q += f" and '{parent}' in parents"
    _s, _h, r = _request("GET", f"{API}/files?" + urllib.parse.urlencode({"q": q, "fields": "files(id,name)",
                                                                          "spaces": "drive"}), token)
    files = r.get("files") or []
    return files[0]["id"] if files else None


def folder(token, name, parent=None):
    fid = _find_folder(token, name, parent)
    if fid:
        return fid
    body = {"name": name, "mimeType": FOLDER_MIME}
    if parent:
        body["parents"] = [parent]
    _s, _h, r = _request("POST", f"{API}/files?fields=id", token, body=body)
    return r["id"]


def server_folder(token, server_name):
    return folder(token, server_name or "Sunucu", folder(token, ROOT_FOLDER))


def list_files(token, parent):
    q = f"'{parent}' in parents and trashed=false and mimeType!='{FOLDER_MIME}'"
    _s, _h, r = _request("GET", f"{API}/files?" + urllib.parse.urlencode(
        {"q": q, "fields": "files(id,name,size,createdTime)", "orderBy": "createdTime desc", "pageSize": 200}), token)
    return r.get("files") or []


def upload(path, server_name, progress=None, keep=0):
    """Zip'i sunucunun Drive klasörüne yükler; keep>0 ise en yeni `keep` dosya kalır. Drive dosya kimliğini döndürür."""
    token = access_token()
    parent = server_folder(token, server_name)
    size = os.path.getsize(path)
    meta = {"name": os.path.basename(path), "parents": [parent]}
    _s, h, _r = _request("POST", f"{UPLOAD}?uploadType=resumable", token, body=meta,
                         headers={"X-Upload-Content-Type": "application/zip", "X-Upload-Content-Length": str(size)})
    session = h.get("Location") or h.get("location")
    if not session:
        raise DriveError(N_("Google Drive yükleme oturumu açılamadı."))
    sent, fid = 0, None
    with open(path, "rb") as f:
        while sent < size:
            chunk = f.read(CHUNK)
            end = sent + len(chunk) - 1
            for attempt in range(4):
                try:
                    st, h, r = _request("PUT", session, access_token(), raw=chunk, timeout=300,
                                        headers={"Content-Length": str(len(chunk)),
                                                 "Content-Range": f"bytes {sent}-{end}/{size}"})
                    break
                except (OSError, DriveError):
                    if attempt == 3:
                        raise
                    time.sleep(2 * (attempt + 1))
            sent = end + 1
            if progress:
                progress(sent, size)
            if st in (200, 201):
                fid = (r or {}).get("id")
    if keep and keep > 0:
        for old in list_files(access_token(), parent)[keep:]:
            try:
                _request("DELETE", f"{API}/files/{old['id']}", access_token())
            except DriveError:
                pass
    return fid


def upload_async(path, server_name, keep=0, log=None):
    def work():
        try:
            upload(path, server_name, keep=keep)
            if log:
                log("ok", os.path.basename(path))
        except Exception as e:
            if log:
                log("error", str(e))
    threading.Thread(target=work, daemon=True).start()
