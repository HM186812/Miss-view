//! Speaking: a queue of sentences → TTS → speakers (rodio), with a loudness
//! meter for lip-sync and instant stop for barge-in.

use super::engines::{Audio, Tts};
use rodio::Source;
use std::num::NonZero;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// How often the mouth is updated.
pub const LEVEL_TICK: Duration = Duration::from_millis(50);

pub enum SpeakerEvent {
    /// Started (true) or finished (false) speaking.
    Speaking(bool),
    /// Loudness 0..1 of what's playing right now, every LEVEL_TICK.
    Level(f32),
    /// A sentence was skipped because the voice can't read its language.
    Unsupported(String),
    Error(String),
}

type OnEvent = Arc<dyn Fn(SpeakerEvent) + Send + Sync>;

struct Job {
    gen: u64,
    text: String,
}

pub struct Speaker {
    tx: Mutex<Sender<Job>>,
    shared: Arc<Shared>,
}

struct Shared {
    /// Bumped on stop(); queued or in-flight work from older generations is dropped.
    gen: AtomicU64,
    pending: AtomicUsize,
    level: Arc<AtomicU32>,
    /// Playback volume 0..1 (f32 bits).
    volume: AtomicU32,
    tts: Mutex<Option<Arc<dyn Tts>>>,
    player: OnceLock<Option<Arc<rodio::Player>>>,
    on_event: OnEvent,
}

impl Speaker {
    pub fn new(on_event: OnEvent) -> Self {
        let shared = Arc::new(Shared {
            gen: AtomicU64::new(0),
            pending: AtomicUsize::new(0),
            level: Arc::new(AtomicU32::new(0)),
            volume: AtomicU32::new(1.0f32.to_bits()),
            tts: Mutex::new(None),
            player: OnceLock::new(),
            on_event,
        });
        let (tx, rx) = channel::<Job>();

        // Synthesis thread: one sentence at a time, while earlier ones play.
        let s = shared.clone();
        std::thread::Builder::new()
            .name("tts".into())
            .spawn(move || {
                for job in rx {
                    s.synth_and_queue(&job);
                    s.pending.fetch_sub(1, Ordering::SeqCst);
                }
            })
            .expect("spawn tts thread");

        // Meter thread: reports loudness and speaking start/stop.
        let s = shared.clone();
        std::thread::Builder::new()
            .name("tts-meter".into())
            .spawn(move || {
                let mut speaking = false;
                loop {
                    std::thread::sleep(LEVEL_TICK);
                    let playing = s.player().is_some_and(|p| !p.empty());
                    let now = playing || s.pending.load(Ordering::SeqCst) > 0;
                    if now != speaking {
                        speaking = now;
                        (s.on_event)(SpeakerEvent::Speaking(now));
                        if !now {
                            (s.on_event)(SpeakerEvent::Level(0.0));
                        }
                    }
                    if playing {
                        let lvl = f32::from_bits(s.level.load(Ordering::Relaxed));
                        (s.on_event)(SpeakerEvent::Level(lvl));
                    }
                }
            })
            .expect("spawn meter thread");

        Self { tx: Mutex::new(tx), shared }
    }

    pub fn set_volume(&self, volume: f32) {
        let v = volume.clamp(0.0, 1.0);
        self.shared.volume.store(v.to_bits(), Ordering::Relaxed);
        if let Some(p) = self.shared.player() {
            p.set_volume(v);
        }
    }

    pub fn set_voice(&self, tts: Option<Arc<dyn Tts>>) {
        *self.shared.tts.lock().unwrap() = tts;
    }

    pub fn has_voice(&self) -> bool {
        self.shared.tts.lock().unwrap().is_some()
    }

    /// Queue one sentence.
    pub fn say(&self, text: String) {
        let gen = self.shared.gen.load(Ordering::SeqCst);
        self.shared.pending.fetch_add(1, Ordering::SeqCst);
        if self.tx.lock().unwrap().send(Job { gen, text }).is_err() {
            self.shared.pending.fetch_sub(1, Ordering::SeqCst);
        }
    }

    /// Barge-in: silence now and drop everything queued.
    pub fn stop(&self) {
        self.shared.gen.fetch_add(1, Ordering::SeqCst);
        if let Some(p) = self.shared.player() {
            p.stop();
        }
        self.shared.level.store(0, Ordering::Relaxed);
    }

    pub fn is_speaking(&self) -> bool {
        self.shared.pending.load(Ordering::SeqCst) > 0
            || self.shared.player().is_some_and(|p| !p.empty())
    }
}

impl Shared {
    fn current(&self, gen: u64) -> bool {
        self.gen.load(Ordering::SeqCst) == gen
    }

    /// The audio output, opened on first use. It lives on its own thread
    /// because the OS stream handle can't move between threads everywhere.
    fn player(&self) -> Option<&Arc<rodio::Player>> {
        self.player
            .get_or_init(|| {
                let (tx, rx) = channel();
                std::thread::Builder::new()
                    .name("audio-out".into())
                    .spawn(move || match rodio::DeviceSinkBuilder::open_default_sink() {
                        Ok(mut sink) => {
                            sink.log_on_drop(false);
                            let _ = tx.send(Some(Arc::new(rodio::Player::connect_new(sink.mixer()))));
                            // Keep the device open for the life of the app.
                            loop {
                                std::thread::park();
                            }
                        }
                        Err(e) => {
                            eprintln!("no audio output: {e}");
                            let _ = tx.send(None);
                        }
                    })
                    .ok()?;
                rx.recv().ok().flatten()
            })
            .as_ref()
    }

    fn synth_and_queue(&self, job: &Job) {
        if !self.current(job.gen) {
            return;
        }
        let Some(tts) = self.tts.lock().unwrap().clone() else { return };
        if !tts.can_say(&job.text) {
            (self.on_event)(SpeakerEvent::Unsupported(job.text.clone()));
            return;
        }
        let audio = match tts.synth(&job.text) {
            Ok(a) => a,
            Err(e) => {
                (self.on_event)(SpeakerEvent::Error(e.to_string()));
                return;
            }
        };
        // Barge-in may have happened while synthesizing.
        if !self.current(job.gen) || audio.samples.is_empty() {
            return;
        }
        let Some(player) = self.player() else {
            (self.on_event)(SpeakerEvent::Error("no audio output device".into()));
            return;
        };
        player.set_volume(f32::from_bits(self.volume.load(Ordering::Relaxed)));
        player.append(Metered::new(audio, self.level.clone()));
        player.play();
    }
}

/// A mono buffer that publishes its loudness as it is played.
struct Metered {
    samples: std::vec::IntoIter<f32>,
    rate: NonZero<u32>,
    remaining: usize,
    window: usize,
    acc: f32,
    count: usize,
    level: Arc<AtomicU32>,
}

impl Metered {
    fn new(audio: Audio, level: Arc<AtomicU32>) -> Self {
        let rate = NonZero::new(audio.rate.max(1)).unwrap();
        let remaining = audio.samples.len();
        Self {
            samples: audio.samples.into_iter(),
            rate,
            remaining,
            window: (audio.rate as usize * LEVEL_TICK.as_millis() as usize / 1000).max(1),
            acc: 0.0,
            count: 0,
            level,
        }
    }
}

/// Speech RMS sits around 0.03–0.2; spread that over 0..1.
pub fn rms_to_level(rms: f32) -> f32 {
    (rms * 6.0).clamp(0.0, 1.0)
}

impl Iterator for Metered {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let s = self.samples.next()?;
        self.remaining -= 1;
        self.acc += s * s;
        self.count += 1;
        if self.count >= self.window {
            let lvl = rms_to_level((self.acc / self.count as f32).sqrt());
            self.level.store(lvl.to_bits(), Ordering::Relaxed);
            self.acc = 0.0;
            self.count = 0;
        }
        Some(s)
    }
}

impl Source for Metered {
    fn current_span_len(&self) -> Option<usize> {
        Some(self.remaining)
    }
    fn channels(&self) -> NonZero<u16> {
        NonZero::new(1).unwrap()
    }
    fn sample_rate(&self) -> NonZero<u32> {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meter_reports_loudness_per_window() {
        let level = Arc::new(AtomicU32::new(0));
        let loud: Vec<f32> = (0..1600).map(|i| if i % 2 == 0 { 0.1 } else { -0.1 }).collect();
        let mut m = Metered::new(Audio { samples: loud, rate: 16_000 }, level.clone());
        for _ in 0..800 {
            m.next();
        }
        let got = f32::from_bits(level.load(Ordering::Relaxed));
        assert!((got - 0.6).abs() < 1e-3, "{got}");
        assert_eq!(m.current_span_len(), Some(800));
    }
}
