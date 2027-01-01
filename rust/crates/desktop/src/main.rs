//! Spypaper masaüstü penceresi (Tauri). Arayüz rust/ui, iş mantığı `spypaper-panel`; burada yalnızca pencere,
//! klasör seçici, bağlantı açma ve çıkış vardır.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde_json::Value;
use spypaper_core::explorer::{self, Editor};
use spypaper_core::{configs, Settings};
use spypaper_panel::{Panel, Session};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
use tauri_plugin_opener::OpenerExt;

/// Sunucuların kapanması en çok bu kadar beklenir.
const STOP_LIMIT: Duration = Duration::from_secs(30);
/// Kapanış ekranı bir an görünüp kaybolmasın.
const OUTRO: Duration = Duration::from_millis(2600);

struct Desktop {
    panel: Panel,
    session: Arc<Mutex<Session>>,
    /// Arayüz çalışıyor mu? Açılmadıysa çıkış sorusunu soramaz; pencere doğrudan kapanır.
    ready: AtomicBool,
    quitting: AtomicBool,
}

/// Beklemesi olabilen iş (şifre özeti, log okuma, pencere) arayüzü dondurmasın.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn call(d: State<'_, Desktop>, method: String, params: Value) -> Result<Value, String> {
    d.ready.store(true, Ordering::SeqCst);
    let (panel, session) = (d.panel.clone(), d.session.clone());
    blocking(move || panel.call(&session, &method, &params)).await
}

/// Eklenti/mod dosyası: gövde dosyanın kendisi, başlıklar sunucu ve (yüzde kodlu) dosya adı.
#[tauri::command]
async fn upload(d: State<'_, Desktop>, request: tauri::ipc::Request<'_>) -> Result<Value, String> {
    let tauri::ipc::InvokeBody::Raw(body) = request.body() else { return Err("body".into()) };
    let head = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
    let (body, server, name) = (body.clone(), head("x-server"), spypaper_panel::decode(&head("x-name")));
    let (panel, session) = (d.panel.clone(), d.session.clone());
    blocking(move || panel.upload(&session, &server, &name, &mut body.as_slice())).await
}

#[tauri::command]
async fn pick_folder(app: AppHandle, start: String, title: String) -> Result<Option<String>, String> {
    blocking(move || {
        let mut d = app.dialog().file().set_title(title);
        if Path::new(&start).is_dir() {
            d = d.set_directory(start);
        }
        d.blocking_pick_folder().and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().into_owned())
    })
    .await
}

#[tauri::command]
fn open_link(app: AppHandle, url: String) -> Result<(), String> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(url);
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

/// Yalnızca listedeki sunucuların klasörleri (ve içlerindeki klasörler) açılır.
#[tauri::command]
fn open_folder(app: AppHandle, d: State<'_, Desktop>, path: String) -> Result<(), String> {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let target = real(Path::new(&path)).filter(|p| p.is_dir());
    let inside = |t: &std::path::PathBuf| {
        d.panel.settings().servers().iter().any(|s| real(&s.path()).is_some_and(|s| t.starts_with(s)))
    };
    let own = spypaper_panel::own_folder(d.panel.settings().path().parent().unwrap_or(Path::new("")), Path::new(&path));
    if own {
        let _ = std::fs::create_dir_all(&path);
    } else if !target.as_ref().is_some_and(inside) {
        return Err(path);
    }
    app.opener().open_path(path, None::<&str>).map_err(|e| e.to_string())
}

/// Dosyayı ayarda seçili düzenleyicide (`editor` verilirse onda) açar. Metin olmayan dosya açılmaz, klasöründe gösterilir:
/// sunucunun jar'ı varsayılan programla çalışabilirdi. Yanıt: "editor" | "image" | "revealed"; hata panel dilindedir.
#[tauri::command]
fn open_file(
    app: AppHandle,
    d: State<'_, Desktop>,
    server: String,
    file: String,
    editor: Option<String>,
    reveal: bool,
) -> Result<&'static str, String> {
    let settings = d.panel.settings();
    let Some(p) = settings.server(&server) else { return Err(server) };
    let (root, text) = (p.path(), |e: &spypaper_core::Error| d.panel.lang().text(e));
    let path = configs::inside(&root, &file).map_err(|e| text(&e))?;
    let image = explorer::is_image(&path);
    if reveal || !(image || explorer::is_text(&path)) {
        return app.opener().reveal_item_in_dir(&path).map(|()| "revealed").map_err(|e| e.to_string());
    }
    let chosen = editor.or_else(|| settings.get("file_editor").as_str().map(str::to_owned));
    if image || !Editor::choose(&chosen.unwrap_or_default()).open(&root, &path).map_err(|e| text(&e))? {
        app.opener().open_path(path.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())?;
    }
    Ok(if image { "image" } else { "editor" })
}

#[tauri::command]
fn set_title(window: tauri::WebviewWindow, text: String) -> Result<(), String> {
    window.set_title(&text).map_err(|e| e.to_string())
}

/// Çıkış istenince arayüz sorar; onaylanırsa `quit` çağırır.
#[tauri::command]
fn ask_quit(app: AppHandle, d: State<'_, Desktop>) {
    let _ = app.emit("closing", d.panel.running());
}

#[tauri::command]
fn quit(app: AppHandle, d: State<'_, Desktop>) {
    if d.quitting.swap(true, Ordering::SeqCst) {
        return;
    }
    let panel = d.panel.clone();
    thread::spawn(move || {
        let t = Instant::now();
        panel.stop_all(STOP_LIMIT, true);
        if !panel.settings().get("reduce_motion").as_bool().unwrap_or(false) {
            thread::sleep(OUTRO.saturating_sub(t.elapsed()));
        }
        app.exit(0);
    });
}

/// Güncellemeden sonra: yeni exe açılır. Sunucular zaten kapalıdır.
#[tauri::command]
fn restart(app: AppHandle, d: State<'_, Desktop>) {
    d.panel.stop_all(STOP_LIMIT, false);
    tauri_plugin_single_instance::destroy(&app); // yeni süreç "zaten açık" sanmasın
    app.restart();
}

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let settings = match Settings::open(spypaper_panel::config_path()) {
        Ok(s) => s,
        Err(e) => {
            // dil ayarı da okunamadığı için ileti olduğu gibi gösterilir
            app.dialog().message(e.to_string()).title("Spypaper").kind(MessageDialogKind::Error).blocking_show();
            std::process::exit(1);
        }
    };
    if let Ok(exe) = std::env::current_exe() {
        spypaper_core::appupdate::cleanup(&exe);
    }
    let panel = Panel::new(settings);
    let session = Arc::new(Mutex::new(panel.desktop_session()));
    let (events, handle, p, s) = (panel.subscribe(), app.handle().clone(), panel.clone(), session.clone());
    thread::spawn(move || {
        for e in events {
            if p.may_see(&s, &e) {
                let _ = handle.emit("spy", &*e.json);
            }
        }
    });
    let p = panel.clone();
    thread::spawn(move || p.start());
    app.manage(Desktop { panel, session, ready: false.into(), quitting: false.into() });
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(setup)
        .invoke_handler(tauri::generate_handler![
            call,
            upload,
            pick_folder,
            open_link,
            open_folder,
            open_file,
            set_title,
            ask_quit,
            quit,
            restart
        ])
        .on_window_event(|w, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let d = w.state::<Desktop>();
                if d.ready.load(Ordering::SeqCst) {
                    api.prevent_close();
                    if !d.quitting.load(Ordering::SeqCst) {
                        ask_quit(w.app_handle().clone(), d);
                    }
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("pencere açılamadı");
}
