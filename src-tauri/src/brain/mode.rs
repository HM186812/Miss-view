//! Two modes, to keep API costs down:
//! - Normal (budget): a cheap model, only the everyday tools, a shorter
//!   history, no screen control. If asked for more, she offers High mode.
//! - High: the model the user picked for hard work, every tool, full history.
//!
//! Each mode has its own provider + model (+ key, by provider, in the
//! keychain). High is the old single "brain" setting; Normal is
//! "brain_normal". The current mode is "brain_mode". Safety rules are the
//! same in both modes.

use super::commands::{brain_settings, BrainState};
use super::memory::Memory;
use super::usage::{self, Usage};
use super::{secrets, Settings, ToolSpec};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

pub const NORMAL_KEY: &str = "brain_normal";
pub const MODE_KEY: &str = "brain_mode";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    #[default]
    Normal,
    High,
}

/// Tools offered in Normal mode: everyday things, no screen, files or terminal.
pub const NORMAL_TOOLS: &[&str] = &[
    "get_time",
    "open_website",
    "search_youtube",
    "get_news",
    "media_control",
    "volume",
    "open_app",
    "list_notes",
    "read_note",
    "search_notes",
    "save_note",
    "remember",
    "forget",
    "read_skill",
];

/// History messages sent per request.
pub fn history_len(tier: Tier) -> usize {
    match tier {
        Tier::Normal => 10,
        Tier::High => super::memory::WINDOW,
    }
}

/// Normal mode until the user saves their own choice.
pub fn default_normal() -> Settings {
    Settings {
        provider: "gemini".into(),
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai".into(),
        model: "gemini-3.5-flash-lite".into(),
        share_apps: true,
    }
}

/// Cloud providers need a key; local servers and custom endpoints may not.
pub fn needs_key(provider: &str) -> bool {
    matches!(provider, "anthropic" | "openai" | "openrouter" | "nvidia" | "gemini" | "nous")
}

/// Normal-mode settings: the saved ones; else the default, unless the default
/// can't work (no Gemini key) and High is set up, then High's.
pub fn pick_normal(saved: Option<Settings>, default_has_key: bool, high: Option<Settings>) -> Option<Settings> {
    if saved.is_some() {
        return saved;
    }
    if default_has_key || high.is_none() {
        return Some(default_normal());
    }
    high
}

pub fn tier(app: &AppHandle) -> Tier {
    crate::settings::load(app, MODE_KEY).unwrap_or_default()
}

pub fn settings_for(app: &AppHandle, mem: &Memory, tier: Tier) -> Option<Settings> {
    let high = brain_settings(app, mem);
    match tier {
        Tier::High => high,
        Tier::Normal => pick_normal(
            crate::settings::load(app, NORMAL_KEY),
            secrets::get(&default_normal().provider).is_some(),
            high,
        ),
    }
}

/// The current mode and its settings.
pub fn active(app: &AppHandle, mem: &Memory) -> (Tier, Option<Settings>) {
    let t = tier(app);
    (t, settings_for(app, mem, t))
}

pub fn save_for(app: &AppHandle, tier: Tier, settings: &Settings) -> Result<(), String> {
    crate::settings::save(app, if tier == Tier::High { "brain" } else { NORMAL_KEY }, settings)
}

// ------------------------------------------------------------------ tools

pub const SUGGEST_TOOL: &str = "suggest_high_mode";

/// Only in Normal mode: lets her offer the switch instead of failing.
fn suggest_spec() -> ToolSpec {
    ToolSpec {
        name: SUGGEST_TOOL.into(),
        description: "Normal (budget) mode can't do this request: it needs screen control, clicking, typing, files, \
                      the terminal or a long hard task. Shows the user a button to switch to High mode. Call it once, \
                      then tell the user in one short sentence why."
            .into(),
        schema: serde_json::json!({
            "type": "object",
            "properties": { "reason": { "type": "string", "description": "Why High mode is needed, in the user's language, a few words." } },
            "required": ["reason"],
        }),
    }
}

/// The tools for this mode, in the catalog's fixed order.
pub fn tools_for(tier: Tier, offered: Vec<ToolSpec>) -> Vec<ToolSpec> {
    match tier {
        Tier::High => offered,
        Tier::Normal => {
            let mut t: Vec<ToolSpec> = offered.into_iter().filter(|s| NORMAL_TOOLS.contains(&s.name.as_str())).collect();
            t.push(suggest_spec());
            t
        }
    }
}

/// Added to the memory block in Normal mode.
pub const NORMAL_NOTE: &str = "## Mode\nYou are in Normal (budget) mode: only everyday tools are available. \
If the user asks for something that needs controlling the screen, clicking, typing into apps, files, the terminal \
or a long multi-step job, call suggest_high_mode once and say in one sentence that High mode (🔴) can do it. \
Don't pretend to do it.";

// ------------------------------------------------------------------ spend

#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Spend {
    /// USD for the requests whose price is known.
    pub cost: f64,
    pub tokens: u64,
    /// Some requests used models with no known price (cost is a floor).
    pub unpriced: bool,
}

/// Add up rows (ts, provider, model, usage) at or after `since`.
pub fn spend(rows: &[(i64, String, String, Usage)], since: i64) -> Spend {
    let mut s = Spend::default();
    for (ts, provider, model, u) in rows.iter().filter(|r| r.0 >= since) {
        let _ = ts;
        s.tokens += u.input + u.output + u.cache_read + u.cache_write;
        match usage::cost_for(provider, model, u) {
            Some(c) => s.cost += c,
            None => s.unpriced = true,
        }
    }
    s
}

// ------------------------------------------------------------------ commands

#[derive(Serialize)]
pub struct ModeView {
    mode: Tier,
    normal: Option<Settings>,
    high: Option<Settings>,
    today: Spend,
    month: Spend,
}

/// Current mode, both modes' models, and spending since local midnight and
/// the 1st of the month (the UI passes both as unix seconds).
#[tauri::command]
pub fn brain_mode_get(app: AppHandle, state: State<'_, BrainState>, day_start: i64, month_start: i64) -> Result<ModeView, String> {
    let mem = state.mem();
    let rows = mem.usage_since(month_start.min(day_start)).map_err(|e| e.to_string())?;
    Ok(ModeView {
        mode: tier(&app),
        normal: settings_for(&app, &mem, Tier::Normal),
        high: settings_for(&app, &mem, Tier::High),
        today: spend(&rows, day_start),
        month: spend(&rows, month_start),
    })
}

/// Switch mode; every window and the tray hear about it.
#[tauri::command]
pub fn brain_mode_set(app: AppHandle, mode: Tier) -> Result<(), String> {
    set(&app, mode)
}

pub fn set(app: &AppHandle, mode: Tier) -> Result<(), String> {
    crate::settings::save(app, MODE_KEY, &mode)?;
    if let Some(item) = app.try_state::<crate::HighModeItem>() {
        let _ = item.0.set_checked(mode == Tier::High);
    }
    let _ = app.emit("brain-mode", mode);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str) -> ToolSpec {
        ToolSpec { name: name.into(), description: String::new(), schema: serde_json::json!({}) }
    }

    #[test]
    fn normal_mode_offers_everyday_tools_and_the_switch() {
        let all: Vec<ToolSpec> = crate::tools::catalog::TOOLS.iter().map(|t| t.spec()).collect();
        let normal: Vec<String> = tools_for(Tier::Normal, all.clone()).into_iter().map(|s| s.name).collect();
        for gone in ["screenshot", "click", "type_text", "run_terminal", "write_file", "read_file", "plan_task"] {
            assert!(!normal.iter().any(|n| n == gone), "{gone} offered in Normal");
        }
        assert!(normal.iter().any(|n| n == "get_news"));
        assert_eq!(normal.last().map(String::as_str), Some(SUGGEST_TOOL));
        // Every Normal tool is a real catalog tool.
        for n in NORMAL_TOOLS {
            assert!(all.iter().any(|s| s.name == *n), "{n} not in the catalog");
        }
        let high = tools_for(Tier::High, all.clone());
        assert_eq!(high.len(), all.len());
        assert!(!high.iter().any(|s| s.name == SUGGEST_TOOL));
        // Tools the user switched off stay off in Normal too.
        let some = tools_for(Tier::Normal, vec![spec("click"), spec("get_time")]);
        assert_eq!(some.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["get_time", SUGGEST_TOOL]);
    }

    #[test]
    fn normal_settings_fall_back_sensibly() {
        let mine = Settings { provider: "ollama".into(), base_url: "x".into(), model: "qwen3".into(), share_apps: true };
        let high = Settings { provider: "anthropic".into(), base_url: "y".into(), model: "claude".into(), share_apps: true };
        assert_eq!(pick_normal(Some(mine.clone()), false, Some(high.clone())).unwrap().model, "qwen3");
        assert_eq!(pick_normal(None, true, Some(high.clone())).unwrap().model, "gemini-3.5-flash-lite");
        // No Gemini key: use the brain that is set up rather than one that can't answer.
        assert_eq!(pick_normal(None, false, Some(high)).unwrap().model, "claude");
        assert_eq!(pick_normal(None, false, None).unwrap().provider, "gemini");
    }

    #[test]
    fn spend_adds_up_by_period_and_flags_unknown_prices() {
        let u = Usage { input: 1_000_000, ..Default::default() };
        let rows = vec![
            (100, "gemini".to_string(), "gemini-3.5-flash-lite".to_string(), u),
            (200, "lmstudio".to_string(), "google/gemma-4-e4b".to_string(), u),
            (300, "openrouter".to_string(), "mystery".to_string(), u),
        ];
        let all = spend(&rows, 0);
        assert!((all.cost - 0.30).abs() < 1e-9);
        assert_eq!(all.tokens, 3_000_000);
        assert!(all.unpriced);
        let late = spend(&rows, 150);
        assert_eq!(late.cost, 0.0);
        assert!(late.unpriced);
        assert_eq!(spend(&rows, 250).tokens, 1_000_000);
        assert_eq!(history_len(Tier::Normal), 10);
        assert_eq!(serde_json::to_string(&Tier::High).unwrap(), "\"high\"");
    }
}
