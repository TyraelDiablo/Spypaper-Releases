//! Çevrilebilir hata: Türkçe kaynak metin + yer tutucular (Python'daki ServerError / N_ düzeni).
use std::fmt;

/// Kullanıcıya gösterilecek, çevrilebilir ileti. Hata da bir iletidir: aynı yapıyı kullanır.
pub type Text = Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// Çeviri anahtarı olan Türkçe metin, ör. `"Komut gönderilemedi: {e}"`.
    pub template: &'static str,
    pub args: Vec<(&'static str, String)>,
}

impl Error {
    pub fn new(template: &'static str) -> Self {
        Self { template, args: Vec::new() }
    }

    pub fn with(mut self, key: &'static str, value: impl fmt::Display) -> Self {
        self.args.push((key, value.to_string()));
        self
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&crate::i18n::format(self.template, &self.args))
    }
}

impl std::error::Error for Error {}
