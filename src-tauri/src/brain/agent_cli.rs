//! Monthly-plan "brains": the agent CLIs the user is already logged in to
//! (Claude Code, Gemini CLI, Codex), used as a plain text brain.
//!
//! Safety: the CLI must never act on its own (that would skip the approval
//! card, the stop key and every refusal rule). So each one runs with its own
//! tools switched off, in an empty folder, and every output event is checked:
//! any sign of a tool call ends the process (see `subscription.rs`). Only
//! fixed flags go on the command line; all of the user's text goes through
//! stdin and a file, never through a shell.
//!
//! This file is the pure part: which program, which flags, how to read each
//! CLI's JSON events and how to explain its errors.

use super::usage::Usage;
use super::{ChatRequest, Role};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    ClaudeCli,
    GeminiCli,
    CodexCli,
}

pub const IDS: &[&str] = &["claude-cli", "gemini-cli", "codex-cli"];

impl Kind {
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "claude-cli" => Some(Self::ClaudeCli),
            "gemini-cli" => Some(Self::GeminiCli),
            "codex-cli" => Some(Self::CodexCli),
            _ => None,
        }
    }

    /// Name shown in errors.
    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCli => "Claude Code",
            Self::GeminiCli => "Gemini CLI",
            Self::CodexCli => "Codex",
        }
    }

    /// Model choices for the settings picker ("default" = the CLI's own choice).
    pub fn models(self) -> Vec<String> {
        let list: &[&str] = match self {
            // Aliases from code.claude.com/docs/en/cli-reference (--model).
            Self::ClaudeCli => &["default", "opus", "sonnet", "haiku", "fable"],
            Self::GeminiCli => &["auto", "pro", "flash", "flash-lite"],
            Self::CodexCli => &["default"],
        };
        list.iter().map(|s| s.to_string()).collect()
    }
}

pub fn is_subscription(provider: &str) -> bool {
    Kind::from_id(provider).is_some()
}

/// A model name safe to pass as one argument; None = let the CLI choose.
pub fn model_arg(model: &str) -> Option<String> {
    let m = model.trim();
    if m.is_empty() || matches!(m, "default" | "auto") {
        return None;
    }
    let ok = m.len() <= 80 && m.chars().all(|c| c.is_ascii_alphanumeric() || "._:/-".contains(c));
    ok.then(|| m.to_string())
}

// ------------------------------------------------------------------ prompt

/// Told to the model on every request through these brains.
pub const CHAT_ONLY_NOTE: &str = "This brain is connected through a chat-only link: you cannot use any tools right now \
(no opening apps, files, notes, memory, the web or the screen). Never say you did an action. If the user asks for one, \
say in one short sentence that this brain can only chat for now, and that an API brain in Settings can do it.";

/// System text: persona + memory + the chat-only note.
pub fn system_text(req: &ChatRequest) -> String {
    let mut s = req.system_stable.clone();
    for part in [req.system_memory.as_str(), CHAT_ONLY_NOTE] {
        if !part.trim().is_empty() {
            s.push_str("\n\n");
            s.push_str(part);
        }
    }
    s
}

/// The conversation as one text (these CLIs take a single prompt).
pub fn transcript(req: &ChatRequest) -> String {
    let mut out = String::new();
    let last = req.messages.len().saturating_sub(1);
    for (i, m) in req.messages.iter().enumerate() {
        let who = match (m.role, i == last) {
            (Role::User, true) => "User (now)",
            (Role::User, false) => "User",
            (Role::Assistant, _) => "You",
        };
        out.push_str(&format!("### {who}\n{}\n\n", m.content.trim()));
    }
    out.push_str("Reply to the last user message only, in character, as plain text.");
    out
}

/// What goes to stdin. Codex has no system-prompt option, so it gets the
/// system text first, marked off.
pub fn stdin_text(kind: Kind, req: &ChatRequest) -> String {
    match kind {
        Kind::CodexCli => format!("<instructions>\n{}\n</instructions>\n\n{}", system_text(req), transcript(req)),
        _ => transcript(req),
    }
}

// ------------------------------------------------------------------ command

/// Deny every tool, built-in or MCP (geminicli.com/docs/reference/policy-engine).
pub const GEMINI_DENY_ALL: &str = "[[rule]]\ntoolName = \"*\"\ndecision = \"deny\"\npriority = 999\n\
denyMessage = \"Tools are disabled. Answer with text only.\"\n";

/// Codex features that offer tools (from `codex features list`, 0.159).
const CODEX_OFF: &[&str] = &[
    "shell_tool",
    "unified_exec",
    "code_mode_host",
    "apps",
    "plugins",
    "remote_plugin",
    "browser_use",
    "browser_use_external",
    "in_app_browser",
    "computer_use",
    "multi_agent",
    "multi_agent_v2",
    "image_generation",
    "view_image",
    "skill_search",
    "tool_suggest",
    "goals",
    "hooks",
    "sleep_tool",
    "workspace_dependencies",
    "in_app_local_automation",
    "realtime_conversation",
];

/// Files the run needs, inside its own empty folder.
pub struct RunFiles {
    pub dir: PathBuf,
    pub system: PathBuf,
    pub policy: PathBuf,
}

impl RunFiles {
    pub fn in_dir(dir: &Path) -> Self {
        Self { dir: dir.to_path_buf(), system: dir.join("system.md"), policy: dir.join("deny-all.toml") }
    }
}

/// Arguments after the program (and after the script, for node CLIs).
pub fn args(kind: Kind, model: &str, f: &RunFiles) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    let mut push = |xs: &[&str]| a.extend(xs.iter().map(|s| s.to_string()));
    match kind {
        Kind::ClaudeCli => {
            push(&["-p", "--output-format", "stream-json", "--verbose", "--include-partial-messages"]);
            // No built-in tools, no MCP, no skills/hooks/CLAUDE.md, one turn.
            push(&["--tools", "", "--strict-mcp-config", "--disallowedTools", "mcp__*"]);
            push(&["--safe-mode", "--disable-slash-commands", "--no-session-persistence", "--max-turns", "1"]);
            a.push("--system-prompt-file".into());
            a.push(f.system.to_string_lossy().into_owned());
        }
        Kind::GeminiCli => {
            // Headless; the conversation comes on stdin, this line is appended.
            push(&["-p", "Reply to the conversation above.", "--output-format", "stream-json"]);
            push(&["--approval-mode", "default", "--skip-trust"]);
            a.push("--policy".into());
            a.push(f.policy.to_string_lossy().into_owned());
        }
        Kind::CodexCli => {
            push(&["exec", "--json", "--ephemeral", "--ignore-user-config", "--ignore-rules", "--skip-git-repo-check"]);
            push(&["--sandbox", "read-only", "--color", "never", "-c", "approval_policy=\"never\""]);
            for feat in CODEX_OFF {
                a.push("--disable".into());
                a.push(feat.to_string());
            }
            a.push("-C".into());
            a.push(f.dir.to_string_lossy().into_owned());
        }
    }
    if let Some(m) = model_arg(model) {
        a.push(if kind == Kind::GeminiCli { "-m".into() } else { "--model".into() });
        a.push(m);
    }
    if kind == Kind::CodexCli {
        a.push("-".into()); // prompt from stdin
    }
    a
}

/// Environment variables for the run.
pub fn env(kind: Kind, f: &RunFiles) -> Vec<(String, String)> {
    match kind {
        // Replaces Gemini CLI's own (coding-agent) system prompt.
        Kind::GeminiCli => vec![("GEMINI_SYSTEM_MD".into(), f.system.to_string_lossy().into_owned())],
        _ => Vec::new(),
    }
}

/// The program and any leading arguments (node + script for npm installs).
/// Only real executables: never a .cmd/.ps1 shim, which would run through a shell.
pub fn program(kind: Kind) -> Option<(PathBuf, Vec<String>)> {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let exe = |name: &str, extra: Option<PathBuf>| find_on_path(name).or_else(|| extra.filter(|p| p.is_file()));
    let npm = |rel: &str| -> Option<(PathBuf, Vec<String>)> {
        let script = appdata.as_ref()?.join("npm").join("node_modules").join(rel);
        let node = find_on_path("node").or_else(|| Some(PathBuf::from(r"C:\Program Files\nodejs\node.exe")).filter(|p| p.is_file()))?;
        script.is_file().then(|| (node, vec![script.to_string_lossy().into_owned()]))
    };
    match kind {
        Kind::ClaudeCli => exe("claude", home.map(|h| h.join(".local").join("bin").join("claude.exe")))
            .map(|p| (p, Vec::new()))
            .or_else(|| npm(r"@anthropic-ai\claude-code\cli.js")),
        Kind::CodexCli => exe("codex", local.map(|l| l.join(r"Programs\OpenAI\Codex\bin\codex.exe")))
            .map(|p| (p, Vec::new()))
            .or_else(|| npm(r"@openai\codex\bin\codex.js")),
        Kind::GeminiCli => exe("gemini", None).map(|p| (p, Vec::new())).or_else(|| npm(r"@google\gemini-cli\bundle\gemini.js")),
    }
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(format!("{name}.exe"))).find(|p| p.is_file())
}

// ------------------------------------------------------------------ events

#[derive(Debug, PartialEq)]
pub enum Event {
    /// Reply text to show (a delta, or a whole message for Codex).
    Text(String),
    /// The final answer, used only when no text came before it.
    Final(String),
    Usage(Usage),
    /// The CLI tried to use a tool: stop it now. Detail: what it tried.
    Tool(String),
    Error(String),
    Ignore,
}

fn s(v: &Value, ptr: &str) -> String {
    v.pointer(ptr).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn n(v: &Value, ptr: &str) -> u64 {
    v.pointer(ptr).and_then(Value::as_u64).unwrap_or(0)
}

/// One line of the CLI's JSON output.
pub fn parse_line(kind: Kind, line: &str) -> Event {
    let Ok(v) = serde_json::from_str::<Value>(line.trim()) else { return Event::Ignore };
    match kind {
        Kind::ClaudeCli => claude_event(&v),
        Kind::GeminiCli => gemini_event(&v),
        Kind::CodexCli => codex_event(&v),
    }
}

fn claude_event(v: &Value) -> Event {
    match s(v, "/type").as_str() {
        "stream_event" => match s(v, "/event/type").as_str() {
            "content_block_start" => {
                let t = s(v, "/event/content_block/type");
                if t.contains("tool_use") {
                    return Event::Tool(s(v, "/event/content_block/name"));
                }
                Event::Ignore
            }
            "content_block_delta" if s(v, "/event/delta/type") == "text_delta" => Event::Text(s(v, "/event/delta/text")),
            _ => Event::Ignore,
        },
        "assistant" => {
            let blocks = v.pointer("/message/content").and_then(Value::as_array).cloned().unwrap_or_default();
            match blocks.iter().find(|b| s(b, "/type").contains("tool_use")) {
                Some(b) => Event::Tool(s(b, "/name")),
                None => Event::Ignore,
            }
        }
        "result" => {
            if v.get("is_error").and_then(Value::as_bool).unwrap_or(false) || s(v, "/subtype").starts_with("error") {
                return Event::Error(s(v, "/result"));
            }
            Event::Final(s(v, "/result"))
        }
        _ => Event::Ignore,
    }
}

fn gemini_event(v: &Value) -> Event {
    match s(v, "/type").as_str() {
        "message" if s(v, "/role") == "assistant" => Event::Text(s(v, "/content")),
        "tool_use" | "tool_call" | "tool_result" => Event::Tool(s(v, "/tool_name")),
        "error" => Event::Error(s(v, "/message")),
        "result" if s(v, "/status") == "error" => Event::Error(s(v, "/error/message")),
        "result" => Event::Usage(Usage {
            input: n(v, "/stats/input_tokens"),
            output: n(v, "/stats/output_tokens"),
            cache_read: n(v, "/stats/cached"),
            cache_write: 0,
        }),
        _ => Event::Ignore,
    }
}

/// Item kinds that are only talk; anything else (commands, file changes, MCP,
/// web search, sub-agents, ...) counts as a tool.
const CODEX_TALK: &[&str] = &["agent_message", "reasoning", "error", "todo_list"];

fn codex_event(v: &Value) -> Event {
    match s(v, "/type").as_str() {
        "item.started" | "item.updated" | "item.completed" => {
            let t = s(v, "/item/type");
            if !CODEX_TALK.contains(&t.as_str()) {
                return Event::Tool(t);
            }
            if t == "agent_message" && s(v, "/type") == "item.completed" {
                return Event::Text(s(v, "/item/text"));
            }
            Event::Ignore
        }
        "turn.completed" => Event::Usage(Usage {
            input: n(v, "/usage/input_tokens").saturating_sub(n(v, "/usage/cached_input_tokens")),
            output: n(v, "/usage/output_tokens"),
            cache_read: n(v, "/usage/cached_input_tokens"),
            cache_write: 0,
        }),
        "turn.failed" => Event::Error(s(v, "/error/message")),
        "error" => Event::Error(s(v, "/message")),
        _ => Event::Ignore,
    }
}

// ------------------------------------------------------------------ errors

/// Detail for `BrainError::AgentCli`: "kind|cli name|their words".
/// kind = missing | login | limit | tool | failed.
pub fn error_detail(kind: &str, cli: Kind, said: &str) -> String {
    let said: String = said.trim().chars().take(300).collect();
    format!("{kind}|{}|{}", cli.name(), said.replace('\n', " "))
}

/// Sort a failure from its message (stderr or an error event).
pub fn classify(cli: Kind, said: &str) -> String {
    let l = said.to_lowercase();
    let any = |xs: &[&str]| xs.iter().any(|x| l.contains(x));
    let kind = if any(&["not logged in", "please log in", "please login", "/login", "authentication required", "auth required",
        "api key not valid", "invalid api key", "unauthenticated", "401", "oauth", "credentials", "sign in"])
    {
        "login"
    } else if any(&["usage limit", "rate limit", "quota", "429", "limit reached", "too many requests", "try again at", "resets"]) {
        "limit"
    } else {
        "failed"
    };
    error_detail(kind, cli, said)
}

#[cfg(test)]
#[path = "agent_cli_tests.rs"]
mod tests;
