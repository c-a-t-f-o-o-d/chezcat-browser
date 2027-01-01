//! Source-scoped media notifications for a worker-owned document. The shell
//! retains the physical player; only the document owner calls author handlers.
use super::*;
use crate::app::page_document::PageDocument;
use crate::app::page_worker::{Command, PageKey, Ticket};
use crate::embedded_video::{Completion as Decoded, Selection, Snapshot, VideoElement};
use crate::media_tasks::{Film, Known, Line};

pub(crate) struct PageMediaCommand {
    /// The film that has loaded, its element, and whether it can play.
    decoded: Option<(Film, usize, bool)>,
    snapshot: Option<Snapshot>,
    known: Known,
    ready: bool,
    native_pause: bool,
    cancel: bool,
}

pub(crate) struct PageMediaResult {
    /// Whether the element still wants the film, and where it starts.
    decoded: Option<(Film, bool, Option<f64>)>,
    source: Option<Film>,
    selection: Option<(Selection, Result<VideoElement,String>)>,
    line: Option<Line>,
    pending_plays: usize,
    fault: Option<String>,
}

mod bytes {
    use super::*;
    use crate::wire::wire;
    wire!(struct PageMediaCommand { decoded, snapshot, known, ready, native_pause, cancel });
    wire!(struct PageMediaResult { decoded, source, selection, line, pending_plays, fault });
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
            .map(|snapshot| snapshot.film),
        selection: None,
        line: None,
        pending_plays: 0,
        fault: None,
    };
    if let Some((film, node, has_metadata)) = command.decoded {
        let eligible = !doc.scripting.as_ref().is_some_and(|page| page.film_ended(film))
            && doc.scripting.as_ref().and_then(|page| page.player_node()).or_else(|| crate::embedded_video::authored_node(&doc.document)) == Some(node);
        let start = if eligible && has_metadata {
            doc.scripting.as_mut().and_then(|page| page.take_media_default_start(film))
        } else { None };
        result.decoded = Some((film, eligible, start));
    }
    let Some(page) = doc.scripting.as_mut() else {
        if let Some(snapshot) = command.snapshot { crate::media_tasks::PageTasks::discard(snapshot.line); }
        return result;
    };
    if command.cancel {
        page.cancel_media_pause();
    }
    if let Some(snapshot) = command
        .snapshot
        .filter(|s| !page.film_ended(s.film))
    {
        let film = snapshot.film;
        let node = snapshot.node;
        page.set_player(snapshot, command.known);
        if command.native_pause && page.native_media_pause_enabled() {
            if let Err(problem) = page.request_native_media_pause(&mut doc.document, &mut doc.forms)
            {
                result.fault = Some(problem);
            }
        }
        if let Err(problem) = page.pause_player_outside(&mut doc.document, &mut doc.forms) { result.fault = Some(problem); }
        let queue = page.media_tasks();
        for _ in 0..queue.as_ref().map_or(0, |queue| queue.count_tasks()) {
            if page.film_ended(film) || result.fault.is_some() {
                break;
            }
            let Some((_, source, task)) = queue.as_ref().and_then(|queue| queue.take_known_task(command.known)) else {
                break;
            };
            if source.node != node || source.film != film {
                continue;
            }
            page.dispatch_media_task(&mut doc.document, &mut doc.forms, node, task);
        }
        if command.ready && !page.film_ended(film) {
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
    result.line = page.media_line();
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
    known: Known,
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

    /// Asks for a frame when the player has another picture.
    fn show_worker_media(&mut self) -> (bool, Option<Snapshot>) {
        self.sync_worker_media_key();
        let snapshot = self.embedded_video_snapshot();
        // A video file that was opened itself has no element of a page.
        let displayed = snapshot
            .as_ref()
            .map(|s| s.node)
            .or_else(|| self.media.as_ref().map(|player| player.node))
            .and_then(|node| self.images.get(&node))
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
        (new_pixels, snapshot)
    }

    pub(in crate::app) fn submit_worker_media(&mut self) -> bool {
        if !self.page_runs_scripts() {
            return self.show_worker_media().0;
        }
        if self.script_jobs_paused() {
            return false;
        }
        let Some(page_key) = self.native_page_key() else {
            return false;
        };
        self.sync_worker_media_key();
        if self.native_page.media.inflight.is_some() {
            // The next picture does not wait for the events of the last one.
            return self.show_worker_media().0;
        }
        let status = self.native_page_frame();
        let realm_work = status.is_some_and(|frame| frame.media_work);
        let (new_pixels, snapshot) = self.show_worker_media();
        let known = self.embedded_video.as_ref().map_or_else(Known::default, |video| video.tasks.known());
        let notifications = snapshot.is_some() && self.embedded_video.as_ref().is_some_and(|v| v.tasks.count_tasks() > 0 || v.tasks.unread());
        let physical = snapshot.as_ref().is_some_and(|new| {
            self.native_page
                .media
                .observed
                .as_ref()
                .is_none_or(|old| changed(old, new))
        }) || known != self.native_page.media.known;
        if !physical
            && !notifications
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
                .map(|(film, decoded)| (*film, decoded.plan.node, decoded.result.is_ok())),
            snapshot: snapshot.clone(),
            known,
            ready,
            native_pause: self.native_page.media.want_pause,
            cancel: self.native_page.media.cancel,
        };
        if let Ok(ticket) = self.try_native_page_command(Command::Media(page_key, command)) {
            self.native_page.media.inflight = Some(ticket);
            self.native_page.media.observed = snapshot;
            self.native_page.media.known = known;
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
            self.apply_media_selection(selection, result.line, element);
        }
        if let Some((film, eligible, start)) = result.decoded {
            if let Some((_, done)) = self.native_page.media.decoded.take_if(|(held, _)| *held == film) {
                self.accept_checked_embedded_video(done, eligible, start);
            }
        }
        let same_source = match (&self.embedded_video, &result.source) {
            (Some(binding), Some(source)) => {
                binding.film.film() == *source && !binding.film.retired()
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
    fn a_video_file_that_was_opened_shows_the_frames_that_it_plays() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.resize(640, 480);
            app.open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/fixtures/scene-intra.ivf"));
            let deadline = Instant::now() + Duration::from_secs(20);
            let wait = |app: &mut App, what: &str, ready: &dyn Fn(&App) -> bool| while !ready(app) {
                assert!(Instant::now() < deadline, "{what}: {}", app.media_report());
                if !(app.poll_load() | app.poll_page_timer()) { std::thread::sleep(Duration::from_millis(1)); }
            };
            wait(app, "video", &|app| app.media.is_some() && !app.is_loading() && app.native_page_frame().is_some());
            let first = app.native_page_frame().unwrap().canvas.pixels.clone();
            // Nothing but the player says that there is another picture.
            app.input_media_action("Play").unwrap();
            wait(app, "frame", &|app| app.native_page_frame().is_some_and(|frame| frame.canvas.pixels != first));
        }).unwrap();
    }

    #[test]
    fn a_picture_of_the_player_does_not_wait_for_the_last_message_about_it() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.scripts_enabled = true;
            app.resize(640, 800);
            app.open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/fixtures/authored-video.html"));
            let deadline = Instant::now() + Duration::from_secs(20);
            while app.media.is_none() || app.is_loading() || app.native_page.media.inflight.is_some() || app.native_page.media.displayed.is_none() {
                assert!(Instant::now() < deadline, "{}", app.media_report());
                if !(app.poll_load() | app.poll_page_timer()) { std::thread::sleep(Duration::from_millis(1)); }
            }
            assert!(!app.submit_worker_media() && app.native_page.media.inflight.is_none(), "the page knows all");
            // The page may wait to hear that an order of it is done.
            app.native_page.media.known = Known::default();
            app.submit_worker_media();
            assert!(app.native_page.media.inflight.is_some() && app.native_page.media.known != Known::default());
            while app.native_page.media.inflight.is_some() {
                assert!(Instant::now() < deadline, "{}", app.media_report());
                if !(app.poll_load() | app.poll_page_timer()) { std::thread::sleep(Duration::from_millis(1)); }
            }
            app.request_worker_media_pause();
            let under_way = app.native_page.media.inflight.expect("a message to the page");
            let node = app.media.as_ref().unwrap().node;
            let old = app.images[&node].clone();
            let picture = Arc::new(Bitmap { width: old.width, height: old.height, pixels: vec![0xff12_3456; old.pixels.len()] });
            app.images.insert(node, picture.clone());
            assert!(app.submit_worker_media());
            assert!(app.native_page.media.inflight == Some(under_way));
            assert!(app.native_page.media.displayed.as_ref().is_some_and(|shown| Arc::ptr_eq(shown, &picture)));
            assert!(app.is_loading(), "a frame is asked for");
        }).unwrap();
    }

    #[test]
    fn a_page_keeps_its_own_orders_and_hears_no_event_before_its_state() {
        use crate::media_tasks::{Scope, WindowTasks};
        let mut doc = PageDocument::new(crate::html::parse("<video id=v src=a.ivf></video>"));
        doc.document.scripting_enabled = true;
        let node = crate::embedded_video::authored_node(&doc.document).unwrap();
        let mut realm = doc.start_scripting().unwrap();
        let (line, film) = (Line::new(), Film::new());
        let state = Snapshot {
            line, film, node, current_src: "a.ivf".into(), width: 64, height: 48, duration: Some(Duration::from_secs(3)),
            position: Duration::from_millis(500), observed: Instant::now(), clock: crate::embedded_video::ClockKind::WallTime,
            playing: true, paused: false, load_pending: false, frame_ready: true, error_code: None, ended: false, seeking: false, ready: 4, network: 1,
        };
        realm.set_embedded_video(Some(state.clone()));
        doc.turn().start_native_page(realm, &[], &crate::csp::PolicySet::default());
        let window = WindowTasks::of(line);
        let hear = |doc: &mut PageDocument, state: &Snapshot, known: Known| {
            let result = run_page_media(doc, PageMediaCommand { decoded: None, snapshot: Some(state.clone()), known, ready: false, native_pause: false, cancel: false });
            assert_eq!(result.fault, None);
        };
        let run = |doc: &mut PageDocument, source: &str| {
            let PageDocument { document, forms, scripting, .. } = doc;
            let realm = scripting.as_mut().unwrap();
            assert_eq!(realm.console_eval(document, forms, source).errors, 0, "{source}: {}", realm.report());
        };
        run(&mut doc, "var video=document.getElementById('v'),heard='';for(var name of ['seeking','seeked'])video.addEventListener(name,function(e){heard+=e.type+video.seeking+' ';});");
        // The player gets its picture while the message about it is under way.
        window.enqueue(Scope { node, film }, "seeking").unwrap();
        let (seeking, known) = (Snapshot { seeking: true, ..state.clone() }, window.known());
        window.enqueue(Scope { node, film }, "seeked").unwrap();
        hear(&mut doc, &seeking, known);
        run(&mut doc, "if(heard!=='seekingtrue ')throw heard;");
        hear(&mut doc, &state, window.known());
        run(&mut doc, "if(heard!=='seekingtrue seekedfalse ')throw heard;");
        // A script pauses while the next message is under way.
        let known = window.known();
        run(&mut doc, "video.pause();");
        hear(&mut doc, &state, known);
        run(&mut doc, "if(!video.paused)throw 'it plays again';");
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
            assert!(video.film.film() != earlier && !video.film.retired() && !video.aborted && video.error.is_none());
            assert!(app.media.as_ref().unwrap().error.is_none());
        }).unwrap();
    }

    #[test]
    fn controls_reach_the_player_while_the_script_that_gave_them_still_runs() {
        for (source, done) in [
            ("video.pause();", (|app, _| app.media.as_ref().is_some_and(|player| player.paused && !player.playing())) as fn(&App, &Source) -> bool),
            ("video.load();", |_, film| film.retired()),
        ] {
            let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
            let window = session.window_ids().next().unwrap();
            session.with_active(window, |app| {
                app.scripts_enabled = true;
                app.resize(640, 800);
                app.open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/fixtures/authored-video.html"));
                let deadline = Instant::now() + Duration::from_secs(20);
                let wait = |app: &mut App, what: &str, ready: &dyn Fn(&App) -> bool| while !ready(app) {
                    assert!(Instant::now() < deadline, "{source} {what}: {}", app.media_report());
                    if !(app.poll_load() | app.poll_page_timer()) { std::thread::sleep(Duration::from_millis(1)); }
                };
                wait(app, "video", &|app| app.media.is_some() && !app.is_loading());
                assert!(app.script_media_play_physical(Instant::now(), true));
                wait(app, "play", &|app| app.native_page.media.inflight.is_none()
                    && app.native_page.media.observed.as_ref().is_some_and(|seen| seen.playing && !seen.paused));
                let film = app.embedded_video.as_ref().unwrap().film.clone();
                let page_key = app.native_page_key().unwrap();
                let command = format!("{source}document.title='Not yet';while(true){{}}");
                while app.try_native_page_command(Command::Inspector(page_key, InspectorCommand::Evaluate(command.clone()))).is_err() {
                    assert!(Instant::now() < deadline, "{source}");
                    app.poll_load();
                }
                wait(app, "control", &|app| done(app, &film));
                assert!(app.native_page_frame().is_none_or(|frame| frame.title != "Not yet" && frame.script_errors == 0), "the script has ended");
            }).unwrap();
        }
    }

    #[test]
    fn a_video_loads_and_plays_on_a_page_whose_engine_did_not_start() {
        let folder = std::env::temp_dir().join(format!("chezcat-video-without-engine-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/fixtures");
        std::fs::copy(fixtures.join("scene-intra.ivf"), folder.join("scene-intra.ivf")).unwrap();
        std::fs::write(folder.join("page.html"), "<!doctype html><html data-test-start-steps=5><body><video src='scene-intra.ivf' controls width=480 height=360></video><script>document.title='ran'</script>").unwrap();
        for native in [false, true] {
            let check = |app: &mut App| {
                app.scripts_enabled = true;
                app.resize(640, 800);
                app.open(&folder.join("page.html"));
                let deadline = Instant::now() + Duration::from_secs(20);
                let mut quiet = 0;
                while quiet < 20 {
                    assert!(Instant::now() < deadline, "{native}: {}", app.media_report());
                    app.poll_load();
                    app.poll_page_timer();
                    quiet = if app.media.is_some() && !app.is_loading() { quiet + 1 } else { 0 };
                    std::thread::sleep(Duration::from_millis(1));
                }
                assert_eq!(app.native_page_active(), native);
                assert!(app.scripting.is_none() && app.media.as_ref().unwrap().error.is_none());
                app.input_media_action("Play").unwrap();
                let shown = |app: &App| {
                    let player = app.media.as_ref().unwrap();
                    player.displayed != player.initial && (!native || app.native_page.media.displayed.as_ref()
                        .is_some_and(|picture| Arc::ptr_eq(&app.images[&player.node], picture)))
                };
                while !shown(app) {
                    assert!(Instant::now() < deadline, "{native} play: {}", app.media_report());
                    if !(app.poll_load() | app.poll_page_timer()) { std::thread::sleep(Duration::from_millis(1)); }
                }
                assert!(app.media.as_ref().unwrap().error.is_none());
                app.input_media_action("Pause").unwrap();
                let mut quiet = 0;
                while quiet < 20 {
                    assert!(Instant::now() < deadline, "{native} pause: {}", app.media_report());
                    app.poll_load();
                    app.poll_page_timer();
                    quiet = if app.is_loading() || app.media.as_ref().unwrap().playing() { 0 } else { quiet + 1 };
                    std::thread::sleep(Duration::from_millis(1));
                }
                // The film ends after three seconds, which is no pause.
                let player = app.media.as_ref().unwrap();
                assert!(player.error.is_none() && player.paused && player.position(Instant::now()) < player.clip.duration, "{native}: {}", app.media_report());
            };
            if native {
                let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
                let window = session.window_ids().next().unwrap();
                session.with_active(window, check).unwrap();
            } else { check(&mut App::new()); }
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_page_without_scripts_loads_shows_and_plays_its_video() {
        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.scripts_enabled = false;
            app.resize(640, 800);
            app.open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/fixtures/authored-video.html"));
            let deadline = Instant::now() + Duration::from_secs(20);
            let wait = |app: &mut App, what: &str, ready: &dyn Fn(&App) -> bool| while !ready(app) {
                assert!(Instant::now() < deadline, "{what}: {}", app.media_report());
                if !(app.poll_load() | app.poll_page_timer()) { std::thread::sleep(Duration::from_millis(1)); }
            };
            let shown = |app: &App| {
                let node = app.media.as_ref().unwrap().node;
                app.native_page_frame().is_some_and(|frame| frame.viewport.items.iter()
                    .any(|item| matches!(item, crate::layout::PaintItem::Image { node: image, .. } if *image == node)))
            };
            wait(app, "video", &|app| app.media.is_some() && shown(app));
            wait(app, "the end of loading", &|app| !app.is_loading());
            assert!(app.native_page_active() && app.media_control_rect().is_some());
            app.input_media_action("Play").unwrap();
            wait(app, "another picture", &|app| app.media.as_ref().is_some_and(|player| player.displayed != player.initial));
            let player = app.media.as_ref().unwrap();
            assert!(player.error.is_none() && Arc::ptr_eq(&app.images[&player.node], app.native_page.media.displayed.as_ref().unwrap()));
            app.input_media_action("Pause").unwrap();
            assert!(!app.media.as_ref().unwrap().playing() && !app.embedded_video.as_ref().unwrap().tasks.has_pending());
        }).unwrap();
    }

    #[test]
    fn the_players_of_two_tabs_belong_to_the_page_of_their_tab() {
        use crate::wire::{Input, Wire};
        let folder = std::env::temp_dir().join(format!("chezcat-players-of-two-tabs-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = |name: &str, markup: &str| { let path = folder.join(name); std::fs::write(&path, markup).unwrap(); path };
        // One player comes from the window, the other from a script of the page.
        let pages = [file("written.html", "<!doctype html><video></video>"),
            file("created.html", "<!doctype html><body><script>var video=document.createElement('video');document.body.appendChild(video);video.src='scene-intra.ivf';</script>")];
        std::fs::copy(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/fixtures/scene-intra.ivf"), folder.join("scene-intra.ivf")).unwrap();
        let mut lines = Vec::new();
        for page in &pages {
            let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
            let window = session.window_ids().next().unwrap();
            let tab = session.active(window).unwrap().unwrap();
            lines.push(session.with_tab(tab, |app| {
                app.scripts_enabled = true;
                app.resize(640, 800);
                app.open(page);
                let deadline = Instant::now() + Duration::from_secs(20);
                while app.embedded_video.is_none() {
                    assert!(Instant::now() < deadline, "{}: {}", page.display(), app.media_report());
                    if !app.poll_load() { std::thread::sleep(Duration::from_millis(1)); }
                }
                (app.page_side, app.embedded_video.as_ref().unwrap().tasks.line())
            }).unwrap());
        }
        for (own, other) in [(0, 1), (1, 0)] {
            let mut bytes = crate::wire::Output::new();
            lines[own].1.write(&mut bytes);
            assert_eq!(Line::read(&mut Input::of(lines[own].0, &bytes)).unwrap(), lines[own].1);
            // On the line of another tab the same bytes name neither player.
            let elsewhere = Line::read(&mut Input::of(lines[other].0, &bytes)).unwrap();
            assert!(lines.iter().all(|(_, line)| *line != elsewhere));
        }
        std::fs::remove_dir_all(&folder).unwrap();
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
