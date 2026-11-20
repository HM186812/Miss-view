//! Tauri commands the UI calls. Streamed text goes out as "reply-chunk" events.

use super::errors::{classify, BrainError};
use super::filter::ReplyFilter;
use super::memory::Memory;
use super::mode;
use super::timing;
use super::usage::{self, Usage};
use super::{make_provider, prompt, secrets, ChatRequest, Msg, Role, Settings, ToolResult};
use crate::tools::{self, ToolState};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

const REPLY_MAX_TOKENS: u32 = 4000;
const SUMMARY_MAX_TOKENS: u32 = 2000;

pub struct BrainState {
    mem: Mutex<Memory>,
    pub(super) http: reqwest::Client,
    busy: AtomicBool,
    summarizing: AtomicBool,
    /// Latest rate limits each provider reported.
    limits: Mutex<std::collections::HashMap<String, usage::RateLimits>>,
}

impl BrainState {
    pub fn new(mem: Memory) -> Self {
        let _ = mem.ensure_memories_file();
        Self {
            mem: Mutex::new(mem),
            http: reqwest::Client::builder()
                .connect_timeout(std::time::Duration::from_secs(10))
                .build()
                .unwrap_or_default(),
            busy: AtomicBool::new(false),
            summarizing: AtomicBool::new(false),
            limits: Mutex::new(Default::default()),
        }
    }

    /// Answering a message right now.
    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }

    pub(super) fn mem(&self) -> std::sync::MutexGuard<'_, Memory> {
        self.mem.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// A file saved as her work with a reply (the document window may open it).
    pub fn is_saved_work(&self, path: &str) -> bool {
        self.mem().is_saved_work(path)
    }
}

/// Brain settings from the store (moved there from the old SQLite kv on first read).
pub(super) fn brain_settings(app: &AppHandle, mem: &Memory) -> Option<Settings> {
    crate::settings::load(app, "brain").or_else(|| {
        let old = mem.settings()?;
        let _ = crate::settings::save(app, "brain", &old);
        Some(old)
    })
}

/// Clears the busy flag however the turn ends.
struct BusyGuard<'a>(&'a AtomicBool);
impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[derive(Serialize)]
pub struct ReplyDto {
    text: String,
    pose: Option<String>,
    /// The reply is being read aloud; the UI keeps the talk pose until
    /// `voice-speaking` turns false.
    spoken: bool,
    /// Something to tell the user besides the reply (Lao), e.g. tools were skipped.
    notice: Option<String>,
    /// The request failed after something was already said or done; the UI
    /// explains it in plain words like any other failure.
    error: Option<BrainError>,
    /// In Normal mode she asked to switch to High mode (with her reason).
    suggest_high: Option<String>,
    /// The chat this turn was saved in (a new chat gets its id here).
    chat: i64,
    /// The saved id of the user message (to delete it later).
    message: i64,
    /// Steps she took and files she made (also saved with the reply).
    extra: super::chats::TurnExtra,
}

/// Send one message and stream the reply. `local_time` comes from the UI,
/// which knows the user's locale and time zone.
#[tauri::command]
pub async fn chat_send(
    app: AppHandle,
    state: State<'_, BrainState>,
    text: String,
    local_time: String,
    images: Option<Vec<super::ImageData>>,
    files: Option<Vec<String>>,
    reply_to: Option<super::reply_to::Quote>,
    month_start: Option<i64>,
) -> Result<ReplyDto, BrainError> {
    let images = images.unwrap_or_default();
    if images.len() > MAX_IMAGES {
        return Err(BrainError::Other(format!("at most {MAX_IMAGES} pictures per message")));
    }
    let files = files.unwrap_or_default();
    if files.len() > super::attach::MAX_FILES {
        return Err(BrainError::Other(format!("at most {} files per message", super::attach::MAX_FILES)));
    }
    if state.busy.swap(true, Ordering::SeqCst) {
        return Err(BrainError::Other("still answering the last message".into()));
    }
    let _guard = BusyGuard(&state.busy);
    // Documents are read off the async threads (a big PDF takes a moment).
    let attached = {
        let f = files.clone();
        tauri::async_runtime::spawn_blocking(move || super::attach::turn_text(&f)).await.unwrap_or_default()
    };

    let (tier, settings, mut req, budget_notice, chat) = {
        let mem = state.mem();
        // The reply is saved here even if another chat is opened meanwhile.
        let chat = mem.current_chat();
        // Past this month's High-mode limit this drops to Normal first.
        let budget_notice = mode::enforce(&app, &mem, month_start);
        let (tier, settings) = mode::active(&app, &mem);
        let settings = settings.ok_or(BrainError::NotConfigured)?;
        let apps = if settings.share_apps { crate::ledges::open_app_names() } else { Vec::new() };
        let mut messages = mem.recent_n(chat, mode::history_len(tier)).map_err(|e| BrainError::Other(e.to_string()))?;
        let quoted = reply_to.as_ref().map(super::reply_to::block).unwrap_or_default() + &text;
        let mut turn = Msg::new(Role::User, prompt::user_turn(&quoted, &local_time, &apps) + &attached);
        turn.images = images.clone();
        messages.push(turn);
        let req = ChatRequest {
            system_stable: prompt::stable(&super::personality::load(mem.dir())),
            system_memory: {
                // Memories, summary, then the installed skills (all change rarely).
                let mut m = prompt::memory_block(&mem.memories(), &mem.summary(chat));
                let skills = crate::skills::prompt_block(&app);
                if !skills.is_empty() {
                    if !m.is_empty() {
                        m.push_str("

");
                    }
                    m.push_str(&skills);
                }
                if tier == mode::Tier::Normal {
                    if !m.is_empty() {
                        m.push_str("\n\n");
                    }
                    m.push_str(mode::NORMAL_NOTE);
                }
                m
            },
            messages,
            max_tokens: REPLY_MAX_TOKENS,
            tools: Vec::new(),
        };
        (tier, settings, req, budget_notice, chat)
    };

    let key = secrets::get(&settings.provider);
    if key.is_none() && mode::needs_key(&settings.provider) {
        return Err(BrainError::MissingKey);
    }
    let provider = make_provider(state.http.clone(), &settings, key);
    let tool_state = app.state::<ToolState>();
    req.tools = mode::tools_for(tier, tool_state.offered());
    let mut suggest_high = None;
    let task = tools::TaskGuard::begin(&app);
    let started = std::time::Instant::now();
    if let Some(d) = app.try_state::<crate::docs::DocState>() {
        d.begin_turn();
    }
    // How long each part takes (timing.jsonl in the app data folder).
    let clock = timing::Clock::default();
    let timing_base = timing::Record::new(&local_time, &settings.provider, &settings.model, &req);

    let filter = Mutex::new(ReplyFilter::default());
    let speech = crate::voice::ReplySpeech::begin(&app);
    // Rounds after the first start on a new line in the bubble.
    let need_sep = AtomicBool::new(false);
    let emit_app = app.clone();
    let on_chunk = |chunk: String| {
        let visible = filter.lock().map(|mut f| f.push(&chunk)).unwrap_or_default();
        if !visible.is_empty() {
            clock.text();
            if need_sep.swap(false, Ordering::SeqCst) {
                let _ = emit_app.emit("reply-chunk", "\n".to_string());
            }
            speech.push(&visible);
            let _ = emit_app.emit("reply-chunk", visible);
        }
    };

    let mut used = Usage::default();
    let mut texts: Vec<String> = Vec::new();
    let mut pose = None;
    let mut actions: Vec<String> = Vec::new();
    let mut notice = None;
    let mut late_error = None;
    // The last successful request: did it fill the reply cap, and its tokens
    // (to spot an Ollama prompt cut to fit its context).
    let mut last_truncated = false;
    let mut last_usage = Usage::default();
    let mut step = 0usize;
    let mut rounds = 0usize;
    loop {
        clock.round_start();
        let result = tokio::select! {
            r = provider.chat(req.clone(), &on_chunk) => Some(r),
            _ = until_cancelled(&tool_state) => None,
        };
        let reply = match result {
            None => {
                notice = Some(STOPPED.to_string());
                break;
            }
            Some(Ok(r)) => {
                clock.model_done(r.startup_ms);
                used.add(&r.usage);
                last_truncated = r.truncated;
                last_usage = r.usage.clone();
                remember_limits(&app, &state, &settings.provider, r.limits.clone());
                r
            }
            Some(Err(e)) => match classify(&e) {
                // Small local models often can't take tools: chat without them.
                BrainError::ToolsUnsupported if !req.tools.is_empty() => {
                    req.tools.clear();
                    notice = Some(NO_TOOLS.to_string());
                    continue;
                }
                err => {
                    speech.cancel();
                    if texts.is_empty() && actions.is_empty() {
                        timing::save(&app, &clock, &timing_base, &format!("error: {err:?}"));
                        return Err(err);
                    }
                    // Keep what was already done and said.
                    late_error = Some(err);
                    break;
                }
            },
        };
        if let Some(tail) = filter.lock().ok().map(|mut f| f.finish()).filter(|t| !t.is_empty()) {
            speech.push(&tail);
            let _ = app.emit("reply-chunk", tail);
        }
        let (clean, p) = ReplyFilter::clean(&reply.text);
        if !clean.is_empty() {
            texts.push(clean);
            need_sep.store(true, Ordering::SeqCst);
        }
        pose = p.or(pose);

        if reply.calls.is_empty() {
            break;
        }
        let limit = if tool_state.task_approved() { tools::TASK_ROUNDS } else { tools::MAX_ROUNDS };
        if rounds >= limit {
            notice = Some(TOO_MANY_STEPS.to_string());
            break;
        }
        rounds += 1;

        // Assistant turn exactly as sent, then all results in one user turn.
        let mut asst = Msg::new(Role::Assistant, reply.text.clone());
        asst.calls = reply.calls.clone();
        asst.raw = reply.raw.clone();
        req.messages.push(asst);
        let mut results = Msg::new(Role::User, "");
        // Small models sometimes repeat the same call: run it once.
        let mut seen: Vec<(String, String, ToolResult)> = Vec::new();
        for call in &reply.calls {
            let key = (call.name.clone(), format!("{:?}", call.input));
            if let Some((_, _, prev)) = seen.iter().find(|(n, i, _)| (n, i) == (&key.0, &key.1)) {
                results.results.push(ToolResult { call_id: call.id.clone(), ..prev.clone() });
                continue;
            }
            if call.name == mode::SUGGEST_TOOL {
                // Not a computer action: show the switch button with her reply.
                let reason = call.input.as_ref().ok().and_then(|i| i.get("reason")?.as_str().map(str::to_string));
                suggest_high = Some(reason.unwrap_or_default());
                let r = ToolResult {
                    call_id: call.id.clone(),
                    text: "The switch button is shown. Tell the user in one short sentence; don't call any tool now.".into(),
                    image: None,
                    is_error: false,
                };
                seen.push((key.0, key.1, r.clone()));
                results.results.push(r);
                continue;
            }
            step += 1;
            let r = if reply.truncated {
                // Output was cut off at max_tokens: the arguments may be incomplete.
                ToolResult {
                    call_id: call.id.clone(),
                    text: "Your output was cut off, so this call was not run. Try again with shorter arguments.".into(),
                    image: None,
                    is_error: true,
                }
            } else {
                tools::run_call(&app, &task, call, step, &local_time).await
            };
            let what = call.input.as_ref().map(|i| tools::describe(&call.name, i)).unwrap_or_else(|_| call.name.clone());
            actions.push(format!("{what} → {}", if r.is_error { "failed" } else { "ok" }));
            seen.push((key.0, key.1, r.clone()));
            results.results.push(r);
        }
        req.messages.push(results);
        clock.tools_done(reply.calls.len());
        if tool_state.cancelled() {
            notice = Some(STOPPED.to_string());
            break;
        }
    }
    drop(task);
    let outcome = match (&late_error, notice.as_deref()) {
        (Some(e), _) => format!("error: {e:?}"),
        (None, Some(STOPPED)) => "stopped".into(),
        (None, Some(TOO_MANY_STEPS)) => "too many steps".into(),
        _ => "ok".into(),
    };
    timing::save(&app, &clock, &timing_base, &outcome);
    if let Some(tail) = filter.lock().ok().map(|mut f| f.finish()).filter(|t| !t.is_empty()) {
        speech.push(&tail);
    }
    speech.finish();

    let clean = texts.join("\n");
    if super::ollama::is_ollama(&settings.base_url) {
        if let Some(ctx) = super::ollama::context_length(&state.http, &settings.base_url, &settings.model).await {
            if super::ollama::prompt_was_cut(last_usage.input, last_usage.output, ctx) {
                notice = super::turn::join_notice(notice, Some(super::ollama::cut_notice(ctx)));
            }
        }
    }
    if clean.is_empty() && late_error.is_none() && notice.is_none() {
        notice = Some(super::turn::empty_reply_notice(last_truncated).to_string());
    }
    let (chat, message, extra) = {
        // History keeps a short note of what was done (and why it stopped), so the next turn knows.
        let saved = super::turn::history_entry(&clean, &actions, late_error.as_ref());
        let extra = turn_extra(&app, started);
        let mem = state.mem();
        let save = || -> rusqlite::Result<(i64, i64, super::chats::TurnExtra)> {
            // History keeps text only: the paths of attached files, and that pictures were shown.
            let mut said = text.clone() + &super::reply_to::history_note(reply_to.as_ref()) + &super::attach::history_note(&files);
            if !images.is_empty() {
                said.push_str(&format!("\n\n(sent {} picture(s))", images.len()));
            }
            let chat = mem.add(chat, Role::User, said.trim())?;
            let message = mem.last_message_id();
            if !saved.trim().is_empty() {
                mem.add_reply(chat, saved.trim(), &extra)?;
            }
            Ok((chat, message, extra))
        };
        save().map_err(|e| BrainError::Other(e.to_string()))?
    };
    if !used.is_empty() {
        let _ = state.mem().add_usage(&settings.provider, &settings.model, &used);
    }
    maybe_summarize(app, settings, chat);
    let notice = super::turn::join_notice(budget_notice, notice);
    Ok(ReplyDto { text: clean, pose, spoken: speech.spoke(), notice, error: late_error, suggest_high, chat, message, extra })
}

/// What this turn did besides talking: its tool steps and the files written.
fn turn_extra(app: &AppHandle, started: std::time::Instant) -> super::chats::TurnExtra {
    super::chats::TurnExtra {
        steps: app.state::<ToolState>().turn_steps(),
        works: app.try_state::<crate::docs::DocState>().map(|d| d.turn_works()).unwrap_or_default(),
        secs: started.elapsed().as_secs(),
    }
}

const STOPPED: &str = "⏹ ຢຸດແລ້ວ";
/// Pictures per message.
const MAX_IMAGES: usize = 4;
const NO_TOOLS: &str = "model ນີ້ໃຊ້ tool ບໍ່ໄດ້ ເລີຍລົມຢ່າງດຽວ (ລອງ qwen3 ຫຼື llama3.2 ຖ້າຢາກໃຫ້ລາວເຮັດວຽກໃຫ້)";
const TOO_MANY_STEPS: &str = "ຢຸດໄວ້ກ່ອນ: ເກີນ 10 ຂັ້ນຕໍ່ຄຳສັ່ງ";

async fn until_cancelled(t: &ToolState) {
    while !t.cancelled() {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

/// Keep the newest rate limits per provider (also in the settings store, so
/// the last known numbers survive a restart).
fn remember_limits(app: &AppHandle, state: &BrainState, provider: &str, limits: Option<usage::RateLimits>) {
    let Some(l) = limits else { return };
    let mut all = state.limits.lock().unwrap_or_else(|p| p.into_inner());
    all.insert(provider.to_string(), l);
    let _ = crate::settings::save(app, "ratelimits", &*all);
}

#[derive(Serialize)]
pub struct UsageRow {
    ts: i64,
    provider: String,
    model: String,
    #[serde(flatten)]
    usage: Usage,
    /// Estimated USD, when the model's price is known.
    cost: Option<f64>,
}

#[derive(Serialize)]
pub struct Credits {
    total: f64,
    used: f64,
    remaining: f64,
}

#[derive(Serialize)]
pub struct UsageView {
    provider: Option<String>,
    model: Option<String>,
    /// What the current provider last said about its limits.
    limits: Option<usage::RateLimits>,
    rows: Vec<UsageRow>,
    /// Account balance, where the provider has an API for it (OpenRouter).
    credits: Option<Credits>,
}

/// Usage page: requests since `since` (unix seconds), limits, credits.
#[tauri::command]
pub async fn usage_get(app: AppHandle, state: State<'_, BrainState>, since: i64) -> Result<UsageView, String> {
    let settings = mode::active(&app, &state.mem()).1;
    let rows = state
        .mem()
        .usage_since(since)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|(ts, provider, model, usage)| UsageRow { cost: usage::cost_for(&provider, &model, &usage), ts, provider, model, usage })
        .collect();
    let limits = {
        let mut all = state.limits.lock().unwrap_or_else(|p| p.into_inner());
        if all.is_empty() {
            if let Some(saved) = crate::settings::load::<std::collections::HashMap<String, usage::RateLimits>>(&app, "ratelimits") {
                *all = saved;
            }
        }
        settings.as_ref().and_then(|s| all.get(&s.provider).cloned())
    };
    let credits = match settings.as_ref() {
        Some(s) if s.provider == "openrouter" => match secrets::get("openrouter") {
            Some(key) => openrouter_credits(&state.http, &key).await,
            None => None,
        },
        _ => None,
    };
    Ok(UsageView {
        provider: settings.as_ref().map(|s| s.provider.clone()),
        model: settings.as_ref().map(|s| s.model.clone()),
        limits,
        rows,
        credits,
    })
}

async fn openrouter_credits(http: &reqwest::Client, key: &str) -> Option<Credits> {
    let v: serde_json::Value = http
        .get("https://openrouter.ai/api/v1/credits")
        .bearer_auth(key)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    let total = v.pointer("/data/total_credits")?.as_f64()?;
    let used = v.pointer("/data/total_usage")?.as_f64()?;
    Some(Credits { total, used, remaining: total - used })
}

/// Fold messages that slid out of the window into the summary, in the background.
fn maybe_summarize(app: AppHandle, settings: Settings, chat: i64) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<BrainState>();
        if state.summarizing.swap(true, Ordering::SeqCst) {
            return;
        }
        let result: anyhow::Result<()> = async {
            let Some((lines, upto, old, edits)) = ({
                let mem = state.mem();
                mem.due_for_summary(chat)?.map(|(l, u)| (l, u, mem.summary(chat), mem.edits()))
            }) else {
                return Ok(());
            };
            let provider = make_provider(state.http.clone(), &settings, secrets::get(&settings.provider));
            let req = ChatRequest {
                system_stable: prompt::SUMMARIZER.to_string(),
                system_memory: String::new(),
                messages: vec![Msg::new(Role::User, prompt::summarize_request(&old, &lines))],
                max_tokens: SUMMARY_MAX_TOKENS,
                tools: Vec::new(),
            };
            let reply = provider.chat(req, &|_| {}).await?;
            if !reply.usage.is_empty() {
                let _ = state.mem().add_usage(&settings.provider, &settings.model, &reply.usage);
            }
            let (summary, _) = ReplyFilter::clean(&reply.text);
            // A message deleted meanwhile may be in it: drop it (it is redone after the next message).
            let mem = state.mem();
            if !summary.is_empty() && mem.edits() == edits {
                mem.set_summary(chat, &summary, upto)?;
            }
            Ok(())
        }
        .await;
        if let Err(e) = result {
            eprintln!("summary failed (will retry after the next message): {e}");
        }
        state.summarizing.store(false, Ordering::SeqCst);
    });
}

#[derive(Serialize)]
pub struct SettingsView {
    settings: Option<Settings>,
    /// Whether a key is stored for the current provider (the key itself never leaves Rust).
    has_key: bool,
}

#[tauri::command]
pub fn get_settings(app: AppHandle, state: State<'_, BrainState>, tier: Option<mode::Tier>) -> SettingsView {
    let settings = mode::settings_for(&app, &state.mem(), tier.unwrap_or(mode::Tier::High));
    let has_key = settings.as_ref().is_some_and(|s| secrets::get(&s.provider).is_some());
    SettingsView { settings, has_key }
}

#[tauri::command]
pub fn has_key(provider: String) -> bool {
    secrets::get(&provider).is_some()
}

/// Save settings; a non-empty `api_key` goes to the OS keychain.
#[tauri::command]
pub fn save_settings(
    app: AppHandle,
    settings: Settings,
    api_key: Option<String>,
    tier: Option<mode::Tier>,
) -> Result<(), String> {
    if let Some(key) = api_key.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
        secrets::set(&settings.provider, key)?;
        if settings.provider == "gemini" {
            crate::voice::reload_voice(&app); // the Lao voice uses this key too
        }
    }
    // A monthly plan has no modes: it is always the one brain.
    let tier = if super::agent_cli::is_subscription(&settings.provider) { mode::Tier::High } else { tier.unwrap_or(mode::Tier::High) };
    mode::save_for(&app, tier, &settings)?;
    mode::sync_tray(&app);
    let _ = app.emit("brain-mode", mode::tier(&app)); // the chat's mode button shows the model
    Ok(())
}


/// "Test" button: one tiny request with these settings (typed key, else the
/// stored one). Nothing is saved to the conversation.
#[tauri::command]
pub async fn brain_test(
    state: State<'_, BrainState>,
    settings: Settings,
    api_key: Option<String>,
) -> Result<String, BrainError> {
    let key = api_key
        .filter(|k| !k.trim().is_empty())
        .map(|k| k.trim().to_string())
        .or_else(|| secrets::get(&settings.provider));
    if key.is_none() && mode::needs_key(&settings.provider) {
        return Err(BrainError::MissingKey);
    }
    let provider = make_provider(state.http.clone(), &settings, key);
    let req = ChatRequest {
        system_stable: "Reply with one short friendly greeting in Lao, at most 8 words.".into(),
        system_memory: String::new(),
        messages: vec![Msg::new(Role::User, "ສະບາຍດີ")],
        max_tokens: 1000,
        tools: Vec::new(),
    };
    let reply = provider.chat(req, &|_| {}).await.map_err(|e| classify(&e))?;
    let (text, _) = ReplyFilter::clean(&reply.text);
    Ok(if text.is_empty() { "✓".into() } else { text })
}

#[tauri::command]
pub fn forget_key(app: AppHandle, provider: String) -> Result<(), String> {
    secrets::delete(&provider)?;
    if provider == "gemini" {
        crate::voice::reload_voice(&app);
    }
    Ok(())
}

/// Available models for the settings picker. Uses the typed key if given, else the stored one.
#[tauri::command]
pub async fn list_models(
    state: State<'_, BrainState>,
    settings: Settings,
    api_key: Option<String>,
) -> Result<Vec<String>, BrainError> {
    let key = api_key
        .filter(|k| !k.trim().is_empty())
        .or_else(|| secrets::get(&settings.provider));
    if let Some(kind) = super::agent_cli::Kind::from_id(&settings.provider) {
        Ok(super::cli_models::models(kind).await)
    } else if settings.is_anthropic() {
        let key = key.ok_or(BrainError::MissingKey)?;
        super::anthropic::list_models(&state.http, &settings.base_url, &key).await
    } else if super::gemini::is_gemini(&settings.base_url) {
        // Only models that can chat (not Live/embedding/image ones).
        let key = key.ok_or(BrainError::MissingKey)?;
        match super::gemini::list_models(&state.http, &key).await {
            Ok(list) => Ok(list),
            Err(BrainError::BadKey) => Err(BrainError::BadKey),
            Err(_) => Ok(super::openai::list_models(&state.http, &settings.base_url, Some(&key))
                .await?
                .into_iter()
                .filter(|m| super::gemini::looks_like_chat(m))
                .collect()),
        }
    } else {
        super::openai::list_models(&state.http, &settings.base_url, key.as_deref()).await
    }
}

#[tauri::command]
pub fn last_reply(state: State<'_, BrainState>) -> Option<String> {
    let mem = state.mem();
    mem.last_reply(mem.current_chat())
}

/// Forget every chat and its summary. memories.md is left alone.
#[tauri::command]
pub fn reset_memory(state: State<'_, BrainState>) -> Result<(), String> {
    state.mem().clear().map_err(|e| e.to_string())
}

/// Open memories.md in the user's default editor.
#[tauri::command]
pub fn open_memories(app: AppHandle, state: State<'_, BrainState>) -> Result<(), String> {
    let path = {
        let mem = state.mem();
        mem.ensure_memories_file().map_err(|e| e.to_string())?;
        mem.memories_path().to_string_lossy().into_owned()
    };
    app.opener().open_path(path, None::<&str>).map_err(|e| e.to_string())
}

/// Open personality.md (who Miss Viwe is) in the user's default editor.
#[tauri::command]
pub fn open_personality(app: AppHandle, state: State<'_, BrainState>) -> Result<(), String> {
    let path = {
        let mem = state.mem();
        super::personality::load(mem.dir()); // creates it if missing
        super::personality::path(mem.dir()).to_string_lossy().into_owned()
    };
    app.opener().open_path(path, None::<&str>).map_err(|e| e.to_string())
}
