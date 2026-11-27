use desk_core::env_editor::{
    Change, Known, Part, apply, as_run, check_name, known, looks_secret, parse, problems, values, variables,
    write_value,
};
use desk_core::env_file::{BLOCK_END, BLOCK_START};
use std::collections::BTreeSet;

fn change(set: &[(&str, &str)], unset: &[&str]) -> Change {
    Change {
        set: set
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect(),
        unset: unset.iter().map(|name| name.to_string()).collect(),
        force: false,
    }
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
}

/// Each case as Node 26's `util.parseEnv` reads it (tried on Node v26.13.0).
#[test]
fn values_are_read_as_nodes_parse_env_reads_them() {
    let cases: &[(&str, &[(&str, &str)])] = &[
        ("A= plain \n", &[("A", "plain")]),
        ("A=a # a comment\nB=x#y\n", &[("A", "a"), ("B", "x")]),
        (
            "A='a # b'\nB=\"x\" # after\nC=\"x\"junk\n",
            &[("A", "a # b"), ("B", "x"), ("C", "x")],
        ),
        ("A=`it's`\n", &[("A", "it's")]),
        // Only \n is a line end inside double quotes; every other backslash is kept, and \" does not escape.
        (
            r#"A="x\ny"
B="x\ty\\z"
C='x\ny'
D=x\ny
E="x\"y"
"#,
            &[
                ("A", "x\ny"),
                ("B", r"x\ty\\z"),
                ("C", r"x\ny"),
                ("D", r"x\ny"),
                ("E", "x\\"),
            ],
        ),
        // A quoted value runs over lines to its closing quote, a PEM key so.
        (
            "KEY=\"-----BEGIN\nabc\n-----END\"\nB=2\n",
            &[("KEY", "-----BEGIN\nabc\n-----END"), ("B", "2")],
        ),
        ("K='a\nb' # note\nB=2\n", &[("K", "a\nb"), ("B", "2")]),
        // Without a closing quote it is read as unquoted, and the next lines are read on their own.
        ("A=\"open\nB=2\nC=3\n", &[("A", "\"open"), ("B", "2"), ("C", "3")]),
        ("export A=1\n  export B = 2\n", &[("A", "1"), ("B", "2")]),
        ("A=1\r\nB=\"x\r\ny\"\r\n", &[("A", "1"), ("B", "x\ny")]),
        ("A=1\nA=2\n=x\nnot a pair\n", &[("A", "2")]),
    ];
    for (text, expected) in cases {
        assert_eq!(values(text), pairs(expected), "{text:?}");
    }
}

#[test]
fn values_are_written_so_they_read_back_the_same() {
    for value in [
        "plain",
        "",
        "a # b",
        " spaced ",
        "'quoted'",
        "it's # \"so\"",
        "postgres://u:p@h/db",
        "-----BEGIN\nabc\n-----END",
        r"back\nslash",
    ] {
        let line = format!("A={}\n", write_value(value).unwrap());
        assert_eq!(values(&line), pairs(&[("A", value)]), "{line:?}");
    }
    assert_eq!(write_value("plain").unwrap(), "plain");
    assert!(write_value("a\rb").is_err());
    assert!(write_value("' ` \" #").is_err());
}

#[test]
fn names_are_letters_digits_and_underscores() {
    for good in ["MAIL_FROM", "_X", "nuxt_public_1"] {
        assert!(check_name(good).is_ok(), "{good}");
    }
    for bad in ["", "1A", "A-B", "A B", "A=B", "../X"] {
        assert!(check_name(bad).is_err(), "{bad}");
    }
}

#[test]
fn secret_looking_names_are_secret() {
    assert!(looks_secret("NUXT_API_TOKEN"));
    assert!(looks_secret("STRIPE_SECRET"));
    assert!(looks_secret("MY_DATABASE_URL"));
    assert!(!looks_secret("SITE_URL"));
}

#[test]
fn desks_block_is_a_part_of_its_own() {
    let text = format!("A=1\n{BLOCK_START}\nC=no\n{BLOCK_END}\nB=2\n");
    let parts = parse(&text);
    assert!(matches!(&parts[1], Part::Block(lines) if lines.len() == 3));
    assert_eq!(values(&text), pairs(&[("A", "1"), ("B", "2")]));
}

#[test]
fn shades_variables_come_first_and_no_secret_has_its_value() {
    let known = vec![
        Known {
            name: "APP_SECRET".into(),
            description: "Seals".into(),
            secret: true,
            required: true,
        },
        Known {
            name: "MAIL_FROM".into(),
            description: "Sender".into(),
            secret: false,
            required: true,
        },
        Known {
            name: "SMTP_PASSWORD".into(),
            description: "SMTP".into(),
            secret: true,
            required: false,
        },
    ];
    let desks = BTreeSet::from(["APP_SECRET".to_string()]);
    let text = "NUXT_TOKEN=t0k\nSITE=x\nSMTP_PASSWORD=hunter22\nMAIL_FROM=a@b.c\nPEM=\"one\ntwo=2\n\"\n";
    let listed = variables(text, &known, &desks);
    let names: Vec<&str> = listed.iter().map(|each| each.name.as_str()).collect();
    // The PEM's second line is part of its value, not a variable.
    assert_eq!(
        names,
        ["APP_SECRET", "MAIL_FROM", "SMTP_PASSWORD", "NUXT_TOKEN", "SITE", "PEM"]
    );
    assert!(listed[0].desk && !listed[0].set);
    assert_eq!(listed[1].value.as_deref(), Some("a@b.c"));
    assert!(listed[2].set && listed[2].value.is_none());
    assert!(listed[3].secret && listed[3].value.is_none() && listed[3].description.is_none());
    assert_eq!(listed[4].value.as_deref(), Some("x"));
    assert!(listed[5].multiline && listed[5].value.as_deref() == Some("one\ntwo=2\n"));
}

#[test]
fn changes_keep_comments_exports_order_and_desks_block() {
    let text = format!("# mine\nexport A=1 # why\n\nB=2\nA=old\n\n{BLOCK_START}\n# password\n{BLOCK_END}\nC=3\n");
    let after = apply(&text, &change(&[("A", "new # one"), ("D", "4")], &["B"])).unwrap();
    assert_eq!(
        after,
        format!("# mine\nexport A='new # one' # why\n\n\n{BLOCK_START}\n# password\n{BLOCK_END}\nC=3\nD=4\n"),
        "the block stays mid-file; D comes after the last variable"
    );
    assert_eq!(apply("", &change(&[("A", "1")], &[])).unwrap(), "A=1\n");
    assert_eq!(
        apply(&format!("{BLOCK_START}\n{BLOCK_END}\n"), &change(&[("A", "1")], &[])).unwrap(),
        format!("A=1\n\n{BLOCK_START}\n{BLOCK_END}\n"),
        "before the block in a file without variables"
    );
    assert!(apply(&text, &change(&[("A", "1")], &["A"])).is_err());
    assert!(apply(&text, &change(&[("A B", "1")], &[])).is_err());
}

#[test]
fn a_value_over_several_lines_is_changed_or_taken_out_whole() {
    let text = "KEY=\"-----BEGIN\nabc\n-----END\"\nB=2\n";
    assert_eq!(
        apply(text, &change(&[("KEY", "short")], &[])).unwrap(),
        "KEY=short\nB=2\n"
    );
    assert_eq!(apply(text, &change(&[], &["KEY"])).unwrap(), "B=2\n");
    assert_eq!(
        apply(text, &change(&[("B", "3")], &[])).unwrap(),
        "KEY=\"-----BEGIN\nabc\n-----END\"\nB=3\n"
    );
}

#[test]
fn a_crlf_file_keeps_its_line_ends() {
    let text = "# mine\r\nA=1\r\nB=2\r\n";
    assert_eq!(
        apply(text, &change(&[("A", "9"), ("C", "3")], &[])).unwrap(),
        "# mine\r\nA=9\r\nB=2\r\nC=3\r\n"
    );
}

#[test]
fn desks_values_win_in_the_file_checked() {
    let text = "A=1\nDATABASE_URL=mine\n";
    let desks = [("DATABASE_URL".to_string(), "postgres://desk".to_string())];
    assert_eq!(as_run(text, &desks).unwrap(), "A=1\nDATABASE_URL=postgres://desk\n");
}

#[test]
fn shades_answers_are_read() {
    let listed = known(r#"{"variables":[{"name":"A","description":"d","secret":false,"required":true}]}"#).unwrap();
    assert_eq!(listed[0].name, "A");
    let found =
        problems(r#"{"ok":false,"problems":[{"name":null,"message":"m"},{"name":"A","message":"n"}]}"#).unwrap();
    assert_eq!((found[0].name.as_deref(), found[1].name.as_deref()), (None, Some("A")));
    assert!(known("usage: env").is_err());
}
