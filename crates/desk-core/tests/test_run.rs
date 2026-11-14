//! SHADE's tests run in a fake SHADE checkout whose vitest and browser runner are a few lines of Node each; skipped
//! (with a note) without Node.

mod fixtures;

use desk_core::home::Home;
use desk_core::registry::Registry;
use desk_core::test_run::{Suite, check_filter, run};
use fixtures::{TempDir, write};

fn node() -> bool {
    std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
}

/// A SHADE checkout whose test programs print their arguments and fail when one of them is `fails`.
fn checkout(dir: &std::path::Path) {
    fixtures::shade_checkout(dir);
    let program = "const a = process.argv.slice(2)\nconsole.log('ran ' + a.join(' '))\nprocess.exit(a.includes('fails') ? 1 : 0)\n";
    write(
        dir,
        "node_modules/vitest/package.json",
        r#"{"bin":{"vitest":"vitest.mjs"}}"#,
    );
    write(dir, "node_modules/vitest/vitest.mjs", program);
    write(dir, "scripts/e2e-build.mjs", "console.log('built')\n");
    write(dir, "e2e/run.ts", program);
}

#[test]
fn only_test_files_and_names_are_taken() {
    assert!(check_filter("apps/api/test/console/create-token.test.ts").is_ok());
    assert!(check_filter("--reporter=json").is_err());
    assert!(check_filter("").is_err());
    assert!(check_filter("a\nb").is_err());
}

#[tokio::test]
async fn unit_tests_run_under_the_lock_and_browser_tests_through_shades_runner() {
    if !node() {
        eprintln!("skipped: needs Node");
        return;
    }
    let dir = TempDir::new();
    let folder = dir.path().join("blog");
    checkout(&folder);
    let home = Home::at(dir.path().join("home"));
    let site = Registry::default().add(&folder, None).unwrap().clone();
    let lock = dir.path().join("shade-e2e.lock");

    let outcome = run(&home, &site, Suite::Unit, &["a.test.ts".into()], &lock)
        .await
        .unwrap();
    assert!(outcome.passed, "{}", outcome.tail);
    assert!(outcome.tail.contains("ran run a.test.ts"), "{}", outcome.tail);
    assert!(!lock.exists(), "the lock is let go");

    let outcome = run(&home, &site, Suite::Unit, &["fails".into()], &lock).await.unwrap();
    assert!(!outcome.passed);

    let outcome = run(&home, &site, Suite::Browser, &["tokens".into()], &lock)
        .await
        .unwrap();
    assert!(outcome.passed, "{}", outcome.tail);
    assert!(
        outcome.tail.contains("built") && outcome.tail.contains("ran test tokens"),
        "{}",
        outcome.tail
    );
    // Each run's log starts empty.
    assert!(!outcome.tail.contains("a.test.ts"));

    std::fs::remove_file(folder.join("e2e/run.ts")).unwrap();
    assert!(run(&home, &site, Suite::Browser, &[], &lock).await.is_err());
    assert!(
        run(&home, &site, Suite::Unit, &["--watch".into()], &lock)
            .await
            .is_err()
    );
}
