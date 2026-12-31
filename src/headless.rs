//! The modes without a window: a picture, an activity report or the source of
//! one page, or an input script. The page runs in its page process, like that of a tab.
use crate::app::session::{Limits, Session};
use crate::app::App;
use crate::desktop_startup::Views;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(crate) struct Outputs {
    pub(crate) picture: Option<PathBuf>,
    pub(crate) activity: Option<PathBuf>,
    pub(crate) source: Option<PathBuf>,
    /// The input script and the new folder for what it writes, instead of the others.
    pub(crate) script: Option<(PathBuf, PathBuf)>,
    /// How long the page goes on after it has loaded.
    pub(crate) wait: Duration,
}

pub(crate) fn run(browser: App, address: Option<OsString>, views: Views, outputs: Outputs) -> Result<(), String> {
    let mut session = Session::adopt(Box::new(browser), Limits::default()).map_err(|(_, error)| error)?;
    let window = session.window_ids().next().ok_or("The browser session has no tab.")?;
    session.with_active(window, |app| write(app, address, views, outputs))?
}

fn write(app: &mut App, address: Option<OsString>, views: Views, outputs: Outputs) -> Result<(), String> {
    // Timers run only in the time that the wait gives them.
    app.rest_page_timers(true);
    match address {
        Some(address) => app.open_argument(&address),
        None => app.open_startup_home(),
    }
    app.wait_for_load();
    app.run_page_timers(outputs.wait);
    app.show_page_errors();
    if let Some((script, folder)) = outputs.script { return app.run_input_script(&script, &folder); }
    if let Some(path) = outputs.activity {
        std::fs::write(&path, app.activity_report_export())
            .map_err(|error| format!("Cannot write activity report {}: {error}", path.display()))?;
    }
    if app.failed { return Err(app.status.clone()); }
    if let Some(path) = outputs.source {
        std::fs::write(&path, app.document_source())
            .map_err(|error| format!("Cannot write page source {}: {error}", path.display()))?;
    }
    let Some(path) = outputs.picture else { return Ok(()) };
    let detached = views.inspector_window;
    views.apply(app);
    // The page paints what the options have changed.
    app.wait_for_load();
    if app.failed { return Err(app.status.clone()); }
    write_picture(&if detached { app.draw_inspector_window() } else { app.draw() }, &path)
}

fn write_picture(canvas: &crate::paint::Canvas, path: &Path) -> Result<(), String> {
    if canvas.pixels.is_empty() { return Err("Could not allocate the drawing surface.".to_owned()); }
    let mut bytes = format!("P6\n{} {}\n255\n", canvas.width, canvas.height).into_bytes();
    bytes.extend(canvas.pixels.iter().flat_map(|pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8]));
    std::fs::File::create(path).and_then(|mut file| file.write_all(&bytes)).map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "headless_tests.rs"]
pub(crate) mod tests;
