//! Dosyalar sayfası (core/explorer.py): klasör içeriği, dış düzenleyiciler, çöpe atma.
//!
//! Metin olmayan dosyalar hiçbir zaman açılmaz: sunucunun jar'ı varsayılan programla (Java) çalışabilirdi.
use crate::configs::{inside, kind_of};
use crate::danger::Danger;
use crate::{Error, Result};
use serde::Serialize;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const TEXT: [&str; 20] = [
    "log",
    "md",
    "csv",
    "tsv",
    "xml",
    "mcfunction",
    "sk",
    "js",
    "bat",
    "cmd",
    "sh",
    "ps1",
    "html",
    "css",
    "secret",
    "lst",
    "env",
    "yml",
    "yaml",
    "toml",
];
const IMAGE: [&str; 6] = ["png", "jpg", "jpeg", "gif", "bmp", "webp"];
/// Windows dışında silinenler sunucu klasöründeki bu klasöre taşınır.
pub const TRASH: &str = "spypaper_deleted_files";

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    /// Son değişiklik (Unix, saniye).
    pub time: u64,
}

/// Klasördekiler; `rel` boşsa sunucu klasörü.
pub fn list(root: &Path, rel: &str) -> Result<Vec<Entry>> {
    let dir = if rel.is_empty() { root.to_owned() } else { inside(root, rel)? };
    let fail = |e: std::io::Error| Error::new("Klasör okunamadı: {e}").with("e", e);
    let entry = |e: fs::DirEntry| {
        let (link, m) = (e.file_type().ok()?.is_symlink(), e.metadata().ok()?);
        let time = m.modified().unwrap_or(SystemTime::UNIX_EPOCH).duration_since(UNIX_EPOCH).unwrap_or_default();
        // kısayolun gösterdiği yer sunucunun dışında olabilir; klasör gibi açılmaz
        Some(Entry {
            name: e.file_name().to_string_lossy().into_owned(),
            dir: m.is_dir() && !link,
            size: if m.is_dir() { 0 } else { m.len() },
            time: time.as_secs(),
        })
    };
    Ok(fs::read_dir(dir).map_err(fail)?.flatten().filter_map(entry).collect())
}

fn extension(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

pub fn is_image(path: &Path) -> bool {
    IMAGE.contains(&extension(path).as_str())
}

pub fn is_text(path: &Path) -> bool {
    let (ext, name) = (extension(path), path.file_name().unwrap_or_default().to_string_lossy());
    if kind_of(&name).is_some() || TEXT.contains(&ext.as_str()) {
        return true;
    }
    if is_image(path) || fs::metadata(path).is_ok_and(|m| m.len() > 5 * 1024 * 1024) {
        return false;
    }
    // uzantısı tanınmayan küçük dosya: içinde sıfır baytı yoksa metindir
    let mut head = Vec::new();
    fs::File::open(path).and_then(|f| f.take(4096).read_to_end(&mut head)).is_ok() && !head.contains(&0)
}

// ------------------------------------------------------------------ dış düzenleyiciler
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Editor {
    VsCode,
    NotepadPp,
    Notepad,
    /// Dosya türünün varsayılan programı.
    System,
}

impl Editor {
    /// Ayarda saklanan adı ve görünen adı.
    pub const ALL: [(Editor, &'static str, &'static str); 4] = [
        (Editor::VsCode, "vscode", "VS Code"),
        (Editor::NotepadPp, "notepadpp", "Notepad++"),
        (Editor::Notepad, "notepad", "Not Defteri"),
        (Editor::System, "system", "Varsayılan program"),
    ];

    /// Programın yeri; kurulu değilse `None`. `System` için boş yol.
    fn program(self) -> Option<PathBuf> {
        let under = |var: &str, rest: &str| Some(PathBuf::from(env::var_os(var)?).join(rest)).filter(|p| p.is_file());
        let any = |vars: &[(&str, &str)]| vars.iter().find_map(|(v, r)| under(v, r));
        match self {
            Editor::VsCode if cfg!(windows) => any(&[
                ("LOCALAPPDATA", r"Programs\Microsoft VS Code\Code.exe"),
                ("ProgramFiles", r"Microsoft VS Code\Code.exe"),
                ("ProgramFiles(x86)", r"Microsoft VS Code\Code.exe"),
            ]),
            Editor::VsCode => on_path("code").or_else(|| {
                let mac = PathBuf::from("/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code");
                mac.is_file().then_some(mac)
            }),
            Editor::NotepadPp if cfg!(windows) => {
                any(&[("ProgramFiles", r"Notepad++\notepad++.exe"), ("ProgramFiles(x86)", r"Notepad++\notepad++.exe")])
            }
            Editor::Notepad if cfg!(windows) => under("SystemRoot", "notepad.exe"),
            Editor::NotepadPp | Editor::Notepad => None,
            Editor::System => Some(PathBuf::new()),
        }
    }

    /// Bu bilgisayarda bulunanlar; ilki "Otomatik" seçilince kullanılandır.
    pub fn installed() -> Vec<Editor> {
        Self::ALL.iter().map(|e| e.0).filter(|e| e.program().is_some()).collect()
    }

    /// Seçili düzenleyici; yoksa ya da "auto" ise ilk bulunan.
    pub fn choose(key: &str) -> Editor {
        let found = Self::installed();
        let want = Self::ALL.iter().find(|e| e.1 == key).map(|e| e.0);
        want.filter(|e| found.contains(e)).unwrap_or_else(|| found[0])
    }

    /// Dosyayı açar. `System` için bir şey yapmaz ve `false` döner (varsayılan programı arayüz açar).
    pub fn open(self, root: &Path, file: &Path) -> Result<bool> {
        let Some(program) = self.program().filter(|p| !p.as_os_str().is_empty()) else { return Ok(false) };
        let mut args: Vec<OsString> = Vec::new();
        if self == Editor::VsCode {
            args.push(root.into()); // sunucu klasörü kenar çubuğunda görünür
        }
        args.push(file.into());
        let mut cmd = Command::new(program);
        cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let done = cmd.spawn().map(|mut c| {
            std::thread::spawn(move || c.wait()); // Linux'ta ölü süreç kalmasın
        });
        done.map(|()| true).map_err(|e| Error::new("Dosya açılamadı: {error}").with("error", e))
    }
}

fn on_path(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?).map(|d| d.join(name)).find(|p| p.is_file())
}

// ------------------------------------------------------------------ silme
/// Windows'ta Geri Dönüşüm Kutusu'na, diğerlerinde sunucu klasöründeki [`TRASH`] klasörüne taşır. Zaten oradaysa siler.
pub fn trash(danger: &Danger, root: &Path, rel: &str) -> Result<()> {
    danger.with_files(|| {
        let path = inside(root, rel)?;
        #[cfg(windows)]
        {
            crate::danger::recycle(&path)
        }
        #[cfg(not(windows))]
        {
            let fail = |e: std::io::Error| Error::new("Silinemedi: {error}").with("error", e);
            if rel.split('/').next() == Some(TRASH) {
                let dir = fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir());
                return if dir { fs::remove_dir_all(&path) } else { fs::remove_file(&path) }.map_err(fail);
            }
            let name = path.file_name().unwrap_or_default();
            let when = crate::scheduler::local_now().format("%Y%m%d_%H%M%S").to_string();
            let dest = root.join(TRASH).join(format!("{when}_{}", crate::util::short_id())).join(name);
            fs::create_dir_all(dest.parent().unwrap()).and_then(|()| fs::rename(&path, &dest)).map_err(fail)
        }
    })
}
