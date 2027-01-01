//! Müzik diski sesi: MP3, WAV, FLAC ya da OGG dosyası tek kanallı OGG Vorbis'e çevrilir (çok kanallı ses oyunda
//! konumdan gelmez).
use crate::content::fail;
use crate::error::{Error, Result};
use std::fs;
use std::io::{BufWriter, Cursor};
use std::num::{NonZeroU32, NonZeroU8};
use std::path::Path;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as Stop;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use vorbis_rs::{VorbisBitrateManagementStrategy, VorbisEncoderBuilder};

const MAX_MINUTES: u64 = 15;

fn samples(data: Vec<u8>) -> Result<(u32, Vec<f32>)> {
    let bad = || Error::new("Ses dosyası okunamadı (MP3, OGG, WAV ya da FLAC olmalı).");
    let stream = MediaSourceStream::new(Box::new(Cursor::new(data)), Default::default());
    let probe = symphonia::default::get_probe();
    let found = probe.format(&Hint::new(), stream, &FormatOptions::default(), &MetadataOptions::default());
    let mut format = found.map_err(|_| bad())?.format;
    let track = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).ok_or_else(bad)?;
    let id = track.id;
    let codecs = symphonia::default::get_codecs();
    let mut decoder = codecs.make(&track.codec_params, &DecoderOptions::default()).map_err(|_| bad())?;
    let (mut rate, mut out) = (0, Vec::new());
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(Stop::IoError(_) | Stop::ResetRequired) => break, // dosya sonu
            Err(_) => return Err(bad()),
        };
        if packet.track_id() != id {
            continue;
        }
        let part = match decoder.decode(&packet) {
            Ok(p) => p,
            Err(Stop::DecodeError(_)) => continue, // bozuk tek kare bütün parçayı iptal etmesin
            Err(_) => return Err(bad()),
        };
        let spec = *part.spec();
        if rate != 0 && rate != spec.rate {
            return Err(bad());
        }
        rate = spec.rate;
        let n = spec.channels.count().max(1);
        let mut buf = SampleBuffer::<f32>::new(part.capacity() as u64, spec);
        buf.copy_interleaved_ref(part);
        out.extend(buf.samples().chunks_exact(n).map(|c| c.iter().sum::<f32>() / n as f32));
        if out.len() as u64 > MAX_MINUTES * 60 * u64::from(rate) {
            return Err(Error::new("Parça çok uzun (en fazla {n} dakika).").with("n", MAX_MINUTES));
        }
    }
    if out.is_empty() || rate == 0 {
        return Err(Error::new("Ses dosyası boş."));
    }
    Ok((rate, out))
}

/// Dönen değer saniyedir.
pub fn to_ogg(data: Vec<u8>, dest: &Path) -> Result<f64> {
    let (rate, mut all) = samples(data)?;
    let peak = all.iter().fold(0f32, |m, s| m.max(s.abs()));
    if peak > 1.0 {
        all.iter_mut().for_each(|s| *s /= peak);
    }
    fs::create_dir_all(dest.parent().unwrap_or(Path::new("."))).map_err(fail)?;
    let part = dest.with_extension("part");
    let write = || -> std::result::Result<(), Box<dyn std::error::Error>> {
        let file = BufWriter::new(fs::File::create(&part)?);
        let (rate, one) = (NonZeroU32::new(rate).ok_or("rate")?, NonZeroU8::MIN);
        let quality = VorbisBitrateManagementStrategy::QualityVbr { target_quality: 0.4 };
        let mut enc = VorbisEncoderBuilder::new(rate, one, file)?.bitrate_management_strategy(quality).build()?;
        for block in all.chunks(8192) {
            enc.encode_audio_block([block])?;
        }
        enc.finish()?.into_inner()?.sync_all()?;
        Ok(())
    };
    if let Err(e) = write() {
        let _ = fs::remove_file(&part);
        return Err(fail(e));
    }
    fs::rename(&part, dest).map_err(fail)?;
    Ok((all.len() as f64 / f64::from(rate) * 10.0).round() / 10.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_wav_becomes_mono_vorbis() {
        let (rate, n) = (8000u32, 12000u32);
        let mut w = Vec::new();
        w.extend(b"RIFF");
        w.extend((36 + n * 4).to_le_bytes());
        w.extend(b"WAVEfmt ");
        w.extend(16u32.to_le_bytes());
        for v in [1u16, 2] {
            w.extend(v.to_le_bytes());
        }
        w.extend(rate.to_le_bytes());
        w.extend((rate * 4).to_le_bytes());
        for v in [4u16, 16] {
            w.extend(v.to_le_bytes());
        }
        w.extend(b"data");
        w.extend((n * 4).to_le_bytes());
        for i in 0..n {
            let s = ((f64::from(i) * 0.3).sin() * 12000.0) as i16;
            w.extend(s.to_le_bytes());
            w.extend(s.to_le_bytes());
        }
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a/b.ogg");
        assert_eq!(to_ogg(w, &p).unwrap(), 1.5);
        let data = fs::read(&p).unwrap();
        assert!(data.starts_with(b"OggS") && data[28..].starts_with(b"\x01vorbis") && data[39] == 1, "tek kanal");
        // kendi çıktısı yeniden okunabilir
        assert_eq!(to_ogg(data, &p).unwrap(), 1.5);
        assert!(to_ogg(b"bu bir ses degil".to_vec(), &p).is_err() && !d.path().join("a/b.part").exists());
    }
}
