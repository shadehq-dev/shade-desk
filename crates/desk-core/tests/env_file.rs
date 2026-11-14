use desk_core::env_file::{BLOCK_END, BLOCK_START, parse, render, with_block};

#[test]
fn parses_what_it_renders() {
    let pairs = vec![
        (
            "DATABASE_URL".to_string(),
            "postgres://desk_blog:x@localhost:5480/desk_blog".to_string(),
        ),
        (
            "STORAGE_LOCAL_ROOT".to_string(),
            "C:\\Users\\Some One\\uploads".to_string(),
        ),
    ];
    assert_eq!(parse(&render(&pairs)), pairs);
    assert_eq!(
        parse("# a comment\n\nA=1\nB = two=2 \nnot a pair\n"),
        [("A".into(), "1".into()), ("B".into(), "two=2".into())]
    );
}

#[test]
fn the_block_is_added_then_replaced_and_the_rest_kept() {
    let original = "# Admin: someone\nDATABASE_URL=postgres://shade:shade@localhost:5432/shade\n";
    let once = with_block(original, &["# first".to_string()]);
    assert_eq!(once, format!("{original}\n{BLOCK_START}\n# first\n{BLOCK_END}\n"));

    let twice = with_block(&once, &["# second".to_string()]);
    assert_eq!(twice, format!("{original}\n{BLOCK_START}\n# second\n{BLOCK_END}\n"));
    assert!(!twice.contains("# first"));

    // A file without one gets just the block.
    assert_eq!(
        with_block("", &["# x".to_string()]),
        format!("{BLOCK_START}\n# x\n{BLOCK_END}\n")
    );
}

#[test]
fn the_block_comes_out_again() {
    use desk_core::env_file::without_block;
    let original = "A=1\n";
    assert_eq!(without_block(&with_block(original, &["# x".to_string()])), original);
    assert_eq!(without_block(&with_block("", &["# x".to_string()])), "");
    assert_eq!(without_block("B=2\n\n\n"), "B=2\n");
}
