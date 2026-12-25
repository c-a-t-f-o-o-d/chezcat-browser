//! Homepage input uses the native address operation without granting it to content.
use super::*;
use crate::search::SearchEngine;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const QUERY: &str = "chezcat-home-query";
const SUBMIT: &str = "chezcat-home-submit";

struct Files(PathBuf);
impl Files {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!("chezcat-home-search-{}-{}",
            std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }
    fn write(&self, name: &str, source: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, source).unwrap();
        path
    }
}
impl Drop for Files {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

struct Site {
    address: SocketAddr,
    stopped: Arc<AtomicBool>,
    paths: Arc<Mutex<Vec<String>>>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Site {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let stopped = Arc::new(AtomicBool::new(false));
        let paths = Arc::new(Mutex::new(Vec::new()));
        let stop = stopped.clone();
        let seen = paths.clone();
        let worker = std::thread::spawn(move || {
            for incoming in listener.incoming() {
                let Ok(mut stream) = incoming else { break };
                if stop.load(Ordering::Acquire) { break; }
                stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                stream.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut bytes = Vec::new();
                while bytes.len() < 16 * 1024 && !bytes.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    if stream.read_exact(&mut byte).is_err() { break; }
                    bytes.push(byte[0]);
                }
                if !bytes.ends_with(b"\r\n\r\n") { continue; }
                let header = String::from_utf8_lossy(&bytes);
                let path = header.lines().next().unwrap().split_whitespace().nth(1).unwrap();
                seen.lock().unwrap().push(path.to_owned());
                let body = "<!doctype html><title>Homepage result</title><p>Local result received.</p>";
                let response = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                let _ = stream.write_all(response.as_bytes());
            }
        });
        Self { address, stopped, paths, worker: Some(worker) }
    }
    fn url(&self, path: &str) -> String { format!("http://{}{path}", self.address) }
    fn requests(&self) -> Vec<String> { self.paths.lock().unwrap().clone() }
    fn attach(&self, app: &mut App) {
        app.input_search_provider = Some(crate::search::local_fixture(&self.url("/search")).unwrap());
    }
}
impl Drop for Site {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        let _ = TcpStream::connect(self.address);
        if let Some(worker) = self.worker.take() { worker.join().unwrap(); }
    }
}

fn node(document: &crate::html::Document, id: &str) -> usize {
    (0..document.nodes.len()).find(|&n| document.attr(n, "id") == Some(id)).unwrap()
}
fn set_engine(app: &mut App, engine: SearchEngine) {
    let mut data = app.profile.data().clone();
    data.settings.search_engine = engine;
    app.profile.save(data).unwrap();
}
fn type_query(app: &mut App, text: &str) {
    let query = node(&app.document, QUERY);
    app.focus_control(query);
    for ch in text.chars() { app.text_input(ch); }
    assert_eq!(app.forms.controls[&query].value.text(), text);
}
fn click(app: &mut App, node: usize) {
    let viewport = app.input_viewport().expect("The current homepage has an input viewport");
    let control = viewport.controls.iter().find(|c| c.node == node).unwrap_or_else(||
        panic!("Homepage control {node} is missing; rendered controls: {:?}",
            viewport.controls.iter().map(|control| control.node).collect::<Vec<_>>()));
    let (x, y) = (control.x + control.width / 2,
        app.content_top() + control.y + control.height / 2 - app.scroll);
    app.pointer_down(x, y, false);
    app.pointer_up(x, y);
}
fn settle(app: &mut App) {
    let until = Instant::now() + Duration::from_secs(12);
    loop {
        app.poll_load();
        app.poll_page_timer();
        if !app.is_loading() { return; }
        assert!(Instant::now() < until, "Homepage operation did not settle: {}", app.status);
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn native_home(app: &mut App) {
    app.resize(1080, 1000);
    let loaded = crate::loader::local_with_scripts(&Location::home(), true).unwrap();
    assert!(app.finish_navigation(NavigationKind::New, loaded, false));
    settle(app);
    assert!(app.native_page_key().is_some());
    assert!(app.native_page_frame().is_some());
    assert!(app.home_search_authorized());
}
fn native_effect(current: Location, input: &str) -> page_input::InputResult {
    let mut result = page_input::InputResult::default();
    result.effect = Some(page_input::Effect::HomeSearch { current, input: input.into() });
    result
}

fn build_version(document: &crate::html::Document) -> String {
    let label = node(document, "chezcat-home-build-version");
    let [text] = document.nodes[label].children.as_slice() else { panic!("One build label text node"); };
    let crate::html::NodeKind::Text(value) = &document.nodes[*text].kind else { panic!("Build label text"); };
    value.to_string()
}

#[test]
fn homepage_build_version_uses_running_identity_on_bootstrap_packaged_and_native_pages() {
    let expected = crate::build_identity::current().display_version();
    let app = App::new();
    assert_eq!(build_version(&app.document), expected);
    assert_eq!(app.document_source(), START);
    assert!(app.home_search_authorized());
    let mut session = session::Session::adopt(Box::new(app), session::Limits::default())
        .map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    session.with_active(window, |app| {
        native_home(app);
        assert_eq!(app.test_page_read(|document, _, _| build_version(document)), expected);
    }).unwrap();

    let files = Files::new();
    let home = files.write("start.html", START);
    for scripts in [false, true] {
        let mut app = App::new();
        app.set_javascript_enabled(scripts);
        app.use_home_file(home.clone());
        settle(&mut app);
        assert_eq!(app.test_page_read(|document, _, _| build_version(document)), expected);
        app.reload();
        settle(&mut app);
        assert_eq!(app.test_page_read(|document, _, _| build_version(document)), expected);
        assert_eq!(app.document_source(), START);
        assert!(app.home_search_authorized());
    }
}

#[test]
fn homepage_build_version_does_not_decorate_ordinary_or_modified_home_copies() {
    let files = Files::new();
    let original = files.write("ordinary.html", START);
    let modified = files.write("start.html", &format!("{START}\n"));
    for custom_home in [false, true] {
        let mut app = App::new();
        if custom_home { app.use_home_file(modified.clone()); } else { app.open(&original); }
        settle(&mut app);
        assert_eq!(app.test_page_read(|document, _, _| build_version(document)), "Browser");
        assert!(!app.home_search_authorized());
    }
    let remote = navigation::address("https://original.invalid/start.html", &Location::home()).unwrap();
    assert!(!home_search::source_authorized(START, &remote, &remote));
}

#[test]
fn homepage_search_embedded_and_packaged_enter_button_encode_once_and_keep_history() {
    let files = Files::new();
    let home = files.write("start.html", START);
    for (packaged, engine) in [(false, SearchEngine::Google), (true, SearchEngine::Bing), (true, SearchEngine::DuckDuckGo)] {
        let site = Site::new();
        let mut app = App::new();
        app.resize(1080, 1000);
        if packaged { app.use_home_file(home.clone()); }
        assert!(app.home_search_authorized());
        site.attach(&mut app);
        set_engine(&mut app, engine);
        let original = app.location.clone();
        type_query(&mut app, "C++ & C# café 🦀 %");
        assert!(app.pending.is_none());
        assert!(site.requests().is_empty(), "Typing must not contact the provider");
        if packaged {
            let button = node(&app.document, SUBMIT);
            click(&mut app, button);
        } else {
            app.key(0x0d, false, false, false);
        }
        settle(&mut app);
        assert!(!app.failed, "packaged={packaged}, engine={engine:?}: {}", app.status);
        assert_eq!(site.requests(), ["/search?q=C%2B%2B+%26+C%23+caf%C3%A9+%F0%9F%A6%80+%25"]);
        assert_eq!(app.document.title, "Homepage result");
        app.mouse_navigation(false);
        settle(&mut app);
        assert_eq!(app.location, original);
        assert!(app.home_search_authorized());
    }
}

#[test]
fn homepage_search_requires_original_source_and_authorized_origin() {
    let files = Files::new();
    let copy = files.write("start.html", START);
    let site = Site::new();
    for scenario in ["copy", "remote", "changed source"] {
        let mut app = App::new();
        site.attach(&mut app);
        match scenario {
            "copy" => app.open(&copy),
            "remote" => app.location = navigation::address("https://counterfeit.invalid/start.html", &Location::home()).unwrap(),
            _ => app.raw.push(' '),
        }
        assert!(!app.home_search_authorized(), "{scenario}");
        type_query(&mut app, "private words");
        app.key(0x0d, false, false, false);
        assert!(app.failed && app.pending.is_none(), "{scenario}: {}", app.status);
        assert!(site.requests().is_empty());
    }
}

#[test]
fn homepage_search_rejects_replaced_or_disabled_controls() {
    for scenario in ["owner", "disabled", "detached", "different button"] {
        let mut app = App::new();
        let owner = node(&app.document, "chezcat-home-search");
        let query = node(&app.document, QUERY);
        let submit = node(&app.document, SUBMIT);
        let mut chosen = Some(submit);
        match scenario {
            "owner" => app.forms.controls.get_mut(&query).unwrap().owner = None,
            "disabled" => app.forms.controls.get_mut(&query).unwrap().disabled = true,
            "detached" => {
                for parent in &mut app.document.nodes { parent.children.retain(|&child| child != query); }
            }
            _ => chosen = Some(query),
        }
        assert!(app.home_search_authorized(), "The source itself has not changed");
        assert!(home_search::submitted_value(&app.document, &app.forms, owner, chosen).is_err(), "{scenario}");
        assert!(app.pending.is_none());
    }
}

#[test]
fn homepage_search_disabled_empty_and_invalid_inputs_never_contact_provider() {
    let site = Site::new();
    for (engine, input) in [(SearchEngine::None, "private ordinary text"),
        (SearchEngine::Google, ""), (SearchEngine::Google, "   "),
        (SearchEngine::Google, "http://[broken"), (SearchEngine::Google, "javascript:alert(1)")] {
        let mut app = App::new();
        site.attach(&mut app);
        set_engine(&mut app, engine);
        type_query(&mut app, input);
        app.key(0x0d, false, false, false);
        assert!(app.pending.is_none());
        assert!(app.home_search_authorized());
        assert!(site.requests().is_empty());
    }
}

#[test]
fn homepage_search_direct_addresses_and_ordinary_forms_keep_their_destinations() {
    let files = Files::new();
    let site = Site::new();
    let mut app = App::new();
    site.attach(&mut app);
    set_engine(&mut app, SearchEngine::None);
    type_query(&mut app, &site.url("/destination?x=%25#section"));
    app.key(0x0d, false, false, false);
    settle(&mut app);
    assert!(!app.failed, "{}", app.status);
    assert_eq!(site.requests(), ["/destination?x=%25"]);
    assert_eq!(app.location.fragment.as_deref(), Some("section"));

    let ordinary = format!("<form id='chezcat-home-search' method='get' action='{}'><input id='chezcat-home-query' name='q' type='search'><button id='chezcat-home-submit' type='submit'>Go</button></form>", site.url("/ordinary"));
    app.use_home_file(files.write("ordinary.html", &ordinary));
    assert!(!app.home_search_authorized());
    set_engine(&mut app, SearchEngine::Google);
    type_query(&mut app, "ordinary value");
    app.key(0x0d, false, false, false);
    settle(&mut app);
    assert!(!app.failed, "{}", app.status);
    assert_eq!(site.requests(), ["/destination?x=%25", "/ordinary?q=ordinary+value"]);
}

#[test]
fn homepage_search_native_worker_enter_and_pointer_use_the_real_controls() {
    use super::session::{Limits, Session};
    for pointer in [false, true] {
        let site = Site::new();
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            native_home(app);
            site.attach(app);
            let (query, submit) = app.test_page_read(|document, _, _|
                (node(document, QUERY), node(document, SUBMIT)));
            settle(app);
            click(app, query);
            settle(app);
            assert_eq!(app.native_page_frame().unwrap().native_focus, Some(query));
            for ch in "native café".chars() { app.text_input(ch); }
            settle(app);
            assert_eq!(app.test_page_read(move |_, forms, _| forms.controls[&query].value.text()), "native café");
            settle(app);
            assert!(site.requests().is_empty());
            if pointer { click(app, submit); }
            else { app.key(0x0d, false, false, false); }
            settle(app);
            assert!(!app.failed, "{}", app.status);
            assert_eq!(site.requests(), ["/search?q=native+caf%C3%A9"]);
            assert_eq!(app.native_page_frame().unwrap().title, "Homepage result");
        }).unwrap();
    }
}

#[test]
fn homepage_search_native_delivery_uses_current_provider_and_rejects_stale_origin() {
    use super::session::{Limits, Session};
    let site = Site::new();
    let mut session = Session::adopt(Box::new(App::new()), Limits::default())
        .map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    session.with_active(window, |app| {
        native_home(app);
        site.attach(app);
        let current = app.location.clone();
        let page_key = app.native_page_key().unwrap();
        let ticket = page_worker::Ticket { page_key, sequence: 1 };
        let pending = native_effect(current.clone(), "late private text");
        set_engine(app, SearchEngine::None);
        app.apply_native_input_result(ticket, pending);
        assert!(app.failed && app.pending.is_none());
        assert!(site.requests().is_empty());

        let mut stale = ticket;
        stale.page_key.document = stale.page_key.document.checked_add(1).unwrap();
        set_engine(app, SearchEngine::DuckDuckGo);
        app.apply_native_input_result(stale, native_effect(current.clone(), "stale text"));
        let elsewhere = navigation::address("https://counterfeit.invalid/", &Location::home()).unwrap();
        app.apply_native_input_result(ticket, native_effect(elsewhere, "wrong location"));
        assert!(app.pending.is_none());
        assert!(site.requests().is_empty());

        app.apply_native_input_result(ticket, native_effect(current, "current setting"));
        settle(app);
        assert!(!app.failed, "{}", app.status);
        assert_eq!(site.requests(), ["/search?q=current+setting"]);
        app.apply_native_input_result(ticket, native_effect(app.location.clone(), "old document"));
        assert!(app.pending.is_none());
        assert_eq!(site.requests().len(), 1);
    }).unwrap();
}

#[test]
fn the_page_thread_fills_the_start_page_with_the_theme_of_the_window() {
    let mut session = session::Session::adopt(Box::new(App::new()), session::Limits::default())
        .map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    session.with_active(window, |app| {
        let style = |app: &mut App| app.test_page_read(|document, _, _| {
            let [text] = document.nodes[node(document, "chezcat-home-theme")].children.as_slice() else { panic!("one style text") };
            let crate::html::NodeKind::Text(value) = &document.nodes[*text].kind else { panic!("style text") };
            value.to_string()
        });
        for theme in [79, 12] {
            let mut data = app.profile.data().clone();
            data.settings.theme_id = theme;
            app.profile.save(data).unwrap();
            native_home(app);
            let background = crate::themes::get(theme).palette.background;
            assert!(style(app).contains(&format!("html {{ background:#{background:06x}")), "{theme}");
        }
        // The same markup from another address is an ordinary page.
        let mut copy = crate::loader::local_with_scripts(&Location::home(), true).unwrap();
        copy.location = crate::navigation::address("https://example.test/start.html", &Location::home()).unwrap();
        let before = match &copy.document.nodes[copy.document.nodes[node(&copy.document, "chezcat-home-theme")].children[0]].kind {
            crate::html::NodeKind::Text(value) => value.to_string(), _ => panic!("style text"),
        };
        assert!(app.finish_navigation(NavigationKind::New, copy, false));
        settle(app);
        assert_eq!(style(app), before);
    }).unwrap();
}
