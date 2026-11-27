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

/// `lines` as a file's text, each ended as `like` ends its lines (CRLF when it has one, else LF).
pub fn with_line_ends(like: &str, lines: &[String]) -> String {
    let end = if like.contains("\r\n") { "\r\n" } else { "\n" };
    lines.iter().map(|line| format!("{line}{end}")).collect()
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
            kept.push(line.to_string());
        }
    }
    while kept.last().is_some_and(|line| line.trim().is_empty()) {
        kept.pop();
    }
    with_line_ends(existing, &kept)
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

/// `existing` with Desk's block replaced by `lines` where it is (or added at the end, after a blank line), everything
/// else kept as it was, with the file's own line ends.
pub fn with_block(existing: &str, lines: &[String]) -> String {
    let mut block = vec![BLOCK_START.to_string()];
    block.extend(lines.iter().cloned());
    block.push(BLOCK_END.to_string());
    let all: Vec<&str> = existing.lines().collect();
    let text: Vec<String> = match all.iter().position(|line| line.trim() == BLOCK_START) {
        Some(start) => {
            let end = (start + 1..all.len())
                .find(|at| all[*at].trim() == BLOCK_END)
                .unwrap_or(all.len() - 1);
            let mut text: Vec<String> = all[..start].iter().map(|line| line.to_string()).collect();
            text.extend(block);
            text.extend(all[end + 1..].iter().map(|line| line.to_string()));
            text
        }
        None => {
            let mut text: Vec<String> = without_block(existing).lines().map(str::to_string).collect();
            if !text.is_empty() {
                text.push(String::new());
            }
            text.extend(block);
            text
        }
    };
    with_line_ends(existing, &text)
}
