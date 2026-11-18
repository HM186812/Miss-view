//! Chat history in SQLite, a rolling summary of older messages, settings,
//! and memories.md (a plain file the user can read and edit).

use super::{Msg, Role, Settings};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};

/// How many recent messages are sent with each request.
pub const WINDOW: usize = 20;
/// Summarize once this many messages have slid out of the window unsummarized.
pub const SUMMARY_BATCH: usize = 10;

const MEMORIES_TEMPLATE: &str = "# Memories\n\n\
Things Miss Viwe should always remember about you. Edit freely: one fact per line.\n\
ສິ່ງທີ່ຢາກໃຫ້ Miss Viwe ຈື່ໄວ້ສະເໝີ. ແກ້ໄຂໄດ້ຕາມໃຈ, ໜຶ່ງແຖວຕໍ່ໜຶ່ງເລື່ອງ.\n\n\
- \n";

pub struct Memory {
    db: Connection,
    memories_path: PathBuf,
}

fn role_str(r: Role) -> &'static str {
    match r {
        Role::User => "user",
        Role::Assistant => "assistant",
    }
}

fn parse_role(s: &str) -> Role {
    if s == "assistant" {
        Role::Assistant
    } else {
        Role::User
    }
}

/// A saved reply without the "(actions: …)" note that commands.rs appends.
fn without_actions(saved: &str) -> String {
    match saved.rfind("(actions: ") {
        Some(i) if saved.trim_end().ends_with(')') => saved[..i].trim().to_string(),
        _ => saved.trim().to_string(),
    }
}

impl Memory {
    pub fn open(dir: &Path) -> rusqlite::Result<Self> {
        let _ = std::fs::create_dir_all(dir);
        let db = Connection::open(dir.join("memory.db"))?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS messages (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 role TEXT NOT NULL,
                 content TEXT NOT NULL,
                 created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
             );
             CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS usage (
                 ts INTEGER NOT NULL, provider TEXT NOT NULL, model TEXT NOT NULL,
                 input INTEGER NOT NULL, output INTEGER NOT NULL,
                 cache_read INTEGER NOT NULL, cache_write INTEGER NOT NULL
             );",
        )?;
        Ok(Self { db, memories_path: dir.join("memories.md") })
    }

    #[cfg(test)]
    pub fn in_memory(dir: &Path) -> Self {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE messages (id INTEGER PRIMARY KEY AUTOINCREMENT, role TEXT NOT NULL,
               content TEXT NOT NULL, created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);
             CREATE TABLE kv (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE usage (ts INTEGER NOT NULL, provider TEXT NOT NULL, model TEXT NOT NULL,
               input INTEGER NOT NULL, output INTEGER NOT NULL, cache_read INTEGER NOT NULL, cache_write INTEGER NOT NULL);",
        )
        .unwrap();
        Self { db, memories_path: dir.join("memories.md") }
    }

    // ---------------------------------------------------------------- kv

    fn get_kv(&self, key: &str) -> Option<String> {
        self.db
            .query_row("SELECT value FROM kv WHERE key = ?1", [key], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    fn set_kv(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        self.db.execute(
            "INSERT INTO kv (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Brain settings from before they moved to the settings store (read once to migrate).
    pub fn settings(&self) -> Option<Settings> {
        self.get_kv("settings").and_then(|s| serde_json::from_str(&s).ok())
    }

    // ---------------------------------------------------------------- messages

    pub fn add(&self, role: Role, content: &str) -> rusqlite::Result<()> {
        self.db.execute(
            "INSERT INTO messages (role, content) VALUES (?1, ?2)",
            params![role_str(role), content],
        )?;
        Ok(())
    }

    /// The last `WINDOW` messages, oldest first, starting with a user message.
    pub fn recent(&self) -> rusqlite::Result<Vec<Msg>> {
        self.recent_n(WINDOW)
    }

    /// The last `n` messages, oldest first, starting with a user message.
    pub fn recent_n(&self, n: usize) -> rusqlite::Result<Vec<Msg>> {
        let mut stmt = self
            .db
            .prepare("SELECT role, content FROM messages ORDER BY id DESC LIMIT ?1")?;
        let mut msgs: Vec<Msg> = stmt
            .query_map([n as i64], |r| {
                Ok(Msg::new(parse_role(&r.get::<_, String>(0)?), r.get::<_, String>(1)?))
            })?
            .collect::<Result<_, _>>()?;
        msgs.reverse();
        let first_user = msgs.iter().position(|m| m.role == Role::User).unwrap_or(msgs.len());
        Ok(msgs.split_off(first_user))
    }

    pub fn last_reply(&self) -> Option<String> {
        // The "(actions: …)" note is for the model, not for her opening bubble;
        // a turn that was only tools falls back to the last thing she said.
        let mut st = self
            .db
            .prepare("SELECT content FROM messages WHERE role = 'assistant' ORDER BY id DESC LIMIT 10")
            .ok()?;
        let rows: Vec<String> = st.query_map([], |r| r.get(0)).ok()?.flatten().collect();
        rows.iter().map(|c| without_actions(c)).find(|c| !c.is_empty())
    }

    /// Record one request's tokens (and drop rows older than 120 days).
    pub fn add_usage(&self, provider: &str, model: &str, u: &super::usage::Usage) -> rusqlite::Result<()> {
        let now = super::usage::now_secs() as i64;
        self.db.execute(
            "INSERT INTO usage (ts, provider, model, input, output, cache_read, cache_write) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            rusqlite::params![now, provider, model, u.input as i64, u.output as i64, u.cache_read as i64, u.cache_write as i64],
        )?;
        self.db.execute("DELETE FROM usage WHERE ts < ?1", [now - 120 * 86_400])?;
        Ok(())
    }

    /// Requests since `since` (unix seconds): (ts, provider, model, usage).
    pub fn usage_since(&self, since: i64) -> rusqlite::Result<Vec<(i64, String, String, super::usage::Usage)>> {
        let mut st = self.db.prepare(
            "SELECT ts, provider, model, input, output, cache_read, cache_write FROM usage WHERE ts >= ?1 ORDER BY ts",
        )?;
        let rows = st.query_map([since], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                super::usage::Usage {
                    input: r.get::<_, i64>(3)? as u64,
                    output: r.get::<_, i64>(4)? as u64,
                    cache_read: r.get::<_, i64>(5)? as u64,
                    cache_write: r.get::<_, i64>(6)? as u64,
                },
            ))
        })?;
        rows.collect()
    }

    pub fn message_count(&self) -> rusqlite::Result<usize> {
        self.db.query_row("SELECT COUNT(*) FROM messages", [], |r| r.get::<_, i64>(0)).map(|n| n as usize)
    }

    pub fn clear(&self) -> rusqlite::Result<()> {
        self.db
            .execute_batch("DELETE FROM messages; DELETE FROM kv WHERE key IN ('summary', 'summary_upto');")
    }

    // ---------------------------------------------------------------- summary

    pub fn summary(&self) -> String {
        self.get_kv("summary").unwrap_or_default()
    }

    /// Messages that have left the window but aren't in the summary yet,
    /// with the id of the last one. None until there are enough of them.
    pub fn due_for_summary(&self) -> rusqlite::Result<Option<(Vec<Msg>, i64)>> {
        let upto: i64 = self.get_kv("summary_upto").and_then(|s| s.parse().ok()).unwrap_or(0);
        let mut stmt = self.db.prepare(
            "SELECT id, role, content FROM messages WHERE id > ?1 AND id NOT IN
               (SELECT id FROM messages ORDER BY id DESC LIMIT ?2)
             ORDER BY id",
        )?;
        let rows: Vec<(i64, Msg)> = stmt
            .query_map(params![upto, WINDOW as i64], |r| {
                Ok((r.get(0)?, Msg::new(parse_role(&r.get::<_, String>(1)?), r.get::<_, String>(2)?)))
            })?
            .collect::<Result<_, _>>()?;
        if rows.len() < SUMMARY_BATCH {
            return Ok(None);
        }
        let last = rows.last().map(|(id, _)| *id).unwrap_or(upto);
        Ok(Some((rows.into_iter().map(|(_, m)| m).collect(), last)))
    }

    pub fn set_summary(&self, text: &str, upto: i64) -> rusqlite::Result<()> {
        self.set_kv("summary", text)?;
        self.set_kv("summary_upto", &upto.to_string())
    }

    // ---------------------------------------------------------------- memories.md

    pub fn memories_path(&self) -> &Path {
        &self.memories_path
    }

    /// The app's data folder (memories.md, personality.md live here).
    pub fn dir(&self) -> &Path {
        self.memories_path.parent().unwrap_or(Path::new("."))
    }

    /// Create memories.md from the template if it doesn't exist.
    pub fn ensure_memories_file(&self) -> std::io::Result<()> {
        if !self.memories_path.exists() {
            std::fs::write(&self.memories_path, MEMORIES_TEMPLATE)?;
        }
        Ok(())
    }

    /// The user's memories, or empty if the file is missing or still the bare template.
    pub fn memories(&self) -> String {
        let text = std::fs::read_to_string(&self.memories_path).unwrap_or_default();
        if text.trim() == MEMORIES_TEMPLATE.trim() {
            String::new()
        } else {
            text.trim().to_string()
        }
    }
}

/// Longest single memory line.
pub const FACT_MAX: usize = 300;

/// Add one fact to memories.md as a "- " line (the remember tool).
pub fn remember(path: &Path, fact: &str) -> Result<String, String> {
    let fact = fact.split_whitespace().collect::<Vec<_>>().join(" ");
    let fact = fact.trim_start_matches(['-', '*', ' ']).trim();
    if fact.is_empty() {
        return Err("nothing to remember".into());
    }
    if fact.chars().count() > FACT_MAX {
        return Err(format!("too long: keep a memory under {FACT_MAX} characters"));
    }
    let mut text = std::fs::read_to_string(path).unwrap_or_else(|_| MEMORIES_TEMPLATE.to_string());
    if text.lines().any(|l| l.trim_start_matches(['-', '*', ' ']).trim().eq_ignore_ascii_case(fact)) {
        return Ok(format!("already remembered: {fact}"));
    }
    // Drop the template's empty "- " placeholder line.
    let lines: Vec<&str> = text.lines().filter(|l| l.trim() != "-").collect();
    text = lines.join("\n");
    text = format!("{}\n- {fact}\n", text.trim_end());
    std::fs::write(path, text).map_err(|e| format!("could not save the memory: {e}"))?;
    Ok(format!("remembered: {fact}"))
}

/// The fact lines of memories.md ("- …" or "* …"), without the marker.
pub fn facts(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| l.starts_with('-') || l.starts_with('*'))
        .map(|l| l.trim_start_matches(['-', '*']).trim().to_string())
        .filter(|f| !f.is_empty())
        .collect()
}

/// Remove one fact, matched exactly (Settings → ຄວາມຈຳ).
pub fn remove_fact(path: &Path, fact: &str) -> Result<(), String> {
    let old = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut removed = false;
    let kept: Vec<&str> = old
        .lines()
        .filter(|l| {
            let t = l.trim();
            let is_it = !removed && (t.starts_with('-') || t.starts_with('*')) && t.trim_start_matches(['-', '*']).trim() == fact.trim();
            removed |= is_it;
            !is_it
        })
        .collect();
    if !removed {
        return Err("that memory is not there any more".into());
    }
    std::fs::write(path, format!("{}\n", kept.join("\n").trim_end())).map_err(|e| e.to_string())
}

/// Start memories.md over from the template; the old file goes to the
/// Recycle Bin so a wrong click can be undone.
pub fn erase(path: &Path) -> Result<(), String> {
    if path.exists() {
        trash::delete(path).map_err(|e| format!("could not move memories.md to the Recycle Bin: {e}"))?;
    }
    std::fs::write(path, MEMORIES_TEMPLATE).map_err(|e| e.to_string())
}

/// Remove the memory lines containing `text` (the forget tool).
pub fn forget(path: &Path, text: &str) -> Result<String, String> {
    let needle = text.trim().to_lowercase();
    if needle.chars().count() < 2 {
        return Err("say which memory to forget".into());
    }
    let old = std::fs::read_to_string(path).unwrap_or_default();
    let mut gone = Vec::new();
    let kept: Vec<&str> = old
        .lines()
        .filter(|l| {
            let is_fact = l.trim_start().starts_with('-') || l.trim_start().starts_with('*');
            let hit = is_fact && l.to_lowercase().contains(&needle);
            if hit {
                gone.push(l.trim().to_string());
            }
            !hit
        })
        .collect();
    if gone.is_empty() {
        return Err(format!("no memory mentions \"{}\"", text.trim()));
    }
    std::fs::write(path, format!("{}\n", kept.join("\n").trim_end())).map_err(|e| format!("could not update memories: {e}"))?;
    Ok(format!("forgot {} line(s): {}", gone.len(), gone.join(" | ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facts_list_and_exact_removal() {
        assert_eq!(facts(MEMORIES_TEMPLATE), Vec::<String>::new(), "the template has no facts");
        assert_eq!(facts("# M\n\n- likes cats\n* drives a Vios\nplain line\n-   \n"), ["likes cats", "drives a Vios"]);

        let d = std::env::temp_dir().join(format!("viwe-facts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("memories.md");
        std::fs::write(&p, "# M\n- likes cats\n- likes cats a lot\n- drives a Vios\n").unwrap();
        remove_fact(&p, "likes cats").unwrap();
        assert_eq!(facts(&std::fs::read_to_string(&p).unwrap()), ["likes cats a lot", "drives a Vios"], "exact match only");
        assert!(remove_fact(&p, "likes cats").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn remember_and_forget_lines() {
        let d = std::env::temp_dir().join(format!("viwe-remember-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("memories.md");
        std::fs::write(&p, MEMORIES_TEMPLATE).unwrap();

        assert_eq!(remember(&p, "  - ຊື່ ສົມພອນ\n").unwrap(), "remembered: ຊື່ ສົມພອນ");
        remember(&p, "Drives a Toyota Vios 2012").unwrap();
        assert!(remember(&p, "drives a toyota vios 2012").unwrap().starts_with("already"));
        assert!(remember(&p, " ").is_err());
        assert!(remember(&p, &"x".repeat(FACT_MAX + 1)).is_err());
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.ends_with("\n- ຊື່ ສົມພອນ\n- Drives a Toyota Vios 2012\n"), "{text}");
        assert!(!text.lines().any(|l| l.trim() == "-"), "template placeholder removed");

        assert!(forget(&p, "vios").unwrap().contains("Toyota Vios"));
        assert!(forget(&p, "vios").is_err());
        assert!(forget(&p, "Memories").is_err(), "headings are not memories");
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("ສົມພອນ") && !text.contains("Vios"));
        let _ = std::fs::remove_dir_all(&d);
    }

    fn mem() -> Memory {
        Memory::in_memory(&std::env::temp_dir())
    }

    #[test]
    fn window_keeps_last_messages_starting_with_user() {
        let m = mem();
        for i in 0..25 {
            m.add(if i % 2 == 0 { Role::User } else { Role::Assistant }, &format!("m{i}")).unwrap();
        }
        let r = m.recent().unwrap();
        // last 20 = m5..m24; m5 is an assistant message, so it's dropped
        assert_eq!(r.len(), 19);
        assert_eq!(r[0].content, "m6");
        assert_eq!(r[0].role, Role::User);
        assert_eq!(m.last_reply().as_deref(), Some("m23"));
    }

    #[test]
    fn last_reply_hides_the_actions_note() {
        let m = mem();
        assert_eq!(m.last_reply(), None);
        m.add(Role::Assistant, "ເປີດໃຫ້ແລ້ວ 😑\n\n(actions: ເປີດເວັບໄຊ: https://www.youtube.com → ok)").unwrap();
        assert_eq!(m.last_reply().as_deref(), Some("ເປີດໃຫ້ແລ້ວ 😑"));
        // Seen 17/11: a turn that only ran tools opened the app with this note.
        m.add(Role::User, "ເຂົ້າໄປສ້າງ ໜ້າຮ້ານຄ້າໃຫ້ແນ່").unwrap();
        m.add(Role::Assistant, "(actions: ເບິ່ງລາຍຊື່ໜ້າຕ່າງ → ok; ອ່ານຂໍ້ຄວາມໃນໜ້າຕ່າງ: index.jsp → ok)").unwrap();
        assert_eq!(m.last_reply().as_deref(), Some("ເປີດໃຫ້ແລ້ວ 😑"));
    }

    #[test]
    fn summary_due_only_after_a_batch_leaves_the_window() {
        let m = mem();
        for i in 0..(WINDOW + SUMMARY_BATCH - 1) {
            m.add(Role::User, &format!("m{i}")).unwrap();
        }
        assert!(m.due_for_summary().unwrap().is_none());
        m.add(Role::User, "one more").unwrap();
        let (msgs, upto) = m.due_for_summary().unwrap().unwrap();
        assert_eq!(msgs.len(), SUMMARY_BATCH);
        m.set_summary("they like cats", upto).unwrap();
        assert!(m.due_for_summary().unwrap().is_none());
        assert_eq!(m.summary(), "they like cats");
    }
}
