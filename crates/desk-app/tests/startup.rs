use desk_app::startup::{desk_program, problems};
use desk_core::doctor::Check;

#[test]
fn finds_the_program_beside_the_app() {
    let folder = std::env::temp_dir().join(format!("desk-app-startup-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let exe = folder.join("shade-desk-app");
    let missing = desk_program(&exe).unwrap_err();
    assert!(missing.contains("cargo build -p shade-desk"), "{missing}");
    let program = folder.join(if cfg!(windows) { "shade-desk.exe" } else { "shade-desk" });
    std::fs::write(&program, "").unwrap();
    assert_eq!(desk_program(&exe).unwrap(), program);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn says_the_missing_program_first_then_the_failed_tools() {
    let check = |name: &str, ok: bool| Check {
        name: name.into(),
        ok,
        not_started: false,
        detail: format!("{name} detail"),
    };
    let tools = vec![check("node", true), check("docker", false)];
    assert_eq!(
        problems(&Err("no program".into()), tools.clone()),
        ["no program", "docker: docker detail"]
    );
    assert_eq!(problems(&Ok("shade-desk".into()), tools), ["docker: docker detail"]);
}
