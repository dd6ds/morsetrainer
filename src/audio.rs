//! Audio-Ausgabe über cpal: Wiedergabewarteschlange + Mithörton (Sidetone) für die Handtaste.

use crate::morse;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

struct Shared {
    queue: Mutex<VecDeque<f32>>,
    /// Mithörton aktiv (Taste gedrückt)
    key_down: AtomicBool,
    /// Tonhöhe in Hz
    pitch_hz: AtomicU32,
}

impl Shared {
    fn new() -> Self {
        Self {
            queue: Mutex::new(VecDeque::new()),
            key_down: AtomicBool::new(false),
            pitch_hz: AtomicU32::new(600),
        }
    }

    /// Nimmt `frames` Mono-Samples aus der Warteschlange.
    fn pop_frames(&self, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0f32; frames];
        if let Ok(mut q) = self.queue.lock() {
            for f in out.iter_mut() {
                *f = q.pop_front().unwrap_or(0.0);
            }
        }
        out
    }
}

/// Berechnet einen Ausgabewert: Warteschlange + Mithörton mit weichem Pegelübergang.
#[inline]
fn mix_frame(
    queued: f32,
    key: bool,
    pitch: f64,
    phase: &mut f64,
    key_gain: &mut f32,
    sample_rate: f32,
) -> f32 {
    let step = 2.0 * std::f64::consts::PI * pitch / sample_rate as f64;
    *phase += step;
    if *phase > 2.0 * std::f64::consts::PI {
        *phase -= 2.0 * std::f64::consts::PI;
    }
    let target = if key { 1.0 } else { 0.0 };
    let speed = 1.0 / (0.004 * sample_rate); // 4 ms gegen Klicks
    let diff = target - *key_gain;
    *key_gain += diff.signum() * diff.abs().min(speed);
    queued + 0.45 * *key_gain * (*phase).sin() as f32
}

pub struct AudioEngine {
    /// Der Stream muss im Objekt lebendig gehalten werden, sonst verstummt die Ausgabe.
    _stream: cpal::Stream,
    sample_rate: f32,
    shared: Arc<Shared>,
}

/// Erzeugt den Ausgabe-Callback für einen konkreten Sample-Typ.
macro_rules! make_cb {
    ($ty:ty, $convert:expr) => {|shared: Arc<Shared>, sample_rate: f32, channels: usize| {
        let mut phase: f64 = 0.0;
        let mut key_gain: f32 = 0.0;
        move |data: &mut [$ty], _info: &cpal::OutputCallbackInfo| {
            let frames = data.len() / channels.max(1);
            let values = shared.pop_frames(frames);
            let key = shared.key_down.load(Ordering::Relaxed);
            let pitch = shared.pitch_hz.load(Ordering::Relaxed) as f64;
            let mut fi = 0usize;
            for v in values {
                let v = mix_frame(v, key, pitch, &mut phase, &mut key_gain, sample_rate);
                let v = $convert(v);
                for _ in 0..channels {
                    data[fi] = v;
                    fi += 1;
                }
            }
        }
    }};
}

impl AudioEngine {
    /// Öffnet das Standard-Ausgabegerät.
    pub fn new() -> Result<Self, String> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or("Kein Audio-Ausgabegerät gefunden")?;
        let supported = device
            .default_output_config()
            .map_err(|e| format!("Audio-Konfiguration fehlgeschlagen: {e}"))?;
        let sample_rate = supported.sample_rate().0 as f32;
        let channels = supported.channels() as usize;
        let sample_format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();

        let shared = Arc::new(Shared::new());

        let stream = match sample_format {
            cpal::SampleFormat::F32 => {
                let cb = make_cb!(f32, |v: f32| v)(shared.clone(), sample_rate, channels);
                device
                    .build_output_stream(&config, cb, err_cb, None)
                    .map_err(|e| format!("Stream konnte nicht geöffnet werden: {e}"))?
            }
            cpal::SampleFormat::I16 => {
                let cb = make_cb!(i16, |v: f32| (v * 32767.0) as i16)(shared.clone(), sample_rate, channels);
                device
                    .build_output_stream(&config, cb, err_cb, None)
                    .map_err(|e| format!("Stream konnte nicht geöffnet werden: {e}"))?
            }
            cpal::SampleFormat::U16 => {
                let cb = make_cb!(u16, |v: f32| (v * 32767.0 + 32768.0) as u16)(shared.clone(), sample_rate, channels);
                device
                    .build_output_stream(&config, cb, err_cb, None)
                    .map_err(|e| format!("Stream konnte nicht geöffnet werden: {e}"))?
            }
            other => return Err(format!("Nicht unterstütztes Audio-Format: {other:?}")),
        };
        stream
            .play()
            .map_err(|e| format!("Wiedergabe konnte nicht gestartet werden: {e}"))?;

        Ok(Self {
            _stream: stream,
            sample_rate,
            shared,
        })
    }

    /// Spielt einen Text als Morse-Audio (ersetzt eine laufende Wiedergabe).
    pub fn play_morse(&self, text: &str, pitch: f32, wpm: f32, eff_wpm: f32) {
        let samples = morse::synth_morse(text, pitch, wpm, eff_wpm, self.sample_rate);
        if let Ok(mut q) = self.shared.queue.lock() {
            q.clear();
            q.extend(samples);
        }
    }

    /// Stoppt die aktuelle Wiedergabe.
    pub fn stop(&self) {
        self.shared.queue.lock().unwrap().clear();
    }

    /// Läuft gerade eine Wiedergabe?
    pub fn is_playing(&self) -> bool {
        self.shared.queue.lock().map(|q| !q.is_empty()).unwrap_or(false)
    }

    /// Mithörton der Handtaste ein-/ausschalten.
    pub fn set_key_down(&self, down: bool) {
        self.shared.key_down.store(down, Ordering::Relaxed);
    }

    pub fn set_sidetone_pitch(&self, hz: u32) {
        self.shared.pitch_hz.store(hz, Ordering::Relaxed);
    }
}

fn err_cb(err: cpal::StreamError) {
    eprintln!("Audio-Fehler: {err}");
}
