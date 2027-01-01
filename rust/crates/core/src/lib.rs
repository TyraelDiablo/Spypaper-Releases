//! Spypaper çekirdeği.
//!
//! Bu crate pencere, tarayıcı ya da ağ arayüzü bilmez: masaüstü uygulaması (Tauri), penceresiz sürüm ve testler
//! aynı çekirdeği kullanır. Kullanıcıya gösterilecek her metin Türkçe kaynak metin olarak döner ([`Error`]) ve
//! gösterileceği dilde [`i18n::Translator`] ile çevrilir; çeviri dosyaları Python sürümüyle aynıdır (src/locales).
//!
//! Davranış kaynağı Python sürümüdür (src/core). Bilerek farklı yapılan yerler rust/README.md'de listelidir.

pub mod app;
pub mod appupdate;
pub mod attach;
pub mod auth;
pub mod autostart;
pub mod backup;
pub mod bedrock;
pub mod bedrock_addon;
mod bedrock_content;
pub mod bedrock_map;
pub mod bedrock_packs;
pub mod bedrock_players;
pub mod bedrock_props;
pub mod blame;
pub mod bluemap;
pub mod bots;
pub mod clone;
pub mod commands;
pub mod configs;
pub mod content;
pub mod creator;
pub mod curseforge;
pub mod danger;
pub mod detect;
pub mod discord;
pub mod error;
pub mod explorer;
pub mod gamefiles;
pub mod gamelang;
pub mod gdrive;
pub mod geyser;
pub mod guard;
pub mod height;
pub mod homes;
pub mod i18n;
pub mod iconrender;
pub mod image;
pub mod itemtex;
pub mod java;
pub mod javaargs;
pub mod langwizard;
pub mod leveldb;
pub mod livemap;
pub mod login;
pub mod logline;
pub mod logtrans;
pub mod logwatch;
pub mod maintenance;
pub mod maps;
pub mod maptext;
pub mod metrics;
pub mod modcompat;
pub mod modlang;
pub mod modrinth;
pub mod nbt;
pub mod net;
pub mod newgrounds;
pub mod packhost;
pub mod perf;
pub mod perfhist;
pub mod playermsg;
pub mod players;
pub mod plugins;
pub mod pregen;
pub mod properties;
pub mod rcon;
pub mod respack;
pub mod safemode;
pub mod sanctions;
pub mod scheduler;
pub mod secrets;
pub mod server;
pub mod settings;
pub mod skins;
pub mod software;
pub mod sound;
pub mod spark;
pub mod spymods;
pub mod structures;
pub mod switch;
pub mod teams;
pub mod template;
pub mod trial;
pub mod trim;
pub mod tunnel;
pub mod uninstall;
pub mod upgrade;
pub mod upnp;
mod util;
pub mod velocity;
pub mod voxel;
pub mod worldborder;

pub use app::App;
pub use error::{Error, Result, Text};
pub use i18n::Lang;
pub use server::{Event, ServerProcess, State};
pub use settings::{ServerProfile, Settings};
pub use util::random_bytes;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
