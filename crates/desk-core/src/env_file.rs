//! `NAME=value` files: Desk's own `site.env`, and the block Desk keeps in a site's `.env`.

/// The lines that open and close Desk's block in a site's `.env`.
pub const BLOCK_START: &str = "# shade-desk: begin (written by Shade Desk; replaced at every setup)";
pub const BLOCK_END: &str = "# shade-desk: end";

/// The `NAME=value` pairs of `text`, in order; comments and blank lines skipped. Values are taken as written: Desk
/// writes no quotes.
pub fn parse(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| line.split_once('='))
        .map(|(name, value)| (name.trim().to_string(), value.trim().to_string()))
        .collect()
}

/// `pairs` as `NAME=value` lines.
pub fn render(pairs: &[(String, String)]) -> String {
    pairs.iter().map(|(name, value)| format!("{name}={value}\n")).collect()
}

/// `existing` without Desk's block (and the blank lines it leaves at the end), everything else kept as it was.
pub fn without_block(existing: &str) -> String {
    let mut kept = Vec::new();
    let mut inside = false;
    for line in existing.lines() {
        if line.trim() == BLOCK_START {
            inside = true;
        } else if inside && line.trim() == BLOCK_END {
            inside = false;
        } else if !inside {
            kept.push(line);
        }
    }
    while kept.last().is_some_and(|line| line.trim().is_empty()) {
        kept.pop();
    }
    let mut text = kept.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

/// The lines inside Desk's block in `existing`, or none without one.
pub fn block(existing: &str) -> Option<Vec<String>> {
    let mut lines = existing.lines().skip_while(|line| line.trim() != BLOCK_START);
    lines.next()?;
    Some(
        lines
            .take_while(|line| line.trim() != BLOCK_END)
            .map(str::to_string)
            .collect(),
    )
}

/// `existing` with Desk's block replaced by `lines` (or added at the end), everything else kept as it was.
pub fn with_block(existing: &str, lines: &[String]) -> String {
    let mut text = without_block(existing);
    if !text.is_empty() {
        text.push('\n');
    }
    text.push_str(BLOCK_START);
    text.push('\n');
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    text.push_str(BLOCK_END);
    text.push('\n');
    text
}
