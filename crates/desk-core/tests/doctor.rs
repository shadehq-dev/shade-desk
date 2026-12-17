use desk_core::Error;
use desk_core::doctor::{Part, dev_port, major, part, valkey_part};
use std::path::Path;

#[test]
fn reads_major_versions() {
    assert_eq!(major("v26.13.0"), Some(26));
    assert_eq!(major("12.18.0\n"), Some(12));
    assert_eq!(major("postgres"), None);
}

#[test]
fn takes_a_missing_or_stopped_valkey_container_as_not_started() {
    let no_ping = || -> desk_core::Result<()> { panic!("a container that is not running is not pinged") };
    // Docker's "No such container", as Valkey::state reports it.
    assert_eq!(valkey_part(Ok(None), no_ping), Part::NotStarted { docker_down: false });
    assert_eq!(
        valkey_part(Ok(Some("exited".into())), no_ping),
        Part::NotStarted { docker_down: false }
    );
    assert_eq!(
        valkey_part(Err(Error::new("Docker does not answer; is it running?")), no_ping),
        Part::NotStarted { docker_down: true }
    );
}

#[test]
fn takes_a_running_container_that_does_not_answer_as_failed() {
    assert_eq!(
        valkey_part(Ok(Some("running".into())), || Ok(())),
        Part::Answers(String::new())
    );
    assert_eq!(
        valkey_part(Ok(Some("running".into())), || Err(Error::new(
            "Desk's Valkey answered LOADING"
        ))),
        Part::Failed("Desk's Valkey answered LOADING".into())
    );
    assert_eq!(
        valkey_part(Ok(Some("restarting".into())), || Ok(())),
        Part::Failed("Desk's Valkey container is restarting".into())
    );
}

#[test]
fn not_started_is_expected_until_a_site_needs_it() {
    let waiting = part("valkey", false, Part::NotStarted { docker_down: false });
    assert!(waiting.ok && waiting.not_started);
    assert_eq!(waiting.detail, "Starts with the first site you start.");
    let no_docker = part("valkey", false, Part::NotStarted { docker_down: true });
    assert!(no_docker.ok && no_docker.not_started);
    assert_eq!(
        no_docker.detail,
        "Starts with the first site you start. Docker must be running."
    );

    let needed = part("valkey", true, Part::NotStarted { docker_down: true });
    assert!(!needed.ok && !needed.not_started);
    assert!(needed.detail.contains("Docker"));
    let failed = part("postgres", false, Part::Failed("port 5480 is held".into()));
    assert!(!failed.ok && !failed.not_started);
}

#[test]
fn a_workspaces_development_port_is_free_or_a_pnpm_dev_beside_desk() {
    let folder = Path::new(r"C:\work\shade-workspace");
    let free = dev_port("workspace dev port 3000", 3000, true, None, folder);
    assert!(free.ok && !free.not_started);
    assert_eq!(free.detail, "free");

    // Held by a node process (an orphaned `pnpm dev`): the fix names `pnpm dev:stop` in the workspace.
    let held = dev_port(
        "workspace dev port 4000",
        4000,
        false,
        Some("node.exe (pid 1234)".into()),
        folder,
    );
    assert!(!held.ok && !held.not_started);
    assert!(held.detail.contains("held by node.exe (pid 1234)"));
    assert!(held.detail.contains("`pnpm dev:stop` in C:\\work\\shade-workspace"));

    // Held, and the holder could not be read (not Windows): the fix is named all the same.
    let unknown = dev_port("workspace dev port 4321", 4321, false, None, folder);
    assert!(!unknown.ok);
    assert!(unknown.detail.contains("held;") && unknown.detail.contains("`pnpm dev:stop`"));
}
