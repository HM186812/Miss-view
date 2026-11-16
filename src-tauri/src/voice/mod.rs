//! Voice: push-to-talk listening (ASR) and speaking (TTS), on-device with
//! sherpa-onnx. Models download on first use (see `voice-models.lock.json`).
//!
//! Events to the UI:
//! - `voice-state`: "idle" | "listening" | "transcribing"
//! - `voice-transcript`: what the user said (the UI sends it as a chat message)
//! - `voice-speaking`: bool, `voice-level`: 0..1 every 50 ms (mouth)
//! - `voice-error`: { kind, detail }, `voice-unsupported`: sentence text
//! - `voice-download`: { id, done, total }

pub mod call;
pub mod engines;
pub mod mic;
pub mod models;
pub mod sentences;
pub mod speaker;

use engines::{Asr, ElevenLabs, SherpaTts, Tts};
use serde::{Deserialize, Serialize};
use speaker::{Speaker, SpeakerEvent};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// Keychain entry name for the ElevenLabs key (same store as LLM keys).
const ELEVEN_KEY: &str = "elevenlabs";
/// Shorter than this is a mis-press, not speech.
const MIN_SPEECH_SECONDS: f32 = 0.3;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct VoiceSettings {
    /// Read replies aloud.
    pub speak: bool,
    /// Catalog id of the speech recognizer.
    pub asr_model: String,
    /// Catalog id of the voice, "elevenlabs", or "" for none.
    pub tts_voice: String,
    /// Speaker number inside multi-voice models.
    pub speaker: i32,
    pub speed: f32,
    /// Language hint for recognizers that take one ("" = auto).
    pub language: String,
    /// Hold to talk, e.g. "Ctrl+Alt+Space".
    pub shortcut: String,
    pub eleven_voice_id: String,
    /// Microphone name ("" = Windows default).
    pub mic: String,
    /// Her speaking volume, 0..1.
    pub volume: f32,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            speak: true,
            asr_model: "omnilingual-300m".into(),
            tts_voice: "kitten-en".into(),
            speaker: 0,
            speed: 1.0,
            language: String::new(),
            shortcut: "Ctrl+Alt+Space".into(),
            eleven_voice_id: String::new(),
            mic: String::new(),
            volume: 1.0,
        }
    }
}

pub struct VoiceState {
    root: PathBuf,
    settings: Mutex<VoiceSettings>,
    mic: mic::Mic,
    speaker: Speaker,
    asr: Mutex<Option<Arc<Asr>>>,
    listening: AtomicBool,
    downloading: Mutex<HashSet<String>>,
    http: reqwest::Client,
    /// Quiet mode: replies aren't read aloud.
    quiet: AtomicBool,
}

#[derive(Serialize, Clone)]
struct VoiceError {
    kind: &'static str,
    detail: String,
}

fn emit_error(app: &AppHandle, kind: &'static str, detail: impl Into<String>) {
    let _ = app.emit("voice-error", VoiceError { kind, detail: detail.into() });
}

impl VoiceState {
    pub fn new(app: &AppHandle, data_dir: &std::path::Path) -> Self {
        let settings: VoiceSettings = crate::settings::load_or_migrate(app, "voice", "voice.json");
        let ev_app = app.clone();
        let speaker = Speaker::new(Arc::new(move |ev| {
            let _ = match ev {
                SpeakerEvent::Speaking(b) => ev_app.emit("voice-speaking", b),
                SpeakerEvent::Level(l) => ev_app.emit("voice-level", l),
                SpeakerEvent::Unsupported(t) => ev_app.emit("voice-unsupported", t),
                SpeakerEvent::Error(e) => {
                    emit_error(&ev_app, "tts", e);
                    Ok(())
                }
            };
        }));
        speaker.set_volume(settings.volume);
        Self {
            root: data_dir.join("models"),
            settings: Mutex::new(settings),
            mic: mic::Mic::new(),
            speaker,
            asr: Mutex::new(None),
            listening: AtomicBool::new(false),
            downloading: Mutex::new(HashSet::new()),
            http: reqwest::Client::new(),
            quiet: AtomicBool::new(crate::settings::general(app).quiet),
        }
    }

    pub fn set_quiet(&self, quiet: bool) {
        self.quiet.store(quiet, Ordering::SeqCst);
        if quiet {
            self.speaker.stop();
        }
    }

    pub fn settings(&self) -> VoiceSettings {
        self.settings.lock().unwrap().clone()
    }

    /// The recognizer for the current settings, loading it if needed (slow: seconds).
    fn asr(&self) -> anyhow::Result<Arc<Asr>> {
        let s = self.settings();
        let mut slot = self.asr.lock().unwrap();
        if let Some(a) = slot.as_ref().filter(|a| a.id == s.asr_model) {
            return Ok(a.clone());
        }
        let entry = models::find(&s.asr_model)
            .ok_or_else(|| anyhow::anyhow!("unknown speech model {}", s.asr_model))?;
        if !models::is_installed(&self.root, entry) {
            anyhow::bail!("asr_missing");
        }
        let asr = Arc::new(Asr::load(entry, &models::model_dir(&self.root, entry), &s.language)?);
        *slot = Some(asr.clone());
        Ok(asr)
    }

    /// Load (or unload) the voice for the current settings.
    fn load_voice(&self) -> anyhow::Result<()> {
        let s = self.settings();
        let tts: Option<Arc<dyn Tts>> = match s.tts_voice.as_str() {
            "" => None,
            "elevenlabs" => {
                let key = crate::brain::secrets::get(ELEVEN_KEY)
                    .ok_or_else(|| anyhow::anyhow!("no ElevenLabs key"))?;
                if s.eleven_voice_id.trim().is_empty() {
                    anyhow::bail!("no ElevenLabs voice id");
                }
                Some(Arc::new(ElevenLabs {
                    http: self.http.clone(),
                    key,
                    voice_id: s.eleven_voice_id.trim().to_string(),
                }))
            }
            id => {
                let entry = models::find(id).ok_or_else(|| anyhow::anyhow!("unknown voice {id}"))?;
                if !models::is_installed(&self.root, entry) {
                    self.speaker.set_voice(None);
                    return Ok(());
                }
                let dir = models::model_dir(&self.root, entry);
                Some(Arc::new(SherpaTts::load(entry, &dir, s.speaker, s.speed)?))
            }
        };
        self.speaker.set_voice(tts);
        Ok(())
    }
}

/// Create the voice state, load models in the background, register the hotkey.
pub fn setup(app: &AppHandle) -> anyhow::Result<()> {
    let dir = app.path().app_data_dir()?;
    app.manage(VoiceState::new(app, &dir));
    reload_voice(app);
    let shortcut = app.state::<VoiceState>().settings().shortcut;
    if let Err(e) = register_shortcut(app, None, &shortcut) {
        eprintln!("push-to-talk shortcut {shortcut}: {e}");
    }
    Ok(())
}

fn reload_voice(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = app.state::<VoiceState>().load_voice() {
            emit_error(&app, "tts", e.to_string());
        }
    });
}

fn register_shortcut(app: &AppHandle, old: Option<&str>, new: &str) -> Result<(), String> {
    let gs = app.global_shortcut();
    if let Some(old) = old.filter(|o| !o.is_empty()) {
        let _ = gs.unregister(old);
    }
    if new.trim().is_empty() {
        return Ok(());
    }
    gs.register(new.trim()).map_err(|e| e.to_string())
}

/// Silence any speech now (used by the stop key).
pub fn stop_speaking(v: &VoiceState) {
    v.speaker.stop();
}

/// Global-shortcut plugin handler: hold = listen, release = transcribe.
pub fn on_shortcut(app: &AppHandle, state: ShortcutState) {
    match state {
        ShortcutState::Pressed => ptt_down(app),
        ShortcutState::Released => ptt_up(app),
    }
}

fn ptt_down(app: &AppHandle) {
    // In a call the mic is already open and listening.
    if call::CALL_GEN.load(Ordering::SeqCst) % 2 == 1 {
        return;
    }
    let v = app.state::<VoiceState>();
    if v.listening.swap(true, Ordering::SeqCst) {
        return; // key repeat
    }
    v.speaker.stop(); // barge-in
    let s = v.settings();
    let installed = models::find(&s.asr_model).is_some_and(|e| models::is_installed(&v.root, e));
    if !installed {
        v.listening.store(false, Ordering::SeqCst);
        emit_error(app, "asr_missing", s.asr_model);
        return;
    }
    if let Err(e) = v.mic.start(&s.mic) {
        v.listening.store(false, Ordering::SeqCst);
        emit_error(app, "mic", e.to_string());
        return;
    }
    let _ = app.emit("voice-state", "listening");
    // Warm the recognizer up while the user talks.
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _ = app2.state::<VoiceState>().asr();
    });
}

fn ptt_up(app: &AppHandle) {
    let v = app.state::<VoiceState>();
    if !v.listening.swap(false, Ordering::SeqCst) {
        return;
    }
    let samples = v.mic.stop();
    if (samples.len() as f32) < mic::RATE as f32 * MIN_SPEECH_SECONDS {
        let _ = app.emit("voice-state", "idle");
        return;
    }
    let _ = app.emit("voice-state", "transcribing");
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let v = app.state::<VoiceState>();
        let result = v.asr().map(|asr| asr.transcribe(&samples));
        let _ = app.emit("voice-state", "idle");
        match result {
            Ok(text) if !text.is_empty() => {
                let _ = app.emit("voice-transcript", text);
            }
            Ok(_) => emit_error(&app, "heard_nothing", ""),
            Err(e) if e.to_string() == "asr_missing" => emit_error(&app, "asr_missing", ""),
            Err(e) => emit_error(&app, "asr", e.to_string()),
        }
    });
}

// ------------------------------------------------------------------ chat hook

/// Speaks a streaming chat reply sentence by sentence.
pub struct ReplySpeech {
    app: AppHandle,
    sentencer: Mutex<sentences::Sentencer>,
    active: bool,
    queued: AtomicBool,
}

impl ReplySpeech {
    pub fn begin(app: &AppHandle) -> Self {
        let active = app.try_state::<VoiceState>().is_some_and(|v| {
            v.speaker.stop(); // a new message interrupts the old answer
            // In a call she always answers out loud.
            let in_call = call::CALL_GEN.load(Ordering::SeqCst) % 2 == 1;
            (v.settings().speak || in_call) && v.speaker.has_voice() && !v.quiet.load(Ordering::SeqCst)
        });
        Self { app: app.clone(), sentencer: Mutex::default(), active, queued: AtomicBool::new(false) }
    }

    pub fn push(&self, visible: &str) {
        if !self.active {
            return;
        }
        let done = self.sentencer.lock().unwrap().push(visible);
        let v = self.app.state::<VoiceState>();
        for s in done {
            self.queued.store(true, Ordering::SeqCst);
            v.speaker.say(s);
        }
    }

    pub fn finish(&self) {
        if !self.active {
            return;
        }
        if let Some(s) = self.sentencer.lock().unwrap().finish() {
            self.queued.store(true, Ordering::SeqCst);
            self.app.state::<VoiceState>().speaker.say(s);
        }
    }

    /// Whether any of the reply was sent to the voice.
    pub fn spoke(&self) -> bool {
        self.queued.load(Ordering::SeqCst)
    }

    /// Stop talking (e.g. the request failed halfway).
    pub fn cancel(&self) {
        if self.active {
            self.app.state::<VoiceState>().speaker.stop();
        }
    }
}

// ------------------------------------------------------------------ commands

#[derive(Serialize)]
pub struct ModelView {
    id: String,
    label: String,
    langs: Vec<String>,
    size: u64,
    license: String,
    installed: bool,
}

#[derive(Serialize)]
pub struct VoiceView {
    settings: VoiceSettings,
    asr: Vec<ModelView>,
    tts: Vec<ModelView>,
    has_eleven_key: bool,
    downloading: Vec<String>,
    speaking: bool,
}

fn view(v: &VoiceState, entries: impl Iterator<Item = &'static models::ModelEntry>) -> Vec<ModelView> {
    entries
        .map(|e| ModelView {
            id: e.id.clone(),
            label: e.label.clone(),
            langs: e.langs.clone(),
            size: e.total_size(),
            license: e.license.clone(),
            installed: models::is_installed(&v.root, e),
        })
        .collect()
}

#[tauri::command]
pub fn voice_get(state: State<'_, VoiceState>) -> VoiceView {
    VoiceView {
        settings: state.settings(),
        asr: view(&state, engines::asr_entries()),
        tts: view(&state, engines::tts_entries()),
        has_eleven_key: crate::brain::secrets::get(ELEVEN_KEY).is_some(),
        downloading: state.downloading.lock().unwrap().iter().cloned().collect(),
        speaking: state.speaker.is_speaking(),
    }
}

#[tauri::command]
pub fn voice_save(
    app: AppHandle,
    state: State<'_, VoiceState>,
    settings: VoiceSettings,
    eleven_key: Option<String>,
) -> Result<(), String> {
    if let Some(key) = eleven_key.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
        crate::brain::secrets::set(ELEVEN_KEY, key)?;
    }
    let old = state.settings();
    if old.shortcut != settings.shortcut {
        if let Err(e) = register_shortcut(&app, Some(&old.shortcut), &settings.shortcut) {
            let _ = register_shortcut(&app, None, &old.shortcut);
            return Err(format!("shortcut: {e}"));
        }
    }
    crate::settings::save(&app, "voice", &settings)?;
    state.speaker.set_volume(settings.volume);
    let asr_changed = old.asr_model != settings.asr_model || old.language != settings.language;
    *state.settings.lock().unwrap() = settings;
    if asr_changed {
        *state.asr.lock().unwrap() = None;
    }
    reload_voice(&app);
    Ok(())
}

#[tauri::command]
pub fn voice_forget_eleven_key() -> Result<(), String> {
    crate::brain::secrets::delete(ELEVEN_KEY)
}

#[derive(Serialize, Clone)]
struct Progress<'a> {
    id: &'a str,
    done: u64,
    total: u64,
}

/// Download, verify and unpack a model, reporting `voice-download` progress.
#[tauri::command]
pub async fn voice_download(app: AppHandle, id: String) -> Result<(), String> {
    let entry = models::find(&id).ok_or_else(|| format!("unknown model {id}"))?;
    let (root, http) = {
        let v = app.state::<VoiceState>();
        if !v.downloading.lock().unwrap().insert(id.clone()) {
            return Err("already downloading".into());
        }
        (v.root.clone(), v.http.clone())
    };
    let last = std::sync::atomic::AtomicU64::new(0);
    let progress_app = app.clone();
    let result = models::ensure(&http, &root, entry, |done, total| {
        // Every ~1 MB is plenty for a progress bar.
        if done - last.load(Ordering::Relaxed) >= 1 << 20 || done == total {
            last.store(done, Ordering::Relaxed);
            let _ = progress_app.emit("voice-download", Progress { id: &entry.id, done, total });
        }
    })
    .await;
    app.state::<VoiceState>().downloading.lock().unwrap().remove(&id);
    result.map_err(|e| e.to_string())?;
    if entry.kind == "tts" {
        reload_voice(&app);
    }
    Ok(())
}

#[tauri::command]
pub fn voice_mics() -> Vec<String> {
    mic::input_devices()
}

#[derive(Serialize)]
pub struct MicCheck {
    /// Loudest moment, 0..1.
    peak: f32,
    /// Something was clearly heard.
    heard: bool,
    /// What was said, if a speech model is installed.
    text: Option<String>,
}

/// Record a few seconds from `mic` (settings/onboarding "test mic").
#[tauri::command]
pub async fn voice_mic_check(app: AppHandle, mic: String, seconds: Option<f32>) -> Result<MicCheck, String> {
    let secs = seconds.unwrap_or(3.0).clamp(1.0, 8.0);
    {
        let v = app.state::<VoiceState>();
        if v.listening.load(Ordering::SeqCst) {
            return Err("busy listening".into());
        }
        v.speaker.stop();
        v.mic.start(&mic).map_err(|e| e.to_string())?;
    }
    tokio::time::sleep(std::time::Duration::from_secs_f32(secs)).await;
    let samples = app.state::<VoiceState>().mic.stop();
    let peak = samples.iter().fold(0f32, |m, s| m.max(s.abs())).min(1.0);
    let heard = peak > 0.05;
    let app2 = app.clone();
    let text = tauri::async_runtime::spawn_blocking(move || {
        let v = app2.state::<VoiceState>();
        if !heard {
            return None;
        }
        v.asr().ok().map(|a| a.transcribe(&samples)).filter(|t| !t.is_empty())
    })
    .await
    .ok()
    .flatten();
    Ok(MicCheck { peak, heard, text })
}

/// Start a hands-free call.
#[tauri::command]
pub async fn call_start(app: AppHandle) -> Result<(), String> {
    call::start(app).await
}

#[tauri::command]
pub fn call_stop(app: AppHandle) {
    call::stop(&app);
}

/// Hold-to-talk from the on-screen mic button.
#[tauri::command]
pub fn voice_ptt_start(app: AppHandle) {
    ptt_down(&app);
}

#[tauri::command]
pub fn voice_ptt_stop(app: AppHandle) {
    ptt_up(&app);
}

#[tauri::command]
pub fn voice_stop(state: State<'_, VoiceState>) {
    state.speaker.stop();
}

/// Say a sample line with the current voice (settings "test" button).
#[tauri::command]
pub fn voice_test(state: State<'_, VoiceState>, text: String) -> Result<(), String> {
    if !state.speaker.has_voice() {
        return Err("no voice loaded".into());
    }
    state.speaker.stop();
    let mut s = sentences::Sentencer::default();
    for line in s.push(&text).into_iter().chain(s.finish()) {
        state.speaker.say(line);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn sherpa_links() {
        // An empty config fails to load, but proves the native libs link.
        let tts = sherpa_onnx::OfflineTts::create(&Default::default());
        assert!(tts.is_none());
    }

    /// Downloads the default models into the app data folder (the same place
    /// the app uses), then: TTS a sentence → resample → ASR it back.
    /// `cargo test --lib real_voice -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_voice() {
        use super::engines::{Asr, SherpaTts, Tts};
        use super::models;
        let root = std::path::PathBuf::from(std::env::var("APPDATA").unwrap()).join("com.missviwe.app").join("models");
        let http = reqwest::Client::new();
        let s = super::VoiceSettings::default();
        let mut dirs = Vec::new();
        for id in [&s.tts_voice, &s.asr_model] {
            let e = models::find(id).unwrap();
            let t = std::time::Instant::now();
            let dir = tauri::async_runtime::block_on(models::ensure(&http, &root, e, |d, t| {
                if d % (32 << 20) < 65536 { println!("  {id}: {} / {} MB", d >> 20, t >> 20); }
            }))
            .unwrap();
            println!("{id} ready in {:?} at {}", t.elapsed(), dir.display());
            dirs.push((e, dir));
        }
        let (tts_e, tts_dir) = &dirs[0];
        let t = std::time::Instant::now();
        let tts = SherpaTts::load(tts_e, tts_dir, s.speaker, 1.0).unwrap();
        println!("tts loaded in {:?}", t.elapsed());
        let text = "Hello, my name is Miss Viwe. Nice to meet you.";
        // (Kitten: fast enough to keep up with the reply on a laptop CPU.)
        let t = std::time::Instant::now();
        let audio = tts.synth(text).unwrap();
        let secs = audio.samples.len() as f32 / audio.rate as f32;
        println!("synth {secs:.2}s of audio @{} Hz in {:?}", audio.rate, t.elapsed());
        assert!(secs > 1.0);
        assert!(!tts.can_say("ສະບາຍດີ"));

        let (asr_e, asr_dir) = &dirs[1];
        let t = std::time::Instant::now();
        let asr = Asr::load(asr_e, asr_dir, "").unwrap();
        println!("asr loaded in {:?}", t.elapsed());
        let pcm = super::mic::resample(&audio.samples, audio.rate, super::mic::RATE);
        let t = std::time::Instant::now();
        let heard = asr.transcribe(&pcm);
        println!("asr in {:?}: {heard:?}", t.elapsed());
        let h = heard.to_lowercase();
        assert!(h.contains("hello") || h.contains("name") || h.contains("meet"), "{heard}");
    }

    #[test]
    fn default_models_exist_in_catalog() {
        let s = super::VoiceSettings::default();
        assert!(super::models::find(&s.asr_model).is_some());
        assert!(super::models::find(&s.tts_voice).is_some());
    }
}
