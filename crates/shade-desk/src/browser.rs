//! Opening an address in the developer's own browser.

use desk_core::Result;
use desk_core::command::quiet;
use desk_core::daemon::SiteState;

/// The address `shade-desk open` and the `open_url` tool give: the frontend, or the admin when it is asked for or the
/// site has no frontend.
pub fn site_url(site: &SiteState, admin: bool) -> String {
    match (admin, &site.frontend_url) {
        (false, Some(frontend)) => frontend.clone(),
        _ => site.admin_url.clone(),
    }
}

/// Opens `url` in the system's browser.
pub fn open(url: &str) -> Result<()> {
    let mut command = if cfg!(windows) {
        // Through the shell's URL handler, as Haunt does: `start` would read & and ^ in the address as its own.
        let mut command = quiet("rundll32");
        command.args(["url.dll,FileProtocolHandler", url]);
        command
    } else {
        let mut command = quiet(if cfg!(target_os = "macos") { "open" } else { "xdg-open" });
        command.arg(url);
        command
    };
    command.spawn()?;
    Ok(())
}
