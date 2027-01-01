//! Arayüz ya da çeviri dosyası değişince gömülü kopyası da yenilensin.
fn main() {
    println!("cargo:rerun-if-changed=../../ui");
    println!("cargo:rerun-if-changed=../../../src/locales");
}
