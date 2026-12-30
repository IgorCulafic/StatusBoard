//! The two sounds: a rising chime for "finished", a repeated ding-dong for
//! "needs you". A `finished.wav` or `needs-you.wav` in the sounds folder plays
//! instead of the built-in one.

use crate::config::data_dir;
use std::path::PathBuf;
pub use imp::play;

#[derive(Clone, Copy)]
pub enum Sound {
    Finished,
    NeedsYou,
}

/// (pitch in Hz, when it starts, how long it rings), times in seconds.
type Note = (f32, f32, f32);

/// C, E, G, C going up: something went well.
const FINISHED: [Note; 4] = [(523.25, 0.0, 0.25), (659.25, 0.09, 0.25), (783.99, 0.18, 0.25), (1046.5, 0.27, 0.6)];
/// High-low, high-low: come and look.
const NEEDS_YOU: [Note; 4] = [(1318.5, 0.0, 0.22), (880.0, 0.17, 0.3), (1318.5, 0.55, 0.22), (880.0, 0.72, 0.45)];

pub fn folder() -> PathBuf {
    data_dir().join("sounds")
}

const RATE: u32 = 44_100;

/// The notes as a 16-bit mono WAV file.
fn wav(notes: &[Note]) -> Vec<u8> {
    let length = notes.iter().map(|n| n.1 + n.2).fold(0.0, f32::max);
    let mut mix = vec![0.0f32; (length * RATE as f32) as usize];
    for &(pitch, start, ring) in notes {
        let first = (start * RATE as f32) as usize;
        for (i, sample) in mix.iter_mut().skip(first).take((ring * RATE as f32) as usize).enumerate() {
            let t = i as f32 / RATE as f32;
            // A quick rise and fall at the ends keeps it from clicking.
            let edge = (t / 0.005).min((ring - t) / 0.02).clamp(0.0, 1.0);
            let wave = |harmonic: f32| (std::f32::consts::TAU * pitch * harmonic * t).sin();
            // Two quiet overtones make it a bell rather than a beep.
            *sample += (wave(1.0) + 0.3 * wave(2.0) + 0.12 * wave(3.0)) * edge * (-t / (ring * 0.4)).exp();
        }
    }
    let peak = mix.iter().fold(0.001f32, |a, b| a.max(b.abs()));

    let data = mix.len() as u32 * 2;
    let mut out = b"RIFF".to_vec();
    out.extend((36 + data).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    // PCM, one channel.
    out.extend([1, 0, 1, 0]);
    out.extend(RATE.to_le_bytes());
    out.extend((RATE * 2).to_le_bytes());
    // Two bytes a sample, sixteen bits.
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    for sample in mix {
        out.extend(((sample / peak * 0.55 * i16::MAX as f32) as i16).to_le_bytes());
    }
    out
}

/// The file name of a sound, and the built-in notes for it.
fn parts(sound: Sound) -> (&'static str, &'static [Note]) {
    match sound {
        Sound::Finished => ("finished.wav", &FINISHED),
        Sound::NeedsYou => ("needs-you.wav", &NEEDS_YOU),
    }
}

/// `play` starts a sound and returns at once.
#[cfg(windows)]
mod imp {
    use super::{Sound, folder, parts, wav};
    use std::sync::OnceLock;
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_MEMORY, SND_NODEFAULT};
    use windows::core::PCWSTR;

    pub fn play(sound: Sound) {
        let flags = SND_ASYNC | SND_NODEFAULT;
        let (file, notes) = parts(sound);
        let own = folder().join(file);
        if own.is_file() {
            let path = crate::wide(&own.to_string_lossy());
            if unsafe { PlaySoundW(PCWSTR(path.as_ptr()), None, SND_FILENAME | flags) }.as_bool() {
                return;
            }
        }
        // Kept for good: Windows reads it while it plays.
        static BUILT: [OnceLock<Vec<u8>>; 2] = [OnceLock::new(), OnceLock::new()];
        let bytes = BUILT[sound as usize].get_or_init(|| wav(notes));
        unsafe {
            let _ = PlaySoundW(PCWSTR(bytes.as_ptr().cast()), None, SND_MEMORY | flags);
        }
    }
}

#[cfg(unix)]
mod imp {
    use super::{Sound, folder, parts, wav};
    use crate::config::data_dir;
    use std::process::{Command, Stdio};

    /// The system's own players: PulseAudio, PipeWire, then plain ALSA.
    const PLAYERS: &[&str] = if cfg!(target_os = "macos") { &["afplay"] } else { &["paplay", "pw-play", "aplay"] };

    pub fn play(sound: Sound) {
        let (file, notes) = parts(sound);
        std::thread::spawn(move || {
            let mut path = folder().join(file);
            if !path.is_file() {
                // The players want a file, so the built-in sound is written out.
                let cache = data_dir().join("cache");
                let _ = std::fs::create_dir_all(&cache);
                path = cache.join(file);
                if !path.is_file() && std::fs::write(&path, wav(notes)).is_err() {
                    return;
                }
            }
            let quiet = |p: &str| {
                Command::new(p).arg(&path).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
            };
            PLAYERS.iter().any(|p| quiet(p));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn well_formed_and_different() {
        let (done, ask) = (wav(&FINISHED), wav(&NEEDS_YOU));
        assert_ne!(done, ask);
        for file in [done, ask] {
            assert_eq!((&file[..4], &file[8..16], &file[36..40]), (&b"RIFF"[..], &b"WAVEfmt "[..], &b"data"[..]));
            let size = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
            assert_eq!((size(4), size(40)), (file.len() - 8, file.len() - 44));
        }
    }

    /// Writes both sounds out to listen to:
    /// `SOUNDS=<folder> cargo test --release write_sounds -- --ignored`
    #[test]
    #[ignore]
    fn write_sounds() {
        let dir = PathBuf::from(std::env::var("SOUNDS").expect("set SOUNDS to a folder"));
        std::fs::write(dir.join("finished.wav"), wav(&FINISHED)).unwrap();
        std::fs::write(dir.join("needs-you.wav"), wav(&NEEDS_YOU)).unwrap();
    }
}
