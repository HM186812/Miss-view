//! Sign in, switch account and sign out of the monthly-plan CLIs, from
//! Settings → Brain. Each CLI does its own sign-in in the browser; Viwe only
//! starts its commands and reads whether it is signed in. No password or
//! token passes through Viwe, and its output is never shown as-is (it could
//! hold part of a key): only the fields below.

use super::agent_cli::{self, Kind};
use serde::Serialize;
use serde_json::Value;
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};
use tokio::io::{AsyncBufReadExt, BufReader};

/// A sign-in left open in the browser this long is given up.
const LOGIN_SECS: u64 = 600;
const QUICK_SECS: u64 = 30;

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct AccountStatus {
    pub installed: bool,
    pub logged_in: bool,
    /// "plan" (subscription), "api" (pay-per-use key), "other" or "none".
    pub method: String,
    pub email: Option<String>,
    pub plan: Option<String>,
}

#[derive(Default)]
pub struct LoginState {
    cancel: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

fn kind(provider: &str) -> Result<Kind, String> {
    Kind::from_id(provider).ok_or_else(|| format!("{provider} is not a monthly-plan brain"))
}

fn status_args(k: Kind) -> &'static [&'static str] {
    match k {
        Kind::Antigravity => &["models"],
        Kind::ClaudeCli => &["auth", "status"],
        Kind::CodexCli => &["login", "status"],
    }
}

fn login_args(k: Kind) -> &'static [&'static str] {
    match k {
        Kind::Antigravity => &[],
        Kind::ClaudeCli => &["auth", "login"],
        Kind::CodexCli => &["login"],
    }
}

fn logout_args(k: Kind) -> &'static [&'static str] {
    match k {
        Kind::Antigravity => &[],
        Kind::ClaudeCli => &["auth", "logout"],
        Kind::CodexCli => &["logout"],
    }
}

fn first_str(v: &Value, ptrs: &[&str]) -> Option<String> {
    ptrs.iter().find_map(|p| v.pointer(p).and_then(Value::as_str)).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// `claude auth status` (JSON; exit 0 = signed in). Only `authMethod` is
/// documented, so email and plan are read from the likely field names.
pub fn parse_claude(out: &str, ok: bool) -> AccountStatus {
    let v: Value = serde_json::from_str(out.trim()).unwrap_or_default();
    let method = match first_str(&v, &["/authMethod"]).as_deref() {
        Some("claude.ai") | Some("oauth_token") => "plan",
        Some("api_key") | Some("api_key_helper") => "api",
        Some("none") | None => "none",
        Some(_) => "other",
    };
    let logged_in = ok && method != "none";
    AccountStatus {
        installed: true,
        logged_in,
        method: if logged_in { method } else { "none" }.into(),
        email: first_str(&v, &["/email", "/emailAddress", "/account/email", "/account/emailAddress", "/user/email"]).filter(|_| logged_in),
        plan: first_str(&v, &["/subscriptionType", "/subscription", "/plan", "/account/subscriptionType"]).filter(|_| logged_in),
    }
}

/// `codex login status`: "Logged in using ChatGPT", "Logged in using an API
/// key - sk-…" or "Not logged in". Only the kind is kept, never the text.
pub fn parse_codex(out: &str) -> AccountStatus {
    let l = out.to_lowercase();
    let method = if l.contains("not logged in") || !l.contains("logged in") {
        "none"
    } else if l.contains("chatgpt") {
        "plan"
    } else if l.contains("api key") {
        "api"
    } else {
        "other"
    };
    AccountStatus { installed: true, logged_in: method != "none", method: method.into(), email: None, plan: None }
}

/// `%USERPROFILE%\.gemini\google_accounts.json` (`{"active": "user@gmail.com"}`).
pub fn parse_agy_accounts(json_text: &str) -> AccountStatus {
    let v: Value = serde_json::from_str(json_text.trim()).unwrap_or_default();
    match first_str(&v, &["/active"]) {
        Some(email) => AccountStatus {
            installed: true,
            logged_in: true,
            method: "plan".into(),
            email: Some(email),
            plan: Some("Antigravity".into()),
        },
        None => AccountStatus { installed: true, method: "none".into(), ..Default::default() },
    }
}

/// The first web address in a line (the sign-in page, if the browser didn't open).
pub fn find_url(line: &str) -> Option<String> {
    let start = line.find("https://")?;
    let url: String = line[start..].chars().take_while(|c| !c.is_whitespace() && !"\"'<>)]".contains(*c)).collect();
    (url.len() > "https://".len()).then_some(url)
}

fn command(k: Kind, args: &[&str]) -> Result<tokio::process::Command, String> {
    let (program, mut pre) = agent_cli::program(k).ok_or("not installed")?;
    pre.extend(args.iter().map(|s| s.to_string()));
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(pre).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    Ok(cmd)
}

/// Run a short command: (exit ok, stdout, stderr).
async fn quick(k: Kind, args: &[&str]) -> Result<(bool, String, String), String> {
    let out = tokio::time::timeout(Duration::from_secs(QUICK_SECS), command(k, args)?.output())
        .await
        .map_err(|_| "ບໍ່ຕອບພາຍໃນ 30 ວິ".to_string())?
        .map_err(|e| e.to_string())?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    Ok((out.status.success(), text(&out.stdout), text(&out.stderr)))
}

async fn status(k: Kind) -> AccountStatus {
    if agent_cli::program(k).is_none() {
        return AccountStatus { method: "none".into(), ..Default::default() };
    }
    if k == Kind::Antigravity {
        let Some(home) = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from) else {
            return AccountStatus { installed: true, method: "none".into(), ..Default::default() };
        };
        let gemini_dir = home.join(".gemini");
        if let Ok(text) = std::fs::read_to_string(gemini_dir.join("google_accounts.json")) {
            let s = parse_agy_accounts(&text);
            if s.logged_in {
                return s;
            }
        }
        if gemini_dir.join("antigravity-cli").join("installation_id").is_file() {
            return AccountStatus {
                installed: true,
                logged_in: true,
                method: "plan".into(),
                email: None,
                plan: Some("Antigravity".into()),
            };
        }
        return AccountStatus { installed: true, method: "none".into(), ..Default::default() };
    }
    match quick(k, status_args(k)).await {
        Ok((ok, out, err)) => match k {
            Kind::Antigravity => AccountStatus { installed: true, method: "none".into(), ..Default::default() },
            Kind::ClaudeCli => parse_claude(&out, ok),
            // Codex may print it on either stream.
            Kind::CodexCli => parse_codex(&format!("{out}\n{err}")),
        },
        Err(e) => {
            eprintln!("{} status: {e}", k.name());
            AccountStatus { installed: true, method: "none".into(), ..Default::default() }
        }
    }
}

#[tauri::command]
pub async fn plan_account(provider: String) -> Result<AccountStatus, String> {
    Ok(status(kind(&provider)?).await)
}

/// Start the CLI's own sign-in (it opens the browser) and wait for it to
/// finish. Emits `plan-login-url` with the sign-in page, in case the browser
/// didn't open.
#[tauri::command]
pub async fn plan_login(app: AppHandle, state: State<'_, LoginState>, provider: String) -> Result<AccountStatus, String> {
    let k = kind(&provider)?;
    if k == Kind::Antigravity {
        return Err("ກະລຸນາ login ຫຼື ປ່ຽນບັນຊີຜ່ານແອັບ Antigravity (ຫຼື ພິມ agy ໃນ terminal)".into());
    }
    let mut child = command(k, login_args(k))?.spawn().map_err(|e| e.to_string())?;
    let (tx, mut rx) = tokio::sync::oneshot::channel();
    if let Ok(mut c) = state.cancel.lock() {
        *c = Some(tx);
    }
    // The page address may come on either stream.
    for stream in [child.stdout.take().map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
        child.stderr.take().map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>)]
    .into_iter()
    .flatten()
    {
        let app = app.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stream).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(url) = find_url(&line) {
                    let _ = app.emit("plan-login-url", url);
                }
            }
        });
    }
    let outcome = tokio::select! {
        r = tokio::time::timeout(Duration::from_secs(LOGIN_SECS), child.wait()) => match r {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => Err("ໝົດເວລາ: ບໍ່ໄດ້ login ພາຍໃນ 10 ນາທີ".to_string()),
        },
        _ = &mut rx => Err("ຍົກເລີກແລ້ວ".to_string()),
    };
    let _ = child.kill().await;
    if let Ok(mut c) = state.cancel.lock() {
        c.take();
    }
    outcome?;
    Ok(status(k).await)
}

#[tauri::command]
pub fn plan_login_cancel(state: State<'_, LoginState>) {
    if let Some(tx) = state.cancel.lock().ok().and_then(|mut c| c.take()) {
        let _ = tx.send(());
    }
}

#[tauri::command]
pub async fn plan_logout(provider: String) -> Result<AccountStatus, String> {
    let k = kind(&provider)?;
    if k == Kind::Antigravity {
        return Err("ກະລຸນາອອກຈາກລະບົບຜ່ານແອັບ Antigravity".into());
    }
    quick(k, logout_args(k)).await?;
    Ok(status(k).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_status_json() {
        let s = parse_claude(r#"{"loggedIn":true,"authMethod":"claude.ai","email":"a@b.c","subscriptionType":"max"}"#, true);
        assert_eq!((s.logged_in, s.method.as_str(), s.email.as_deref(), s.plan.as_deref()), (true, "plan", Some("a@b.c"), Some("max")));
        let api = parse_claude(r#"{"authMethod":"api_key"}"#, true);
        assert_eq!((api.logged_in, api.method.as_str()), (true, "api"));
        let none = parse_claude(r#"{"authMethod":"none","email":"old@x.y"}"#, false);
        assert_eq!((none.logged_in, none.method.as_str(), none.email), (false, "none", None));
        assert!(!parse_claude("not json", true).logged_in);
        assert_eq!(parse_claude(r#"{"authMethod":"claude.ai","account":{"email":"n@e.st"}}"#, true).email.as_deref(), Some("n@e.st"));
    }

    #[test]
    fn codex_status_text_never_kept() {
        assert_eq!(parse_codex("Logged in using ChatGPT\n").method, "plan");
        let api = parse_codex("Logged in using an API key - sk-proj-***abcd\n");
        assert_eq!((api.method.as_str(), api.email, api.plan), ("api", None, None));
        assert!(!parse_codex("Not logged in\n").logged_in);
        assert!(!parse_codex("").logged_in);
    }

    #[test]
    fn sign_in_page_is_found_in_a_line() {
        assert_eq!(
            find_url("If the browser didn't open, visit: https://auth.openai.com/oauth/authorize?a=1&b=2 then wait").as_deref(),
            Some("https://auth.openai.com/oauth/authorize?a=1&b=2")
        );
        assert_eq!(find_url("open \"https://claude.ai/oauth?x=y\"").as_deref(), Some("https://claude.ai/oauth?x=y"));
        assert_eq!(find_url("no link here"), None);
        assert_eq!(find_url("https://"), None);
    }

    #[test]
    fn only_plan_brains_have_accounts() {
        assert!(kind("antigravity").is_ok() && kind("claude-cli").is_ok() && kind("codex-cli").is_ok());
        assert!(kind("gemini").is_err() && kind("gemini-cli").is_err());
        assert_eq!(login_args(Kind::ClaudeCli), &["auth", "login"]);
        assert_eq!(logout_args(Kind::CodexCli), &["logout"]);
    }

    #[test]
    fn agy_accounts_json() {
        let s = parse_agy_accounts(r#"{"active":"bham1669@gmail.com","old":["x@y.z"]}"#);
        assert_eq!((s.installed, s.logged_in, s.method.as_str(), s.email.as_deref(), s.plan.as_deref()), (true, true, "plan", Some("bham1669@gmail.com"), Some("Antigravity")));
        assert!(!parse_agy_accounts("{}").logged_in);
    }

    /// Reads the real Codex sign-in state (changes nothing):
    /// cargo test --lib real_codex_account -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_codex_account() {
        let s = tauri::async_runtime::block_on(status(Kind::CodexCli));
        println!("{s:?}");
        assert!(s.installed);
    }
}
