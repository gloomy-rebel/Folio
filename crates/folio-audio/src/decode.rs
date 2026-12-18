//! Decodes one audio file to stereo samples.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use symphonia::core::codecs::audio::well_known::{CODEC_ID_AAC, CODEC_ID_OPUS};
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::errors::Error as DecodeError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase};

/// One moment of sound, left and right.
pub type Frame = [f32; 2];

/// Damaged packets in a row after which a file counts as unreadable.
const MAX_DAMAGED: u32 = 200;
/// Decoded before a place that was sought, as decoders need some sound to settle.
const PREROLL: Duration = Duration::from_millis(80);

/// Why a file cannot be played.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The file is missing or cannot be read.
    #[error("The file can't be read: {0}")]
    File(String),
    /// The sound is stored in a way Folio does not know, or is protected.
    #[error("Folio can't play this kind of audio: {0}")]
    Unsupported(String),
    /// The contents are broken.
    #[error("The file is damaged: {0}")]
    Damaged(String),
    /// No loudspeaker or headphones.
    #[error("No sound output is available")]
    NoOutput,
}

impl From<DecodeError> for Error {
    fn from(error: DecodeError) -> Self {
        match error {
            DecodeError::Unsupported(what) => Self::Unsupported(what.into()),
            other => Self::Damaged(other.to_string()),
        }
    }
}

fn codecs() -> &'static CodecRegistry {
    static CODECS: OnceLock<CodecRegistry> = OnceLock::new();
    CODECS.get_or_init(|| {
        let mut codecs = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut codecs);
        #[cfg(feature = "opus")]
        codecs.register_audio_decoder::<symphonia_adapter_libopus::OpusDecoder>();
        codecs
    })
}

/// The setup of the plain AAC inside HE-AAC that announces itself in the first bits.
///
/// HE-AAC is AAC at half the sample rate, plus hints to guess the high notes. The
/// decoder ignores such hints when they come last, but refuses them up front. Speech is
/// all there without them, only duller.
fn plain_aac(setup: &[u8]) -> Option<Box<[u8]>> {
    let mut start = [0; 8];
    let length = setup.len().min(8);
    start[..length].copy_from_slice(&setup[..length]);
    let bits = u64::from_be_bytes(start);
    let field = |at: u32, length: u32| (bits << at) >> (64 - length);
    let (kind, rate, channels) = (field(0, 5), field(5, 4), field(9, 4));
    let (full_rate, core) = (field(13, 4), field(17, 5));
    // 5 is HE-AAC, 29 version 2, 15 a rate spelled out, 2 plain AAC.
    if !matches!(kind, 5 | 29) || rate == 15 || full_rate == 15 || core != 2 {
        return None;
    }
    let plain = u16::try_from(2 << 11 | rate << 7 | channels << 3).ok()?;
    Some(Box::new(plain.to_be_bytes()))
}

/// An open audio file.
pub struct Decoder {
    path: PathBuf,
    /// The last packet has been read.
    ended: bool,
    format: Box<dyn FormatReader>,
    codec: Box<dyn AudioDecoder>,
    track: u32,
    base: TimeBase,
    duration: Option<Duration>,
    rate: u32,
    /// Frames before this time are dropped, after seeking.
    from: Duration,
    samples: Vec<f32>,
}

impl std::fmt::Debug for Decoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Decoder")
            .field("track", &self.track)
            .field("duration", &self.duration)
            .field("rate", &self.rate)
            .finish_non_exhaustive()
    }
}

fn to_duration(time: Time) -> Duration {
    Duration::try_from_secs_f64(time.as_secs_f64()).unwrap_or_default()
}

impl Decoder {
    /// Opens a file for playing from its start.
    pub fn open(path: &Path) -> Result<Self, Error> {
        let file = File::open(path).map_err(|e| Error::File(e.to_string()))?;
        let stream = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
        let mut hint = Hint::new();
        if let Some(extension) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(extension);
        }
        let format = symphonia::default::get_probe().probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )?;
        let none = || Error::Unsupported("there is no sound in it".into());
        let track = format.default_track(TrackType::Audio).ok_or_else(none)?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(none)?;
        if params.codec == CODEC_ID_OPUS && cfg!(not(feature = "opus")) {
            return Err(Error::Unsupported(
                "this copy of Folio was built without Opus".into(),
            ));
        }
        let mut params = params.clone();
        if params.codec == CODEC_ID_AAC
            && let Some(plain) = params.extra_data.as_deref().and_then(plain_aac)
        {
            params.extra_data = Some(plain);
        }
        let decoder = codecs().make_audio_decoder(&params, &AudioDecoderOptions::default())?;
        let rate = params.sample_rate.unwrap_or(44_100).max(1);
        let base = track
            .time_base
            .or_else(|| TimeBase::try_from_recip(rate))
            .ok_or_else(none)?;
        let duration = track
            .duration
            .and_then(|d| base.calc_duration(d))
            .map(to_duration);
        Ok(Self {
            path: path.to_path_buf(),
            ended: false,
            track: track.id,
            base,
            duration,
            rate,
            codec: decoder,
            from: Duration::ZERO,
            samples: Vec::new(),
            format,
        })
    }

    /// How long the file plays, if it says so.
    pub fn duration(&self) -> Option<Duration> {
        self.duration
    }

    /// Frames per second of what [`next`](Self::next) returns. It can change.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Continues at a time.
    pub fn seek(&mut self, to: Duration) -> Result<(), Error> {
        if self.ended {
            // MP4 files cannot go back once they have been read to the end.
            *self = Self::open(&self.path)?;
        }
        self.from = to;
        let early = to.saturating_sub(PREROLL);
        let target = SeekTo::Time {
            time: Time::from_micros_u64(u64::try_from(early.as_micros()).unwrap_or(u64::MAX)),
            track_id: Some(self.track),
        };
        if let Err(error) = self.format.seek(SeekMode::Accurate, target) {
            // Reading from the start always gets there, if slowly.
            tracing::info!(%error, ?to, "seeking the long way");
            *self = Self::open(&self.path)?;
            self.from = to;
        }
        self.codec.reset();
        Ok(())
    }

    /// Decodes a little more into `out` and returns when its first frame plays, or
    /// `None` at the end.
    pub fn next(&mut self, out: &mut Vec<Frame>) -> Result<Option<Duration>, Error> {
        let mut damaged = 0;
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => {
                    self.ended = true;
                    return Ok(None);
                }
                // A file cut short ends where it is cut.
                Err(DecodeError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    self.ended = true;
                    return Ok(None);
                }
                Err(error) => return Err(error.into()),
            };
            if packet.track_id != self.track {
                continue;
            }
            let start = to_duration(self.base.calc_time_saturating(packet.pts));
            let sound = match self.codec.decode(&packet) {
                Ok(sound) => sound,
                Err(DecodeError::DecodeError(_) | DecodeError::IoError(_))
                    if damaged < MAX_DAMAGED =>
                {
                    damaged += 1;
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            self.rate = sound.spec().rate().max(1);
            let channels = sound.num_planes();
            if channels == 0 || sound.frames() == 0 {
                continue;
            }
            sound.copy_to_vec_interleaved(&mut self.samples);
            let early = self.from.saturating_sub(start).as_secs_f64() * f64::from(self.rate);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let skip = early.round() as usize;
            let frames = self.samples.chunks_exact(channels);
            if skip >= frames.len() {
                continue;
            }
            out.extend(frames.skip(skip).map(|frame| match *frame {
                [mono] => [mono, mono],
                [left, right] => [left, right],
                // Speech in surround sound is in the middle.
                _ => [frame.iter().sum::<f32>() / channels as f32; 2],
            }));
            return Ok(Some(start.max(self.from)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: &[&str] = &[
        "rise.m4b",
        "rise-he.m4a",
        "rise.flac",
        "rise.mp3",
        "rise.ogg",
        #[cfg(feature = "opus")]
        "rise.opus",
    ];

    fn file(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/sounds")
            .join(name)
    }

    /// The test sounds rise from 300 Hz by 100 Hz a second: their pitch tells the time.
    fn time_of(sound: &[Frame], rate: u32) -> f64 {
        (crate::pitch(sound, rate) - 300.0) / 100.0
    }

    fn read(decoder: &mut Decoder, seconds: f64) -> Vec<Frame> {
        let mut sound = Vec::new();
        while (sound.len() as f64) < seconds * f64::from(decoder.rate()) {
            if decoder.next(&mut sound).unwrap().is_none() {
                break;
            }
        }
        sound
    }

    #[test]
    fn every_format_plays_to_its_end() {
        for name in FILES {
            let mut decoder = Decoder::open(&file(name)).unwrap();
            let says = decoder.duration().unwrap().as_secs_f64();
            let sound = read(&mut decoder, f64::MAX);
            let seconds = sound.len() as f64 / f64::from(decoder.rate());
            assert!((seconds - 6.0).abs() < 0.3, "{name}: {seconds} s");
            assert!((says - seconds).abs() < 0.3, "{name} says {says} s");
            assert!(sound.iter().all(|[l, r]| (l - r).abs() < 1e-6), "{name}");
        }
    }

    #[test]
    fn seeking_lands_where_asked() {
        for name in FILES {
            let mut decoder = Decoder::open(&file(name)).unwrap();
            for to in [4.5, 0.5, 2.25, 5.0, 0.0] {
                decoder
                    .seek(Duration::from_secs_f64(to))
                    .unwrap_or_else(|e| panic!("{name} {to}: {e}"));
                let mut first = Vec::new();
                let at = decoder.next(&mut first).unwrap().unwrap().as_secs_f64();
                assert!((at - to).abs() < 0.05, "{name}: {at} instead of {to}");
                first.extend(read(&mut decoder, 0.2));
                if to == 0.0 {
                    // Encoders put a moment of silence first.
                    continue;
                }
                let n = (f64::from(decoder.rate()) * 0.2) as usize;
                let heard = time_of(&first[..n], decoder.rate()) - 0.1;
                assert!((heard - to).abs() < 0.12, "{name}: {heard} heard, not {to}");
            }
            // Also after it has been read to the end.
            while decoder.next(&mut Vec::new()).unwrap().is_some() {}
            decoder.seek(Duration::from_secs(3)).unwrap();
            assert!(decoder.next(&mut Vec::new()).unwrap().is_some(), "{name}");
        }
    }

    #[test]
    fn unreadable_files_say_why() {
        let dir = std::env::temp_dir().join(format!("folio-audio-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(matches!(
            Decoder::open(&dir.join("missing.mp3")),
            Err(Error::File(_))
        ));
        let noise = dir.join("noise.m4b");
        std::fs::write(&noise, [7; 4096]).unwrap();
        assert!(Decoder::open(&noise).is_err());
        // Cut short: what is there plays.
        for name in ["rise.mp3", "rise.flac"] {
            let bytes = std::fs::read(file(name)).unwrap();
            let cut = dir.join(name);
            std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
            let mut decoder = Decoder::open(&cut).unwrap();
            let mut sound = Vec::new();
            while let Ok(Some(_)) = decoder.next(&mut sound) {}
            assert!(sound.len() > 44_100, "{name}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn he_aac_plays_however_it_is_announced() {
        // HE-AAC, 22.05 kHz, 2 channels, 44.1 kHz with the hints, plain AAC inside.
        let announced = 0x2B92_0800_u32;
        assert_eq!(
            plain_aac(&announced.to_be_bytes()).as_deref(),
            Some(&[0x13, 0x90][..])
        );
        assert_eq!(plain_aac(&[0x12, 0x10]), None, "already plain");
        assert_eq!(plain_aac(&[]), None);

        let mut bytes = std::fs::read(file("rise-he.m4a")).unwrap();
        let setup = bytes.windows(2).position(|w| w == [0x05, 0x80]).unwrap() + 5;
        assert_eq!(bytes[setup] >> 3, 2, "announced at the end");
        let channels = u32::from(bytes[setup + 1] >> 3 & 15);
        let announced = 0x2B82_0800 | channels << 19;
        bytes[setup..setup + 4].copy_from_slice(&announced.to_be_bytes());
        bytes[setup + 4] = 0;
        let path = std::env::temp_dir().join(format!("folio-he-{}.m4a", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let mut decoder = Decoder::open(&path).unwrap();
        let sound = read(&mut decoder, f64::MAX);
        std::fs::remove_file(&path).unwrap();
        assert!(sound.len() > 22_050 * 5);
    }

    #[cfg(not(feature = "opus"))]
    #[test]
    fn missing_opus_is_explained() {
        let error = Decoder::open(&file("rise.opus")).unwrap_err();
        assert!(error.to_string().contains("without Opus"), "{error}");
    }
}
