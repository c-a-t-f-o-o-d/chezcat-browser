//! How many connections the server of a page sees.
use super::*;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The connection and the path of every request.
type Seen = Arc<Mutex<Vec<(usize, String)>>>;

/// A server that leaves its connections open.
fn server(answer: fn(&str) -> (&'static str, &'static str)) -> (String, Seen) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let seen = Seen::default();
    let notes = seen.clone();
    std::thread::spawn(move || for (number, stream) in listener.incoming().enumerate() {
        let (mut stream, notes) = (stream.unwrap(), notes.clone());
        std::thread::spawn(move || loop {
            let (mut head, mut byte) = (Vec::new(), [0]);
            while !head.ends_with(b"\r\n\r\n") {
                if !matches!(stream.read(&mut byte), Ok(1)) { return; }
                head.push(byte[0]);
            }
            let path = String::from_utf8(head).unwrap().split(' ').nth(1).unwrap().to_owned();
            notes.lock().unwrap().push((number, path.clone()));
            // News comes after the last question.
            while path == "/news" && !notes.lock().unwrap().iter().any(|(_, path)| path == "/last") { std::thread::sleep(Duration::from_millis(1)); }
            let (kind, body) = answer(&path);
            if write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).is_err() { return; }
        });
    });
    (address, seen)
}

/// Once with a page that the App owns, and once with a page thread.
fn both(run: impl Fn(&mut App)) {
    run(&mut App::new());
    let mut session = crate::app::session::Session::adopt(Box::new(App::new()), crate::app::session::Limits::default())
        .map_err(|(_, error)| error).unwrap();
    let window = session.window_ids().next().unwrap();
    let tab = session.active(window).unwrap().unwrap();
    session.with_tab(tab, |app| run(app)).unwrap();
}

fn go(app: &mut App, address: &str, title: &str) {
    app.scripts_enabled = true;
    app.navigate_location(crate::navigation::address(address, &Location::home()).unwrap(), true);
    let end = Instant::now() + Duration::from_secs(40);
    while app.document.title != title || app.is_loading() {
        assert!(Instant::now() < end, "{} {:?}", app.document.title, app.events);
        app.poll_load();
        app.poll_page_timer();
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Scripts, style sheets, pictures and requests that a page makes one after
/// another, and then the next page of the same server.
fn answer(path: &str) -> (&'static str, &'static str) {
    match path {
        "/first" => ("text/html", "<!doctype html><title>-</title><script>
            var next=function(kind,name,value,then){var made=document.createElement(kind);made[name]=value;made.rel='stylesheet';made.onload=then;document.head.append(made)};
            onload=function(){next('script','src','/a.js',function(){next('link','href','/a.css',function(){var picture=new Image;picture.onload=function(){
                fetch('/one',{referrerPolicy:'no-referrer'}).then(function(){return fetch('/two',{referrerPolicy:'no-referrer'})}).then(function(){return fetch('/three',{referrerPolicy:'no-referrer'})}).then(function(answer){return answer.text()}).then(function(){document.title='first'})};picture.src='/a.ppm'})})}</script>"),
        "/second" => ("text/html", "<!doctype html><title>-</title><script src=/b.js></script>"),
        "/b.js" => ("text/javascript", "onload=function(){document.title='second'}"),
        "/a.css" => ("text/css", "p{color:red}"),
        "/a.js" => ("text/javascript", ""),
        "/a.ppm" => ("image/x-portable-pixmap", "P6\n1 1\n255\nabc"),
        _ => ("text/plain", "ok"),
    }
}

#[test]
fn everything_that_pages_ask_a_server_for_comes_over_one_connection() {
    both(|app| {
        let (address, seen) = server(answer);
        go(app, &format!("{address}/first"), "first");
        go(app, &format!("{address}/second"), "second");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.iter().map(|(_, path)| path.as_str()).collect::<Vec<_>>(),
            ["/first", "/a.js", "/a.css", "/a.ppm", "/one", "/two", "/three", "/second", "/b.js"]);
        assert!(seen.iter().all(|(connection, _)| *connection == 0), "{seen:?}");
    });
}

#[test]
fn a_request_without_an_answer_holds_up_no_other_one() {
    both(|app| {
        let (address, seen) = server(|path| match path {
            "/page" => ("text/html", "<!doctype html><title>-</title><script>
                var log=[],options={referrerPolicy:'no-referrer'},ask=function(path,then){fetch(path,options).then(function(){log.push(path);if(then)then();if(log.length==5)document.title=log.slice(0,2).join(' ')})};
                ask('/news');ask('/news');
                var request=new XMLHttpRequest;request.open('GET','/xhr');request.onload=function(){log.push('/xhr');ask('/next',function(){ask('/last')})};request.send()</script>"),
            _ => ("text/plain", "ok"),
        });
        go(app, &format!("{address}/page"), "/xhr /next");
        assert_eq!(seen.lock().unwrap().len(), 6);
    });
}
