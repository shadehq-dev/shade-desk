//! A query's answer as the window shows it: the CSV `query_db` answers with (psql's `--csv`) read into columns and
//! rows. A field may be quoted, with `""` for a quote and line breaks inside; the line `(cut after …)` the daemon adds
//! when it cut the answer short becomes the table's note.

use serde::Serialize;
use specta::Type;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// The daemon's note when it cut the answer short.
    pub note: Option<String>,
}

/// Reads `csv` into a table; a statement that answers nothing gives no columns.
pub fn parse(csv: &str) -> Table {
    let (body, note) = match csv.rsplit_once('\n') {
        Some((body, last)) if last.starts_with("(cut after ") => (body, Some(last.to_string())),
        _ if csv.starts_with("(cut after ") => ("", Some(csv.to_string())),
        _ => (csv, None),
    };
    let mut records = records(body).into_iter();
    let columns = records.next().unwrap_or_default();
    Table {
        columns,
        rows: records.collect(),
        note,
    }
}

/// The records of `text`, each a list of fields.
fn records(text: &str) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            (true, '"') => quoted = false,
            (true, c) => field.push(c),
            (false, '"') if field.is_empty() => quoted = true,
            (false, ',') => record.push(std::mem::take(&mut field)),
            (false, '\r') if chars.peek() == Some(&'\n') => {}
            (false, '\n') => {
                record.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut record));
            }
            (false, c) => field.push(c),
        }
    }
    if !field.is_empty() || !record.is_empty() {
        record.push(field);
        records.push(record);
    }
    records
}
