//! SHADE's tests run in a fake SHADE checkout whose vitest and browser runner are a few lines of Node each; skipped
//! (with a note) without Node.

mod fixtures;

use desk_core::home::Home;
use desk_core::registry::Registry;
use desk_core::test_run::{Record, Request, Suite, check, check_filter, history, record, remember, report_dir, run};
use fixtures::{TempDir, write};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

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
    // The affected runners say whether Desk's lock is passed on to them, so SHADE's own locked scripts never wait.
    write(
        dir,
        "scripts/test-affected.mjs",
        "console.log('affected unit, lock held by ' + process.env.SHADE_TEST_LOCK_HELD)
",
    );
    write(
        dir,
        "scripts/e2e-affected.mjs",
        "console.log('affected browser')
",
    );
}

fn request(suite: Suite, files: &[&str], affected: bool) -> Request {
    Request {
        suite,
        files: files.iter().map(|file| file.to_string()).collect(),
        affected,
    }
}

#[test]
fn only_test_files_and_names_are_taken() {
    assert!(check_filter("apps/api/test/console/create-token.test.ts").is_ok());
    assert!(check_filter("--reporter=json").is_err());
    assert!(check_filter("").is_err());
    assert!(check_filter("a\nb").is_err());
}

#[test]
fn affected_picks_its_own_files() {
    assert!(check(&request(Suite::Unit, &[], true)).is_ok());
    assert!(check(&request(Suite::Unit, &["a.test.ts"], false)).is_ok());
    assert!(check(&request(Suite::Unit, &["a.test.ts"], true)).is_err());
    assert!(check(&request(Suite::Browser, &["--ui"], false)).is_err());
}

#[test]
fn a_site_keeps_its_last_twenty_runs_newest_first() {
    let dir = TempDir::new();
    let home = Home::at(dir.path());
    assert!(history(&home, "blog").unwrap().is_empty());
    for second in 0..25u64 {
        remember(&home, "blog", &record(&request(Suite::Unit, &[], false), second, &[])).unwrap();
    }
    let runs = history(&home, "blog").unwrap();
    assert_eq!(runs.len(), 20);
    assert!(runs[0].started.ends_with(":24Z"), "{}", runs[0].started);

    // A run that ends is updated in its place.
    let ended = Record {
        passed: Some(true),
        seconds: Some(3),
        ..runs[0].clone()
    };
    remember(&home, "blog", &ended).unwrap();
    let runs = history(&home, "blog").unwrap();
    assert_eq!((runs.len(), &runs[0]), (20, &ended));
}

#[test]
fn runs_started_in_the_same_second_have_their_own_ids() {
    let unit = request(Suite::Unit, &[], false);
    let first = record(&unit, 7, &[]);
    let second = record(&unit, 7, std::slice::from_ref(&first.id));
    let third = record(&unit, 7, &[first.id.clone(), second.id.clone()]);
    assert_eq!(second.id, format!("{}-2", first.id));
    assert_eq!(third.id, format!("{}-3", first.id));
    assert_eq!(
        record(&unit, 8, std::slice::from_ref(&first.id)).id.len(),
        first.id.len()
    );
}

#[tokio::test]
async fn a_run_stops_when_asked_with_its_programs() {
    if !node() {
        eprintln!("skipped: needs Node");
        return;
    }
    let dir = TempDir::new();
    let folder = dir.path().join("blog");
    checkout(&folder);
    write(
        &folder,
        "e2e/run.ts",
        "console.log('hanging')\nsetTimeout(() => {}, 600000)\n",
    );
    let home = Home::at(dir.path().join("home"));
    let site = Registry::default().add(&folder, None).unwrap().clone();
    let stop = Notify::new();
    let begun = Instant::now();
    let browser = request(Suite::Browser, &[], false);
    let lock = dir.path().join("shade-e2e.lock");
    let running = run(&home, &site, &browser, &lock, &stop);
    let stopping = async {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        stop.notify_one();
    };
    let (outcome, ()) = tokio::join!(running, stopping);
    assert!(outcome.unwrap_err().0.contains("Stopped"));
    assert!(begun.elapsed() < Duration::from_secs(30));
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

    let outcome = run(
        &home,
        &site,
        &request(Suite::Unit, &["a.test.ts"], false),
        &lock,
        &Notify::new(),
    )
    .await
    .unwrap();
    assert!(outcome.passed, "{}", outcome.tail);
    assert!(outcome.tail.contains("ran run a.test.ts"), "{}", outcome.tail);
    assert!(!lock.exists(), "the lock is let go");
    assert!(!outcome.report, "only browser runs leave a report");

    let outcome = run(
        &home,
        &site,
        &request(Suite::Unit, &["fails"], false),
        &lock,
        &Notify::new(),
    )
    .await
    .unwrap();
    assert!(!outcome.passed);

    let outcome = run(&home, &site, &request(Suite::Unit, &[], true), &lock, &Notify::new())
        .await
        .unwrap();
    let pid = std::process::id().to_string();
    assert!(
        outcome.tail.contains(&format!("affected unit, lock held by {pid}")),
        "{}",
        outcome.tail
    );

    let outcome = run(
        &home,
        &site,
        &request(Suite::Browser, &["tokens"], false),
        &lock,
        &Notify::new(),
    )
    .await
    .unwrap();
    assert!(outcome.passed, "{}", outcome.tail);
    assert!(
        outcome.tail.contains("built") && outcome.tail.contains("ran test --reporter=list,html tokens"),
        "{}",
        outcome.tail
    );
    assert!(!outcome.report, "the fake runner writes no report");

    // A report written during the run is found.
    write(
        &folder,
        "e2e/run.ts",
        "require('fs').mkdirSync('playwright-report', { recursive: true }); require('fs').writeFileSync('playwright-report/index.html', 'report')
",
    );
    let outcome = run(
        &home,
        &site,
        &request(Suite::Browser, &[], false),
        &lock,
        &Notify::new(),
    )
    .await
    .unwrap();
    assert!(outcome.report, "{}", outcome.tail);
    assert!(report_dir(&site).join("index.html").is_file());

    let outcome = run(&home, &site, &request(Suite::Browser, &[], true), &lock, &Notify::new())
        .await
        .unwrap();
    assert!(outcome.tail.contains("affected browser"), "{}", outcome.tail);

    std::fs::remove_file(folder.join("e2e/run.ts")).unwrap();
    assert!(
        run(
            &home,
            &site,
            &request(Suite::Browser, &[], false),
            &lock,
            &Notify::new()
        )
        .await
        .is_err()
    );
    assert!(
        run(
            &home,
            &site,
            &request(Suite::Unit, &["--watch"], false),
            &lock,
            &Notify::new()
        )
        .await
        .is_err()
    );
}
