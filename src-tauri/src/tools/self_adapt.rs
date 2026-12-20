//! Miss Viwe's safe self-adaptation tools:
//! - Level 1 (`adjust_viwe`, `diagnose_viwe`): instant runtime self-control
//!   (compact mode, music tag toggle, voice mute/quiet, character scale/speed,
//!   and reading her own checkpoints/timing/eval health).
//! - Level 2 (`propose_self_fix`): dispatches her dev+test team to propose and
//!   verify code fixes for her own repo while keeping Immutable Core files locked.

use crate::brain::agents::workflow;
use crate::brain::commands::BrainState;
use crate::brain::mode;
use crate::settings;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager};

/// Immutable Core source files that self-fix workflows must never overwrite.
const IMMUTABLE_CORE_SUFFIXES: &[&str] = &[
    r"src-tauri\src\tools\mod.rs",
    r"src-tauri\src\tools\catalog.rs",
    r"src-tauri\src\tools\files.rs",
    r"src-tauri\src\tools\validate.rs",
    r"src-tauri\src\brain\secrets.rs",
];

pub fn is_immutable_core(path: &Path) -> bool {
    let norm = path.to_string_lossy().replace('/', "\\").to_lowercase();
    IMMUTABLE_CORE_SUFFIXES.iter().any(|s| norm.ends_with(s))
}

/// Level 1: adjust Miss Viwe's own UI, music tag, voice quiet mode, or character settings.
pub fn adjust_viwe(app: &AppHandle, input: &Value) -> Result<String, String> {
    let mut changes: Vec<String> = Vec::new();

    if let Some(show) = input.get("show_player").and_then(Value::as_bool) {
        settings::set_show_player(app.clone(), show)?;
        changes.push(if show { "show_player=on (ເປີດແທັກເພງ)" } else { "show_player=off (ປິດແທັກເພງ)" }.into());
    }

    if let Some(quiet) = input.get("quiet").and_then(Value::as_bool) {
        settings::set_quiet(app.clone(), quiet)?;
        changes.push(if quiet { "quiet=on (ປິດສຽງເວົ້າ)" } else { "quiet=off (ເປີດສຽງເວົ້າ)" }.into());
    }

    if let Some(compact) = input.get("compact").and_then(Value::as_bool) {
        let _ = app.emit("chat-compact-set", compact);
        changes.push(if compact { "compact=on (ຫຍໍ້ກ່ອງແຊັດ)" } else { "compact=off (ຂະຫຍາຍກ່ອງແຊັດ)" }.into());
    }

    let scale = input.get("scale").and_then(Value::as_f64).map(|v| v as f32);
    let speed = input.get("speed").and_then(Value::as_f64).map(|v| v as f32);
    let sunglasses = input.get("sunglasses").and_then(Value::as_bool);
    if scale.is_some() || speed.is_some() || sunglasses.is_some() {
        let mut ch = settings::character(app);
        if let Some(s) = scale {
            ch.scale = s.clamp(0.6, 1.6);
            changes.push(format!("scale={:.2}", ch.scale));
        }
        if let Some(sp) = speed {
            ch.speed = sp.clamp(0.5, 2.0);
            changes.push(format!("speed={:.2}", ch.speed));
        }
        if let Some(sg) = sunglasses {
            ch.sunglasses = sg;
            changes.push(format!("sunglasses={sg}"));
        }
        settings::character_save(app.clone(), ch)?;
    }

    if changes.is_empty() {
        return Err("specify at least one setting to adjust: show_player, quiet, compact, scale, speed, or sunglasses".into());
    }
    Ok(format!("Adjusted Miss Viwe settings: {}", changes.join(", ")))
}

/// Level 1: inspect Miss Viwe's own runtime health (settings, active brain,
/// interrupted checkpoints, recent timing/cutoffs, and team eval health).
pub fn diagnose_viwe(app: &AppHandle) -> Result<String, String> {
    let g = settings::general(app);
    let ch = settings::character(app);
    let brain = app.state::<BrainState>();
    let mem = brain.mem();
    let (tier, active_brain) = mode::active(app, &mem);
    let brain_desc = active_brain
        .map(|s| format!("{}/{}", s.provider, s.model))
        .unwrap_or_else(|| "not configured".into());

    let checkpoints = mem.list_checkpoints().unwrap_or_default();
    let cp_lines = if checkpoints.is_empty() {
        "none".to_string()
    } else {
        checkpoints
            .iter()
            .take(5)
            .map(|c| format!("- [{}] {} (last error: {})", c.kind, c.title, c.error))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let stats = mem.role_stats().unwrap_or_default();
    let stat_lines = if stats.is_empty() {
        "no team eval runs yet".to_string()
    } else {
        stats
            .iter()
            .map(|s| {
                format!(
                    "- agent-{}: {:.1}% pass ({}/{}, avg_fixes={:.2}){}",
                    s.agent_id,
                    s.success_rate,
                    s.passed_runs,
                    s.total_runs,
                    s.avg_fixes,
                    if s.needs_attention { " [NEEDS ATTENTION]" } else { "" }
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    // Last 5 timing entries (helps spot slow startups, timeouts, or cutoffs).
    let timing_tail = app
        .path()
        .app_data_dir()
        .ok()
        .and_then(|d| std::fs::read_to_string(d.join("timing.jsonl")).ok())
        .map(|raw| {
            let lines: Vec<&str> = raw.lines().rev().take(5).collect();
            lines.into_iter().rev().collect::<Vec<_>>().join("\n")
        })
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "no timing log yet".into());

    Ok(format!(
        "Miss Viwe Self-Diagnostics:\n\
         - Active brain ({tier:?}): {brain_desc}\n\
         - UI: show_player={}, quiet={}, scale={:.2}, speed={:.2}\n\
         - Interrupted checkpoints:\n{cp_lines}\n\
         - Team eval health:\n{stat_lines}\n\
         - Recent timing.jsonl (last 5):\n{timing_tail}",
        g.show_player, g.quiet, ch.scale, ch.speed
    ))
}

fn default_self_repo() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors() {
            if anc.join("src-tauri").join("Cargo.toml").is_file() && anc.join("package.json").is_file() {
                return Some(anc.to_path_buf());
            }
        }
    }
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        let candidate = home.join("Documents").join("Web_App").join("Miss_View");
        if candidate.join("src-tauri").join("Cargo.toml").is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Level 2: dispatch a guarded 2-step self-healing workflow (agent-dev -> agent-test)
/// to investigate and propose a tested fix in Miss Viwe's own repository.
pub fn propose_self_fix(app: &AppHandle, input: &Value) -> Result<String, String> {
    let issue = input.get("issue").and_then(Value::as_str).unwrap_or("").trim();
    if issue.chars().count() < 8 {
        return Err("describe the issue to fix clearly (at least 8 characters)".into());
    }
    let area = input.get("area").and_then(Value::as_str).unwrap_or("general").trim();
    let project_raw = input.get("project").and_then(Value::as_str).unwrap_or("").trim();
    let project = if !project_raw.is_empty() {
        project_raw.to_string()
    } else {
        default_self_repo()
            .ok_or_else(|| "could not locate Miss Viwe source folder; pass `project` with the full repo path".to_string())?
            .to_string_lossy()
            .into_owned()
    };

    let dev_brief = format!(
        "Investigate and fix this Miss Viwe issue (area: {area}):\n{issue}\n\n\
         Immutable Core Guardrails (STRICT):\n\
         - NEVER modify security/permission core files: tools/mod.rs, tools/catalog.rs, tools/files.rs, tools/validate.rs, brain/secrets.rs.\n\
         - NEVER weaken approval cards, emergency stop, or secret blocks.\n\
         - Read the relevant source files first, keep edits minimal and modular, and write/update unit tests."
    );
    let test_brief = format!(
        "Verify the proposed fix for Miss Viwe (area: {area}): {issue}\n\
         Run type-check, Vitest (`npm test`), and Rust tests (`cargo test --lib`) using run_check, \
         and confirm no Immutable Core guardrails were weakened."
    );

    let wf_input = json!({
        "title": format!("Self-Fix: {area}"),
        "steps": [
            {
                "agent": "dev",
                "title": format!("Fix {area}"),
                "brief": dev_brief,
                "project": project,
                "section": "documents",
                "save": true
            },
            {
                "agent": "test",
                "title": format!("Verify {area} fix"),
                "brief": test_brief,
                "project": project,
                "section": "documents",
                "save": true
            }
        ]
    });
    workflow::start_from_tool(app, &wf_input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn immutable_core_paths_are_protected() {
        assert!(is_immutable_core(Path::new(r"C:\Users\me\Miss_View\src-tauri\src\tools\mod.rs")));
        assert!(is_immutable_core(Path::new(r"C:/Users/me/Miss_View/src-tauri/src/tools/catalog.rs")));
        assert!(is_immutable_core(Path::new(r"C:\Users\me\Miss_View\src-tauri\src\brain\secrets.rs")));
        assert!(!is_immutable_core(Path::new(r"C:\Users\me\Miss_View\src\media\NowPlaying.tsx")));
        assert!(!is_immutable_core(Path::new(r"C:\Users\me\Miss_View\src\chat\ChatPanel.tsx")));
    }
}
