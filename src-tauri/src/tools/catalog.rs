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
        description: "List the notes you saved for the user earlier (Documents\\Miss Viwe), newest first.",
        schema: || obj(json!({}), &[]),
    },
    Tool {
        name: "read_note",
        level: Level::Safe,
        label: "ອ່ານບັນທຶກ",
        description: "Read one saved note, to reuse it (answer questions about it, rewrite it, turn it into an email...).",
        schema: || obj(json!({ "name": { "type": "string", "description": "The note's file name, as list_notes shows it" } }), &["name"]),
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
        name: "save_note",
        level: Level::Ask,
        label: "ບັນທຶກໂນດ",
        description: "Save a note for the user as a Markdown file in Documents\\Miss Viwe (never overwrites). \
                      Use when they ask to save, note down or keep something, e.g. a summary or analysis. \
                      The note is not limited like your bubble: put the full useful content in it, Markdown allowed.",
        schema: || {
            obj(
                json!({
                    "title": { "type": "string", "description": "Short title, also the file name" },
                    "content": { "type": "string", "description": "The note itself (Markdown)" }
                }),
                &["title", "content"],
            )
        },
    },
    Tool {
        name: "screenshot",
        level: Level::Ask,
        label: "ເບິ່ງໜ້າຈໍ",
        description: "Take a screenshot of the main screen to see what is on it. Needed before click. \
                      Coordinates for click are pixels in this screenshot.",
        schema: || obj(json!({}), &[]),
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
