//! Spypaper çekirdeği.
//!
//! Bu crate pencere, tarayıcı ya da ağ arayüzü bilmez: masaüstü uygulaması (Tauri), penceresiz sürüm ve testler
//! aynı çekirdeği kullanır. Kullanıcıya gösterilecek her metin Türkçe kaynak metin olarak döner ([`Error`]) ve
//! gösterileceği dilde [`i18n::Translator`] ile çevrilir; çeviri dosyaları Python sürümüyle aynıdır (src/locales).
//!
//! Davranış kaynağı Python sürümüdür (src/core). Bilerek farklı yapılan yerler rust/README.md'de listelidir.

pub mod attach;
pub mod backup;
pub mod bedrock;
pub mod detect;
pub mod error;
pub mod i18n;
pub mod javaargs;
pub mod logline;
pub mod properties;
pub mod rcon;
pub mod secrets;
pub mod server;
pub mod settings;
mod util;

pub use error::{Error, Result};
pub use server::{Event, ServerProcess, State};
pub use settings::{ServerProfile, Settings};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
