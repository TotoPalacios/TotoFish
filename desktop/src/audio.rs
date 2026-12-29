use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

const SAMPLE_RATE: u32 = 22_050;

#[derive(Debug, Clone, Copy)]
enum Wave {
    Sine,
    Triangle,
    Saw,
}

#[derive(Debug, Clone, Copy)]
pub enum SoundKind {
    Move,
    Capture,
    Check,
    Correct,
    Wrong,
}

struct ToneSpec {
    freq_start: f32,
    freq_end: f32,
    duration_ms: u32,
    gain_peak: f32,
    wave: Wave,
    delay_ms: u32,
}

fn synth_wav(tones: &[ToneSpec]) -> Vec<u8> {
    let total_ms = tones
        .iter()
        .map(|t| t.delay_ms + t.duration_ms + 15)
        .max()
        .unwrap_or(50);
    let total_samples = (SAMPLE_RATE as usize * total_ms as usize) / 1000;
    let mut mix = vec![0.0f32; total_samples];

    for t in tones {
        let start = (SAMPLE_RATE as usize * t.delay_ms as usize) / 1000;
        let len = ((SAMPLE_RATE as usize * t.duration_ms as usize) / 1000).max(1);
        let attack = ((SAMPLE_RATE as f32) * 0.008) as usize;
        let mut phase = 0.0f32;
        for i in 0..len {
            if start + i >= total_samples {
                break;
            }
            let frac = i as f32 / len as f32;
            let freq = if (t.freq_end - t.freq_start).abs() < 0.1 {
                t.freq_start
            } else {
                t.freq_start * (t.freq_end / t.freq_start).powf(frac)
            };
            phase = (phase + freq / SAMPLE_RATE as f32).fract();
            let raw = match t.wave {
                Wave::Sine => (phase * TAU).sin(),
                Wave::Triangle => {
                    if phase < 0.25 {
                        phase * 4.0
                    } else if phase < 0.75 {
                        2.0 - phase * 4.0
                    } else {
                        phase * 4.0 - 4.0
                    }
                }
                Wave::Saw => phase * 2.0 - 1.0,
            };
            let env = if i < attack && attack > 0 {
                i as f32 / attack as f32
            } else {
                let tail = (len.saturating_sub(i)) as f32 / (len.saturating_sub(attack).max(1) as f32);
                tail * tail
            };
            mix[start + i] += raw * env * t.gain_peak;
        }
    }

    let data_bytes = (mix.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for s in mix {
        let clamped = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        wav.extend_from_slice(&clamped.to_le_bytes());
    }
    wav
}

struct SoundBank {
    mv: Vec<u8>,
    capture: Vec<u8>,
    check: Vec<u8>,
    correct: Vec<u8>,
    wrong: Vec<u8>,
}

fn bank() -> &'static SoundBank {
    static BANK: OnceLock<SoundBank> = OnceLock::new();
    BANK.get_or_init(|| SoundBank {
        mv: synth_wav(&[ToneSpec {
            freq_start: 220.0,
            freq_end: 120.0,
            duration_ms: 65,
            gain_peak: 0.25,
            wave: Wave::Triangle,
            delay_ms: 0,
        }]),
        capture: synth_wav(&[ToneSpec {
            freq_start: 320.0,
            freq_end: 95.0,
            duration_ms: 95,
            gain_peak: 0.30,
            wave: Wave::Saw,
            delay_ms: 0,
        }]),
        check: synth_wav(&[
            ToneSpec {
                freq_start: 520.0,
                freq_end: 440.0,
                duration_ms: 80,
                gain_peak: 0.24,
                wave: Wave::Sine,
                delay_ms: 0,
            },
            ToneSpec {
                freq_start: 660.0,
                freq_end: 580.0,
                duration_ms: 90,
                gain_peak: 0.22,
                wave: Wave::Sine,
                delay_ms: 60,
            },
        ]),
        correct: synth_wav(&[
            ToneSpec {
                freq_start: 523.0,
                freq_end: 523.0,
                duration_ms: 85,
                gain_peak: 0.22,
                wave: Wave::Sine,
                delay_ms: 0,
            },
            ToneSpec {
                freq_start: 659.0,
                freq_end: 659.0,
                duration_ms: 120,
                gain_peak: 0.24,
                wave: Wave::Sine,
                delay_ms: 75,
            },
        ]),
        wrong: synth_wav(&[ToneSpec {
            freq_start: 210.0,
            freq_end: 145.0,
            duration_ms: 160,
            gain_peak: 0.25,
            wave: Wave::Triangle,
            delay_ms: 0,
        }]),
    })
}

#[derive(Clone)]
pub struct AudioPlayer {
    muted: Arc<AtomicBool>,
}

impl AudioPlayer {
    pub fn new(muted: bool) -> Self {
        Self {
            muted: Arc::new(AtomicBool::new(muted)),
        }
    }

    pub fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
    }

    pub fn play(&self, kind: SoundKind) {
        if self.is_muted() {
            return;
        }
        let wav = match kind {
            SoundKind::Move => &bank().mv,
            SoundKind::Capture => &bank().capture,
            SoundKind::Check => &bank().check,
            SoundKind::Correct => &bank().correct,
            SoundKind::Wrong => &bank().wrong,
        };
        play_wav_bytes(wav);
    }

    pub fn play_san(&self, san: Option<&str>) {
        match san {
            Some(s) if s.contains('+') || s.contains('#') => self.play(SoundKind::Check),
            Some(s) if s.contains('x') => self.play(SoundKind::Capture),
            _ => self.play(SoundKind::Move),
        }
    }
}

#[cfg(target_os = "windows")]
fn play_wav_bytes(wav: &'static [u8]) {
    // Win32 SND_MEMORY | SND_ASYNC plays directly from static memory without extra crates
    #[link(name = "winmm")]
    extern "system" {
        fn PlaySoundW(psz_sound: *const u8, hmod: usize, fdw_sound: u32) -> i32;
    }
    const SND_ASYNC: u32 = 0x0001;
    const SND_NODEFAULT: u32 = 0x0002;
    const SND_MEMORY: u32 = 0x0004;
    unsafe {
        let _ = PlaySoundW(wav.as_ptr(), 0, SND_ASYNC | SND_NODEFAULT | SND_MEMORY);
    }
}

#[cfg(not(target_os = "windows"))]
fn play_wav_bytes(wav: &'static [u8]) {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let filename = format!("totofish-{}.wav", wav.len());
    let path = std::env::temp_dir().join(filename);
    if !path.exists() {
        if let Ok(mut f) = std::fs::File::create(&path) {
            let _ = f.write_all(wav);
        }
    }

    std::thread::spawn(move || {
        #[cfg(target_os = "macos")]
        let candidates = ["afplay"];
        #[cfg(not(target_os = "macos"))]
        let candidates = ["pw-play", "paplay", "aplay"];

        for bin in candidates {
            if let Ok(mut child) = Command::new(bin)
                .arg(&path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                let _ = child.wait();
                return;
            }
        }
    });
}
