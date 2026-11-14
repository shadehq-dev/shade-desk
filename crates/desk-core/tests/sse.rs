//! The daemon's server-sent events: their text, and reading them back as they arrive in pieces.

use desk_core::sse::{event, parse, ping};

#[test]
fn an_event_is_one_data_line_and_a_blank_one() {
    // A newline in a value stays escaped inside the one line.
    let value = serde_json::json!({ "type": "removed", "name": "blog\nshop" });
    let text = String::from_utf8(event(&value).to_vec()).unwrap();
    assert!(text.starts_with("data: {") && text.ends_with("}\n\n"), "{text}");
    assert_eq!(text.matches('\n').count(), 2, "{text}");
    assert_eq!(parse(&text), (vec![value], String::new()));
}

#[test]
fn events_are_read_as_they_complete_and_comments_skipped() {
    let first = String::from_utf8(event(&serde_json::json!({ "n": 1 })).to_vec()).unwrap();
    let second = String::from_utf8(event(&serde_json::json!({ "n": 2 })).to_vec()).unwrap();
    let ping = String::from_utf8(ping().to_vec()).unwrap();
    let text = format!("{first}{ping}{second}");
    // Cut in the middle of the second event: the first comes now, the rest waits.
    let cut = text.len() - 4;
    let (events, rest) = parse(&text[..cut]);
    assert_eq!(events, [serde_json::json!({ "n": 1 })]);
    let (events, rest) = parse(&format!("{rest}{}", &text[cut..]));
    assert_eq!(events, [serde_json::json!({ "n": 2 })]);
    assert_eq!(rest, "");
}
