//! Hands and eyes: tools the model can call, each checked against the user's
//! permissions before it runs, and logged.
//!
//! Events to the UI:
//! - `tool-ask`: AskDto — show Allow / Deny (answer with `tool_answer`)
//! - `tool-ask-done`: id — that question is settled (answered, timed out, stopped)
//! - `tool-step`: StepDto — a step started / finished (for the progress list)
//! - `tool-looking`: bool — she is looking at the screen
//! - `tool-stopped` — the stop key was pressed

pub mod catalog;
pub mod exec;
mod focus;
mod notes;
mod screen_text;

use crate::brain::{ToolCall, ToolResult, ToolSpec};
use catalog::Level;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};
use tokio::sync::oneshot;

/// Most tool rounds per message.
pub const MAX_ROUNDS: usize = 10;
/// Unanswered questions count as Deny after this.
const ASK_TIMEOUT: Duration = Duration::from_secs(120);
/// Always-on stop key.
pub const STOP_SHORTCUT: &str = "Ctrl+Alt+P";
/// Also stops, but only grabbed while a task is running.
const STOP_WHILE_RUNNING: &str = "Escape";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Run without asking.
    Auto,
    /// Show Allow / Deny every time.
    Ask,
    /// Never offered to the model.
    Off,
}

pub fn default_mode(level: Level) -> Mode {
    match level {
        Level::Safe => Mode::Auto,
        Level::Ask => Mode::Ask,
        Level::Danger => Mode::Off,
    }
}

/// Ask- and danger-level tools can never run without asking.
pub fn clamp(level: Level, mode: Mode) -> Mode {
    match (level, mode) {
        (Level::Ask | Level::Danger, Mode::Auto) => Mode::Ask,
        (_, m) => m,
    }
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct ToolSettings {
    /// Overrides of the default mode, by tool name.
    pub modes: BTreeMap<String, Mode>,
}

impl ToolSettings {
    pub fn mode(&self, tool: &catalog::Tool) -> Mode {
        clamp(tool.level, self.modes.get(tool.name).copied().unwrap_or_else(|| default_mode(tool.level)))
    }
}

pub struct ToolState {
    log_path: PathBuf,
    settings: Mutex<ToolSettings>,
    pending: Mutex<HashMap<u64, oneshot::Sender<bool>>>,
    /// The window the user was working in before Miss Viwe took focus.
    work_window: Mutex<Option<isize>>,
    next_id: AtomicU64,
    cancel: AtomicBool,
    running: AtomicBool,
    last_shot: Mutex<Option<exec::Shot>>,
}

impl ToolState {
    pub fn new(log_path: PathBuf, settings: ToolSettings) -> Self {
        Self {
            log_path,
            settings: Mutex::new(settings),
            pending: Mutex::new(HashMap::new()),
            work_window: Mutex::new(None),
            next_id: AtomicU64::new(1),
            cancel: AtomicBool::new(false),
            running: AtomicBool::new(false),
            last_shot: Mutex::new(None),
        }
    }

    /// Tool definitions to send this turn: everything not switched off.
    pub fn offered(&self) -> Vec<ToolSpec> {
        let s = self.settings.lock().unwrap();
        catalog::TOOLS.iter().filter(|t| s.mode(t) != Mode::Off).map(catalog::Tool::spec).collect()
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    fn deny_all_pending(&self) {
        for (_, tx) in self.pending.lock().unwrap().drain() {
            let _ = tx.send(false);
        }
    }

    fn log(&self, entry: Value) {
        let line = entry.to_string();
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&self.log_path) {
            let _ = writeln!(f, "{line}");
        }
    }
}

pub fn setup(app: &AppHandle) -> anyhow::Result<()> {
    let dir = app.path().app_data_dir()?;
    std::fs::create_dir_all(&dir)?;
    let settings: ToolSettings = crate::settings::load_or_migrate(app, "tools", "tools.json");
    app.manage(ToolState::new(dir.join("tool-log.jsonl"), settings));
    if let Err(e) = app.global_shortcut().register(STOP_SHORTCUT) {
        eprintln!("stop shortcut {STOP_SHORTCUT}: {e}");
    }
    Ok(())
}

/// Is this one of the stop keys?
pub fn is_stop_shortcut(shortcut: &Shortcut) -> bool {
    [STOP_SHORTCUT, STOP_WHILE_RUNNING]
        .iter()
        .filter_map(|s| s.parse::<Shortcut>().ok())
        .any(|s| s.id() == shortcut.id())
}

/// Stop everything now: the running task, open questions, and speech.
pub fn stop(app: &AppHandle) {
    let t = app.state::<ToolState>();
    t.cancel.store(true, Ordering::SeqCst);
    t.deny_all_pending();
    if let Some(v) = app.try_state::<crate::voice::VoiceState>() {
        crate::voice::stop_speaking(&v);
        // Hang up a call too.
        if crate::voice::call::CALL_GEN.load(std::sync::atomic::Ordering::SeqCst) % 2 == 1 {
            crate::voice::call::stop(app);
        }
    }
    let _ = app.emit("tool-stopped", ());
}

/// Marks a message's tool work as running; grabs Esc as a second stop key.
pub struct TaskGuard {
    app: AppHandle,
}

impl TaskGuard {
    pub fn begin(app: &AppHandle) -> Self {
        let t = app.state::<ToolState>();
        t.cancel.store(false, Ordering::SeqCst);
        t.running.store(true, Ordering::SeqCst);
        Self { app: app.clone() }
    }

    fn grab_escape(&self) {
        let gs = self.app.global_shortcut();
        if !gs.is_registered(STOP_WHILE_RUNNING) {
            let _ = gs.register(STOP_WHILE_RUNNING);
        }
    }
}

impl Drop for TaskGuard {
    fn drop(&mut self) {
        let t = self.app.state::<ToolState>();
        t.running.store(false, Ordering::SeqCst);
        t.deny_all_pending();
        let _ = self.app.global_shortcut().unregister(STOP_WHILE_RUNNING);
        let _ = self.app.emit("tool-looking", false);
    }
}

#[derive(Serialize, Clone)]
struct AskDto {
    id: u64,
    tool: String,
    label: String,
    level: Level,
    /// What exactly will happen, in words.
    summary: String,
    args: Value,
}

#[derive(Serialize, Clone)]
struct StepDto {
    step: usize,
    call_id: String,
    tool: String,
    summary: String,
    /// "asking" | "running" | "done" | "denied" | "error"
    status: &'static str,
    detail: String,
}

/// One line describing a call, for the step list and the Allow/Deny card.
pub fn describe(name: &str, input: &Value) -> String {
    let s = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let label = catalog::find(name).map_or(name, |t| t.label);
    let detail = match name {
        "open_website" => s("url"),
        "open_app" => s("name"),
        "media_control" | "volume" | "power" => {
            let steps = input.get("steps").and_then(Value::as_f64).map(|n| format!(" ×{n}")).unwrap_or_default();
            format!("{}{steps}", s("action"))
        }
        "click" => format!(
            "({}, {}){}",
            input.get("x").and_then(Value::as_f64).unwrap_or(0.0).round(),
            input.get("y").and_then(Value::as_f64).unwrap_or(0.0).round(),
            if input.get("double").and_then(Value::as_bool) == Some(true) { " ×2" } else { "" }
        ),
        "type_text" => format!("“{}”", exec::truncate(&s("text"), 60)),
        "press_keys" => s("keys"),
        "run_terminal" => exec::truncate(&s("command"), 120),
        "delete_file" => s("path"),
        "read_window" => s("window"),
        "save_note" => s("title"),
        "read_note" => s("name"),
        _ => String::new(),
    };
    if detail.is_empty() { label.to_string() } else { format!("{label}: {detail}") }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Check permission, run one call, log it, report progress.
pub async fn run_call(app: &AppHandle, guard: &TaskGuard, call: &ToolCall, step: usize, local_time: &str) -> ToolResult {
    let t = app.state::<ToolState>();
    let fail = |text: String| ToolResult { call_id: call.id.clone(), text, image: None, is_error: true };
    let emit_step = |summary: &str, status: &'static str, detail: &str| {
        let _ = app.emit(
            "tool-step",
            StepDto { step, call_id: call.id.clone(), tool: call.name.clone(), summary: summary.into(), status, detail: detail.into() },
        );
    };

    let Some(tool) = catalog::find(&call.name) else {
        return fail(format!("There is no tool called {}.", call.name));
    };
    let input = match &call.input {
        Ok(v) => v.clone(),
        Err(raw) => {
            t.log(json!({ "time": unix_now(), "local_time": local_time, "tool": call.name, "decision": "invalid", "raw": exec::truncate(raw, 500) }));
            return fail(format!("The arguments were not valid JSON: {}. Call the tool again with valid JSON.", exec::truncate(raw, 200)));
        }
    };
    let summary = describe(tool.name, &input);
    if let Err(e) = catalog::validate(&(tool.schema)(), &input) {
        t.log(json!({ "time": unix_now(), "local_time": local_time, "tool": tool.name, "args": input, "decision": "invalid", "error": e }));
        emit_step(&summary, "error", &e);
        return fail(format!("Invalid arguments: {e}."));
    }
    let mode = t.settings.lock().unwrap().mode(tool);
    if mode == Mode::Off {
        t.log(json!({ "time": unix_now(), "local_time": local_time, "tool": tool.name, "args": input, "decision": "disabled" }));
        return fail("The user has turned this tool off.".into());
    }
    if t.cancelled() {
        return fail("Stopped by the user.".into());
    }
    guard.grab_escape();
    if let Some(w) = focus::foreign_foreground() {
        *t.work_window.lock().unwrap() = Some(w);
    }

    let decision = if mode == Mode::Ask {
        emit_step(&summary, "asking", "");
        if !ask(app, tool, &summary, &input).await {
            let why = if t.cancelled() { "stopped" } else { "denied" };
            t.log(json!({ "time": unix_now(), "local_time": local_time, "tool": tool.name, "level": tool.level, "args": input, "decision": why }));
            emit_step(&summary, "denied", "");
            return fail(if why == "stopped" {
                "Stopped by the user.".into()
            } else {
                "The user denied this action. Don't try it again unless they ask.".into()
            });
        }
        "allowed"
    } else {
        "auto"
    };

    // Typing and keys go to the focused window: give focus back first.
    if matches!(tool.name, "type_text" | "press_keys") && focus::foreign_foreground().is_none() {
        let work = *t.work_window.lock().unwrap();
        if let Some(w) = work {
            focus::restore(w);
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
    emit_step(&summary, "running", "");
    let looking = matches!(tool.name, "screenshot" | "read_window" | "list_windows");
    if looking {
        let _ = app.emit("tool-looking", true);
    }
    let (app2, name, input2, lt) = (app.clone(), tool.name, input.clone(), local_time.to_string());
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let t = app2.state::<ToolState>();
        let ctx = exec::Ctx { app: &app2, local_time: &lt, last_shot: &t.last_shot };
        exec::run(name, &input2, &ctx)
    })
    .await
    .unwrap_or_else(|e| Err(format!("tool crashed: {e}")));
    if looking {
        let _ = app.emit("tool-looking", false);
    }

    match outcome {
        Ok(out) => {
            t.log(json!({
                "time": unix_now(), "local_time": local_time, "tool": tool.name, "level": tool.level,
                "args": input, "decision": decision, "ok": true,
                "result": exec::truncate(&out.text, 300), "image": out.image.is_some(),
            }));
            emit_step(&summary, "done", &exec::truncate(&out.text, 120));
            ToolResult { call_id: call.id.clone(), text: out.text, image: out.image, is_error: false }
        }
        Err(e) => {
            t.log(json!({
                "time": unix_now(), "local_time": local_time, "tool": tool.name, "level": tool.level,
                "args": input, "decision": decision, "ok": false, "error": e,
            }));
            emit_step(&summary, "error", &e);
            fail(e)
        }
    }
}

/// Show Allow / Deny and wait. Deny on timeout or stop.
async fn ask(app: &AppHandle, tool: &catalog::Tool, summary: &str, input: &Value) -> bool {
    let t = app.state::<ToolState>();
    let id = t.next_id.fetch_add(1, Ordering::SeqCst);
    let (tx, rx) = oneshot::channel();
    t.pending.lock().unwrap().insert(id, tx);
    let _ = app.emit(
        "tool-ask",
        AskDto { id, tool: tool.name.into(), label: tool.label.into(), level: tool.level, summary: summary.into(), args: input.clone() },
    );
    let allowed = matches!(tokio::time::timeout(ASK_TIMEOUT, rx).await, Ok(Ok(true)));
    t.pending.lock().unwrap().remove(&id);
    let _ = app.emit("tool-ask-done", id);
    allowed && !t.cancelled()
}

// ------------------------------------------------------------------ commands

#[derive(Serialize)]
pub struct ToolView {
    name: &'static str,
    label: &'static str,
    level: Level,
    mode: Mode,
    /// Modes the user may pick for this tool.
    choices: Vec<Mode>,
}

#[tauri::command]
pub fn tools_get(state: State<'_, ToolState>) -> Vec<ToolView> {
    let s = state.settings.lock().unwrap();
    catalog::TOOLS
        .iter()
        .map(|t| ToolView {
            name: t.name,
            label: t.label,
            level: t.level,
            mode: s.mode(t),
            choices: match t.level {
                Level::Safe => vec![Mode::Auto, Mode::Ask, Mode::Off],
                Level::Ask | Level::Danger => vec![Mode::Ask, Mode::Off],
            },
        })
        .collect()
}

#[tauri::command]
pub fn tools_save(app: AppHandle, state: State<'_, ToolState>, modes: BTreeMap<String, Mode>) -> Result<(), String> {
    let mut clean = BTreeMap::new();
    for (name, mode) in modes {
        let tool = catalog::find(&name).ok_or_else(|| format!("unknown tool {name}"))?;
        let mode = clamp(tool.level, mode);
        if mode != default_mode(tool.level) {
            clean.insert(name, mode);
        }
    }
    let settings = ToolSettings { modes: clean };
    crate::settings::save(&app, "tools", &settings)?;
    *state.settings.lock().unwrap() = settings;
    Ok(())
}

#[tauri::command]
pub fn tool_answer(state: State<'_, ToolState>, id: u64, allow: bool) {
    if let Some(tx) = state.pending.lock().unwrap().remove(&id) {
        let _ = tx.send(allow);
    }
}

#[tauri::command]
pub fn tools_stop(app: AppHandle) {
    stop(&app);
}

/// Latest log entries, newest first.
#[tauri::command]
pub fn tool_log_recent(state: State<'_, ToolState>, limit: Option<usize>) -> Vec<Value> {
    let text = std::fs::read_to_string(&state.log_path).unwrap_or_default();
    text.lines()
        .rev()
        .take(limit.unwrap_or(50).min(500))
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

#[tauri::command]
pub fn open_tool_log(app: AppHandle, state: State<'_, ToolState>) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !state.log_path.exists() {
        std::fs::write(&state.log_path, "").map_err(|e| e.to_string())?;
    }
    app.opener().open_path(state.log_path.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_cap_the_mode() {
        assert_eq!(clamp(Level::Safe, Mode::Auto), Mode::Auto);
        assert_eq!(clamp(Level::Ask, Mode::Auto), Mode::Ask);
        assert_eq!(clamp(Level::Danger, Mode::Auto), Mode::Ask);
        assert_eq!(clamp(Level::Danger, Mode::Off), Mode::Off);
    }

    #[test]
    fn dangerous_tools_start_off_and_ask_when_enabled() {
        let mut s = ToolSettings::default();
        let term = catalog::find("run_terminal").unwrap();
        assert_eq!(s.mode(term), Mode::Off);
        s.modes.insert("run_terminal".into(), Mode::Auto); // even a hand-edited file can't skip asking
        assert_eq!(s.mode(term), Mode::Ask);
        assert_eq!(s.mode(catalog::find("open_website").unwrap()), Mode::Auto);
        assert_eq!(s.mode(catalog::find("screenshot").unwrap()), Mode::Ask);
    }

    #[test]
    fn offered_tools_skip_disabled_ones() {
        let st = ToolState::new(std::env::temp_dir().join("mv-tools-test.jsonl"), ToolSettings::default());
        let names: Vec<String> = st.offered().into_iter().map(|t| t.name).collect();
        assert!(names.contains(&"open_website".to_string()));
        assert!(!names.contains(&"run_terminal".to_string()));
        assert!(!names.contains(&"delete_file".to_string()));
    }

    #[test]
    fn describes_calls_in_words() {
        assert_eq!(describe("open_website", &json!({ "url": "https://youtube.com" })), "ເປີດເວັບໄຊ: https://youtube.com");
        assert_eq!(describe("click", &json!({ "x": 10.4, "y": 20, "double": true })), "ຄລິກເມົາສ໌: (10, 20) ×2");
        assert_eq!(describe("screenshot", &json!({})), "ເບິ່ງໜ້າຈໍ");
    }

    #[test]
    fn stop_shortcuts_are_recognized() {
        assert!(is_stop_shortcut(&"Ctrl+Alt+P".parse().unwrap()));
        assert!(is_stop_shortcut(&"Escape".parse().unwrap()));
        assert!(!is_stop_shortcut(&"Ctrl+Alt+Space".parse().unwrap()));
    }
}
