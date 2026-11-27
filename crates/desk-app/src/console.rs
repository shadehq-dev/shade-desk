//! What one of SHADE's console commands said, as the window shows it (the daemon's `console::Answer`): its JSON as
//! text, which the window reads itself, since each command answers in its own shape.

use serde::Serialize;
use specta::Type;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConsoleAnswer {
    pub command: String,
    /// It exited 0 (`status` and `doctor` exit 1 with their report all the same).
    pub ok: bool,
    /// The JSON it printed, as text; null when it printed none.
    pub json: Option<String>,
    /// What else it said.
    pub said: String,
}

impl From<desk_core::console::Answer> for ConsoleAnswer {
    fn from(answer: desk_core::console::Answer) -> ConsoleAnswer {
        ConsoleAnswer {
            command: answer.command,
            ok: answer.ok,
            json: answer.json.map(|json| json.to_string()),
            said: answer.said,
        }
    }
}
