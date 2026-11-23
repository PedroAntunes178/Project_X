//! Plays `.wav` files (the generated placeholders) without Bevy's `wav` feature.
//!
//! Bevy only decodes `.ogg` in this project's build (its default `vorbis` feature), and we can't
//! change `Cargo.toml`. So this file teaches Bevy two things:
//!
//! 1. **An asset type and its loader.** `PcmSound` holds decoded samples. `WavLoader` is an
//!    `AssetLoader`: when someone calls `asset_server.load::<PcmSound>("audio/x.wav")`, Bevy
//!    reads the file on a background thread and hands the bytes to `WavLoader::load`, which
//!    returns a `PcmSound`. The `Handle<PcmSound>` you got back from `load` points to it.
//! 2. **How to play it.** Bevy plays anything that implements `Decodable`: it asks for a
//!    "decoder", an iterator of samples (the `rodio::Source` trait describes their format).
//!    `App::add_audio_source::<PcmSound>()` then makes `AudioPlayer<PcmSound>` work exactly like
//!    the usual `AudioPlayer<AudioSource>`, with the same `AudioSink` / `SpatialAudioSink`.
//!
//! Only plain PCM WAV is supported: 8 or 16-bit integers, or 32-bit floats, any channel count.

use std::sync::Arc;
use std::time::Duration;

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::audio::{ChannelCount, Decodable, SampleRate, Source};
use bevy::prelude::*;
use bevy::reflect::TypePath;

/// A decoded sound: samples in `-1.0..=1.0`, interleaved when there are several channels.
/// `Arc` makes cloning cheap: every playing copy shares the same samples.
#[derive(Asset, TypePath, Debug, Clone)]
pub struct PcmSound {
    pub samples: Arc<[f32]>,
    pub channels: u16,
    pub sample_rate: u32,
}

impl PcmSound {
    /// How long the sound lasts.
    pub fn duration(&self) -> Duration {
        let frames = self.samples.len() as f64 / self.channels.max(1) as f64;
        Duration::from_secs_f64(frames / self.sample_rate.max(1) as f64)
    }
}

/// Walks through a `PcmSound`'s samples once. Bevy (rodio, its audio library) pulls samples
/// from it on the audio thread; looping is done by Bevy, which asks for a new decoder.
pub struct PcmDecoder {
    sound: PcmSound,
    next: usize,
}

impl Iterator for PcmDecoder {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let sample = self.sound.samples.get(self.next).copied();
        self.next += 1;
        sample
    }
}

impl Source for PcmDecoder {
    /// `None`: the format never changes within the sound.
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(self.sound.channels).unwrap_or(ChannelCount::MIN)
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(self.sound.sample_rate).unwrap_or(SampleRate::MIN)
    }

    fn total_duration(&self) -> Option<Duration> {
        Some(self.sound.duration())
    }
}

impl Decodable for PcmSound {
    type Decoder = PcmDecoder;

    fn decoder(&self) -> PcmDecoder {
        PcmDecoder {
            sound: self.clone(),
            next: 0,
        }
    }
}

/// Why a `.wav` file couldn't be read.
#[derive(Debug)]
pub enum WavError {
    Io(std::io::Error),
    /// Not a RIFF/WAVE file, or a chunk is cut short.
    Malformed(&'static str),
    /// A WAV encoding we don't decode (compressed, 24-bit...).
    Unsupported {
        format: u16,
        bits: u16,
    },
}

impl std::fmt::Display for WavError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WavError::Io(e) => write!(f, "can't read the file: {e}"),
            WavError::Malformed(what) => write!(f, "not a valid WAV file: {what}"),
            WavError::Unsupported { format, bits } => write!(
                f,
                "unsupported WAV encoding (format {format}, {bits} bits); use PCM 8/16-bit or float"
            ),
        }
    }
}

impl std::error::Error for WavError {}

impl From<std::io::Error> for WavError {
    fn from(e: std::io::Error) -> Self {
        WavError::Io(e)
    }
}

/// Little-endian readers over a byte slice (WAV numbers are little-endian).
fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// Decodes a whole WAV file. Pure function (no Bevy), so it is easy to test.
///
/// A WAV file is a "RIFF" container: a 12-byte header, then chunks of `[4-byte name][4-byte
/// size][data]`. We need two of them: `fmt ` (encoding, channels, rate) and `data` (samples).
pub fn parse_wav(bytes: &[u8]) -> Result<PcmSound, WavError> {
    if bytes.get(0..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err(WavError::Malformed("missing RIFF/WAVE header"));
    }
    let mut format = None; // (format tag, channels, sample rate, bits per sample)
    let mut data = None;
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let name = &bytes[at..at + 4];
        let size = u32_at(bytes, at + 4).ok_or(WavError::Malformed("chunk size"))? as usize;
        let body = at + 8;
        let end = body.saturating_add(size).min(bytes.len());
        match name {
            b"fmt " => {
                let field = |offset| u16_at(bytes, body + offset);
                let short = || WavError::Malformed("fmt chunk too short");
                let tag = field(0).ok_or_else(short)?;
                let channels = field(2).ok_or_else(short)?;
                let rate = u32_at(bytes, body + 4).ok_or_else(short)?;
                let bits = field(14).ok_or_else(short)?;
                // 0xFFFE = "extensible": the real format tag is the first 2 bytes of its GUID.
                let tag = if tag == 0xFFFE {
                    field(24).ok_or_else(short)?
                } else {
                    tag
                };
                format = Some((tag, channels, rate, bits));
            }
            b"data" => data = Some(&bytes[body..end]),
            _ => {} // Other chunks (metadata, cue points): skip.
        }
        // Chunks are padded to an even size.
        at = body.saturating_add(size).saturating_add(size % 2);
    }

    let (tag, channels, sample_rate, bits) = format.ok_or(WavError::Malformed("no fmt chunk"))?;
    let data = data.ok_or(WavError::Malformed("no data chunk"))?;
    if channels == 0 || sample_rate == 0 {
        return Err(WavError::Malformed("zero channels or sample rate"));
    }
    let samples: Vec<f32> = match (tag, bits) {
        // 8-bit WAV is unsigned: 128 is silence.
        (1, 8) => data.iter().map(|&b| (b as f32 - 128.0) / 128.0).collect(),
        (1, 16) => data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| i16::from_le_bytes(c) as f32 / 32768.0)
            .collect(),
        (3, 32) => data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&c| f32::from_le_bytes(c).clamp(-1.0, 1.0))
            .collect(),
        (format, bits) => return Err(WavError::Unsupported { format, bits }),
    };
    Ok(PcmSound {
        samples: samples.into(),
        channels,
        sample_rate,
    })
}

/// Loads `.wav` files as `PcmSound` assets. `TypePath` gives Bevy a stable name for the loader
/// (used in `.meta` files and error messages).
#[derive(Default, TypePath)]
pub struct WavLoader;

impl AssetLoader for WavLoader {
    type Asset = PcmSound;
    type Settings = ();
    type Error = WavError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        _load_context: &mut LoadContext<'_>,
    ) -> Result<PcmSound, WavError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        parse_wav(&bytes)
    }

    fn extensions(&self) -> &[&str] {
        &["wav"]
    }
}
