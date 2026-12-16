//! A content export loaded into a site (the daemon's `POST /sites/<site>/import`): the file, the modules switched
//! on as they were in the export, and what the developer should read.

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Imported {
    /// The export loaded.
    pub file: String,
    /// The modules switched on, as they were where it was exported.
    pub switched_on: Vec<String>,
    /// What SHADE's import left as it was, and modules that would not switch on, with why.
    pub notes: Vec<String>,
}

impl From<desk_core::daemon::Imported> for Imported {
    fn from(imported: desk_core::daemon::Imported) -> Self {
        Imported {
            file: imported.file.display().to_string(),
            switched_on: imported.switched_on,
            notes: imported.notes,
        }
    }
}
