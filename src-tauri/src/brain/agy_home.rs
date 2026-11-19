//! Antigravity runs in a clean home folder of its own.
//!
//! The user's `~/.gemini` holds their MCP servers, plugins and hooks. Started
//! from there, `agy` launched every one of them on each message (npx, PowerShell,
//! Flutter's dart server…): seconds of delay and console windows flashing up,
//! and none of it is wanted, since its own tools are off anyway. So Miss Viwe
//! points HOME/USERPROFILE at `%LOCALAPPDATA%\com.missviwe.app\agy-home`, which
//! holds only the sign-in files (copied when the user's copy is newer) and a
//! settings.json that just picks the sign-in type.

use std::path::{Path, PathBuf};

/// Sign-in files copied from the user's `~/.gemini`.
const AUTH_FILES: &[&str] = &["oauth_creds.json", "google_accounts.json", "installation_id"];
/// No MCP servers, plugins or hooks: only how to sign in.
const SETTINGS: &str = "{\"security\":{\"auth\":{\"selectedType\":\"oauth-personal\"}}}\n";

/// The clean home, ready to use, or None (then `agy` runs as before).
pub fn prepare() -> Option<PathBuf> {
    let real = PathBuf::from(std::env::var_os("USERPROFILE")?).join(".gemini");
    let home = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("com.missviwe.app").join("agy-home");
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

fn prepare_in(real: &Path, home: &Path) -> std::io::Result<()> {
    let g = home.join(".gemini");
    std::fs::create_dir_all(&g)?;
    for f in AUTH_FILES {
        let (src, dst) = (real.join(f), g.join(f));
        if src.is_file() && newer(&src, &dst) {
            std::fs::copy(&src, &dst)?;
        }
    }
    let settings = g.join("settings.json");
    if std::fs::read_to_string(&settings).ok().as_deref() != Some(SETTINGS) {
        std::fs::write(&settings, SETTINGS)?;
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
    fn env_points_both_home_variables_at_it() {
        let e = env(Path::new("C:\\x"));
        assert!(e.contains(&("USERPROFILE".into(), "C:\\x".into())));
        assert!(e.contains(&("HOME".into(), "C:\\x".into())));
    }
}
