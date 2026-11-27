use desk_core::env_editor::{
    Change, Known, apply, as_run, check_name, known, looks_secret, problems, read_value, values, variables, write_value,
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

#[test]
fn values_are_read_as_node_reads_them() {
    assert_eq!(read_value(" plain "), "plain");
    assert_eq!(read_value("a # a comment"), "a");
    assert_eq!(read_value("a#b"), "a");
    assert_eq!(read_value("'a # b'"), "a # b");
    assert_eq!(read_value("\"x\" # after"), "x");
    assert_eq!(read_value("`it's`"), "it's");
    assert_eq!(read_value("'open"), "'open");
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
    ] {
        assert_eq!(read_value(&write_value(value).unwrap()), value, "{value}");
    }
    assert_eq!(write_value("plain").unwrap(), "plain");
    assert!(write_value("two\nlines").is_err());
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
fn the_file_is_read_outside_desks_block_the_last_line_winning() {
    let text = format!("# mine\nA=1\nexport B=two\nA=3\n{BLOCK_START}\nC=no\n{BLOCK_END}\n");
    assert_eq!(values(&text), [("A".into(), "3".into()), ("B".into(), "two".into())]);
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
    let listed = variables(
        "NUXT_TOKEN=t0k\nSITE=x\nSMTP_PASSWORD=hunter22\nMAIL_FROM=a@b.c\n",
        &known,
        &desks,
    );
    let names: Vec<&str> = listed.iter().map(|each| each.name.as_str()).collect();
    assert_eq!(
        names,
        ["APP_SECRET", "MAIL_FROM", "SMTP_PASSWORD", "NUXT_TOKEN", "SITE"]
    );
    assert!(listed[0].desk && !listed[0].set);
    assert_eq!(listed[1].value.as_deref(), Some("a@b.c"));
    assert!(listed[2].set && listed[2].value.is_none());
    assert!(listed[3].secret && listed[3].value.is_none() && listed[3].description.is_none());
    assert_eq!(listed[4].value.as_deref(), Some("x"));
}

#[test]
fn changes_keep_comments_order_and_desks_block() {
    let text = format!("# mine\nA=1\n\nB=2 # why\nA=old\n\n{BLOCK_START}\n# password\n{BLOCK_END}\n");
    let after = apply(&text, &change(&[("A", "new # one"), ("C", "3")], &["B"])).unwrap();
    assert_eq!(
        after,
        format!("# mine\nA='new # one'\n\nC=3\n\n{BLOCK_START}\n# password\n{BLOCK_END}\n")
    );
    assert_eq!(apply("", &change(&[("A", "1")], &[])).unwrap(), "A=1\n");
    assert!(apply(&text, &change(&[("A", "1")], &["A"])).is_err());
    assert!(apply(&text, &change(&[("A B", "1")], &[])).is_err());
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
