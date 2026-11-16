//! Settings → ຄວາມຈຳ: what Viwe remembers, the conversation summary, the
//! knowledge base at a glance, and the two "forget" buttons.

use super::commands::BrainState;
use super::memory;
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

#[derive(Serialize)]
pub struct NoteCount {
    key: &'static str,
    folder: &'static str,
    count: usize,
}

#[derive(Serialize)]
pub struct MemoryView {
    facts: Vec<String>,
    summary: String,
    /// Messages kept in the conversation history.
    messages: usize,
    notes: Vec<NoteCount>,
    notes_dir: String,
}

#[tauri::command]
pub fn memory_view(app: AppHandle, state: State<'_, BrainState>) -> Result<MemoryView, String> {
    let mem = state.mem();
    mem.ensure_memories_file().map_err(|e| e.to_string())?;
    let text = std::fs::read_to_string(mem.memories_path()).unwrap_or_default();
    let root = crate::tools::notes_root(&app)?;
    Ok(MemoryView {
        facts: memory::facts(&text),
        summary: mem.summary(),
        messages: mem.message_count().map_err(|e| e.to_string())?,
        notes: crate::tools::note_counts(&root).into_iter().map(|(key, folder, count)| NoteCount { key, folder, count }).collect(),
        notes_dir: root.to_string_lossy().into_owned(),
    })
}

#[tauri::command]
pub fn memory_add(state: State<'_, BrainState>, fact: String) -> Result<String, String> {
    let mem = state.mem();
    mem.ensure_memories_file().map_err(|e| e.to_string())?;
    memory::remember(mem.memories_path(), &fact)
}

#[tauri::command]
pub fn memory_remove(state: State<'_, BrainState>, fact: String) -> Result<(), String> {
    memory::remove_fact(state.mem().memories_path(), &fact)
}

/// Forget the conversation and its summary; with `everything`, memories.md
/// too (to the Recycle Bin). Notes and personality.md are never touched.
#[tauri::command]
pub fn memory_clear(state: State<'_, BrainState>, everything: bool) -> Result<(), String> {
    let mem = state.mem();
    mem.clear().map_err(|e| e.to_string())?;
    if everything {
        memory::erase(mem.memories_path())?;
    }
    Ok(())
}

#[tauri::command]
pub fn notes_open_folder(app: AppHandle) -> Result<(), String> {
    let root = crate::tools::notes_root(&app)?;
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    app.opener().open_path(root.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}
