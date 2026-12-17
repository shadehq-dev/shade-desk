use desk_app::live::{Daemon, Live, Process, Site, State};
use desk_app::tray::{Action, Entry, entries};

fn site(name: &str, state: State, frontend: bool) -> Site {
    Site {
        name: name.into(),
        folder: format!("C:/sites/{name}"),
        state,
        message: None,
        admin_url: format!("http://admin.{name}.localhost:4780"),
        frontend_url: frontend.then(|| format!("http://{name}.localhost:4780")),
        mail_url: None,
        processes: Vec::<Process>::new(),
        services: Vec::new(),
        release: false,
        mode: "dev".into(),
    }
}

fn actions(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .flat_map(|entry| match entry {
            Entry::Item { action, .. } => action.iter().map(Action::id).collect::<Vec<_>>(),
            Entry::Site { items, .. } => actions(items),
            Entry::Separator => Vec::new(),
        })
        .collect()
}

#[test]
fn lists_running_sites_with_their_addresses_and_stopped_ones_to_start() {
    let live = Live {
        daemon: Daemon::Running,
        sites: vec![site("blog", State::Running, true), site("shop", State::Failed, false)],
        confirmations: Vec::new(),
    };
    let menu = entries(&live);
    assert!(matches!(&menu[0], Entry::Site { label, .. } if label == "blog (running)"));
    assert!(matches!(&menu[1], Entry::Site { label, .. } if label == "shop (failed)"));
    assert_eq!(
        actions(&menu),
        [
            "frontend:blog",
            "admin:blog",
            "down:blog",
            "up:shop",
            "open",
            "stop-everything",
            "quit"
        ]
    );
}

#[test]
fn says_when_the_daemon_is_not_running_and_offers_no_stop_with_nothing_running() {
    let menu = entries(&Live::default());
    assert!(matches!(&menu[0], Entry::Item { action: None, label } if label == "The daemon is not running"));
    assert_eq!(actions(&menu), ["open", "quit"]);
}

#[test]
fn reads_back_every_actions_id() {
    for action in [
        Action::Open,
        Action::Quit,
        Action::StopEverything,
        Action::Up("blog".into()),
        Action::Down("blog".into()),
        Action::Frontend("blog".into()),
        Action::Admin("blog".into()),
    ] {
        assert_eq!(Action::parse(&action.id()), Some(action));
    }
    assert_eq!(Action::parse("delete:blog"), None);
    assert_eq!(Action::parse(""), None);
}
