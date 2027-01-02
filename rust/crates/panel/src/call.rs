//! Arayüzün istekleri. Yöntem adları rust/ui/api.js'tekilerle aynıdır.
use crate::{
    bds, bots, content, copies, create, danger, dashboard, discord, esplora, extras, files, game, javas, languages,
    logs, map, maps, mods, network, people, props, protect, proxy, remote, role, system, tasks, teams, upgrade, upkeep,
};
use crate::{Panel, Session, Slot};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Map, Value};
use spypaper_core::auth::PanelAuth;
use spypaper_core::creator;
use spypaper_core::error::Error;
use spypaper_core::java;
use spypaper_core::safemode::{self, Verdict};
use spypaper_core::{bedrock, detect, ServerProfile};
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

/// Arayüzün ayrıca davrandığı hatalar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    Error,
    /// Panel doğrulaması gerekli.
    Locked,
    /// Sunucunun PIN'i gerekli.
    Pin,
}

impl Code {
    fn as_str(self) -> &'static str {
        match self {
            Code::Error => "error",
            Code::Locked => "locked",
            Code::Pin => "pin",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Fail {
    pub code: Code,
    pub text: Error,
}

impl From<Error> for Fail {
    fn from(text: Error) -> Self {
        Self { code: Code::Error, text }
    }
}

pub(crate) fn fail<T>(text: &'static str) -> Res<T> {
    Err(Error::new(text).into())
}

pub(crate) type Res<T = Value> = Result<T, Fail>;

/// İstek parametreleri.
pub(crate) struct Args<'a>(pub &'a Value);

impl Args<'_> {
    pub fn text(&self, key: &str) -> &str {
        self.0[key].as_str().unwrap_or("").trim()
    }

    pub fn flag(&self, key: &str) -> bool {
        self.0[key].as_bool().unwrap_or(false)
    }

    pub fn int(&self, key: &str) -> i64 {
        self.0[key].as_i64().unwrap_or(0)
    }
}

/// Arayüzden okunup değiştirilebilen ayarlar. Şifre özetleri, API anahtarları ve sunucu listesi burada değildir.
const SETTINGS: [&str; 32] = [
    "esplora_save_chats",
    "esplora_tone",
    "esplora_length",
    "esplora_emoji",
    "esplora_user_name",
    "skip_version",
    "file_editor",
    "language",
    "theme",
    "font_scale",
    "ui_scale",
    "high_contrast",
    "reduce_motion",
    "show_intro",
    "confirm_on_close",
    "open_last_on_start",
    "console_max_lines",
    "update_contact",
    "translate_logs",
    "check_updates",
    "player_heads",
    "page_order",
    "hidden_pages",
    "page_names",
    "page_descs",
    "nav_width",
    "nav_collapsed",
    "dashboard_hidden",
    "units",
    "last_server",
    "tour_done",
    "news_seen",
];

fn safe_level(p: &ServerProfile) -> i64 {
    p.get("safe_mode").as_i64().unwrap_or(0).clamp(0, 3)
}

fn has_pin(p: &ServerProfile) -> bool {
    !p.text("pin_hash").is_empty()
}

/// Sunucunun PIN'i yoksa ya da bu oturumda girildiyse `true`.
pub(crate) fn pin_open(session: &Mutex<Session>, p: &ServerProfile) -> bool {
    !has_pin(p) || session.lock().unwrap().pins.contains(p.id())
}

fn valid_pin(pin: &str) -> bool {
    (4..=12).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
}

/// Klasör seçiciden gelen yol; `\\?\` öneki atılır, sondaki ayraç kalmaz.
pub(crate) fn clean_path(p: &str) -> String {
    let p = p.trim().trim_matches('"');
    let p = p.strip_prefix(r"\\?\").unwrap_or(p);
    let cut = p.trim_end_matches(['/', '\\']);
    // "C:\" ve "/" kök klasördür
    if cut.is_empty() || cut.ends_with(':') {
        p.to_owned()
    } else {
        cut.to_owned()
    }
}

fn same_folder(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

impl Panel {
    /// Arayüzün bir isteği. Yanıt `{"ok": …}` ya da `{"err": metin, "code": "error"|"locked"|"pin"}`; metin panel dilindedir.
    pub fn call(&self, session: &Mutex<Session>, method: &str, params: &Value) -> Value {
        self.answer(self.dispatch(session, method, &Args(params)))
    }

    pub(crate) fn answer(&self, r: Res) -> Value {
        match r {
            Ok(v) => json!({"ok": v}),
            Err(f) => json!({"err": self.0.lang.text(&f.text), "code": f.code.as_str()}),
        }
    }

    fn dispatch(&self, session: &Mutex<Session>, method: &str, a: &Args) -> Res {
        let auth = PanelAuth::new(&self.0.settings);
        let locked = !self.is_open(session);
        match method {
            "boot" => {
                return Ok({
                    let (asleep, role) = {
                        let s = session.lock().unwrap();
                        (s.asleep, s.role)
                    };
                    let mut b = self.boot(&auth, locked, asleep);
                    b["role"] = role.key().into();
                    b
                })
            }
            "strings" => return Ok(json!(self.0.lang.get().table())),
            "unlock" => {
                self.guess(|| auth.check(a.text("password"), a.text("answer"), a.text("code")))?;
                session.lock().unwrap().unlocked = true;
                return Ok(Value::Null);
            }
            "asleep" if session.lock().unwrap().asleep => return Ok(self.asleep()),
            "wake" => {
                self.guess(|| self.wake(&auth, a))?;
                session.lock().unwrap().asleep = false;
                return Ok(Value::Null);
            }
            _ if locked => return Err(Fail { code: Code::Locked, text: Error::new("Panel kilitli.") }),
            _ if !session.lock().unwrap().role.allows(method) => return Err(role::denied()),
            _ => {}
        }
        if let Some(name) = method.strip_prefix("server.") {
            let p = self.0.settings.server(a.text("server"));
            let p = p.ok_or_else(|| Error::new("Sunucu bulunamadı."))?;
            return self.on_server(session, name, &p, a);
        }
        match method {
            "servers" => Ok(Value::Array(self.0.settings.servers().iter().map(|p| self.summary(p)).collect())),
            "set" => self.set(a.text("key"), &a.0["value"]),
            "auth" => Ok(system::auth_state(self)),
            "auth_set" => system::auth_set(self, session, a),
            "config_export" => system::export(self, a),
            "config_import" => system::import(self, a),
            "program" => Ok(system::program(self)),
            "autostart" => system::set_autostart(self, a),
            "update" => system::update(self, a),
            "update_install" => system::update_install(self),
            "uninstall" => system::remove_program(self, a),
            "wizard" => system::wizard(self, a),
            "wizard_translate" => Ok(system::wizard_translate(self, a)),
            "wizard_save" => system::wizard_save(self, a),
            "maps" => maps::list(self),
            "map_image" => Ok(maps::image(self, a)),
            "map_own" => maps::own(a),
            "map_upload" => Ok(Value::Null),
            "ai" => Ok(esplora::ai_state(self)),
            "ai_save" => esplora::ai_save(self, a),
            "ai_test" => Ok(esplora::ai_test(self)),
            "ai_models" => Ok(esplora::ai_models(self)),
            "skills" => Ok(esplora::skill_list(self)),
            "skill_save" => esplora::skill_save(self, a),
            "skill_delete" => esplora::skill_delete(self, a),
            "skill_read" => esplora::skill_read(a),
            "remote" => Ok(remote::load(self)),
            "remote_set" => remote::set(self, a),
            "remote_code" => remote::code(self, a),
            "remote_device" => remote::device(self, a),
            "gamefiles" => Ok(game::files(self, a)),
            "gamefiles_make" => game::make(self, a),
            "legal" => Ok(system::legal(self)),
            "sleep" => self.sleep(session, &auth, a),
            "detect" => Ok(detected(Path::new(&clean_path(a.text("path"))))),
            "add" => self.add(a),
            "editors" => Ok(files::editors()),
            "browse" => Ok(browse(a.text("path"))),
            "new_server" => Ok(create::form(self)),
            "versions" => create::versions(self, a),
            "create" => create::start(self, a),
            "job" => self.job_state(a.text("id")),
            "job_cancel" => {
                self.0.jobs.cancel(a.text("id"));
                Ok(Value::Null)
            }
            _ => fail("Bilinmeyen istek."),
        }
    }

    /// Şifre, kod ya da PIN denemesi; art arda yanlışta bekletir.
    pub(crate) fn guess(&self, check: impl FnOnce() -> spypaper_core::Result<()>) -> Res<()> {
        let now = Instant::now();
        let wait = self.0.limiter.lock().unwrap().wait(now).as_secs();
        if wait > 0 {
            return Err(Error::new("Çok fazla yanlış deneme. {n} saniye bekle.").with("n", wait + 1).into());
        }
        let done = check();
        let mut l = self.0.limiter.lock().unwrap();
        match done {
            Ok(()) => l.ok(),
            Err(_) => l.failed(now),
        }
        done.map_err(Fail::from)
    }

    /// Uyku modundan panel doğrulamasıyla mı çıkılır? Yoksa ayrı bir uyku PIN'i kullanılır.
    fn sleep_uses_auth(auth: &PanelAuth) -> bool {
        auth.enabled() && auth.on_sleep()
    }

    fn wake(&self, auth: &PanelAuth, a: &Args) -> spypaper_core::Result<()> {
        if Self::sleep_uses_auth(auth) {
            return auth.check(a.text("password"), a.text("answer"), a.text("code"));
        }
        let pin = self.0.settings.get("sleep_pin_hash");
        let ok = safemode::verify_pin(a.text("pin"), pin.as_str().unwrap_or(""));
        ok.then_some(()).ok_or_else(|| Error::new("PIN yanlış."))
    }

    /// Ekranı kilitler; sunucular çalışmaya devam eder. Uyku PIN'i henüz yoksa `{"need": "pin"}` döner.
    fn sleep(&self, session: &Mutex<Session>, auth: &PanelAuth, a: &Args) -> Res {
        let pin = self.0.settings.get("sleep_pin_hash");
        if !Self::sleep_uses_auth(auth) && pin.as_str().unwrap_or("").is_empty() {
            if a.text("pin").is_empty() {
                return Ok(json!({"need": "pin"}));
            }
            if !valid_pin(a.text("pin")) {
                return fail("PIN 4-12 rakamdan oluşmalı.");
            }
            self.0.settings.set("sleep_pin_hash", safemode::hash_pin(a.text("pin")))?;
        }
        let mut s = session.lock().unwrap();
        s.asleep = true;
        s.danger.clear();
        Ok(json!({}))
    }

    /// Uyku ekranındaki satırlar: `[ad, çalışıyor mu, oyuncu sayısı, TPS]`.
    fn asleep(&self) -> Value {
        let row = |p: ServerProfile| {
            let slot = self.slot(&p);
            let on = slot.app.server.is_running();
            let tps = slot.app.perf.latest().filter(|_| on).and_then(|v| v.tps);
            json!([p.name(), on, if on { slot.app.online_players().len() } else { 0 }, tps])
        };
        self.0.settings.servers().into_iter().map(row).collect()
    }

    fn boot(&self, auth: &PanelAuth, locked: bool, asleep: bool) -> Value {
        let s = &self.0.settings;
        let mut out = json!({
            "version": spypaper_core::VERSION,
            "os": std::env::consts::OS,
            "languages": languages(&self.0.base),
            "language": self.0.lang.get().lang(),
            "theme": s.get("theme"),
            "locked": locked,
        });
        if locked {
            if asleep && !Self::sleep_uses_auth(auth) {
                out["lock"] = json!({"sleep": true, "pin": true});
                return out;
            }
            out["lock"] = system::lock_info(auth, asleep);
            return out;
        }
        let all: Map<String, Value> = SETTINGS.iter().map(|k| ((*k).to_owned(), s.get(k))).collect();
        out["settings"] = Value::Object(all);
        out["broken_config"] = json!(s.broken_copy());
        out["safe_levels"] = json!(safemode::LEVELS);
        out
    }

    fn set(&self, key: &str, value: &Value) -> Res {
        if !SETTINGS.contains(&key) {
            return fail("Bilinmeyen istek.");
        }
        // tür değişmesin: bozuk bir istek ayarı bir sonraki açılışta okunamaz yapmasın
        let old = self.0.settings.get(key);
        let same = old.is_null() || std::mem::discriminant(&old) == std::mem::discriminant(value);
        if !same || value.is_null() {
            return fail("Geçersiz değer.");
        }
        self.0.settings.set(key, value.clone())?;
        if key == "language" {
            self.0.set_language(value.as_str().unwrap_or("tr"));
        }
        self.0.bus.send(&json!({"t": "setting", "key": key, "value": value}));
        Ok(Value::Null)
    }

    // ---- sunucular
    pub(crate) fn summary(&self, p: &ServerProfile) -> Value {
        let path = p.path();
        let exists = path.is_dir();
        let sw = if exists { detect::software(&path) } else { detect::Software::default() };
        let state = self.0.slots.lock().unwrap().get(p.id()).map_or("stopped", |s| s.app.server.state().as_str());
        let jar = p.text("jar_name");
        json!({
            "id": p.id(),
            "name": p.name(),
            "path": path,
            "exists": exists,
            "software": sw.name,
            "version": sw.version,
            "bedrock": bedrock::is_bedrock(&path),
            "proxy": exists && detect::is_proxy(&path),
            "state": state,
            "pin": has_pin(p),
            "safe_mode": safe_level(p),
            "last_opened": p.get("last_opened"),
            "icon": icon(&path),
            "jar_name": jar,
            "java_path": p.text("java_path"),
            "ram_min": p.text("ram_min"),
            "ram_max": p.text("ram_max"),
        })
    }

    pub(crate) fn servers_changed(&self) {
        self.0.bus.send(&json!({"t": "servers"}));
    }

    fn add(&self, a: &Args) -> Res {
        let path = clean_path(a.text("path"));
        self.check_folder(&path, None)?;
        let fields = fields(a, None)?;
        let p = self.0.settings.add_server(&path, a.text("name"))?;
        for (k, v) in fields {
            p.set(k, v)?;
        }
        self.slot(&p);
        self.servers_changed();
        Ok(self.summary(&p))
    }

    fn check_folder(&self, path: &str, own: Option<&str>) -> Res<()> {
        let p = Path::new(path);
        if !p.is_absolute() || !p.is_dir() {
            return fail("Geçerli bir klasör seçin.");
        }
        for s in self.0.settings.servers() {
            if Some(s.id()) != own && !s.text("server_path").is_empty() && same_folder(&s.path(), p) {
                return Err(Error::new("Bu klasör zaten '{name}' olarak kayıtlı.").with("name", s.name()).into());
            }
        }
        Ok(())
    }

    fn on_server(&self, session: &Mutex<Session>, method: &str, p: &ServerProfile, a: &Args) -> Res {
        if method == "unlock" {
            let pin = a.text("pin").to_owned();
            self.guess(|| {
                let ok = !has_pin(p) || safemode::verify_pin(&pin, &p.text("pin_hash"));
                ok.then_some(()).ok_or_else(|| Error::new("PIN yanlış."))
            })?;
            session.lock().unwrap().pins.insert(p.id().to_owned());
            return Ok(Value::Null);
        }
        if !pin_open(session, p) {
            let text = Error::new("'{name}' PIN ile korunuyor.").with("name", p.name());
            return Err(Fail { code: Code::Pin, text });
        }
        match method {
            "edit" => return self.edit(session, p, a),
            "remove" => return self.remove(p),
            _ if !p.path().is_dir() => {
                let e = Error::new("Sunucu klasörü bulunamadı:\n{path}").with("path", p.path().display());
                return Err(e.into());
            }
            _ => {}
        }
        let slot = self.slot(p);
        let srv = &slot.app.server;
        match method {
            "open" => {
                self.0.settings.touch(p.id())?;
                Ok(self.summary(p))
            }
            // PIN'i açık tutan oturum, panelden çıkınca yeniden sorulsun diye kilitler
            "lock" => {
                session.lock().unwrap().pins.remove(p.id());
                Ok(Value::Null)
            }
            "start" => self.start_server(p, &slot, a),
            "stop" => Ok(json!(srv.stop()?)),
            "restart" => {
                let (me, slot, id) = (self.clone(), slot.clone(), p.id().to_owned());
                thread::spawn(move || {
                    if let Err(e) = slot.app.server.restart(Duration::from_secs(180)) {
                        me.0.notice(&id, &e);
                    }
                });
                Ok(Value::Null)
            }
            "online" => Ok(json!(slot.app.online_players())),
            "send" => run_commands(&slot, &[a.text("cmd").to_owned()], a.flag("confirmed")),
            "safe_mode" => {
                let (new, old) = (a.int("level").clamp(0, 3), safe_level(p));
                if new < old && has_pin(p) {
                    let pin = a.text("pin").to_owned();
                    self.guess(|| {
                        let ok = safemode::verify_pin(&pin, &p.text("pin_hash"));
                        ok.then_some(()).ok_or_else(|| Error::new("PIN yanlış."))
                    })?;
                }
                p.set("safe_mode", new)?;
                self.servers_changed();
                Ok(Value::Null)
            }
            "console" => {
                let c = slot.console.lock().unwrap();
                Ok(json!(self.0.lines(&slot.app, &c, a.int("after").max(0) as u64)))
            }
            "dashboard" => Ok(dashboard::today(&self.0, &slot)),
            "week" => Ok(dashboard::week(&slot)),
            "usage" => Ok(dashboard::usage(&slot)),
            "perf" => Ok(dashboard::perf(&slot, a.int("hours"), a.text("key"))),
            "perf_enabled" => {
                writable(p)?;
                p.set("perf_monitor", a.flag("on"))?;
                Ok(Value::Null)
            }
            "notes" => Ok(p.get("notes")),
            "set_notes" => {
                let text: String = a.0["text"].as_str().unwrap_or("").chars().take(100_000).collect();
                p.set("notes", text)?;
                Ok(Value::Null)
            }
            "events" => logs::events(&self.0, &slot, a),
            "log_files" => Ok(logs::files(&slot)),
            "settings" => Ok(props::load(p, &slot)),
            "save_settings" => props::save(p, &slot, a),
            "set_icon" => {
                props::set_icon(p, a)?;
                self.servers_changed();
                Ok(Value::Null)
            }
            "border" => props::border(p, a),
            "players" => Ok(people::list(&slot, a)),
            "player" => people::details(&slot, a),
            "player_history" => people::history(&slot, a),
            "player_act" => people::act(&slot, a),
            "player_delete" => people::delete(&slot, a),
            "home_add" => people::home_add(&slot, a),
            "home_remove" => people::home_remove(&slot, a),
            "items" => Ok(people::items(&slot, a)),
            "skin" => Ok(people::skin(self, p, a)),
            "icons" => Ok(people::icons(self, &slot, a)),
            "admin" => Ok(people::admin(&slot)),
            "punish" => people::punish(&slot, a),
            "access" => people::access(&slot, a),
            "plugins" => Ok(mods::list(&slot)),
            "plugin_toggle" => mods::toggle(&slot, a),
            "plugin_remove" => mods::remove(&slot, a),
            "plugin_updates" => mods::updates(self, &slot, a),
            "upload_check" => mods::upload_check(&slot, a),
            "modrinth" => mods::search(self, a),
            "modrinth_versions" => mods::versions(self, &slot, a),
            "modrinth_install" => mods::install(self, &slot, a),
            "upkeep" => Ok(upkeep::load(&slot)),
            "maintenance" => upkeep::maintenance(&slot, a),
            "maintenance_plan" => upkeep::save_plan(&slot, a),
            "backup" => upkeep::backup(self, &slot),
            "map_export" => maps::export(self, &slot, a),
            "cloud" => Ok(upkeep::cloud(self, &slot)),
            "cloud_set" => upkeep::cloud_set(self, &slot, a),
            "pregen" => upkeep::pregen(&slot, a),
            "pregen_install" => upkeep::pregen_install(self, &slot),
            "tasks" => Ok(tasks::list(&slot)),
            "task_save" => tasks::save(&slot, a),
            "task_toggle" => tasks::toggle(&slot, a),
            "task_remove" => tasks::remove(&slot, a),
            "task_run" => tasks::run(&slot, a),
            "configs" => Ok(files::configs(p)),
            "config" => files::open(slot.app.lang(), p, a),
            "config_check" => files::check(slot.app.lang(), a),
            "config_save" => files::save(p, a),
            "config_backups" => Ok(files::backups(p, a)),
            "config_backup" => files::backup(p, a),
            "files" => files::list(p, a),
            "file_delete" => files::delete(&slot, a),
            "teams" => Ok(teams::list(&slot)),
            "team_act" => teams::act(&slot, a),
            "discord" => Ok(discord::load(&slot)),
            "discord_save" => discord::save(&slot, a),
            "discord_test" => Ok(discord::test(self, &slot, a)),
            "geyser" => Ok(network::geyser(&slot)),
            "geyser_install" => network::install(self, &slot),
            "geyser_remove" => network::remove(&slot),
            "geyser_save" => network::save(&slot, a),
            "geyser_port" => network::open_port(self, a),
            "geyser_share" => network::share_key(self, session, &slot),
            "tunnel" => Ok(network::tunnel(self, &slot)),
            "tunnel_install" => network::tunnel_install(self, p),
            "tunnel_claim" => network::tunnel_claim(self, p),
            "tunnel_prepare" => network::tunnel_prepare(self, &slot),
            "tunnel_run" => network::tunnel_run(self, p, a),
            "tunnel_unlink" => network::tunnel_unlink(self, p),
            "tunnel_auto" => network::tunnel_auto(p, a),
            "velocity" => Ok(proxy::load(self, p)),
            "velocity_save" => proxy::save(p, a),
            "velocity_link" => proxy::link(self, session, p, a),
            "velocity_players" => Ok(proxy::players(self, session, a)),
            "guard" => Ok(protect::load(&slot)),
            "guard_allow" => protect::allow(&slot, a),
            "guard_xray" => protect::xray(&slot, a),
            "guard_op" => protect::op(&slot, a),
            "guard_ops" => protect::ops(&slot, a),
            "guard_install" => protect::install(self, &slot),
            "guard_toggle" => protect::toggle(&slot),
            "guard_captcha" => protect::captcha(self, &slot, a),
            "guard_options" => protect::options(&slot, a),
            "guard_verify" => protect::verify(&slot, a),
            "bedrock_settings" => Ok(bds::settings(&slot)),
            "bedrock_settings_save" => bds::settings_save(&slot, a),
            "bedrock_players" => bds::player_list(&slot, a),
            "bedrock_player" => bds::player(&slot, a),
            "bedrock_act" => bds::act(&slot, a),
            "bedrock_permission" => bds::permission(&slot, a),
            "bedrock_allow" => bds::allow(&slot, a),
            "addons" => bds::addons(self, &slot),
            "addon_act" => bds::addon_act(self, &slot, a),
            "cf_key" => bds::cf_key(self, a),
            "cf_search" => bds::cf_search(self, a),
            "cf_install" => bds::cf_install(self, &slot, a),
            "bots" => Ok(bots::load(&slot)),
            "bot_install" => bots::install(self, &slot, a),
            "bot_at" => bots::at(&slot, a),
            "bot_save" => bots::save(self, &slot, a),
            "bot_act" => bots::act(&slot, a),
            "bot_delete" => bots::delete(&slot, a),
            "bot_watch" => bots::watch(self, &slot, a),
            "map" => Ok(map::load(&slot)),
            "map_url" => map::set_url(p, a),
            "map_probe" => map::probe(self, &slot),
            "map_install" => map::install(self, &slot, a),
            "map_accept" => map::accept(self, &slot),
            "map_structures" => map::structures(&slot, a),
            "map_update" => map::update(self, &slot),
            "cards" => extras::cards(&slot),
            "height" => extras::set_height(self, &slot, a),
            "login" => extras::set_login(self, &slot, a),
            "reset_password" => extras::reset_password(&slot, a),
            "messages" => extras::messages(self, &slot, a),
            "skin_state" => Ok(extras::skin_state(&slot, a)),
            "skin_install" => extras::skin_install(self, &slot),
            "skin_set" => extras::skin_set(&slot, a),
            "spark" => Ok(extras::spark_state(&slot)),
            "spark_run" => extras::spark_run(&slot),
            "spark_install" => extras::spark_install(self, &slot),
            "software" => Ok(upgrade::load(&slot)),
            "software_check" => upgrade::check(self, &slot, a),
            "software_install" => upgrade::install(self, &slot, a),
            "clone_info" => copies::clone_info(&slot),
            "clone" => copies::clone_server(self, &slot, a),
            "template_save" => copies::template_save(self, &slot, a),
            "template_apply" => copies::template_apply(self, &slot, a),
            "suggest" => Ok(people::suggest(self, &slot, a)),
            "content" => Ok(content::load(&slot)),
            "content_files" => Ok(content::files(&slot, a)),
            "content_save" => content::save(&slot, a),
            "content_delete" => content::delete(&slot, a),
            "content_song" => content::song(self, &slot, a),
            "content_build" => content::build(self, &slot),
            "content_share" => content::share(self, &slot, a),
            "content_give" => content::give(&slot, a),
            "content_game" => content::game(a),
            "spymods" => content::mods(&slot),
            "spymod_toggle" => content::mod_toggle(self, &slot, a),
            "pack" => Ok(content::pack(&slot)),
            "pack_set" => content::set_pack(&slot, a),
            "pack_sha1" => content::pack_sha1(self, a),
            "pack_versions" => content::pack_versions(self, a),
            "modlang" => game::scan(&slot, a),
            "modlang_open" => game::open(&slot, a),
            "modlang_save" => game::save(&slot, a),
            "modlang_restore" => game::restore(&slot, a),
            "modlang_export" => game::export(&slot, a),
            "modlang_read" => game::read(a),
            "esplora" => Ok(esplora::load(self, &slot)),
            "esplora_image" => Ok(esplora::image(&slot, a)),
            "esplora_ask" => esplora::ask(self, &slot, a),
            "esplora_decide" => esplora::decide(self, &slot, a),
            "esplora_stop" => Ok(esplora::stop(self, &slot)),
            "esplora_retry" => Ok(esplora::retry(self, &slot, a)),
            "esplora_reset" => Ok(esplora::reset(self, &slot)),
            "esplora_run" => Ok(esplora::run(self, &slot, a)),
            "esplora_apply" => esplora::apply(self, &slot, a),
            "esplora_attach" => esplora::attach(a),
            "esplora_chats" => Ok(esplora::history(self, &slot)),
            "esplora_open" => esplora::history_open(self, &slot, a),
            "esplora_delete" => Ok(esplora::history_delete(self, &slot, a)),
            "esplora_access" => esplora::permissions(&slot, a),
            "esplora_knowledge" => esplora::knowledge(&slot, a),
            "esplora_report" => Ok(esplora::last_report(&slot, a)),
            "ingame" => Ok(esplora::ingame(self, &slot)),
            "ingame_save" => esplora::ingame_save(self, &slot, a),
            "danger" => Ok(danger::load(session, p, &slot)),
            "danger_unlock" => danger::unlock(self, session, p, a),
            "danger_lock" => danger::lock(session, p),
            "danger_players" => danger::players(session, p, &slot, a),
            "danger_act" => danger::act(session, self, p, &slot, a),
            "javas" => Ok(javas::list(self, p)),
            "use_java" => javas::choose(p, a),
            "get_java" => javas::download(self, p),
            _ => fail("Bilinmeyen istek."),
        }
    }

    /// Eksik bir şey varsa başlatmaz, neyin gerektiğini döndürür: `{"need": "eula"}` / `{"need": "java", …}`.
    fn start_server(&self, p: &ServerProfile, slot: &Slot, a: &Args) -> Res {
        let path = p.path();
        if !bedrock::is_bedrock(&path) && !detect::is_proxy(&path) && !creator::eula_accepted(&path) {
            if !a.flag("eula") {
                return Ok(json!({"need": "eula"}));
            }
            creator::accept_eula(&path)?;
        }
        if !a.flag("any_java") {
            if let Some(need) = java::check(p).filter(|n| !n.is_met()) {
                let major = need.selected.map(|(_, v)| v);
                let java = p.text("java_path");
                return Ok(json!({"need": "java", "required": need.required, "major": major, "path": java}));
            }
        }
        slot.app.server.start()?;
        Ok(json!({"started": true}))
    }

    fn edit(&self, session: &Mutex<Session>, p: &ServerProfile, a: &Args) -> Res {
        let path = clean_path(a.text("path"));
        let moved = Path::new(&path) != p.path();
        if moved {
            if self.is_running(p) {
                return fail("Sunucu çalışırken klasör değiştirilemez!");
            }
            self.idle(p)?;
            self.check_folder(&path, Some(p.id()))?;
        }
        let fields = fields(a, Some(p))?;
        let name = a.text("name");
        if !name.is_empty() {
            p.set("name", name)?;
        }
        for (k, v) in fields {
            if k == "pin_hash" {
                // PIN'i kendisi koyan oturum hemen dışarıda kalmasın
                session.lock().unwrap().pins.insert(p.id().to_owned());
            }
            p.set(k, v)?;
        }
        if moved {
            p.set("server_path", path.as_str())?;
            self.0.slots.lock().unwrap().remove(p.id()); // eski klasörün servisleri bırakılır
            self.slot(p);
        }
        self.servers_changed();
        Ok(self.summary(p))
    }

    fn is_running(&self, p: &ServerProfile) -> bool {
        self.0.slots.lock().unwrap().get(p.id()).is_some_and(|s| s.app.server.is_running())
    }

    fn remove(&self, p: &ServerProfile) -> Res {
        if self.is_running(p) {
            return fail("Sunucu çalışırken listeden kaldırılamaz.");
        }
        self.idle(p)?;
        self.forget(p)
    }

    /// Dosyalarında süren bir işlem (geri yükleme, silme…) varsa hata.
    fn idle(&self, p: &ServerProfile) -> Res<()> {
        match self.0.slots.lock().unwrap().get(p.id()) {
            Some(s) => Ok(s.app.server.check_idle()?),
            None => Ok(()),
        }
    }

    /// Sunucuyu listeden çıkarır; dosyalarına dokunmaz.
    pub(crate) fn forget(&self, p: &ServerProfile) -> Res {
        self.0.slots.lock().unwrap().remove(p.id());
        self.0.settings.remove_server(p.id())?;
        self.servers_changed();
        Ok(Value::Null)
    }
}

/// Güvenli mod Yüksek ise değişiklik yapılmaz.
pub(crate) fn writable(p: &ServerProfile) -> Res<()> {
    if safe_level(p) >= 3 {
        return fail("Güvenli mod (Yüksek) açık: değişiklik yapılamaz.");
    }
    Ok(())
}

/// Sunucu ekleme/düzenleme formunun alanları. Verilmeyen alan değişmez.
fn fields(a: &Args, old: Option<&ServerProfile>) -> Res<Vec<(&'static str, Value)>> {
    let mut out: Vec<(&'static str, Value)> = Vec::new();
    for k in ["jar_name", "java_path", "ram_min", "ram_max"] {
        if !a.text(k).is_empty() {
            out.push((k, a.text(k).into()));
        }
    }
    let ram = |k: &str, normal: &str| match a.text(k) {
        "" => old.map_or_else(|| normal.to_owned(), |p| p.text(k)),
        v => v.to_owned(),
    };
    if !(a.text("ram_min").is_empty() && a.text("ram_max").is_empty()) {
        props::check_ram(&ram("ram_min", "2G"), &ram("ram_max", "4G"))?;
    }
    if let Some(level) = a.0["safe_mode"].as_i64() {
        out.push(("safe_mode", level.clamp(0, 3).into()));
    }
    match a.0["pin_on"].as_bool() {
        Some(false) => out.push(("pin_hash", "".into())),
        Some(true) if !a.text("pin").is_empty() || !old.is_some_and(has_pin) => {
            if !valid_pin(a.text("pin")) {
                return fail("PIN 4-12 rakamdan oluşmalı.");
            }
            out.push(("pin_hash", safemode::hash_pin(a.text("pin")).into()));
        }
        _ => {}
    }
    Ok(out)
}

/// Kullanıcının komutları: güvenli mod izin vermiyorsa hiçbiri gönderilmez, onay istiyorsa bir kez sorulur.
/// `{"sent": true}` | `{"block": neden, "cmd": …}` | `{"confirm": neden, "cmd": hepsi}`
pub(crate) fn run_commands(slot: &Slot, commands: &[String], confirmed: bool) -> Res {
    if let Some(stop) = blocked(slot, commands, confirmed) {
        return Ok(stop);
    }
    for cmd in commands {
        slot.app.server.send(cmd)?;
    }
    Ok(json!({"sent": true}))
}

/// Güvenli modun yanıtı; komutlar gönderilebiliyorsa yok.
pub(crate) fn blocked(slot: &Slot, commands: &[String], confirmed: bool) -> Option<Value> {
    let level = safe_level(slot.app.profile());
    for cmd in commands {
        match safemode::check(level, cmd) {
            Verdict::Block(why) => return Some(json!({"block": why, "cmd": cmd})),
            Verdict::Confirm(why) if !confirmed => {
                return Some(json!({"confirm": why, "cmd": commands.join("\n")}));
            }
            _ => {}
        }
    }
    None
}

/// Sunucu simgesi, sayfaya gömülebilir hâlde.
pub(crate) fn icon(path: &Path) -> Option<String> {
    let file = path.join("server-icon.png");
    let small = fs::metadata(&file).ok().is_some_and(|m| m.len() < 300_000);
    let data = small.then(|| fs::read(file).ok())??;
    data.starts_with(b"\x89PNG").then(|| format!("data:image/png;base64,{}", STANDARD.encode(data)))
}

fn detected(path: &Path) -> Value {
    let sw = detect::software(path);
    json!({"exists": path.is_dir(), "software": sw.name, "version": sw.version, "jars": detect::jars(path)})
}

/// Tarayıcıdaki klasör seçici: alt klasörler. Boş yol: başlangıç noktaları.
fn browse(path: &str) -> Value {
    let path = clean_path(path);
    if path.is_empty() {
        let mut roots: Vec<String> = std::env::home_dir().iter().map(|h| h.to_string_lossy().into_owned()).collect();
        if cfg!(windows) {
            let drives = (b'A'..=b'Z').map(|c| format!("{}:\\", char::from(c)));
            roots.extend(drives.filter(|d| Path::new(d).is_dir()));
        } else {
            roots.push("/".into());
        }
        return json!({"path": "", "parent": null, "dirs": roots.iter().map(|r| json!([r, r])).collect::<Vec<_>>()});
    }
    let here = Path::new(&path);
    let mut dirs: Vec<(String, String)> = fs::read_dir(here)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path().to_string_lossy().into_owned()))
        .filter(|(n, _)| !n.starts_with('.') && !n.starts_with('$'))
        .collect();
    dirs.sort_by_key(|(n, _)| n.to_lowercase());
    json!({"path": here, "parent": here.parent().unwrap_or(Path::new("")), "dirs": dirs})
}
