//! The words of `shade-desk test` become the run it asks for.

use desk_core::test_run::Suite;
use shade_desk::test_runs::request;

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|word| word.to_string()).collect()
}

#[test]
fn the_first_word_picks_the_suite_and_the_rest_are_files() {
    let browser = request(words(&["browser", "tokens", "login"]), false);
    assert_eq!(browser.suite, Suite::Browser);
    assert_eq!(browser.files, words(&["tokens", "login"]));

    let unit = request(words(&["unit"]), true);
    assert_eq!((unit.suite, unit.files.len(), unit.affected), (Suite::Unit, 0, true));

    let plain = request(words(&["a.test.ts"]), false);
    assert_eq!(plain.suite, Suite::Unit);
    assert_eq!(plain.files, words(&["a.test.ts"]));
}
