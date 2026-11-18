use desk_app::doctor::{doctor, fix};
use desk_core::doctor::Check;

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.into(),
        ok,
        not_started: false,
        detail: format!("{name} detail"),
    }
}

#[test]
fn says_what_to_do_about_a_failed_check_only() {
    let found = doctor(
        vec![check("node", true), check("docker", false)],
        vec![check("postgres", false), check("daemon", true)],
    );
    assert_eq!(found.tools[0].fix, None, "a check that passed needs nothing");
    assert!(found.tools[1].fix.as_deref().unwrap().contains("Docker Desktop"));
    assert!(found.parts[0].fix.as_deref().unwrap().contains("Restart the site"));
    assert_eq!(found.parts[1].fix, None);
}

#[test]
fn tells_the_tool_from_desks_part_of_the_same_name() {
    assert_ne!(fix("tools", "postgres"), fix("parts", "postgres"));
    assert_eq!(fix("tools", "unknown"), None);
}
