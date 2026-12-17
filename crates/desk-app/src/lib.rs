//! Shade Desk's app (plans/d3-plan-2026-11-14.md): a window on top of the daemon. The window calls Rust through typed
//! commands (api.rs; their TypeScript is app/bindings.ts); Rust holds the line to the daemon (link.rs), which the
//! window never reaches itself, and passes the daemon's news on as the Tauri event `desk`. While the app is worked on,
//! the same commands also answer on 127.0.0.1 for the dev server's page (devbridge.rs).

pub mod api;
pub mod bucket;
pub mod checkout;
pub mod console;
#[cfg(debug_assertions)]
mod devbridge;
pub mod doctor;
pub mod editor;
pub mod env;
pub mod events;
pub mod import;
pub mod link;
pub mod live;
pub mod logs;
pub mod modules;
pub mod queue;
pub mod startup;
pub mod table;
pub mod tests;
pub mod tray;
pub mod update;

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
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
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        // Where the window was and how big.
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED)
                .build(),
        )
        .invoke_handler(commands.invoke_handler())
        // Closing the window hides it: the tray keeps the app, and the daemon and the sites run on regardless.
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .setup(|app| {
            // The data folder chosen in Settings, if any: applied before anything reads the home.
            let config_dir = app.path().app_config_dir().map_err(|error| error.to_string())?;
            if let Some(folder) = api::saved_data_folder(&config_dir) {
                // Safety: called once at setup, before any other thread reads the environment.
                unsafe { std::env::set_var("SHADE_DESK_HOME", &folder) };
            }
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
                updates: update::Updates::default(),
                config_dir,
            });
            desk.updates.attach(app.handle().clone());
            app.manage(desk.clone());
            tray::start(app.handle(), &link.live())?;
            let handle = app.handle().clone();
            link.observe(Box::new(move |before, after| {
                tray::refresh(&handle, after);
                alert(&handle, before, after);
            }));
            tauri::async_runtime::spawn(link.follow());
            #[cfg(debug_assertions)]
            devbridge::start(desk, events);
            #[cfg(not(debug_assertions))]
            let _ = (desk, events);

            let builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App(PathBuf::from("index.html")))
                .title("Shade Desk")
                .inner_size(1200.0, 800.0)
                .min_inner_size(MIN_WIDTH, MIN_HEIGHT);
            // The window's own title bar (TitleBar.vue), as in Haunt: on macOS over the system's traffic lights,
            // elsewhere with Desk's own window buttons and no system frame (the shadow keeps the edges for resizing).
            #[cfg(target_os = "macos")]
            let builder = builder
                .title_bar_style(tauri::TitleBarStyle::Overlay)
                .hidden_title(true);
            #[cfg(not(target_os = "macos"))]
            let builder = builder.decorations(false).shadow(true);
            builder.build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("the app could not start");
}

/// An agent's action waiting for a yes brings the window to the front; it and a site that failed are also said in a
/// notification while the window is hidden.
fn alert(app: &tauri::AppHandle, before: &live::Live, after: &live::Live) {
    use tauri_plugin_notification::NotificationExt;
    let visible = app
        .get_webview_window("main")
        .and_then(|window| window.is_visible().ok())
        .unwrap_or(false);
    let notify = |title: String, body: String| {
        let _ = app.notification().builder().title(title).body(body).show();
    };
    for confirmation in after.new_confirmations(before) {
        if !visible {
            notify(
                format!("An agent asks to {} {}", confirmation.action, confirmation.site),
                format!("Type {} in Shade Desk to confirm it.", confirmation.site),
            );
        }
        tray::show(app);
    }
    if !visible {
        for site in after.newly_failed(before) {
            notify(
                format!("{} failed", site.name),
                site.message.clone().unwrap_or_default(),
            );
        }
    }
}

/// The smallest window, which every screen is checked at.
pub const MIN_WIDTH: f64 = 800.0;
pub const MIN_HEIGHT: f64 = 560.0;
