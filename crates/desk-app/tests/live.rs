use desk_app::live::{Daemon, Live, State};
use desk_core::daemon::{self, Confirmation, Event, SiteState};
use std::path::PathBuf;

fn site(name: &str, state: daemon::State) -> SiteState {
    SiteState {
        name: name.into(),
        folder: PathBuf::from(format!("C:/sites/{name}")),
        state,
        message: None,
        admin_url: format!("http://admin.{name}.localhost:4780"),
        frontend_url: None,
        processes: Vec::new(),
        services: Vec::new(),
        release: false,
        mode: desk_core::registry::Mode::Dev,
    }
}

fn confirmation(id: &str, site: &str) -> Confirmation {
    Confirmation {
        id: id.into(),
        site: site.into(),
        action: "migrate".into(),
        what: "runs the migrations".into(),
    }
}

#[test]
fn starts_from_everything_the_daemon_says() {
    let mut live = Live::default();
    assert_eq!(live.daemon, Daemon::Connecting);
    assert!(live.apply(Event::Sites {
        sites: vec![
            site("zeta", daemon::State::Running),
            site("alpha", daemon::State::Stopped)
        ],
        confirmations: vec![confirmation("1", "zeta")],
    }));
    assert_eq!(live.daemon, Daemon::Running);
    let names: Vec<_> = live.sites.iter().map(|site| site.name.as_str()).collect();
    assert_eq!(names, ["alpha", "zeta"], "sorted by name");
    assert_eq!(live.sites[1].state, State::Running);
    assert_eq!(live.confirmations.len(), 1);
}

#[test]
fn follows_sites_added_changed_and_removed() {
    let mut live = Live::default();
    live.apply(Event::Sites {
        sites: vec![site("blog", daemon::State::Stopped)],
        confirmations: vec![confirmation("1", "blog")],
    });
    live.apply(Event::Site {
        site: site("blog", daemon::State::Starting),
    });
    live.apply(Event::Site {
        site: site("app", daemon::State::Stopped),
    });
    assert_eq!(live.sites.len(), 2);
    assert_eq!(live.sites[0].name, "app");
    assert_eq!(live.site("blog").unwrap().state, State::Starting);
    live.apply(Event::Removed { name: "blog".into() });
    assert!(live.site("blog").is_none());
    assert!(
        live.confirmations.is_empty(),
        "a removed site's confirmations go with it"
    );
}

#[test]
fn follows_confirmations_asked_and_answered() {
    let mut live = Live::default();
    live.apply(Event::Confirm {
        confirmation: confirmation("7", "blog"),
    });
    live.apply(Event::Confirm {
        confirmation: confirmation("7", "blog"),
    });
    assert_eq!(live.confirmations.len(), 1, "the same one once");
    live.apply(Event::Answered {
        id: "7".into(),
        confirmed: true,
    });
    assert!(live.confirmations.is_empty());
}

#[test]
fn a_snapshot_changes_nothing_shown_and_a_lost_daemon_forgets_everything() {
    let mut live = Live::default();
    live.apply(Event::Sites {
        sites: vec![site("blog", daemon::State::Running)],
        confirmations: Vec::new(),
    });
    assert!(!live.apply(Event::SnapshotDeleted {
        site: "blog".into(),
        id: "1".into(),
    }));
    live.lost(Some("it crashed".into()));
    assert_eq!(
        live.daemon,
        Daemon::Stopped {
            problem: Some("it crashed".into())
        }
    );
    assert!(live.sites.is_empty());
}

#[test]
fn says_which_sites_failed_and_which_confirmations_are_new() {
    let mut before = Live::default();
    before.apply(Event::Sites {
        sites: vec![
            site("blog", daemon::State::Failed),
            site("shop", daemon::State::Starting),
        ],
        confirmations: vec![confirmation("1", "blog")],
    });
    let mut after = before.clone();
    after.apply(Event::Site {
        site: site("shop", daemon::State::Failed),
    });
    after.apply(Event::Confirm {
        confirmation: confirmation("2", "shop"),
    });
    let failed: Vec<_> = after
        .newly_failed(&before)
        .iter()
        .map(|site| site.name.as_str())
        .collect();
    assert_eq!(failed, ["shop"], "blog had failed already");
    let asked: Vec<_> = after.new_confirmations(&before).iter().map(|c| c.id.as_str()).collect();
    assert_eq!(asked, ["2"]);
}

#[test]
fn a_site_with_mail_on_has_its_inboxs_address() {
    let mut with_mail = site("blog", daemon::State::Running);
    with_mail.services = vec![desk_core::registry::Service::Mail];
    assert_eq!(
        desk_app::live::Site::from(with_mail).mail_url.as_deref(),
        Some("http://mail.blog.localhost:4780")
    );
    assert_eq!(
        desk_app::live::Site::from(site("blog", daemon::State::Running)).mail_url,
        None
    );
}
