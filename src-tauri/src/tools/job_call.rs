//! Tool calls from the team's background jobs (brain::agents). Same rules
//! as Miss Viwe's own calls: the user's mode for each tool, a card for
//! "ask", every call logged. Differences: only the team's read-only tools
//! (agents::TEAM_TOOLS) and the final save; nothing touches the screen; the
//! questions aren't tied to a chat message; the card names who asks.

use super::{catalog, describe, exec, notes, AskDto, Answer, Mode, ToolState};
use crate::brain::agents::TEAM_TOOLS;
use crate::brain::{ToolCall, ToolResult};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;

/// A job may wait a while for the user (they may be away from the computer).
const JOB_ASK_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, PartialEq)]
enum Refusal {
    Off,
    Denied,
    Cancelled,
}

/// Run one of the team's tools for `who` (e.g. "ທີມຄົ້ນຄວ້າ").
pub async fn run(app: &AppHandle, who: &str, call: &ToolCall, cancel: &AtomicBool) -> ToolResult {
    let t = app.state::<ToolState>();
    let fail = |text: String| ToolResult { call_id: call.id.clone(), text, image: None, is_error: true };
    if !TEAM_TOOLS.contains(&call.name.as_str()) {
        return fail(format!("{} is not one of your tools. You can use: {}.", call.name, TEAM_TOOLS.join(", ")));
    }
    let Some(tool) = catalog::find(&call.name) else { return fail(format!("There is no tool called {}.", call.name)) };
    let input = match &call.input {
        Ok(v) => v.clone(),
        Err(raw) => return fail(format!("The arguments were not valid JSON: {}.", exec::truncate(raw, 200))),
    };
    if let Err(e) = catalog::validate(&(tool.schema)(), &input) {
        return fail(format!("Invalid arguments: {e}."));
    }
    let decision = match permit(app, who, tool, &input, cancel).await {
        Ok(d) => d,
        Err(r) => {
            t.log(json!({ "time": now(), "by": who, "tool": tool.name, "args": input, "decision": format!("{r:?}").to_lowercase() }));
            return fail(match r {
                Refusal::Off => "The user has turned this tool off.".into(),
                Refusal::Denied => "The user said no to this. Carry on without it.".into(),
                Refusal::Cancelled => "Stopped by the user.".into(),
            });
        }
    };
    let (app2, name, input2) = (app.clone(), tool.name, input.clone());
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let t = app2.state::<ToolState>();
        let ctx = exec::Ctx { app: &app2, local_time: "", last_shot: &t.last_shot };
        exec::run(name, &input2, &ctx)
    })
    .await
    .unwrap_or_else(|e| Err(format!("tool crashed: {e}")));
    match outcome {
        Ok(out) => {
            t.log(json!({ "time": now(), "by": who, "tool": tool.name, "args": input, "decision": decision, "ok": true, "result": exec::truncate(&out.text, 300) }));
            ToolResult { call_id: call.id.clone(), text: out.text, image: None, is_error: false }
        }
        Err(e) => {
            t.log(json!({ "time": now(), "by": who, "tool": tool.name, "args": input, "decision": decision, "ok": false, "error": e }));
            fail(e)
        }
    }
}

/// Why a finished job wasn't saved.
#[derive(Debug, PartialEq)]
pub enum SaveError {
    Denied,
    Cancelled,
    Failed(String),
}

/// Save a finished job as a note, after asking (save_note's own mode).
pub async fn save(app: &AppHandle, who: &str, section: &str, title: &str, content: &str, cancel: &AtomicBool) -> Result<PathBuf, SaveError> {
    let t = app.state::<ToolState>();
    let tool = catalog::find("save_note").ok_or_else(|| SaveError::Failed("save_note is missing".into()))?;
    let input = json!({ "section": section, "title": title, "content": content });
    let decision = match permit(app, who, tool, &input, cancel).await {
        Ok(d) => d,
        Err(Refusal::Cancelled) => return Err(SaveError::Cancelled),
        Err(r) => {
            t.log(json!({ "time": now(), "by": who, "tool": "save_note", "args": { "section": section, "title": title }, "decision": format!("{r:?}").to_lowercase() }));
            return Err(if r == Refusal::Off { SaveError::Failed("ການບັນທຶກໂນດຖືກປິດໄວ້ໃນ ສິດ".into()) } else { SaveError::Denied });
        }
    };
    let root = notes::root(app).map_err(SaveError::Failed)?;
    let local_time = chrono_free_local_time();
    let path = notes::save(&root, section, title, content, &local_time).map_err(SaveError::Failed)?;
    t.log(json!({ "time": now(), "by": who, "tool": "save_note", "args": { "section": section, "title": title }, "decision": decision, "ok": true, "result": path.display().to_string() }));
    crate::docs::wrote_by_team(app, &path);
    Ok(path)
}

/// The user's setting for this tool, and a card when it says "ask".
async fn permit(app: &AppHandle, who: &str, tool: &catalog::Tool, input: &Value, cancel: &AtomicBool) -> Result<&'static str, Refusal> {
    let mode = app.state::<ToolState>().settings.lock().unwrap().mode(tool);
    if cancel.load(Ordering::SeqCst) {
        return Err(Refusal::Cancelled);
    }
    match mode {
        Mode::Off => Err(Refusal::Off),
        Mode::Auto => Ok("auto"),
        Mode::Ask => match ask(app, who, tool, input, cancel).await {
            Answer::Deny if cancel.load(Ordering::SeqCst) => Err(Refusal::Cancelled),
            Answer::Deny => Err(Refusal::Denied),
            _ => Ok("allowed"),
        },
    }
}

/// The Allow / Deny card, labelled with who asks. Deny on timeout, stop or cancel.
async fn ask(app: &AppHandle, who: &str, tool: &catalog::Tool, input: &Value, cancel: &AtomicBool) -> Answer {
    let t = app.state::<ToolState>();
    let id = t.next_id.fetch_add(1, Ordering::SeqCst);
    let (tx, rx) = oneshot::channel();
    t.pending.lock().unwrap().insert(id, tx);
    t.job_asks.lock().unwrap().insert(id);
    let summary = card_summary(tool.name, input);
    let _ = app.emit(
        "tool-ask",
        AskDto {
            id,
            tool: tool.name.into(),
            label: format!("{who} · {}", tool.label),
            level: tool.level,
            summary,
            args: input.clone(),
            session_ok: false,
            steps: Vec::new(),
            warning: None,
        },
    );
    let watch = async {
        while !cancel.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    };
    let answer = tokio::select! {
        r = tokio::time::timeout(JOB_ASK_TIMEOUT, rx) => match r { Ok(Ok(a)) => a, _ => Answer::Deny },
        _ = watch => Answer::Deny,
    };
    t.pending.lock().unwrap().remove(&id);
    t.job_asks.lock().unwrap().remove(&id);
    let _ = app.emit("tool-ask-done", id);
    answer
}

/// The card's line: for a save, where it goes and how it starts.
fn card_summary(tool: &str, input: &Value) -> String {
    if tool != "save_note" {
        return describe(tool, input);
    }
    let s = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("");
    let folder = notes::SECTIONS.iter().find(|(k, _)| *k == s("section")).map_or(s("section"), |(_, f)| *f);
    let start: String = s("content").lines().filter(|l| !l.trim().is_empty()).take(3).collect::<Vec<_>>().join(" · ");
    format!("“{}” → Documents\\Miss Viwe\\{folder} · {}", s("title"), exec::truncate(&start, 140))
}

impl ToolState {
    /// A message ended: deny its open questions, not the team's.
    pub(super) fn deny_turn_pending(&self) {
        let jobs = self.job_asks.lock().unwrap().clone();
        let mut pending = self.pending.lock().unwrap();
        let ids: Vec<u64> = pending.keys().filter(|id| !jobs.contains(id)).copied().collect();
        for id in ids {
            if let Some(tx) = pending.remove(&id) {
                let _ = tx.send(Answer::Deny);
            }
        }
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Notes put the save time in their header; the UI's local time isn't at
/// hand in a background job, so this is the UTC time, marked as such.
fn chrono_free_local_time() -> String {
    let secs = now() as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = civil(days);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", rem / 3600, rem % 3600 / 60)
}

/// Days since 1970-01-01 to (year, month, day) (Howard Hinnant's algorithm).
fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_from_days() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_412), (2025, 11, 20));
        assert_eq!(civil(19_782), (2024, 2, 29));
    }

    #[test]
    fn the_save_card_says_where_and_how_it_starts() {
        let s = card_summary("save_note", &json!({ "section": "creative", "title": "ລົດຄັນສຸດທ້າຍ", "content": "# ລົດຄັນສຸດທ້າຍ\n\nLogline: ..." }));
        assert!(s.contains("ລົດຄັນສຸດທ້າຍ") && s.contains("ງານສ້າງສັນ") && s.contains("Logline"), "{s}");
        assert!(card_summary("fetch_url", &json!({ "url": "https://example.com" })).contains("https://example.com"));
    }
}
