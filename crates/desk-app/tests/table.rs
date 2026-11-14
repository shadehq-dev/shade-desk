use desk_app::table::{Table, parse};

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

#[test]
fn reads_columns_and_rows() {
    assert_eq!(
        parse("id,email\n1,a@example.org\n2,b@example.org"),
        Table {
            columns: strings(&["id", "email"]),
            rows: vec![strings(&["1", "a@example.org"]), strings(&["2", "b@example.org"])],
            note: None,
        }
    );
}

#[test]
fn reads_quotes_commas_line_breaks_and_empty_fields() {
    let table = parse("title,body,extra\r\n\"Hello, world\",\"one\nline \"\"two\"\"\",\r\n");
    assert_eq!(table.columns, strings(&["title", "body", "extra"]));
    assert_eq!(table.rows, vec![strings(&["Hello, world", "one\nline \"two\"", ""])]);
}

#[test]
fn keeps_the_daemons_note_and_answers_nothing_as_no_columns() {
    let table = parse("n\n1\n2\n(cut after 3 of 500 lines: add a LIMIT)");
    assert_eq!(table.rows.len(), 2);
    assert_eq!(table.note.as_deref(), Some("(cut after 3 of 500 lines: add a LIMIT)"));
    assert_eq!(
        parse(""),
        Table {
            columns: Vec::new(),
            rows: Vec::new(),
            note: None
        }
    );
}
