//! SVG files that gzip has made smaller, from folders and from a server.
use super::{in_window, poll, wait};
use super::*;

/// The left half is red and the right one is blue, 40 by 40 pixels.
const DRAWING: &str = "<svg xmlns='http://www.w3.org/2000/svg' width='40' height='40' viewBox='0 0 40 40'><rect width='20' height='40' fill='#f00'/><rect x='20' width='20' height='40' fill='#00f'/><rect width='0' height='0' fill='#00f'/></svg>";
/// The same file after gzip.
const PACKED: &[u8] = &[
    31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 125, 206, 187, 10, 131, 64, 16, 133, 225, 87, 25, 72, 49, 157, 115, 48, 86, 193,
    181, 200, 171, 36, 123, 131, 77, 12, 186, 56, 251, 248, 70, 52, 34, 9, 4, 166, 56, 197, 247, 195, 180, 227, 228, 169, 60, 210,
    115, 52, 28, 114, 126, 93, 68, 84, 181, 210, 115, 213, 15, 94, 106, 0, 242, 22, 76, 26, 239, 57, 24, 110, 192, 20, 108, 244,
    33, 175, 123, 138, 86, 175, 125, 49, 12, 2, 53, 203, 113, 215, 14, 246, 150, 63, 65, 253, 21, 184, 152, 146, 225, 147, 3, 88,
    54, 89, 86, 245, 63, 0, 220, 30, 108, 242, 0, 127, 220, 242, 116, 55, 3, 0, 86, 71, 148, 220, 0, 0, 0,
];
const RED: u32 = 0xff0000;
const BLUE: u32 = 0x0000ff;

struct Folder(std::path::PathBuf);
impl Drop for Folder { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

fn folder(name: &str, files: &[(&str, &[u8])]) -> Folder {
    let path = std::env::temp_dir().join(format!("chezcat-svgz-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap();
    for (name, bytes) in files { std::fs::write(path.join(name), bytes).unwrap(); }
    Folder(path)
}

/// The pixels of the page without the browser around it.
fn content(app: &App) -> Vec<u32> {
    let canvas = app.draw();
    canvas.pixels[app.content_top() as usize * canvas.width..app.content_bottom() as usize * canvas.width].to_vec()
}

fn cut() -> &'static [u8] { &PACKED[..PACKED.len() - 20] }

#[test]
fn a_compressed_drawing_opens_in_a_tab_like_the_plain_one() {
    assert_eq!(crate::compression::gzip(PACKED, 1_000, &|| Ok(())).unwrap(), DRAWING.as_bytes());
    let files = folder("tab", &[("plain.svg", DRAWING.as_bytes()), ("packed.svgz", PACKED), ("cut.svgz", cut())]);
    let open = |name: &str| {
        let mut app = App::new();
        app.resize(400, 300);
        app.open(&files.0.join(name));
        wait(&mut app, name, |app| !app.is_loading());
        app
    };
    let (plain, packed) = (open("plain.svg"), open("packed.svgz"));
    assert!(!plain.failed && !packed.failed, "{} {}", plain.status, packed.status);
    let seen = content(&packed);
    assert!(seen.iter().any(|&pixel| pixel & 0xffffff == RED) && seen.iter().any(|&pixel| pixel & 0xffffff == BLUE));
    assert!(seen == content(&plain));
    let cut = open("cut.svgz");
    assert!(cut.failed || cut.status.contains("unpack"), "{}", cut.status);
    assert!(!content(&cut).iter().any(|&pixel| pixel & 0xffffff == RED));
}

const PAGE: &str = "<!doctype html><title>-</title><style>body{margin:0;background:white}img,div{position:absolute;top:0;width:40px;height:40px}</style>
<img id=a src=packed.svgz style='left:0'><div style='left:40px;background:url(packed.svgz)'></div>
<img id=b src=cut.svgz style='left:80px'><img id=c src=plain.svgz style='left:120px'>";

#[test]
fn local_pages_show_compressed_drawings_as_pictures_and_backgrounds() {
    let files = folder("page", &[("index.html", PAGE.as_bytes()), ("packed.svgz", PACKED), ("cut.svgz", cut()), ("plain.svgz", DRAWING.as_bytes())]);
    let run = |app: &mut App| {
        app.resize(400, 300);
        app.scripts_enabled = true;
        app.images_enabled = true;
        app.open(&files.0.join("index.html"));
        wait(app, "the page", |app| !app.is_loading());
        wait(app, "the pictures", |app| strip(app)[..4] == [RED, BLUE, RED, BLUE]);
        assert!(!strip(app)[4..].iter().any(|&color| color == RED || color == BLUE), "{:?}", strip(app));
    };
    run(&mut App::new());
    in_window(run);
}

/// The colors of the squares of 20 pixels from the left.
fn strip(app: &App) -> Vec<u32> {
    let canvas = app.draw();
    (0..8).map(|at| canvas.pixels[(app.content_top() as usize + 20) * canvas.width + at * 20 + 10] & 0xffffff).collect()
}

/// A server that names an encoding for each of its files, or none.
struct Encodings { address: SocketAddr, stopped: Arc<AtomicBool>, worker: Option<std::thread::JoinHandle<()>> }

impl Encodings {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        let worker = std::thread::spawn(move || {
            let mut children = Vec::new();
            for stream in listener.incoming() {
                if stop.load(Ordering::Relaxed) { break; }
                let Ok(mut stream) = stream else { break };
                children.push(std::thread::spawn(move || {
                    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                    let (mut request, mut byte) = (Vec::new(), [0u8; 1]);
                    while !request.ends_with(b"\r\n\r\n") {
                        if stream.read_exact(&mut byte).is_err() { return; }
                        request.push(byte[0]);
                    }
                    let path = String::from_utf8_lossy(&request).split_ascii_whitespace().nth(1).unwrap_or("").to_owned();
                    // The stream between the head and the trailer, in the zlib form.
                    let zlib = || [&[0x78, 0x9c][..], &PACKED[10..PACKED.len() - 8], &adler(DRAWING.as_bytes()).to_be_bytes()].concat();
                    let (mime, more, body) = match path.as_str() {
                        "/page" => ("text/html", "", web_page().into_bytes()),
                        "/gzip.svg" | "/gzip.svgz" | "/gzip.png" => ("image/svg+xml", "Content-Encoding: gzip\r\n", PACKED.to_vec()),
                        "/deflate.svg" => ("image/svg+xml", "Content-Encoding: deflate\r\n", zlib()),
                        "/none.svgz" => ("image/svg+xml", "", PACKED.to_vec()),
                        "/other.svgz" => ("image/svg+xml", "Content-Encoding: compress\r\n", PACKED.to_vec()),
                        "/wrong.svgz" => ("image/svg+xml", "Content-Encoding: deflate\r\n", PACKED.to_vec()),
                        "/transfer.svgz" => ("image/svg+xml", "Transfer-Encoding: compress\r\n", PACKED.to_vec()),
                        "/cut.svgz" => ("image/svg+xml", "Content-Encoding: gzip\r\n", cut().to_vec()),
                        "/plain.svgz" => ("image/svg+xml", "", DRAWING.as_bytes().to_vec()),
                        _ => ("text/plain", "", Vec::new()),
                    };
                    let length = if more.starts_with("Transfer") { String::new() } else { format!("Content-Length: {}\r\n", body.len()) };
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\n{length}Connection: close\r\n{more}\r\n");
                    let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&body));
                }));
            }
            for child in children { child.join().unwrap(); }
        });
        Self { address, stopped, worker: Some(worker) }
    }
    fn open(&self, app: &mut App, path: &str) {
        app.resize(400, 300);
        app.scripts_enabled = true;
        app.images_enabled = true;
        app.navigate_location(navigation::address(&format!("http://{}/{path}", self.address), &Location::home()).unwrap(), true);
    }
}

impl Drop for Encodings {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_secs(1));
        self.worker.take().unwrap().join().unwrap();
    }
}

fn adler(data: &[u8]) -> u32 {
    let (a, b) = data.iter().fold((1u32, 0u32), |(a, b), &byte| { let a = (a + u32::from(byte)) % 65_521; (a, (b + a) % 65_521) });
    b << 16 | a
}

/// The files of the server, and whether each one is a drawing.
const FILES: [(&str, bool); 10] = [("gzip.svg", true), ("gzip.svgz", true), ("gzip.png", true), ("deflate.svg", true), ("plain.svgz", true),
    ("none.svgz", false), ("other.svgz", false), ("wrong.svgz", false), ("transfer.svgz", false), ("cut.svgz", false)];

fn web_page() -> String {
    let images: String = FILES.iter().enumerate().map(|(at, (name, _))| format!("<img id={at} src={name} onload=told(event) onerror=told(event) style='left:{}px'>", at * 40)).collect();
    format!("<!doctype html><title>-</title><style>body{{margin:0;background:white}}img{{position:absolute;top:0;width:40px;height:40px}}</style>\
        <script>var log=[];function told(e){{log[e.target.id]=e.type;if(Object.keys(log).length=={})document.title=log.join()}}</script>{images}", FILES.len())
}

#[test]
fn a_response_is_unpacked_by_its_encoding_and_never_by_its_name() {
    let server = Encodings::new();
    let wanted = FILES.map(|(_, drawn)| if drawn { "load" } else { "error" }).join(",");
    in_window(|app| {
        server.open(app, "page");
        wait(app, "the events", |app| app.title().contains("error") || app.title().contains("load"));
        assert!(app.title().starts_with(&wanted), "{}", app.title());
        wait(app, "the pictures", |app| strip(app)[..4] == [RED, BLUE, RED, BLUE]);
    });
}

#[test]
fn a_tab_shows_a_compressed_response_and_refuses_an_unnamed_one() {
    let server = Encodings::new();
    for (name, drawn) in FILES {
        in_window(|app| {
            server.open(app, name);
            wait(app, name, |app| !app.is_loading());
            if drawn { wait(app, name, |app| content(app).iter().any(|&pixel| pixel & 0xffffff == RED)); }
            poll(app, 60);
            assert_eq!(content(app).iter().any(|&pixel| pixel & 0xffffff == RED), drawn, "{name}: {}", app.status);
        });
    }
}
