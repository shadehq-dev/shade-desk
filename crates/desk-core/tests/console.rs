use desk_core::console::{Request, answer, args, check};

fn request(command: &str, args: &[&str], input: Option<&str>) -> Request {
    Request {
        command: command.into(),
        args: args.iter().map(|arg| arg.to_string()).collect(),
        input: input.map(str::to_string),
    }
}

#[test]
fn only_the_listed_commands_and_never_desks_own_flags() {
    assert!(check(&request("status", &[], None)).is_ok());
    assert!(
        check(&request(
            "create-token",
            &["--email", "a@example.org", "--kind", "mcp"],
            None
        ))
        .is_ok()
    );
    let refused = check(&request("restore", &[], None)).unwrap_err();
    assert!(refused.0.contains("not a console command Desk runs"), "{refused}");
    for flag in ["--out", "--stdout", "--json", "--password-stdin", "--out=token.txt"] {
        assert!(check(&request("create-token", &[flag], None)).is_err(), "{flag}");
    }
    assert!(check(&request("create-member", &[], Some("two\nlines"))).is_err());
    assert!(
        check(&request("status", &[], Some("x"))).is_err(),
        "only create-member reads input"
    );
}

#[test]
fn json_where_the_command_has_it_and_the_password_on_stdin() {
    assert_eq!(args(&request("status", &[], None)), ["--json"]);
    assert!(args(&request("rotate-secrets", &[], None)).is_empty());
    assert_eq!(
        args(&request("create-member", &["--role", "editor"], Some("pw"))),
        ["--role", "editor", "--json", "--password-stdin"]
    );
}

#[test]
fn reads_the_json_and_keeps_stdout_out_of_what_was_said() {
    let made = answer(
        "create-token",
        true,
        "{\"token\":\"shd_secret\",\"kind\":\"mcp\"}\n",
        "[info] made a token\n",
    );
    assert_eq!(made.json.unwrap()["kind"], "mcp");
    assert_eq!(made.said, "[info] made a token");

    // A log line before the object, and a report on a failing exit.
    let status = answer("status", false, "note\n{\"ok\":false}", "");
    assert_eq!(status.json.unwrap()["ok"], false);
    assert!(!status.ok);

    let plain = answer("rotate-secrets", true, "Plugins' secret settings: 2 sealed again", "");
    assert_eq!(plain.json, None);
    assert_eq!(plain.said, "Plugins' secret settings: 2 sealed again");
}
