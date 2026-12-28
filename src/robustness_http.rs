//! HTTP responses as a robustness target: a listener on this machine serves
//! a changed response, and the browser's own fetch reads it.

use super::*;
use crate::http::{fetch, FetchMode, Response};
use crate::trust;
use crate::url::HttpUrl;
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

static SEEDS: &[&[u8]] = &[
    b"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: 5\r\n\r\nhello",
    // A body in chunks, with an extension and a trailer.
    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nTrailer: X-T\r\n\r\n5;ext=1\r\nhello\r\n3\r\n, a\r\n0\r\nX-T: v\r\n\r\n",
    // A compressed body: one stored block in a gzip member.
    b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: 27\r\n\r\n\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03\x01\x04\x00\xfb\xffseed\x06\xe3\x87\x44\x04\x00\x00\x00",
    // A redirect that stays on this listener, which answers it the same way.
    b"HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\n\r\n",
    // An interim response before the final one.
    b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 204 No Content\r\nSet-Cookie: a=b; Path=/; HttpOnly\r\nCache-Control: no-store\r\n\r\n",
    // A body that ends when the connection does.
    b"HTTP/1.0 200 OK\r\nContent-Type: text/plain\r\n\r\nbody until close",
    b"HTTP/1.1 404 Not Found\r\nContent-Type: text/html\r\nConnection: close\r\nVary: Accept-Encoding\r\nX-Long: a, b\r\nContent-Length: 9\r\n\r\nnot found",
];

static TOKENS: &[&[u8]] = &[
    b"\r\n",
    b"\r\n\r\n",
    // A header value that goes on in the next line.
    b"\r\n ",
    b"\n",
    b"\r",
    b"HTTP/1.1 ",
    b"HTTP/1.0 ",
    b"HTTP/2 ",
    b"HTTP/0.9 ",
    b"200",
    b"100",
    b"101",
    b"103",
    b"204",
    b"206",
    b"301",
    b"304",
    b"401",
    b"407",
    b"999",
    b"Content-Length: ",
    b"Content-Length: 0\r\n",
    b"Content-Length: 18446744073709551616\r\n",
    b"Content-Length: 5, 5\r\n",
    b"Transfer-Encoding: chunked\r\n",
    b"Transfer-Encoding: gzip, chunked\r\n",
    b"Content-Encoding: gzip\r\n",
    b"Content-Encoding: deflate\r\n",
    b"Content-Encoding: br\r\n",
    b"Content-Range: bytes 0-4/5\r\n",
    b"Connection: keep-alive\r\n",
    b"Connection: close\r\n",
    b"Upgrade: h2c\r\n",
    b"Location: /a\r\n",
    b"Set-Cookie: ",
    b"WWW-Authenticate: Basic realm=\"r\"\r\n",
    b"Retry-After: 1\r\n",
    b"0\r\n\r\n",
    b"1\r\n",
    b"ffffffffffffffff\r\n",
    b"-1\r\n",
    b";",
    b":",
    b",",
    b" ",
    b"\t",
    b"\0",
    b"\x80",
    b"=",
    b"\"",
];

/// How many connections a listener answers at once, and how long each later one waits.
const UNPACED: usize = 4000;
const PACE: Duration = Duration::from_millis(25);

/// A listener on this machine that answers every connection with the same bytes.
struct Site {
    address: SocketAddr,
    url: HttpUrl,
    answer: Arc<Mutex<Arc<Vec<u8>>>>,
    /// How many connections the listener has taken.
    taken: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    trust: trust::Store,
}

impl Site {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        let address = listener.local_addr().expect("the listener's address");
        let url = crate::url::parse(&format!("http://{address}/0")).expect("the listener's address as a URL").0;
        let answer = Arc::new(Mutex::new(Arc::new(Vec::new())));
        let stop = Arc::new(AtomicBool::new(false));
        let taken = Arc::new(AtomicUsize::new(0));
        let (served, done, count) = (answer.clone(), stop.clone(), taken.clone());
        std::thread::Builder::new()
            .name("robustness http site".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if done.load(Ordering::SeqCst) {
                        break;
                    }
                    if let Ok(stream) = stream {
                        // A connection that the asking side closes first keeps its port for two
                        // minutes, and the machine has some sixteen thousand of them for everyone.
                        if count.fetch_add(1, Ordering::SeqCst) >= UNPACED {
                            std::thread::sleep(PACE);
                        }
                        let answer = served.lock().map_or_else(|_| Arc::new(Vec::new()), |answer| answer.clone());
                        serve(stream, &answer);
                    }
                }
            })
            .expect("a thread for the listener");
        Self { address, url, answer, taken, stop, cancel: Arc::new(AtomicBool::new(false)), trust: trust::Store::unconfigured() }
    }

    fn fetch(&self, answer: &[u8]) -> Result<Response, String> {
        if let Ok(mut served) = self.answer.lock() {
            *served = Arc::new(answer.to_vec());
        }
        let before = self.taken.load(Ordering::SeqCst);
        let result = fetch(&self.url, 1 << 20, None, &self.cancel, &self.trust, FetchMode::Normal);
        if let Err(refusal) = &result {
            // A refusal must be about the answer. One that came without a connection would
            // let a run pass in which the client read nothing.
            assert!(self.taken.load(Ordering::SeqCst) > before, "the listener was not reached: {refusal}");
        }
        result
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        // The listener's thread sees the mark at its next connection.
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_secs(1));
    }
}

/// Read the request to its empty line, answer, and close first, so that the
/// asking side's port is free again at once.
fn serve(mut stream: TcpStream, answer: &[u8]) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let mut request = Vec::new();
    let mut part = [0_u8; 2048];
    while !request.windows(4).any(|window| window == b"\r\n\r\n") && request.len() < 64 * 1024 {
        match stream.read(&mut part) {
            Ok(read) if read > 0 => request.extend_from_slice(&part[..read]),
            _ => break,
        }
    }
    let _ = stream.write_all(answer);
    let _ = stream.shutdown(Shutdown::Both);
}

thread_local! {
    static SITE: Site = Site::new();
}

/// Whether every redirect that the response may name leads back to this
/// listener. The target must never ask another machine, so a response is not
/// served unless each `location` in it is followed by a path on this host:
/// a slash, and after it neither a slash nor a backslash, with spaces, tabs
/// and line ends between them left out as a URL parser leaves them out.
fn stays_here(response: &[u8]) -> bool {
    let name = b"location";
    (0..response.len().saturating_sub(name.len() - 1)).filter(|&at| response[at..at + name.len()].eq_ignore_ascii_case(name)).all(
        |at| {
            let mut value = response[at + name.len()..].iter().copied().filter(|&byte| byte > b' ' && byte != b':' && byte != 0x7f);
            match (value.next(), value.next()) {
                (None, _) => true,
                (Some(b'/'), second) => !matches!(second, Some(b'/' | b'\\')),
                _ => false,
            }
        },
    )
}

/// What the fetch makes of a response: its status and body, or its refusal.
fn result(response: &[u8]) -> Option<Result<(u16, Vec<u8>), String>> {
    stays_here(response).then(|| SITE.with(|site| site.fetch(response)).map(|response| (response.status, response.body)))
}

fn read(input: &[u8]) {
    let _ = result(input);
}

fn target(name: &'static str, parse: fn(&[u8])) -> Target {
    Target {
        name,
        seeds: SEEDS,
        tokens: TOKENS,
        longest: 4 * 1024,
        // Each exchange ends when the listener closes; a fetch that waits for more has 20 s of its own.
        time: Duration::from_secs(60),
        hang: Duration::from_secs(300),
        memory: 64 << 20,
        parse,
    }
}

fn seed_results() -> &'static Vec<Result<(u16, Vec<u8>), String>> {
    static RESULTS: OnceLock<Vec<Result<(u16, Vec<u8>), String>>> = OnceLock::new();
    RESULTS.get_or_init(|| SEEDS.iter().map(|seed| result(seed).expect("every seed stays on this machine")).collect())
}

/// Planted in the test, not in the client: a changed response that is still
/// accepted, with a status and body that no seed gives, counts as a defect.
fn read_and_refuse_new_responses(input: &[u8]) {
    if let Some(Ok(new)) = result(input) {
        assert!(seed_results().contains(&Ok(new)), "a new response");
    }
}

#[test]
fn every_http_seed_is_well_formed() {
    let results = seed_results();
    let accepted = |at: usize| results[at].clone().unwrap_or_else(|refusal| panic!("seed {at}: {refusal}"));
    assert_eq!(accepted(0), (200, b"hello".to_vec()));
    assert_eq!(accepted(1), (200, b"hello, a".to_vec()));
    assert_eq!(accepted(2), (200, b"seed".to_vec()));
    // The listener answers the redirect with the same redirect until the fetch gives up.
    assert!(results[3].is_err(), "{:?}", results[3]);
    assert_eq!(accepted(4), (204, Vec::new()));
    assert_eq!(accepted(5), (200, b"body until close".to_vec()));
    assert_eq!(accepted(6), (404, b"not found".to_vec()));
}

#[test]
fn a_redirect_to_another_machine_is_never_served() {
    for stays in [
        &b"HTTP/1.1 302 Found\r\nLocation: /next\r\n\r\n"[..],
        b"HTTP/1.1 302 Found\r\nContent-Location: /a/b\r\nlocation:/\r\n\r\n",
        b"HTTP/1.1 200 OK\r\n\r\nno redirect at all",
        b"HTTP/1.1 302 Found\r\nLocation: \r\n\r\n",
    ] {
        assert!(stays_here(stays), "{}", String::from_utf8_lossy(stays));
    }
    for leaves in [
        &b"HTTP/1.1 302 Found\r\nLocation: http://example.org/\r\n\r\n"[..],
        b"HTTP/1.1 302 Found\r\nLocation: //example.org/\r\n\r\n",
        b"HTTP/1.1 302 Found\r\nLocation: /\\example.org/\r\n\r\n",
        b"HTTP/1.1 302 Found\r\nLocation: /\t/example.org/\r\n\r\n",
        b"HTTP/1.1 302 Found\r\nLocation: /\r\n /example.org/\r\n\r\n",
        b"HTTP/1.1 302 Found\r\nLOCATION : example.org\r\n\r\n",
        b"HTTP/1.1 302 Found\r\nLocation: /next\r\nLocation: https://example.org/\r\n\r\n",
        b"HTTP/1.1 302 Found\r\nLocation: next\r\n\r\n",
    ] {
        assert!(!stays_here(leaves), "{}", String::from_utf8_lossy(leaves));
        assert!(result(leaves).is_none());
    }
}

#[test]
fn changed_responses_do_not_break_the_http_client() {
    let target = target("http", read);
    let count = inputs(400);
    let report = run(&target, seed(0x4771), count);
    println!("{}", report.describe());
    assert!(report.failures.is_empty(), "{}", report.describe());
    assert_eq!(report.inputs, count);
}

#[test]
fn the_http_target_reaches_responses_that_no_seed_gives() {
    let target = target("http planted response", read_and_refuse_new_responses);
    let report = run(&target, 0x4771, 400);
    assert!(!report.failures.is_empty(), "{}", report.describe());
    for failure in &report.failures {
        assert!(matches!(&failure.kind, Kind::Panic(words) if words.contains("a new response")), "{}", report.describe());
        assert!(matches!(result(&failure.input), Some(new @ Ok(_)) if !seed_results().contains(&new)));
        if let Some(kept) = &failure.kept {
            let _ = std::fs::remove_file(kept);
        }
    }
}
