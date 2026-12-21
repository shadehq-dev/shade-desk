use desk_core::command::{finish, output_within, quiet};
use std::time::{Duration, Instant};

#[test]
fn a_program_past_its_limit_is_stopped() {
    let started = Instant::now();
    let error = output_within(
        quiet("node").args(["-e", "setTimeout(() => {}, 60000)"]),
        Vec::new(),
        Duration::from_secs(1),
        "waiting",
    )
    .unwrap_err();
    assert!(error.0.contains("did not finish within 1 s"), "{}", error.0);
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn much_in_and_much_out_does_not_wait_on_a_full_pipe() {
    // More than any pipe holds, both ways: the program writes back while it is still being written to.
    let input = "x".repeat(4 * 1024 * 1024).into_bytes();
    let out = output_within(
        quiet("node").args([
            "-e",
            "process.stdin.pipe(process.stdout); process.stdin.on('end', () => console.error('done'))",
        ]),
        input,
        Duration::from_secs(60),
        "echoing",
    )
    .unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout.len(), 4 * 1024 * 1024);
    assert_eq!(String::from_utf8_lossy(&out.stderr).trim(), "done");
}

#[test]
fn a_failing_program_still_answers_with_what_it_said() {
    let out = output_within(
        quiet("node").args(["-e", "console.log('said'); process.exit(3)"]),
        Vec::new(),
        Duration::from_secs(30),
        "failing",
    )
    .unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "said");
}

#[test]
fn a_noisy_stdout_does_not_hide_the_error() {
    // Twenty lines on stdout would push a single stderr line out of one shared tail of the joined text.
    let error = finish(
        quiet("node")
            .args([
                "-e",
                "for (let i = 0; i < 20; i++) console.log('info ' + i); console.error('REAL ERROR'); process.exit(1)",
            ])
            .output(),
        "migrating",
    )
    .unwrap_err();
    assert!(error.0.contains("REAL ERROR"), "{}", error.0);
    assert!(error.0.contains("info 19"), "{}", error.0);
}

/// What the program started is stopped with it: `cmd /c pnpm` past its limit leaves no pnpm or Node behind.
#[cfg(windows)]
#[test]
fn a_program_past_its_limit_is_stopped_with_what_it_started() {
    let dir = std::env::temp_dir().join(format!("desk-command-tree-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (started, mark) = (dir.join("started"), dir.join("still-ran"));
    // It says it runs at once, and would write its mark well after the limit.
    let grandchild = format!(
        "require('fs').writeFileSync({:?}, 'x'); setTimeout(() => require('fs').writeFileSync({:?}, 'x'), 5000)",
        started.display().to_string(),
        mark.display().to_string()
    );
    let script = format!(
        "require('child_process').spawn(process.execPath, ['-e', {:?}], {{ stdio: 'ignore' }}); setTimeout(() => {{}}, 60000)",
        grandchild
    );
    let error = output_within(
        quiet("node").args(["-e", &script]),
        Vec::new(),
        Duration::from_secs(3),
        "waiting",
    )
    .unwrap_err();
    assert!(error.0.contains("did not finish"), "{}", error.0);
    assert!(started.exists(), "the grandchild ran before the program was stopped");
    std::thread::sleep(Duration::from_secs(6));
    assert!(!mark.exists(), "the program's own child was stopped too");
    std::fs::remove_dir_all(&dir).unwrap();
}
