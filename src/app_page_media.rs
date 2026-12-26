//! Source-scoped media notifications for a worker-owned document. The shell
//! retains the physical player; only the document owner calls author handlers.
use super::*;
use crate::app::page_document::PageDocument;
use crate::app::page_worker::{Command, PageKey, Ticket};
use crate::embedded_video::{Completion as Decoded, Selection, Snapshot, VideoElement};
use crate::media_tasks::{Film, Tasks};

pub(crate) struct PageMediaCommand {
    /// The film that has loaded, its element, and whether it can play.
    decoded: Option<(Film, usize, bool)>,
    snapshot: Option<Snapshot>,
    ready: bool,
    native_pause: bool,
    cancel: bool,
    notifications: usize,
}

pub(crate) struct PageMediaResult {
    /// Whether the element still wants the film, and where it starts.
    decoded: Option<(Film, bool, Option<f64>)>,
    source: Option<Film>,
    selection: Option<(Selection, Result<VideoElement,String>)>,
    tasks: Option<Tasks>,
    pending_plays: usize,
    fault: Option<String>,
}

#[cfg(test)]
mod bytes {
    use super::*;
    use crate::wire::wire;
    wire!(struct PageMediaCommand { decoded, snapshot, ready, native_pause, cancel, notifications });
    wire!(struct PageMediaResult { decoded, source, selection, tasks, pending_plays, fault });
}

impl std::fmt::Debug for PageMediaResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageMediaResult")
            .field("selected", &self.selection.is_some())
            .field("pending_plays", &self.pending_plays)
            .field("fault", &self.fault)
            .finish()
    }
}

pub(crate) fn run_page_media(doc: &mut PageDocument, command: PageMediaCommand) -> PageMediaResult {
    let mut result = PageMediaResult {
        decoded: None,
        source: command
            .snapshot
            .as_ref()
            .map(|snapshot| snapshot.film.clone()),
        selection: None,
        tasks: None,
        pending_plays: 0,
        fault: None,
    };
    if let Some((film, node, has_metadata)) = command.decoded {
        let eligible = !film.retired()
            && doc.scripting.as_ref().and_then(|page| page.player_node()).or_else(|| crate::embedded_video::authored_node(&doc.document)) == Some(node);
        let start = if eligible && has_metadata {
            doc.scripting.as_mut().and_then(|page| page.take_media_default_start(&film))
        } else { None };
        result.decoded = Some((film, eligible, start));
    }
    let Some(page) = doc.scripting.as_mut() else {
        return result;
    };
    if command.cancel {
        page.cancel_media_pause();
    }
    if let Some(snapshot) = command
        .snapshot
        .filter(|s| !s.film.retired())
    {
        let scope = snapshot.film.clone();
        let queue = snapshot.tasks.clone();
        let node = snapshot.node;
        page.set_embedded_video(Some(snapshot));
        if command.native_pause && page.native_media_pause_enabled() {
            if let Err(problem) = page.request_native_media_pause(&mut doc.document, &mut doc.forms)
            {
                result.fault = Some(problem);
            }
        }
        if let Err(problem) = page.pause_player_outside(&mut doc.document, &mut doc.forms) { result.fault = Some(problem); }
        for _ in 0..command.notifications {
            if scope.retired() || result.fault.is_some() {
                break;
            }
            let Some((_, source, task)) = queue.take_task() else {
                break;
            };
            if source.node != node
                || source.film != scope
                || source.film.retired()
            {
                continue;
            }
            page.dispatch_media_task(&mut doc.document, &mut doc.forms, node, task);
        }
        if command.ready && !scope.retired() {
            page.finish_loading(&mut doc.document, &mut doc.forms);
        }
    }
    if page.has_media_promise_effects() {
        page.run_media_promise_cleanup(&mut doc.document, &mut doc.forms);
    }
    result.pending_plays = page.pending_media_play_count();
    if let Some(problem) = page.take_media_play_fault() {
        result.fault = Some(problem);
    }
    result.tasks = page.media_tasks();
    result.selection = page.take_media_selection().map(|selection| {
        let element = VideoElement::capture(&doc.document,selection.node);
        (selection,element)
    });
    result
}

#[derive(Default)]
pub(crate) struct NativeMedia {
    /// A load that waits for the word of the page, with the film it was for.
    decoded: Option<(Film, Decoded)>,
    page_key: Option<PageKey>,
    inflight: Option<Ticket>,
    observed: Option<Snapshot>,
    want_pause: bool,
    cancel: bool,
    displayed: Option<Arc<Bitmap>>,
}

fn changed(old: &Snapshot, new: &Snapshot) -> bool {
    old.film!=new.film
        || old.node != new.node
        || old.width != new.width
        || old.height != new.height
        || old.duration != new.duration
        || old.paused != new.paused
        || old.playing != new.playing
        || old.ended != new.ended
        || old.ready != new.ready
        || old.network != new.network
        || old.error_code != new.error_code
        || old.seeking != new.seeking
        || old.frame_ready != new.frame_ready
        || old.load_pending != new.load_pending
        || old.clock != new.clock
        || (!new.playing || new.clock == crate::embedded_video::ClockKind::AcknowledgedPcm)
            && old.position != new.position
}

impl App {
    pub(super) fn check_native_media_completion(&mut self, film: Film, decoded: Decoded) -> bool {
        self.sync_worker_media_key();
        self.native_page.media.decoded = Some((film, decoded));
        self.submit_worker_media();
        true
    }

    pub(in crate::app) fn request_worker_media_pause(&mut self) {
        self.sync_worker_media_key();
        self.native_page.media.want_pause = true;
        self.submit_worker_media();
    }

    fn sync_worker_media_key(&mut self) {
        let page_key = self.native_page_key();
        if self.native_page.media.page_key != page_key {
            self.native_page.media = NativeMedia {
                page_key,
                ..NativeMedia::default()
            };
        }
    }

    pub(in crate::app) fn abort_worker_media(&mut self) {
        self.sync_worker_media_key();
        self.native_page.media.cancel = true;
    }

    pub(in crate::app) fn submit_worker_media(&mut self) -> bool {
        if self.script_jobs_paused() {
            return false;
        }
        let Some(page_key) = self.native_page_key() else {
            return false;
        };
        self.sync_worker_media_key();
        if self.native_page.media.inflight.is_some() {
            return false;
        }
        let status = self.native_page_frame();
        let realm_work = status.is_some_and(|frame| frame.media_work);
        let snapshot = self.embedded_video_snapshot();
        let displayed = snapshot
            .as_ref()
            .and_then(|s| self.images.get(&s.node))
            .cloned();
        let new_pixels = match (&displayed, &self.native_page.media.displayed) {
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
            (None, None) => false,
            _ => true,
        };
        if new_pixels {
            self.native_page.media.displayed = displayed;
            self.request_native_presentation();
        }
        let notifications = snapshot
            .as_ref()
            .map_or(0, |s| s.tasks.count_tasks());
        let physical = snapshot.as_ref().is_some_and(|new| {
            self.native_page
                .media
                .observed
                .as_ref()
                .is_none_or(|old| changed(old, new))
        });
        if !physical
            && notifications == 0
            && !realm_work
            && self.native_page.media.decoded.is_none()
            && !self.native_page.media.want_pause
            && !self.native_page.media.cancel
        {
            return new_pixels;
        }
        let ready = self
            .embedded_video
            .as_ref()
            .is_some_and(|s| s.plan.is_none() && !s.aborted && !s.film.retired());
        let command = PageMediaCommand {
            decoded: self.native_page.media.decoded.as_ref()
                .map(|(film, decoded)| (film.clone(), decoded.plan.node, decoded.result.is_ok())),
            snapshot: snapshot.clone(),
            ready,
            native_pause: self.native_page.media.want_pause,
            cancel: self.native_page.media.cancel,
            notifications,
        };
        if let Ok(ticket) = self.try_native_page_command(Command::Media(page_key, command)) {
            self.native_page.media.inflight = Some(ticket);
            self.native_page.media.observed = snapshot;
            self.native_page.media.want_pause = false;
            self.native_page.media.cancel = false;
            return true;
        }
        false
    }

    pub(in crate::app) fn accept_native_media(&mut self, ticket: Ticket, result: PageMediaResult) {
        if self.native_page.media.inflight != Some(ticket)
            || self.native_page_key() != Some(ticket.page_key)
        {
            return;
        }
        self.native_page.media.inflight = None;
        if let Some((selection, element)) = result.selection {
            self.apply_media_selection(selection, result.tasks, element);
        }
        if let Some((film, eligible, start)) = result.decoded {
            if let Some((_, done)) = self.native_page.media.decoded.take_if(|(held, _)| *held == film) {
                self.accept_checked_embedded_video(done, eligible, start);
            }
        }
        let same_source = match (&self.embedded_video, &result.source) {
            (Some(binding), Some(source)) => {
                binding.film == *source && !source.retired()
            }
            (None, None) => true,
            _ => false,
        };
        if same_source {
            if result.pending_plays == 0 {
                if let Some(player) = &mut self.media {
                    player.script_play_waiting = false;
                }
            }
            if let Some(problem) = result.fault {
                self.fail_media_queue(problem);
            }
        }
        self.apply_media_pause();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::page_worker::InspectorCommand;
    use crate::app::session::{Limits, Session};

    #[test]
    fn native_media_metadata_events_and_pixels_match_the_bound_video() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error)
            .unwrap();
        let window = session.window_ids().next().unwrap();
        let tab = session.active(window).unwrap().unwrap();
        session.with_tab(tab, |app| {
            let (sender, wake) = std::sync::mpsc::channel();
            app.set_load_wake(Arc::new(move || { let _ = sender.send(()); }));
            app.scripts_enabled = true;
            app.resize(640, 800);
            app.open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/fixtures/authored-video.html"));
            let deadline = Instant::now() + Duration::from_secs(20);
            let mut evaluated = false;
            loop {
                app.poll_load();
                let captured = app.native_page_frame().is_some_and(|f| f.ready == Some("complete") &&
                    f.media_controls.is_some() && app.media_control_rect().is_some());
                if captured && !evaluated {
                    let page_key = app.native_page_key().unwrap();
                    let command = "if(!video.videoWidth||mediaEvents.indexOf('loadedmetadata')<0)throw Error('no metadata event');document.title='Native video '+video.videoWidth;";
                    evaluated = app.try_native_page_command(Command::Inspector(page_key, InspectorCommand::Evaluate(command.into()))).is_ok();
                }
                if evaluated && app.native_page_frame().is_some_and(|f| f.title.starts_with("Native video ")) { break; }
                let remaining = deadline.saturating_duration_since(Instant::now());
                assert!(!remaining.is_zero(), "Native video fixture timed out: {}", app.media_report());
                if wake.recv_timeout(remaining).is_err() {
                    let frame=app.native_page_frame();
                    panic!("No media or document completion: evaluated={evaluated}, status={:?}, title={:?}, ready={:?}, controls={:?}, errors={:?}, console={:?}, player={}",app.status,frame.map(|f| &f.title), frame.and_then(|f| f.ready),frame.and_then(|f| f.media_controls),frame.map(|f| f.script_errors),frame.and_then(|f| f.last_console.as_ref()),app.media_report());
                }
            }
            assert!(app.native_page_active());
            assert!(app.scripting.is_none());
            let player = app.media.as_ref().unwrap();
            let frame = app.native_page_frame().unwrap();
            assert_eq!(frame.title, format!("Native video {}", player.clip.width));
            assert_eq!(frame.script_errors, 0);
            let source = app.images.get(&player.node).unwrap();
            assert_eq!(source.width, player.clip.width as usize);
            assert!(frame.viewport.items.iter().any(|item| matches!(item, crate::layout::PaintItem::Image { node, .. } if *node == player.node)));
        }).unwrap();
    }

    #[test]
    fn native_media_pauses_outside_of_the_page_and_shows_again_when_it_returns() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        let tab = session.active(window).unwrap().unwrap();
        session.with_tab(tab, |app| {
            let (sender, wake) = std::sync::mpsc::channel();
            app.set_load_wake(Arc::new(move || { let _ = sender.send(()); }));
            app.scripts_enabled = true;
            app.resize(640, 800);
            app.open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/fixtures/authored-video.html"));
            let shown = |app: &App, node: usize| app.native_page_frame().is_some_and(|frame| frame.viewport.items.iter()
                .any(|item| matches!(item, crate::layout::PaintItem::Image { node: image, .. } if *image == node)));
            let wait = |app: &mut App, what: &str, ready: &dyn Fn(&App) -> bool| {
                let deadline = Instant::now() + Duration::from_secs(20);
                while !ready(app) {
                    let progressed = app.poll_load();
                    if ready(app) { break; }
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    assert!(!remaining.is_zero(), "{what}: {}", app.media_report());
                    if !progressed { let _ = wake.recv_timeout(remaining.min(Duration::from_millis(20))); }
                }
            };
            let run = |app: &mut App, source: &str| {
                let page_key = app.native_page_key().unwrap();
                let deadline = Instant::now() + Duration::from_secs(20);
                while app.try_native_page_command(Command::Inspector(page_key, InspectorCommand::Evaluate(source.into()))).is_err() {
                    assert!(Instant::now() < deadline, "{source}");
                    app.poll_load();
                }
            };
            wait(app, "video", &|app| app.media.as_ref().is_some_and(|player| shown(app, player.node)));
            let node = app.media.as_ref().unwrap().node;
            assert!(app.script_media_play_physical(Instant::now(), true));
            run(app, "var home=video.parentNode;video.addEventListener('pause',function(){document.title='Paused '+video.isConnected+' '+video.paused;});");
            wait(app, "play", &|app| app.media.as_ref().is_some_and(|player| player.playing()));
            run(app, "video.remove();document.title='Removed '+video.paused;");
            wait(app, "pause", &|app| app.native_page_frame().is_some_and(|frame| frame.title == "Paused false true"));
            let player = app.media.as_ref().expect("the player stays with its element");
            assert!(player.paused && !player.playing() && player.error.is_none());
            wait(app, "gone", &|app| !shown(app, node));
            assert!(app.media_control_rect().is_none());
            run(app, "home.appendChild(video);document.title='Back '+video.paused+' '+video.readyState;");
            wait(app, "back", &|app| shown(app, node) && app.native_page_frame().is_some_and(|frame| frame.title == "Back true 4"));
            assert!(app.media_control_rect().is_some());
            assert_eq!(app.native_page_frame().unwrap().script_errors, 0);
        }).unwrap();
    }

    #[test]
    fn a_load_of_an_earlier_source_ends_under_its_own_number() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        let tab = session.active(window).unwrap().unwrap();
        session.with_tab(tab, |app| {
            app.scripts_enabled = true;
            app.resize(640, 800);
            app.open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/fixtures/authored-video.html"));
            let deadline = Instant::now() + Duration::from_secs(20);
            let wait = |app: &mut App, what: &str, ready: &dyn Fn(&App) -> bool| while !ready(app) {
                assert!(Instant::now() < deadline, "{what}: {}", app.media_report());
                if !app.poll_load() { std::thread::sleep(Duration::from_millis(1)); }
            };
            wait(app, "load", &|app| app.embedded_video.as_ref().is_some_and(|video| video.plan.is_some()));
            let plan = app.embedded_video.as_ref().unwrap().plan.clone().unwrap();
            wait(app, "video", &|app| app.media.is_some() && app.native_page.media.inflight.is_none());
            // The load of the source before this one came late.
            let earlier = Film::new();
            app.native_page.media.decoded = Some((earlier.clone(), Decoded { plan, result: Err("late".into()) }));
            app.submit_worker_media();
            wait(app, "answer", &|app| app.native_page.media.decoded.is_none() && app.native_page.media.inflight.is_none());
            let video = app.embedded_video.as_ref().unwrap();
            assert!(video.film != earlier && !video.film.retired() && !video.aborted && video.error.is_none());
            assert!(app.media.as_ref().unwrap().error.is_none());
        }).unwrap();
    }

    #[test]
    fn a_video_that_leaves_while_it_loads_still_becomes_ready() {
        let mut app = App::new();
        app.scripts_enabled = true;
        app.resize(640, 800);
        app.open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/fixtures/authored-video.html"));
        let deadline = Instant::now() + Duration::from_secs(20);
        while app.embedded_video.as_ref().is_none_or(|video| video.plan.is_none()) {
            assert!(Instant::now() < deadline && app.media.is_none(), "{}", app.media_report());
            app.poll_load_once();
        }
        let node = app.embedded_video.as_ref().unwrap().node;
        let App { scripting, document, forms, .. } = &mut app;
        assert_eq!(scripting.as_mut().unwrap().console_eval(document, forms, "video.remove();").errors, 0);
        while app.media.is_none() {
            assert!(Instant::now() < deadline, "{}", app.media_report());
            app.poll_load();
        }
        assert_eq!(app.media.as_ref().unwrap().node, node);
        assert!(!app.embedded_video.as_ref().unwrap().aborted);
    }
}
