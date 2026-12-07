//! Antigravity runs in a clean home folder of its own.
//!
//! The user's `~/.gemini` holds their MCP servers, plugins and hooks. Started
//! from there, `agy` launched every one of them on each message (npx, PowerShell,
//! Flutter's dart server…): seconds of delay and console windows flashing up,
//! and none of it is wanted, since its own tools are off anyway. So Miss Viwe
//! points HOME/USERPROFILE at `%LOCALAPPDATA%\com.missviwe.app\agy-home`, which
//! holds only the sign-in files (copied when the user's copy is newer or when
//! the active Google account changed) and a settings.json that just picks the
//! sign-in type.

use serde_json::Value;
use std::path::{Path, PathBuf};

/// Sign-in files copied from the user's `~/.gemini`.
const AUTH_FILES: &[&str] = &["oauth_creds.json", "google_accounts.json", "installation_id"];
/// Marker file written when the user explicitly signs out inside Miss Viwe so
/// `prepare()` does not immediately re-copy the old account from `~/.gemini`.
const LOGGED_OUT_MARKER: &str = ".missviwe_logged_out";
/// No MCP servers, plugins or hooks: only how to sign in.
const SETTINGS: &str = "{\"security\":{\"auth\":{\"selectedType\":\"oauth-personal\"}}}\n";

/// Path to Miss Viwe's isolated Antigravity home folder.
pub fn home_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("com.missviwe.app").join("agy-home"))
}

/// The clean home, ready to use, or None (then `agy` runs as before).
pub fn prepare() -> Option<PathBuf> {
    let real = PathBuf::from(std::env::var_os("USERPROFILE")?).join(".gemini");
    let home = home_dir()?;
    match prepare_in(&real, &home) {
        Ok(()) => Some(home),
        Err(e) => {
            eprintln!("Antigravity clean home not ready ({e}); using the normal one");
            None
        }
    }
}

/// Environment for `agy` started in `home`.
pub fn env(home: &Path) -> Vec<(String, String)> {
    let h = home.to_string_lossy().into_owned();
    vec![("USERPROFILE".into(), h.clone()), ("HOME".into(), h)]
}

/// True if the user explicitly signed out of Antigravity inside Miss Viwe.
pub fn is_logged_out() -> bool {
    home_dir().is_some_and(|h| h.join(".gemini").join(LOGGED_OUT_MARKER).is_file())
}

/// Remove cached Google OAuth credentials from Miss Viwe's clean home and mark
/// it signed out (or ready for a fresh login when `mark_logged_out` is false).
pub fn clear_auth(mark_logged_out: bool) -> std::io::Result<PathBuf> {
    let home = home_dir().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "LOCALAPPDATA not set"))?;
    clear_auth_in(&home, mark_logged_out)?;
    Ok(home)
}

/// Clear the logged-out marker after a fresh sign-in succeeds in `agy-home`.
pub fn clear_logged_out_marker() {
    if let Some(home) = home_dir() {
        let _ = std::fs::remove_file(home.join(".gemini").join(LOGGED_OUT_MARKER));
    }
}

/// Read the OAuth token to revoke (refresh_token preferred, else access_token)
/// from `agy-home` (or `~/.gemini` if `agy-home` has none). Never logged.
pub fn current_oauth_token() -> Option<String> {
    let candidates = [
        home_dir().map(|h| h.join(".gemini").join("oauth_creds.json")),
        std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join(".gemini").join("oauth_creds.json")),
    ];
    for path in candidates.into_iter().flatten() {
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Some(tok) = extract_revoke_token(&text) {
                return Some(tok);
            }
        }
    }
    None
}

pub fn extract_revoke_token(json_text: &str) -> Option<String> {
    let v: Value = serde_json::from_str(json_text.trim()).ok()?;
    for key in ["refresh_token", "access_token"] {
        if let Some(t) = v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            return Some(t.to_string());
        }
    }
    None
}

fn clear_auth_in(home: &Path, mark_logged_out: bool) -> std::io::Result<()> {
    let g = home.join(".gemini");
    std::fs::create_dir_all(&g)?;
    for f in AUTH_FILES {
        let p = g.join(f);
        if p.is_file() {
            let _ = std::fs::remove_file(p);
        }
    }
    let marker = g.join(LOGGED_OUT_MARKER);
    if mark_logged_out {
        std::fs::write(&marker, "1")?;
    } else if marker.is_file() {
        let _ = std::fs::remove_file(&marker);
    }
    let settings = g.join("settings.json");
    if std::fs::read_to_string(&settings).ok().as_deref() != Some(SETTINGS) {
        std::fs::write(&settings, SETTINGS)?;
    }
    Ok(())
}

fn active_email(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("google_accounts.json")).ok()?;
    let v: Value = serde_json::from_str(text.trim()).ok()?;
    v.get("active").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn prepare_in(real: &Path, home: &Path) -> std::io::Result<()> {
    let g = home.join(".gemini");
    std::fs::create_dir_all(&g)?;
    let settings = g.join("settings.json");
    if std::fs::read_to_string(&settings).ok().as_deref() != Some(SETTINGS) {
        std::fs::write(&settings, SETTINGS)?;
    }
    // If the user explicitly logged out in Miss Viwe, keep the clean home empty
    // until they sign in again (so the old ~/.gemini account isn't copied back).
    if g.join(LOGGED_OUT_MARKER).is_file() {
        return Ok(());
    }
    // If the user switched Google accounts in ~/.gemini (newer google_accounts.json
    // with a different active email), force-sync all auth files even if agy-home's
    // old oauth_creds.json had a more recent refresh mtime.
    let real_acct = real.join("google_accounts.json");
    let dst_acct = g.join("google_accounts.json");
    let account_switched = real_acct.is_file()
        && newer(&real_acct, &dst_acct)
        && active_email(real) != active_email(&g);

    for f in AUTH_FILES {
        let (src, dst) = (real.join(f), g.join(f));
        if src.is_file() && (account_switched || newer(&src, &dst)) {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

/// `src` is newer than `dst` (or `dst` is missing). A token `agy` refreshed in
/// the clean home is newer, so the user's older copy doesn't overwrite it.
fn newer(src: &Path, dst: &Path) -> bool {
    let m = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    match (m(src), m(dst)) {
        (_, None) => true,
        (Some(s), Some(d)) => s > d,
        (None, Some(_)) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("viwe-agy-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn only_sign_in_files_and_plain_settings_are_set_up() {
        let (real, home) = (temp("real"), temp("home"));
        std::fs::write(real.join("oauth_creds.json"), "creds").unwrap();
        std::fs::write(real.join("settings.json"), "{\"hooks\":{}}").unwrap();
        std::fs::create_dir_all(real.join("config")).unwrap();
        std::fs::write(real.join("config").join("mcp_config.json"), "{}").unwrap();

        prepare_in(&real, &home).unwrap();
        let g = home.join(".gemini");
        assert_eq!(std::fs::read_to_string(g.join("oauth_creds.json")).unwrap(), "creds");
        assert_eq!(std::fs::read_to_string(g.join("settings.json")).unwrap(), SETTINGS);
        assert!(!g.join("config").exists(), "no MCP servers or plugins");
        assert!(!g.join("google_accounts.json").exists(), "missing files are skipped");

        let _ = std::fs::remove_dir_all(&real);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_refreshed_token_in_the_clean_home_is_kept() {
        let (real, home) = (temp("real2"), temp("home2"));
        std::fs::write(real.join("oauth_creds.json"), "old").unwrap();
        prepare_in(&real, &home).unwrap();
        // agy refreshes the token later, in the clean home.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(home.join(".gemini").join("oauth_creds.json"), "refreshed").unwrap();

        prepare_in(&real, &home).unwrap();
        assert_eq!(std::fs::read_to_string(home.join(".gemini").join("oauth_creds.json")).unwrap(), "refreshed");

        let _ = std::fs::remove_dir_all(&real);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn clear_auth_blocks_recopy_and_account_switch_overwrites_stale_token() {
        let (real, home) = (temp("real3"), temp("home3"));
        std::fs::write(real.join("oauth_creds.json"), "acctA-token").unwrap();
        std::fs::write(real.join("google_accounts.json"), r#"{"active":"a@gmail.com"}"#).unwrap();
        prepare_in(&real, &home).unwrap();

        // Logout inside Miss Viwe: clears creds and prevents re-copying acctA.
        clear_auth_in(&home, true).unwrap();
        prepare_in(&real, &home).unwrap();
        assert!(!home.join(".gemini").join("oauth_creds.json").exists());

        // Clear marker and simulate switching to acctB in real ~/.gemini even when home had a newer token.
        clear_auth_in(&home, false).unwrap();
        prepare_in(&real, &home).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(home.join(".gemini").join("oauth_creds.json"), "acctA-refreshed").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(real.join("google_accounts.json"), r#"{"active":"b@gmail.com"}"#).unwrap();
        std::fs::write(real.join("oauth_creds.json"), "acctB-token").unwrap();

        prepare_in(&real, &home).unwrap();
        assert_eq!(std::fs::read_to_string(home.join(".gemini").join("oauth_creds.json")).unwrap(), "acctB-token");

        let _ = std::fs::remove_dir_all(&real);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn extracts_refresh_or_access_token_for_revoke() {
        assert_eq!(extract_revoke_token(r#"{"refresh_token":"rt1","access_token":"at1"}"#).as_deref(), Some("rt1"));
        assert_eq!(extract_revoke_token(r#"{"access_token":"at2"}"#).as_deref(), Some("at2"));
        assert_eq!(extract_revoke_token("{}"), None);
    }

    #[test]
    fn env_points_both_home_variables_at_it() {
        let e = env(Path::new("C:\\x"));
        assert!(e.contains(&("USERPROFILE".into(), "C:\\x".into())));
        assert!(e.contains(&("HOME".into(), "C:\\x".into())));
    }
}
