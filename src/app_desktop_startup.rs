//! Native command-line navigation starts after HWND adoption. Its initial
//! history entry points back to the packaged home when one is installed.
use super::*;
use std::ffi::OsStr;

impl App {
    pub(crate) fn configure_desktop_home(&mut self, path: PathBuf) {
        if !path.is_file() { return; }
        let Ok(location) = navigation::explicit(&path) else { return };
        let entry = HistoryEntry { scroll_restoration: Default::default(), location: location.clone(), scroll: 0, request: crate::http::Request::Get,
            document: self.script_epoch, data: Default::default() };
        let Ok(history) = SessionHistory::shared(entry) else { return };
        self.history = session_history::HistorySlot::Local(history);
        self.home_location = location.clone();
        self.base_location = location.clone();
        self.location = location;
        self.address.set(&self.location.display());
    }

    pub(crate) fn begin_desktop_navigation(&mut self, argument: Option<&OsStr>) -> Option<u64> {
        let target = if let Some(argument) = argument {
            navigation::explicit(Path::new(argument)).or_else(|file_error| match argument.to_str() {
                Some(text) => navigation::address(text, &Location::home()),
                None => Err(file_error),
            })
        } else if let Some(home) = &self.profile.data().settings.home {
            navigation::address(home, &Location::home())
        } else { Ok(self.home_location.clone()) };
        match target {
            Ok(location) => {
                self.start_network(location, NavigationKind::New, crate::http::FetchMode::Normal);
                self.pending.as_ref().map(|pending| pending.id)
            }
            Err(error) => {
                self.navigation_error(&argument.map(|s| s.to_string_lossy()).unwrap_or_default(), error);
                None
            }
        }
    }

    /// Some(true) admits view options, Some(false) retires them on a
    /// superseding navigation or Stop, and None waits for the next real wake.
    pub(crate) fn desktop_view_ready(&self, request: u64) -> Option<bool> {
        if self.next_request != request { return Some(false); }
        if self.is_loading() { return None; }
        Some(self.committed_request == Some(request) || self.failed)
    }
}
