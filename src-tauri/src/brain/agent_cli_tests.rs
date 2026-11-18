use super::*;
use crate::brain::{ChatRequest, Msg, Role};

fn req() -> ChatRequest {
    ChatRequest {
        system_stable: "You are Viwe.".into(),
        system_memory: "User's name: Kham.".into(),
        messages: vec![Msg::new(Role::User, "hi"), Msg::new(Role::Assistant, "hello"), Msg::new(Role::User, "ສະບາຍດີ")],
        max_tokens: 100,
        tools: Vec::new(),
    }
}

#[test]
fn ids_round_trip_and_api_providers_are_not_subscriptions() {
    for id in IDS {
        assert!(is_subscription(id));
    }
    for id in ["anthropic", "gemini", "ollama", "openai", "antigravity", ""] {
        assert!(!is_subscription(id), "{id}");
    }
}

#[test]
fn model_names_are_checked_before_they_reach_the_command_line() {
    assert_eq!(model_arg("default"), None);
    assert_eq!(model_arg("auto"), None);
    assert_eq!(model_arg("  "), None);
    assert_eq!(model_arg("opus"), Some("opus".into()));
    assert_eq!(model_arg("gpt-6-luna"), Some("gpt-6-luna".into()));
    assert_eq!(model_arg("a b"), None);
    assert_eq!(model_arg("x\" --dangerously-skip-permissions"), None);
    assert_eq!(model_arg("x&calc"), None);
}

#[test]
fn prompt_carries_persona_memory_and_the_chat_only_note() {
    let r = req();
    let sys = system_text(&r);
    assert!(sys.starts_with("You are Viwe."));
    assert!(sys.contains("Kham") && sys.contains(CHAT_ONLY_NOTE));
    let t = transcript(&r);
    assert!(t.contains("### User\nhi") && t.contains("### You\nhello") && t.contains("### User (now)\nສະບາຍດີ"));
    // Codex has no system-prompt flag: the system text leads stdin.
    assert!(stdin_text(Kind::CodexCli, &r).starts_with("<instructions>\nYou are Viwe."));
    assert!(!stdin_text(Kind::ClaudeCli, &r).contains("You are Viwe."));
}

#[test]
fn flags_switch_every_cli_tool_off_and_carry_no_user_text() {
    let f = RunFiles::in_dir(Path::new(r"C:\t\run"));
    let claude = args(Kind::ClaudeCli, "opus", &f);
    let pair = |a: &[String], k: &str| a.iter().position(|x| x == k).map(|i| a[i + 1].clone());
    assert_eq!(pair(&claude, "--tools").as_deref(), Some(""));
    assert_eq!(pair(&claude, "--disallowedTools").as_deref(), Some("mcp__*"));
    assert_eq!(pair(&claude, "--max-turns").as_deref(), Some("1"));
    assert_eq!(pair(&claude, "--model").as_deref(), Some("opus"));
    assert!(claude.contains(&"--strict-mcp-config".to_string()) && claude.contains(&"--safe-mode".to_string()));

    let gem = args(Kind::GeminiCli, "auto", &f);
    assert!(pair(&gem, "--policy").unwrap().ends_with("deny-all.toml"));
    assert!(!gem.contains(&"-m".to_string()), "auto = the CLI's own choice");
    assert!(!gem.iter().any(|a| a == "--yolo" || a == "yolo"));
    assert!(GEMINI_DENY_ALL.contains("toolName = \"*\"") && GEMINI_DENY_ALL.contains("decision = \"deny\""));
    assert_eq!(env(Kind::GeminiCli, &f)[0].0, "GEMINI_SYSTEM_MD");

    let codex = args(Kind::CodexCli, "default", &f);
    assert_eq!(pair(&codex, "--sandbox").as_deref(), Some("read-only"));
    for feat in ["shell_tool", "unified_exec", "code_mode_host", "multi_agent", "computer_use", "apps", "plugins"] {
        assert!(codex.windows(2).any(|w| w[0] == "--disable" && w[1] == feat), "{feat}");
    }
    assert_eq!(codex.last().map(String::as_str), Some("-"), "prompt from stdin");
    assert!(!codex.iter().any(|a| a.contains("dangerously")));
    for a in claude.iter().chain(&gem).chain(&codex) {
        assert!(!a.contains("Viwe") && !a.contains("ສະບາຍດີ"));
    }
}

// Lines below are real output (shortened) from codex-cli 0.159, Gemini CLI 0.65
// and the Claude Code stream-json format.

#[test]
fn codex_events() {
    let p = |l| parse_line(Kind::CodexCli, l);
    assert_eq!(p(r#"{"type":"item.completed","item":{"id":"item_1","type":"agent_message","text":"ສະບາຍດີ!"}}"#), Event::Text("ສະບາຍດີ!".into()));
    assert_eq!(p(r#"{"type":"item.completed","item":{"id":"item_0","type":"error","message":"Exceeded skills context budget."}}"#), Event::Ignore);
    assert_eq!(
        p(r#"{"type":"item.started","item":{"id":"item_2","type":"collab_tool_call","tool":"wait","status":"in_progress"}}"#),
        Event::Tool("collab_tool_call".into())
    );
    assert_eq!(p(r#"{"type":"item.started","item":{"type":"command_execution","command":"type x"}}"#), Event::Tool("command_execution".into()));
    assert_eq!(p(r#"{"type":"item.started","item":{"type":"mcp_tool_call"}}"#), Event::Tool("mcp_tool_call".into()));
    assert_eq!(p(r#"{"type":"item.started","item":{"type":"something_new"}}"#), Event::Tool("something_new".into()));
    assert!(matches!(
        p(r#"{"type":"turn.completed","usage":{"input_tokens":20207,"cached_input_tokens":7,"output_tokens":18}}"#),
        Event::Usage(Usage { input: 20200, cache_read: 7, output: 18, .. })
    ));
    assert_eq!(p(r#"{"type":"turn.failed","error":{"message":"You've hit your usage limit."}}"#), Event::Error("You've hit your usage limit.".into()));
    assert_eq!(p("not json"), Event::Ignore);
}

#[test]
fn gemini_events() {
    let p = |l| parse_line(Kind::GeminiCli, l);
    assert_eq!(p(r#"{"type":"message","role":"user","content":"secret prompt"}"#), Event::Ignore);
    assert_eq!(p(r#"{"type":"message","role":"assistant","content":"ສະ","delta":true}"#), Event::Text("ສະ".into()));
    assert_eq!(p(r#"{"type":"tool_use","tool_name":"read_file","parameters":{}}"#), Event::Tool("read_file".into()));
    assert!(matches!(
        p(r#"{"type":"result","status":"error","error":{"type":"unknown","message":"[API Error: 401]"}}"#),
        Event::Error(m) if m.contains("401")
    ));
}

#[test]
fn claude_events() {
    let p = |l| parse_line(Kind::ClaudeCli, l);
    assert_eq!(
        p(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"ໂອ"}}}"#),
        Event::Text("ໂອ".into())
    );
    assert_eq!(
        p(r#"{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","name":"Bash"}}}"#),
        Event::Tool("Bash".into())
    );
    assert_eq!(
        p(r#"{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"server_tool_use","name":"web_search"}}}"#),
        Event::Tool("web_search".into())
    );
    assert_eq!(p(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read"}]}}"#), Event::Tool("Read".into()));
    assert_eq!(p(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"hi"}]}}"#), Event::Ignore);
    assert_eq!(p(r#"{"type":"result","subtype":"success","is_error":false,"result":"hi"}"#), Event::Final("hi".into()));
    assert_eq!(p(r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in"}"#), Event::Error("Not logged in".into()));
}

#[test]
fn failures_are_sorted_into_plain_kinds() {
    assert!(classify(Kind::GeminiCli, "API key not valid. Please pass a valid API key.").starts_with("login|Gemini CLI|"));
    assert!(classify(Kind::ClaudeCli, "Not logged in · Please run /login").starts_with("login|"));
    assert!(classify(Kind::CodexCli, "You've hit your usage limit. Try again at 4:12 PM.").starts_with("limit|Codex|"));
    assert!(classify(Kind::CodexCli, "exit code: 2").starts_with("failed|"));
    assert_eq!(error_detail("tool", Kind::CodexCli, "a\nb"), "tool|Codex|a b");
}
