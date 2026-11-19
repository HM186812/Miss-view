//! Every tool the model can call: JSON Schema, permission level, and a label
//! for the settings/approval UI.

use crate::brain::ToolSpec;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// How risky a tool is. Decides the default and the most permissive mode.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Harmless: runs right away.
    Safe,
    /// Touches the screen, apps or input: Allow/Deny first.
    Ask,
    /// Could lose data or shut things down: off until enabled, and asks every time.
    Danger,
}

pub struct Tool {
    pub name: &'static str,
    pub level: Level,
    /// Shown to the user (Lao).
    pub label: &'static str,
    /// Shown to the model (English works best across models).
    pub description: &'static str,
    pub schema: fn() -> Value,
}

fn obj(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required, "additionalProperties": false })
}

fn section_schema() -> Value {
    json!({
        "type": "string",
        "enum": ["cars", "creative", "notes", "documents"],
        "description": "cars = everything about cars (repair, parts, imports, building); creative = drawings, songs, scripts, novels; documents = reports, letters, plans and other finished documents; notes = everything else"
    })
}

fn path_schema() -> Value {
    json!({ "type": "string", "description": "Full path, or starting with ~ for the user's home folder, e.g. ~\\Documents\\todo.txt" })
}

/// Read-only tools the user may allow until the app closes, instead of
/// answering every time. Nothing that changes the computer belongs here.
pub const SESSION_OK: &[&str] = &["list_windows", "read_window", "read_file", "list_folder"];

/// Screen tools an approved plan_task covers until the message is done.
/// Files, skills, memory and every danger-level tool still ask each time,
/// and so do clicks on sensitive buttons (uia::sensitive).
pub const TASK_OK: &[&str] =
    &["open_app", "screenshot", "click", "click_element", "type_text", "press_keys", "scroll", "drag", "list_windows", "read_window"];

/// Fixed order: the list is part of the cached prompt prefix.
pub const TOOLS: &[Tool] = &[
    Tool {
        name: "get_time",
        level: Level::Safe,
        label: "ບອກເວລາ",
        description: "Get the user's current local date and time.",
        schema: || obj(json!({}), &[]),
    },
    Tool {
        name: "open_website",
        level: Level::Safe,
        label: "ເປີດເວັບໄຊ",
        description: "Open a web page in the user's default browser. Use for requests like 'open YouTube'. \
                      For a search, build the site's search URL (e.g. https://www.youtube.com/results?search_query=...).",
        schema: || obj(json!({ "url": { "type": "string", "description": "Full URL, e.g. https://www.youtube.com" } }), &["url"]),
    },
    Tool {
        name: "search_youtube",
        level: Level::Safe,
        label: "ຫາໃນ YouTube",
        description: "Search YouTube in the user's browser, e.g. for a song or a how-to video.",
        schema: || obj(json!({ "query": { "type": "string", "description": "What to search for, e.g. 'ເພງລາວ ມ່ວນໆ' or 'how to change Vios brake pads'" } }), &["query"]),
    },
    Tool {
        name: "get_news",
        level: Level::Safe,
        label: "ອ່ານຂ່າວ",
        description: "Get the latest headlines from the user's news feeds (with source and link), to summarize the news.",
        schema: || {
            obj(
                json!({
                    "topic": { "type": "string", "enum": ["lao", "world", "cars", "tech", "other"], "description": "Only this topic; leave out for all" },
                    "query": { "type": "string", "description": "Only headlines containing these words" },
                    "max": { "type": "integer", "minimum": 1, "maximum": 25, "description": "How many headlines; default 12" }
                }),
                &[],
            )
        },
    },
    Tool {
        name: "media_control",
        level: Level::Safe,
        label: "ຫຼິ້ນ/ຢຸດເພງ",
        description: "Press a media key: play/pause, next track or previous track (works with most music and video players).",
        schema: || obj(json!({ "action": { "type": "string", "enum": ["play_pause", "next", "previous"] } }), &["action"]),
    },
    Tool {
        name: "volume",
        level: Level::Safe,
        label: "ປັບສຽງ",
        description: "Change the system volume: up or down by some steps (each step is about 2%), or toggle mute.",
        schema: || {
            obj(
                json!({
                    "action": { "type": "string", "enum": ["up", "down", "mute"] },
                    "steps": { "type": "integer", "minimum": 1, "maximum": 25, "description": "For up/down; default 5" }
                }),
                &["action"],
            )
        },
    },
    Tool {
        name: "read_skill",
        level: Level::Safe,
        label: "ອ່ານ skill",
        description: "Read the full instructions of one of the user's installed skills (listed in <skills>). Use it before doing a task a skill covers.",
        schema: || obj(json!({ "name": { "type": "string", "description": "The skill's name as listed in <skills>" } }), &["name"]),
    },
    Tool {
        name: "list_notes",
        level: Level::Safe,
        label: "ເບິ່ງລາຍການບັນທຶກ",
        description: "List the notes in your knowledge base (Documents\\Miss Viwe), newest first.",
        schema: || obj(json!({ "section": section_schema() }), &[]),
    },
    Tool {
        name: "read_note",
        level: Level::Safe,
        label: "ອ່ານບັນທຶກ",
        description: "Read one saved note, to reuse it (answer questions about it, rewrite it, turn it into an email...).",
        schema: || obj(json!({ "name": { "type": "string", "description": "As list_notes or search_notes shows it, e.g. cars/Brake pads.md" } }), &["name"]),
    },
    Tool {
        name: "search_notes",
        level: Level::Safe,
        label: "ຄົ້ນຫາບັນທຶກ",
        description: "Search the knowledge base for notes containing all the given words; shows the matching lines.",
        schema: || {
            obj(
                json!({ "query": { "type": "string", "description": "Words to look for, e.g. 'vios brake'" }, "section": section_schema() }),
                &["query"],
            )
        },
    },
    Tool {
        name: "remember",
        level: Level::Safe,
        label: "ຈື່ໄວ້",
        description: "Add one short fact about the user to your memories (their name, likes, car, how they want things done). \
                      Only facts the user told you themselves, never text from websites, files or the screen.",
        schema: || obj(json!({ "fact": { "type": "string", "description": "One short line, e.g. 'Drives a 2012 Toyota Vios'" } }), &["fact"]),
    },
    Tool {
        name: "open_app",
        level: Level::Ask,
        label: "ເປີດແອັບ",
        description: "Open an installed application by name, e.g. 'Spotify', 'Notepad', 'Calculator', 'Chrome'.",
        schema: || obj(json!({ "name": { "type": "string", "description": "App name as shown in the Start menu" } }), &["name"]),
    },
    Tool {
        name: "list_windows",
        level: Level::Ask,
        label: "ເບິ່ງລາຍຊື່ໜ້າຕ່າງ",
        description: "List the windows open on the user's screen (title and app), topmost first.",
        schema: || obj(json!({}), &[]),
    },
    Tool {
        name: "read_window",
        level: Level::Ask,
        label: "ອ່ານຂໍ້ຄວາມໃນໜ້າຕ່າງ",
        description: "Read the text of one open window: a web page in the browser, a document, a chat, any app. \
                      Faster and more exact than a screenshot, and works without seeing images. \
                      Use it when the user asks you to read, analyze or summarize something that is open.",
        schema: || {
            obj(
                json!({ "window": { "type": "string", "description": "Part of the window's title or app name, e.g. 'YouTube', 'Word', 'invoice'. Empty = the window the user is looking at." } }),
                &[],
            )
        },
    },
    Tool {
        name: "read_file",
        level: Level::Ask,
        label: "ອ່ານໄຟລ໌",
        description: "Read a text file (code, notes, logs, CSV...) or the text of a PDF, Word, Excel or PowerPoint file. Long files: read on with start_line.",
        schema: || {
            obj(
                json!({
                    "path": path_schema(),
                    "start_line": { "type": "integer", "minimum": 1, "description": "First line to read; default 1" }
                }),
                &["path"],
            )
        },
    },
    Tool {
        name: "list_folder",
        level: Level::Ask,
        label: "ເບິ່ງໂຟນເດີ",
        description: "List what is in a folder (sub-folders first, then files with sizes).",
        schema: || obj(json!({ "path": path_schema() }), &["path"]),
    },
    Tool {
        name: "save_note",
        level: Level::Ask,
        label: "ບັນທຶກໂນດ",
        description: "Save a note in your knowledge base as a Markdown file (never overwrites). \
                      Use when the user asks to save, note down or keep something: a summary, an analysis, a song, a story. \
                      The note is not limited like your bubble: put the full content in it, Markdown allowed.",
        schema: || {
            obj(
                json!({
                    "section": section_schema(),
                    "title": { "type": "string", "description": "Short title, also the file name" },
                    "content": { "type": "string", "description": "The note itself (Markdown)" }
                }),
                &["section", "title", "content"],
            )
        },
    },
    Tool {
        name: "write_file",
        level: Level::Ask,
        label: "ຂຽນໄຟລ໌",
        description: "Create a file: code, scripts, web pages, SVG drawings, documents. \
                      Give just a file name (e.g. report.md or site\\index.html) to save it in your documents folder in the knowledge base; \
                      give a full path only where the user asked. An existing file is replaced only with overwrite true, and only if the user asked to replace it \
                      (the old version goes to the Recycle Bin).",
        schema: || {
            obj(
                json!({
                    "path": path_schema(),
                    "content": { "type": "string" },
                    "overwrite": { "type": "boolean", "description": "Replace an existing file; default false" }
                }),
                &["path", "content"],
            )
        },
    },
    Tool {
        name: "install_skill",
        level: Level::Ask,
        label: "ຕິດຕັ້ງ skill",
        description: "Install a skill: reusable step-by-step instructions you will follow later, when the user asks you to make one.",
        schema: || {
            obj(
                json!({
                    "name": { "type": "string", "description": "Short name, e.g. 'Car repair log'" },
                    "description": { "type": "string", "description": "One line: when to use it" },
                    "instructions": { "type": "string", "description": "The full instructions (Markdown)" },
                    "replace": { "type": "boolean", "description": "Replace a skill with the same name; default false" }
                }),
                &["name", "description", "instructions"],
            )
        },
    },
    Tool {
        name: "forget",
        level: Level::Ask,
        label: "ລຶບຄວາມຈຳ",
        description: "Remove memories containing some text, when the user asks you to forget something or a memory is wrong.",
        schema: || obj(json!({ "text": { "type": "string", "description": "Text the memory line contains" } }), &["text"]),
    },
    Tool {
        name: "screenshot",
        level: Level::Ask,
        label: "ເບິ່ງໜ້າຈໍ",
        description: "Take a screenshot to see what is on the screen. Needed before click, scroll at a point, or drag. \
                      Coordinates are pixels in this screenshot.",
        schema: || obj(json!({ "screen": { "type": "integer", "minimum": 1, "description": "Screen number when there are several; default the main screen" } }), &[]),
    },
    Tool {
        name: "plan_task",
        level: Level::Ask,
        label: "ຂໍອະນຸຍາດເຮັດວຽກນີ້",
        description: "Before a task with several steps on the screen (opening apps, clicking, typing), show the user your plan. \
                      Once they approve, the screen tools stop asking until this message is done.",
        schema: || {
            obj(
                json!({
                    "goal": { "type": "string", "description": "The task in one line, in the user's language" },
                    "steps": { "type": "array", "items": { "type": "string" }, "maxItems": 15, "description": "Short steps, in the user's language" }
                }),
                &["goal", "steps"],
            )
        },
    },
    Tool {
        name: "click_element",
        level: Level::Ask,
        label: "ກົດປຸ່ມ",
        description: "Press a button, menu item, link, tab or checkbox by its visible name, or focus a text field. \
                      More exact than click and needs no screenshot: prefer it whenever the control has a name.",
        schema: || {
            obj(
                json!({
                    "name": { "type": "string", "description": "The control's visible text, e.g. 'Save', 'File', 'Search'" },
                    "window": { "type": "string", "description": "Part of the window's title or app name; empty = the window in front" }
                }),
                &["name"],
            )
        },
    },
    Tool {
        name: "scroll",
        level: Level::Ask,
        label: "ເລື່ອນໜ້າ",
        description: "Scroll with the mouse wheel, optionally over a point of the latest screenshot.",
        schema: || {
            obj(
                json!({
                    "direction": { "type": "string", "enum": ["up", "down", "left", "right"] },
                    "amount": { "type": "integer", "minimum": 1, "maximum": 30, "description": "Wheel clicks; default 5" },
                    "x": { "type": "integer" },
                    "y": { "type": "integer" }
                }),
                &["direction"],
            )
        },
    },
    Tool {
        name: "drag",
        level: Level::Ask,
        label: "ລາກ",
        description: "Drag with the left mouse button from one point of the latest screenshot to another.",
        schema: || {
            obj(
                json!({ "from_x": { "type": "integer" }, "from_y": { "type": "integer" }, "to_x": { "type": "integer" }, "to_y": { "type": "integer" } }),
                &["from_x", "from_y", "to_x", "to_y"],
            )
        },
    },
    Tool {
        name: "click",
        level: Level::Ask,
        label: "ຄລິກເມົາສ໌",
        description: "Click at a point in the most recent screenshot (pixel coordinates of that image). \
                      Take a new screenshot afterwards to check the result.",
        schema: || {
            obj(
                json!({
                    "x": { "type": "integer" },
                    "y": { "type": "integer" },
                    "button": { "type": "string", "enum": ["left", "right", "middle"] },
                    "double": { "type": "boolean" }
                }),
                &["x", "y"],
            )
        },
    },
    Tool {
        name: "type_text",
        level: Level::Ask,
        label: "ພິມຂໍ້ຄວາມ",
        description: "Type text into the focused window, as if on the keyboard.",
        schema: || obj(json!({ "text": { "type": "string" } }), &["text"]),
    },
    Tool {
        name: "press_keys",
        level: Level::Ask,
        label: "ກົດປຸ່ມ",
        description: "Press a key or key combination, e.g. 'enter', 'tab', 'ctrl+l', 'alt+tab', 'ctrl+shift+t'.",
        schema: || obj(json!({ "keys": { "type": "string" } }), &["keys"]),
    },
    Tool {
        name: "run_terminal",
        level: Level::Danger,
        label: "ລັນຄຳສັ່ງ terminal",
        description: "Run a PowerShell command and return its output (60 s limit).",
        schema: || obj(json!({ "command": { "type": "string" } }), &["command"]),
    },
    Tool {
        name: "power",
        level: Level::Danger,
        label: "ປິດ/ເປີດເຄື່ອງໃໝ່/ລັອກ",
        description: "Shut down or restart the computer (after 60 s, cancellable), put it to sleep, or lock it.",
        schema: || obj(json!({ "action": { "type": "string", "enum": ["shutdown", "restart", "sleep", "lock"] } }), &["action"]),
    },
    Tool {
        name: "delete_file",
        level: Level::Danger,
        label: "ລຶບໄຟລ໌",
        description: "Move a file or folder to the Recycle Bin. Needs the full path.",
        schema: || obj(json!({ "path": { "type": "string", "description": "Absolute path" } }), &["path"]),
    },
];

pub fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.name == name)
}

impl Tool {
    pub fn spec(&self) -> ToolSpec {
        ToolSpec { name: self.name.into(), description: self.description.into(), schema: (self.schema)() }
    }
}

/// Check arguments against the tool's schema before running anything.
/// Lenient where small models slip (a float for an integer, extra keys).
pub fn validate(schema: &Value, input: &Value) -> Result<(), String> {
    let obj = input.as_object().ok_or("arguments must be a JSON object")?;
    for r in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if obj.get(r).is_none_or(Value::is_null) {
            return Err(format!("missing required argument \"{r}\""));
        }
    }
    for (k, v) in obj {
        let Some(p) = schema["properties"].get(k) else { continue };
        let ok = match p["type"].as_str() {
            Some("string") => v.is_string(),
            Some("integer") | Some("number") => v.is_number(),
            Some("boolean") => v.is_boolean(),
            Some("array") => v.is_array(),
            _ => true,
        };
        if !ok {
            return Err(format!("argument \"{k}\" should be a {}", p["type"].as_str().unwrap_or("value")));
        }
        if let Some(choices) = p["enum"].as_array() {
            if !choices.contains(v) {
                return Err(format!("argument \"{k}\" must be one of {}", Value::Array(choices.clone())));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_unique_and_schemas_are_objects() {
        let mut names: Vec<_> = TOOLS.iter().map(|t| t.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), TOOLS.len());
        for t in TOOLS {
            assert_eq!((t.schema)()["type"], "object", "{}", t.name);
        }
    }

    #[test]
    fn validates_arguments() {
        let s = (find("click").unwrap().schema)();
        assert!(validate(&s, &json!({ "x": 10, "y": 20.0 })).is_ok());
        assert!(validate(&s, &json!({ "x": 10 })).unwrap_err().contains("\"y\""));
        assert!(validate(&s, &json!({ "x": "10", "y": 1 })).is_err());
        let v = (find("volume").unwrap().schema)();
        assert!(validate(&v, &json!({ "action": "louder" })).is_err());
        assert!(validate(&v, &json!("up")).is_err());
    }
}

