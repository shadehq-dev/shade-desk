use desk_app::events::Events;
use desk_app::link::Link;
use desk_app::logs::{Follows, names};
use desk_core::home::Home;
use std::sync::Arc;

fn link(name: &str) -> (Arc<Link>, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("desk-app-logs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let link = Link::new(Home::at(&root), Err("no program".into()), Arc::new(Events::default()));
    (link, root)
}

#[test]
fn lists_the_logs_a_site_has_in_their_order() {
    let (link, root) = link("names");
    assert!(names(&link, "blog").is_empty(), "no logs before the first start");
    let folder = Home::at(&root).logs_dir("blog");
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["setup", "api", "other"] {
        std::fs::write(folder.join(format!("{name}.log")), "").unwrap();
    }
    assert_eq!(names(&link, "blog"), ["api", "setup"]);
    std::fs::remove_dir_all(&root).unwrap();
}

#[tokio::test]
async fn refuses_a_log_that_is_not_one_and_a_daemon_that_is_not_running() {
    let (link, _) = link("refuses");
    let follows = Follows::default();
    let events = Arc::new(Events::default());
    let wrong = follows
        .start(&link, events.clone(), "blog", "../secrets", "1".into())
        .await
        .unwrap_err();
    assert!(wrong.contains("There is no ../secrets log"), "{wrong}");
    let stopped = follows
        .start(&link, events, "blog", "api", "1".into())
        .await
        .unwrap_err();
    assert_eq!(stopped, "The daemon is not running.");
}
