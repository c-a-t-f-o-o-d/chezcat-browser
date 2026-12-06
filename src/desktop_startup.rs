//! Command-line presentation choices are applied in the same order to a render
//! and to the initial interactive tab once its navigation is ready.
use crate::app::App;

pub(crate) struct Views {
    pub(crate) source: bool,
    pub(crate) resources: bool,
    pub(crate) find: Option<String>,
    pub(crate) scroll: i32,
    pub(crate) inspector: Option<String>,
    pub(crate) inspector_window: bool,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) browser: Option<String>,
}

impl Views {
    pub(crate) fn needed(&self) -> bool {
        self.source || self.resources || self.find.is_some() || self.scroll != 0 || self.inspector.is_some() || self.browser.is_some()
    }

    pub(crate) fn apply(self, app: &mut App) {
        if self.source { app.show_source(); }
        if self.resources { app.show_resources(); }
        if let Some(query) = self.find { app.search(&query); }
        app.scroll_by(self.scroll);
        if let Some(tab) = self.inspector {
            app.open_inspector();
            app.inspector_tab_by_name(&tab);
            if self.inspector_window {
                app.detach_inspector();
                app.inspector_window_size(self.width, self.height);
            }
        }
        match self.browser.as_deref() {
            Some("settings") => app.show_settings(),
            Some("appearance") => app.show_appearance_settings(),
            Some("passwords") => app.show_passwords(),
            Some("bookmarks") => app.show_bookmarks(),
            Some("downloads") => app.show_downloads(),
            Some("download-settings") => app.show_download_settings(),
            _ => {}
        }
    }
}
