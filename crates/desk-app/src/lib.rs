//! Shade Desk's app (plans/d3-plan-2026-11-14.md): a window on top of the daemon. The window calls Rust through typed
//! commands (api.rs; their TypeScript is app/bindings.ts); Rust holds the line to the daemon (link.rs), which the
//! window never reaches itself, and passes the daemon's news on as the Tauri event `desk`. While the app is worked on,
//! the same commands also answer on 127.0.0.1 for the dev server's page (devbridge.rs).

pub mod api;
#[cfg(debug_assertions)]
mod devbridge;
pub mod editor;
pub mod events;
pub mod link;
pub mod live;
pub mod logs;
pub mod plugins;
pub mod startup;
pub mod table;

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_window_state::StateFlags;

use api::Desk;
use events::Events;
use link::Link;

/// The commands, for Tauri and for the window's generated bindings.
pub fn bindings() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        .commands(api::collect())
        // One shape per type, and a failed command throws its message, as every caller in the window expects.
        .disable_serde_phases()
        .error_handling(tauri_specta::ErrorHandlingMode::Throw)
}

pub fn run() {
    let commands = bindings();
    tauri::Builder::default()
        // First: a second start brings the window already running to the front instead of starting another app.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        // Where the window was and how big.
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED)
                .build(),
        )
        .invoke_handler(commands.invoke_handler())
        .setup(|app| {
            let home = desk_core::home::Home::from_env().map_err(|error| error.to_string())?;
            let program = startup::desk_program(&std::env::current_exe()?);
            let events = Arc::new(Events::default());
            let handle = app.handle().clone();
            events.attach(Box::new(move |news| {
                let _ = handle.emit("desk", news);
            }));
            let link = Link::new(home, program.clone(), events.clone());
            let desk = Arc::new(Desk {
                link: link.clone(),
                events: events.clone(),
                follows: logs::Follows::default(),
                program,
            });
            app.manage(desk.clone());
            tauri::async_runtime::spawn(link.follow());
            #[cfg(debug_assertions)]
            devbridge::start(desk, events);
            #[cfg(not(debug_assertions))]
            let _ = (desk, events);

            WebviewWindowBuilder::new(app, "main", WebviewUrl::App(PathBuf::from("index.html")))
                .title("Shade Desk")
                .inner_size(1200.0, 800.0)
                .min_inner_size(MIN_WIDTH, MIN_HEIGHT)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("the app could not start");
}

/// The smallest window, which every screen is checked at.
pub const MIN_WIDTH: f64 = 800.0;
pub const MIN_HEIGHT: f64 = 560.0;
