//! The tray icon (plans/d3-plan-2026-11-14.md, section 6): every site, a running one with its addresses and Stop, a
//! stopped one with Start; open the window; stop every site; quit (the daemon and the sites keep running). Its menu is
//! made again from `Live` at each change (`entries`, which the tests read), and its items' ids say what they do
//! (`Action::parse`).

use crate::live::{Daemon, Live, State};

/// What a menu item does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Open,
    Quit,
    StopEverything,
    Up(String),
    Down(String),
    Frontend(String),
    Admin(String),
}

impl Action {
    pub fn id(&self) -> String {
        match self {
            Action::Open => "open".into(),
            Action::Quit => "quit".into(),
            Action::StopEverything => "stop-everything".into(),
            Action::Up(site) => format!("up:{site}"),
            Action::Down(site) => format!("down:{site}"),
            Action::Frontend(site) => format!("frontend:{site}"),
            Action::Admin(site) => format!("admin:{site}"),
        }
    }

    pub fn parse(id: &str) -> Option<Action> {
        Some(match id.split_once(':') {
            None => match id {
                "open" => Action::Open,
                "quit" => Action::Quit,
                "stop-everything" => Action::StopEverything,
                _ => return None,
            },
            Some(("up", site)) => Action::Up(site.into()),
            Some(("down", site)) => Action::Down(site.into()),
            Some(("frontend", site)) => Action::Frontend(site.into()),
            Some(("admin", site)) => Action::Admin(site.into()),
            Some(_) => return None,
        })
    }
}

/// One line of the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Item { action: Option<Action>, label: String },
    Site { label: String, items: Vec<Entry> },
    Separator,
}

fn item(action: Action, label: impl Into<String>) -> Entry {
    Entry::Item {
        action: Some(action),
        label: label.into(),
    }
}

/// The menu for `live`.
pub fn entries(live: &Live) -> Vec<Entry> {
    let mut entries = Vec::new();
    if live.daemon != Daemon::Running {
        entries.push(Entry::Item {
            action: None,
            label: "The daemon is not running".into(),
        });
    }
    for site in &live.sites {
        let (state, items) = match site.state {
            State::Running | State::Starting | State::Restarting => {
                let mut items = Vec::new();
                if let Some(frontend) = &site.frontend_url {
                    items.push(item(Action::Frontend(site.name.clone()), format!("Open {frontend}")));
                }
                items.push(item(
                    Action::Admin(site.name.clone()),
                    format!("Open {}", site.admin_url),
                ));
                items.push(Entry::Separator);
                items.push(item(Action::Down(site.name.clone()), "Stop"));
                (
                    match site.state {
                        State::Running => "running",
                        State::Restarting => "restarting",
                        _ => "starting",
                    },
                    items,
                )
            }
            State::Stopped | State::Failed => (
                if site.state == State::Failed {
                    "failed"
                } else {
                    "stopped"
                },
                vec![item(Action::Up(site.name.clone()), "Start")],
            ),
        };
        entries.push(Entry::Site {
            label: format!("{} ({state})", site.name),
            items,
        });
    }
    if !live.sites.is_empty() {
        entries.push(Entry::Separator);
    }
    entries.push(item(Action::Open, "Open Shade Desk"));
    if live
        .sites
        .iter()
        .any(|site| matches!(site.state, State::Running | State::Starting | State::Restarting))
    {
        entries.push(item(Action::StopEverything, "Stop every site"));
    }
    entries.push(Entry::Separator);
    entries.push(item(Action::Quit, "Quit Shade Desk (the sites keep running)"));
    entries
}

/// Makes the tray icon, with `live`'s menu.
pub fn start(app: &tauri::AppHandle, live: &Live) -> tauri::Result<()> {
    let mut tray = tauri::tray::TrayIconBuilder::with_id("main")
        .tooltip("Shade Desk")
        .menu(&menu(app, &entries(live))?)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| {
            if let Some(action) = Action::parse(event.id().as_ref()) {
                act(app, action);
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Makes the menu again from `live`.
pub fn refresh(app: &tauri::AppHandle, live: &Live) {
    let entries = entries(live);
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let (Some(tray), Ok(menu)) = (handle.tray_by_id("main"), menu(&handle, &entries)) {
            let _ = tray.set_menu(Some(menu));
        }
    });
}

fn menu(app: &tauri::AppHandle, entries: &[Entry]) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
    let menu = Menu::new(app)?;
    for entry in entries {
        match entry {
            Entry::Item { action, label } => menu.append(&MenuItem::with_id(
                app,
                action.as_ref().map(Action::id).unwrap_or_default(),
                label,
                action.is_some(),
                None::<&str>,
            )?)?,
            Entry::Separator => menu.append(&PredefinedMenuItem::separator(app)?)?,
            Entry::Site { label, items } => {
                let submenu = Submenu::new(app, label, true)?;
                for item in items {
                    match item {
                        Entry::Item { action, label } => submenu.append(&MenuItem::with_id(
                            app,
                            action.as_ref().map(Action::id).unwrap_or_default(),
                            label,
                            action.is_some(),
                            None::<&str>,
                        )?)?,
                        Entry::Separator => submenu.append(&PredefinedMenuItem::separator(app)?)?,
                        Entry::Site { .. } => {}
                    }
                }
                menu.append(&submenu)?;
            }
        }
    }
    Ok(menu)
}

/// Brings the window back, unminimised and in front.
pub fn show(app: &tauri::AppHandle) {
    use tauri::Manager;
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn act(app: &tauri::AppHandle, action: Action) {
    use tauri::Manager;
    let desk = app.state::<std::sync::Arc<crate::api::Desk>>().inner().clone();
    let call = |path: String| {
        let desk = desk.clone();
        tauri::async_runtime::spawn(async move {
            let _ = desk.link.call(hyper::Method::POST, &path, None).await;
        });
    };
    match action {
        Action::Open => show(app),
        Action::Quit => app.exit(0),
        Action::Up(site) => call(format!("/sites/{site}/up")),
        Action::Down(site) => call(format!("/sites/{site}/down")),
        Action::StopEverything => {
            for site in desk.link.live().sites {
                if matches!(site.state, State::Running | State::Starting | State::Restarting) {
                    call(format!("/sites/{}/down", site.name));
                }
            }
        }
        Action::Frontend(ref site) | Action::Admin(ref site) => {
            let admin = matches!(action, Action::Admin(_));
            if let Some(site) = desk.link.live().site(site) {
                let url = match (admin, &site.frontend_url) {
                    (false, Some(frontend)) => frontend.clone(),
                    _ => site.admin_url.clone(),
                };
                let _ = shade_desk::browser::open(&url);
            }
        }
    }
}
