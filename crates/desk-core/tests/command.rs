use desk_core::command::{output_within, quiet};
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
