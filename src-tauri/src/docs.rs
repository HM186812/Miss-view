//! The document window: shows what she just wrote (a note or a file) so the
//! user can read it right away.
//!
//! The window only ever reads files she wrote this session (`DocState`), never
//! a path it is handed, and its content is shown as data: Markdown without raw
//! HTML, SVG as an image, everything else as plain text.

use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

pub const WINDOW: &str = "doc";
/// Bigger files open in their own app instead.
const MAX_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Default)]
pub struct DocState {
    /// Files she wrote this session: the only ones the window may read.
    written: Mutex<HashSet<PathBuf>>,
    /// Newest first, for the window's list.
    recent: Mutex<Vec<PathBuf>>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Markdown,
    Svg,
    Text,
}

#[derive(Serialize, Clone, Debug)]
pub struct DocView {
    pub path: String,
    pub name: String,
    pub kind: Kind,
    pub content: String,
}

/// How to show a file, from its extension; None = not a document (open it in its app).
pub fn kind_of(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "md" | "markdown" => Kind::Markdown,
        "svg" => Kind::Svg,
        "txt" | "csv" | "json" | "html" | "htm" | "css" | "js" | "ts" | "tsx" | "jsx" | "py" | "rs" | "java" | "c" | "cpp"
        | "h" | "cs" | "go" | "rb" | "php" | "sh" | "ps1" | "bat" | "xml" | "yaml" | "yml" | "toml" | "ini" | "sql" | "lua"
        | "srt" | "log" => Kind::Text,
        _ => return None,
    })
}

impl DocState {
    fn add(&self, path: &Path) {
        let p = path.to_path_buf();
        if let Ok(mut w) = self.written.lock() {
            w.insert(p.clone());
        }
        if let Ok(mut r) = self.recent.lock() {
            r.retain(|x| x != &p);
            r.insert(0, p);
            r.truncate(20);
        }
    }

    fn allowed(&self, path: &Path) -> bool {
        self.written.lock().map(|w| w.contains(path)).unwrap_or(false)
    }

    fn newest(&self) -> Option<PathBuf> {
        self.recent.lock().ok()?.first().cloned()
    }
}

/// She wrote `path`: remember it and, if it is a document, show the window.
pub fn wrote(app: &AppHandle, path: &Path) {
    let Some(state) = app.try_state::<DocState>() else { return };
    state.add(path);
    // The chat's "works" pane lists it right away.
    let _ = app.emit_to("main", "doc-written", path.to_string_lossy().into_owned());
    if kind_of(path).is_none() {
        return;
    }
    let _ = app.emit_to(WINDOW, "doc-open", path.to_string_lossy().into_owned());
    if let Some(w) = app.get_webview_window(WINDOW) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn load(path: &Path) -> Result<DocView, String> {
    let kind = kind_of(path).ok_or("ໄຟລ໌ນີ້ບໍ່ແມ່ນເອກະສານ: ເປີດໃນແອັບຂອງມັນແທນ")?;
    let size = std::fs::metadata(path).map_err(|_| "ບໍ່ພົບໄຟລ໌ນີ້ແລ້ວ (ອາດຖືກຍ້າຍ ຫຼື ລຶບ)")?.len();
    if size > MAX_BYTES {
        return Err("ໄຟລ໌ໃຫຍ່ເກີນໄປ: ເປີດໃນແອັບຂອງມັນແທນ".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok(DocView {
        path: path.to_string_lossy().into_owned(),
        name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        kind,
        content: String::from_utf8_lossy(&bytes).into_owned(),
    })
}

fn checked(state: &DocState, path: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(path);
    if state.allowed(&p) {
        Ok(p)
    } else {
        Err("ເປີດໄດ້ສະເພາະເອກະສານທີ່ Viwe ຂຽນ".into())
    }
}

/// The document at `path` (one she wrote), or the newest one.
#[tauri::command]
pub fn doc_get(state: State<'_, DocState>, path: Option<String>) -> Result<Option<DocView>, String> {
    let p = match path {
        Some(p) => checked(&state, &p)?,
        None => match state.newest().filter(|p| kind_of(p).is_some()) {
            Some(p) => p,
            None => return Ok(None),
        },
    };
    load(&p).map(Some)
}

/// Her documents this session, newest first: (path, file name).
#[tauri::command]
pub fn doc_recent(state: State<'_, DocState>) -> Vec<(String, String)> {
    let list = state.recent.lock().map(|r| r.clone()).unwrap_or_default();
    list.into_iter()
        .filter(|p| kind_of(p).is_some())
        .map(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            (p.to_string_lossy().into_owned(), name)
        })
        .collect()
}

/// One thing she made this session, for the chat's "works" pane.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Work {
    pub path: String,
    pub name: String,
    /// None: not shown in the document window (opens in its own app).
    pub kind: Option<Kind>,
}

impl DocState {
    fn works(&self) -> Vec<Work> {
        let list = self.recent.lock().map(|r| r.clone()).unwrap_or_default();
        list.into_iter()
            .map(|p| Work {
                name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                kind: kind_of(&p),
                path: p.to_string_lossy().into_owned(),
            })
            .collect()
    }
}

/// Everything she wrote this session, newest first (documents and other files).
#[tauri::command]
pub fn doc_works(state: State<'_, DocState>) -> Vec<Work> {
    state.works()
}

/// Open one of her works: documents in the document window, anything else
/// in its own app. Only files she wrote.
#[tauri::command]
pub fn doc_focus(app: AppHandle, state: State<'_, DocState>, path: String) -> Result<(), String> {
    let p = checked(&state, &path)?;
    if kind_of(&p).is_none() {
        return app.opener().open_path(p.to_string_lossy(), None::<&str>).map_err(|e| e.to_string());
    }
    let _ = app.emit_to(WINDOW, "doc-open", path);
    if let Some(w) = app.get_webview_window(WINDOW) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    Ok(())
}

/// Open in the user's default app.
#[tauri::command]
pub fn doc_open_external(app: AppHandle, state: State<'_, DocState>, path: String) -> Result<(), String> {
    let p = checked(&state, &path)?;
    app.opener().open_path(p.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

/// Show it in File Explorer.
#[tauri::command]
pub fn doc_reveal(app: AppHandle, state: State<'_, DocState>, path: String) -> Result<(), String> {
    let p = checked(&state, &path)?;
    app.opener().reveal_item_in_dir(p).map_err(|e| e.to_string())
}

/// Show the window (tray / chat button).
#[tauri::command]
pub fn doc_show(app: AppHandle) {
    if let Some(w) = app.get_webview_window(WINDOW) {
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_from_extension() {
        assert_eq!(kind_of(Path::new(r"C:\n\ລົດຍົນ\ແຜນ.md")), Some(Kind::Markdown));
        assert_eq!(kind_of(Path::new("a.SVG")), Some(Kind::Svg));
        assert_eq!(kind_of(Path::new("page.html")), Some(Kind::Text), "HTML is shown as source, never run");
        assert_eq!(kind_of(Path::new("a.py")), Some(Kind::Text));
        assert_eq!(kind_of(Path::new("a.exe")), None);
        assert_eq!(kind_of(Path::new("noext")), None);
    }

    #[test]
    fn only_files_she_wrote_can_be_read() {
        let s = DocState::default();
        assert!(checked(&s, r"C:\Users\x\.ssh\id_rsa").is_err());
        s.add(Path::new(r"C:\notes\a.md"));
        assert!(checked(&s, r"C:\notes\a.md").is_ok());
        assert!(checked(&s, r"C:\notes\b.md").is_err());
    }

    #[test]
    fn recent_is_newest_first_without_repeats() {
        let s = DocState::default();
        s.add(Path::new("a.md"));
        s.add(Path::new("b.md"));
        s.add(Path::new("a.md"));
        assert_eq!(s.newest(), Some(PathBuf::from("a.md")));
        assert_eq!(s.recent.lock().unwrap().len(), 2);
    }

    #[test]
    fn works_list_every_file_newest_first() {
        let s = DocState::default();
        s.add(Path::new(r"C:\n\a.md"));
        s.add(Path::new(r"C:\out\logo.png"));
        let w = s.works();
        assert_eq!(w.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(), ["logo.png", "a.md"]);
        assert_eq!((w[0].kind.clone(), w[1].kind.clone()), (None, Some(Kind::Markdown)));
    }

    #[test]
    fn loads_text_and_refuses_missing_files() {
        let dir = std::env::temp_dir().join(format!("viwe-doc-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("ບົດ.md");
        std::fs::write(&f, "# ຫົວຂໍ້\n\n• ໜຶ່ງ").unwrap();
        let v = load(&f).unwrap();
        assert_eq!((v.kind, v.name.as_str()), (Kind::Markdown, "ບົດ.md"));
        assert!(v.content.contains("ຫົວຂໍ້"));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(load(&f).is_err());
    }
}
