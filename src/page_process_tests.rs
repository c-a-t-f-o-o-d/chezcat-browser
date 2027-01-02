//! Page processes that really run. This test program is started again and runs
//! one test, which serves.
use super::*;
use crate::css::imports;
use crate::http::ContentCoding;
use crate::image;
use crate::loader::page_decode::{decode, SheetFile};
use crate::navigation::Location;
use crate::text_codec::Encoding;
use crate::url::HttpUrl;
use std::borrow::Cow;
use std::time::Instant;

const SERVES: &str = "CHEZCAT_TEST_PAGE_PROCESS";
/// The harness writes to the same pipe before a page process greets.
const START: &[u8] = b"\x01page process\x02";

pub(super) fn program() -> Result<Program, String> { Ok(program_for("orders")) }

/// Page sides whose program cannot be found.
pub(crate) static MISSING: Mutex<Vec<Side>> = Mutex::new(Vec::new());

pub(super) fn may_start(side: Side) -> Result<(), String> {
    if !held(&MISSING).contains(&side) { return Ok(()); }
    Process::start(side, &Program { path: "a program that is missing".into(), ..program_for("orders") }).map(drop)
}

fn program_for(work: &str) -> Program {
    Program { path: std::env::current_exe().unwrap(), variables: vec![(SERVES.into(), work.into())],
        arguments: ["loader::page_process::tests::a_page_process_serves", "--exact", "--nocapture", "--test-threads=1"].map(String::from).into() }
}

#[test]
fn a_page_process_serves() {
    let Ok(work) = std::env::var(SERVES) else { return };
    let mut results = pipes().unwrap().1;
    results.write_all(START).unwrap();
    if work == "orders" { serve() }
    #[cfg(windows)]
    if let Some(address) = work.strip_prefix("network ") { return container::tests::use_network(address, &mut results); }
    // This one never looks at its orders, and does not end with their pipe.
    results.write_all(GREETING.as_bytes()).unwrap();
    if work == "babble" { results.write_all(&framed(|out| (1u64, Said::Result).write(out))).unwrap(); }
    std::thread::sleep(Duration::from_secs(60));
}

pub(super) fn skip_the_harness(results: &mut impl Read) -> io::Result<()> {
    let mut last = [0; START.len()];
    while last != *START {
        last.rotate_left(1);
        results.read_exact(&mut last[START.len() - 1..])?;
    }
    Ok(())
}

/// The number of the process of a page side while it runs.
pub(crate) fn running(side: Side) -> Option<u32> {
    let process = held(&PROCESSES).get(&side)?.running.upgrade()?;
    let number = process.child.id();
    process.ended().is_none().then_some(number)
}

/// Orders that make the page process do something wrong start with this.
const WRONG: &[u8] = b"test of a page process: ";
/// A picture that ends the process that decodes it.
pub(crate) const ENDS: &[u8] = b"test of a page process: end";

fn wrong(what: &str) -> Picture<'static> { Picture(Cow::Owned([WRONG, what.as_bytes()].concat())) }

/// What a page process does for such an order in the place of its work.
pub(super) fn instead(bytes: &[u8]) -> Option<Work> {
    let at = bytes.windows(WRONG.len()).position(|part| part == WRONG)?;
    // A sheet has more fields behind its text.
    let what: String = bytes[at + WRONG.len()..].iter().take_while(|byte| byte.is_ascii_lowercase() || **byte == b' ').map(|byte| char::from(*byte)).collect();
    Some(Box::new(move |task| {
        let message = wrong_message(&what, task);
        held(&task.shared.running).remove(&task.number);
        task.shared.send(&message);
    }))
}

fn cookies(path: &str) -> Output {
    let url = HttpUrl { secure: true, host: "cookies.test".into(), port: 443, path: path.split('?').next().unwrap().into(), query: path.split_once('?').map(|(_, query)| query.into()) };
    framed(|out| { (lines::COOKIES, Said::Line).write(out); (1u64, 1u64, u64::MAX).write(out); url.write(out); None::<String>.write(out); })
}

fn wrong_message(what: &str, task: &Task) -> Output {
    let (number, check) = (task.number, || task.check());
    let picture = |width: usize, height: usize, pixels: usize| Ok::<_, String>(image::DecodedImage {
        bitmap: Arc::new(image::Bitmap { width, height, pixels: vec![0; pixels] }), animation: None, notice: None });
    let answer = |result: Result<image::DecodedImage, String>| framed(|out| { (number, Said::Result).write(out); result.write(out); });
    let asks = |imports: Imports| framed(|out| { (number, Said::Question).write(out); imports.write(out); });
    let wanted = |path: &str| imports::Wanted { target: Location { url: Some(HttpUrl { secure: true, host: "sheets.test".into(), port: 443, path: path.into(), query: None }), ..Location::home() }, environment: Encoding::UTF8 };
    let raw = |bytes: &[u8]| { let mut out = Output::new(); out.extend_from_slice(bytes); out };
    match what {
        "end" => std::process::abort(),
        "exit" => std::process::exit(0),
        "wait" => loop {
            if let Err(reason) = check() { break answer(Err(reason)); }
            std::thread::sleep(Duration::from_millis(1));
        },
        "never" => loop { std::thread::sleep(Duration::from_secs(1)); },
        // How many large values this process keeps, as the width of a picture.
        "count" => { let count = 1 + task.shared.large.count(); answer(picture(count, 1, count)) }
        "another number" => framed(|out| { (number + 1000, Said::Result).write(out); picture(1, 1, 1).write(out); }),
        "no number" => framed(|out| out.extend_from_slice(&[1, 2, 3])),
        "nothing" => framed(|_| {}),
        "too long" => raw(&u64::MAX.to_le_bytes()),
        "cut" => { let whole = answer(picture(1, 1, 1)); framed(|out| out.extend_from_slice(&whole[8..whole.len() - 1])) }
        "more" => { let whole = answer(picture(1, 1, 1)); framed(|out| { out.extend_from_slice(&whole[8..]); out.push(0); }) }
        "wrong choice" => framed(|out| { (number, Said::Result).write(out); out.push(7); }),
        "neither" => framed(|out| { number.write(out); out.extend_from_slice(&[7, 0]); }),
        "question" => framed(|out| { (number, Said::Question).write(out); }),
        "question of nobody" => framed(|out| { (number + 1000, Said::Question).write(out); }),
        "more room" => asks(Imports { wanted: vec![wanted("/a.css")], limit: 1001 }),
        "line break" => asks(Imports { wanted: vec![wanted("/a.css"), wanted("/a HTTP/1.1\r\nX: y")], limit: 1 }),
        "no question" => framed(|out| { (number, Said::Question).write(out); out.push(1); }),
        "wrong pixels" => answer(picture(2, 2, 3)),
        "no pixels" => answer(picture(0, 5, 0)),
        "too large" => answer(picture(image::MAX_DIMENSION + 1, 1, image::MAX_DIMENSION + 1)),
        // On the lines of a page: one that never was, a player that cannot be
        // read, more than a player, and an end of nothing.
        "line of nobody" => framed(|out| { (1u64 << 40, Said::Line).write(out); 1u64.write(out); }),
        "player" => framed(|out| { (lines::PLAYERS, Said::Line).write(out); (1u64, 7u8).write(out); }),
        "record and more" => framed(|out| { (lines::RECORDS, Said::Line).write(out); (1u64, 1u64, 1u8).write(out); }),
        "end of nobody" => framed(|out| (1u64 << 40, Said::Shut).write(out)),
        "line without number" => framed(|out| (lines::RECORDS, Said::Line).write(out)),
        // A question for cookies that names no document. Only its address differs.
        "cookies at an address" => { task.shared.send(&cookies("/a?b")); answer(picture(1, 1, 1)) }
        "cookies at a wrong address" => { task.shared.send(&cookies("/a HTTP/1.1\r\nX: y")); answer(picture(1, 1, 1)) }
        // A file that is there, in a folder that no document here came from.
        "file of a folder" => { let file = std::env::current_exe().unwrap(); answer(Err(crate::loader::page_files::place(&file, file.parent().unwrap()).map_or_else(|refused| refused, |place| format!("{place:?}")))) }
        "file itself" => answer(Err(crate::navigation::read_limited(&std::env::current_exe().unwrap(), usize::MAX - 1).map_or_else(|refused| refused, |file| format!("{} bytes", file.len())))),
        "font of nobody" => answer(Err(crate::loader::page_files::font(usize::MAX).is_some().to_string())),
        // What this process knows, as the text of an error.
        "time" => answer(Err(crate::wire::Clock::now().elapsed().as_micros().to_string())),
        "loads" => answer(Err(crate::loader::page_port::RUNNING.load(std::sync::atomic::Ordering::Relaxed).to_string())),
        "documents" => answer(Err(crate::loader::DocumentNumber::count(lines::to_window().unwrap().side()).to_string())),
        "next number" => answer(Err(crate::loader::numbered::next(&std::sync::atomic::AtomicU64::new(0)).to_string())),
        "local time" => answer(Err(crate::scripting::script_timezone::times())),
        #[cfg(windows)]
        "reach" => answer(Err(container::tests::reach(&std::env::var(container::tests::TARGETS).unwrap()))),
        "twice" => { let mut whole = answer(picture(1, 1, 1)); let again = whole.to_vec(); whole.extend_from_slice(&again); whole }
        other => panic!("unknown: {other}"),
    }
}

/// A page side with a process for as long as this lives.
struct Page { side: Side, _owner: Owner }

impl Page {
    fn new() -> Self {
        let side = Side::new();
        Self { side, _owner: Owner::new(side) }
    }
    fn picture(&self, picture: Picture<'_>) -> Result<image::DecodedImage, String> { decode(self.side, picture, &|| Ok(())) }
    /// Shows that this page side answers, and says in which process.
    fn answers(&self) -> u32 {
        assert_eq!(self.picture(Picture(PPM.into())).unwrap().bitmap.pixels, [0xffff_0000]);
        running(self.side).expect("the process of an owner goes on")
    }
}

/// A process that gets these targets, and what it says about reaching them.
#[cfg(windows)]
pub(super) fn reached_by(targets: &str) -> (Arc<Process>, String) {
    let mut program = program_for("orders");
    program.variables.push((container::tests::TARGETS.into(), targets.into()));
    let process = Process::start(Side::new(), &program).unwrap();
    let said = process.run(wrong("reach"), &mut |never| match never {}, &|| Ok(())).err().unwrap();
    (process, said)
}

#[cfg(windows)]
pub(super) fn greeted(results: &mut File) { assert!(super::greeted(results).unwrap()); }

/// The number of a process, and its container.
#[cfg(windows)]
pub(super) fn contained(process: &Process) -> &Contained { &process.child }

/// A program that serves, or one that never looks at its orders.
#[cfg(windows)]
pub(super) fn serves(work: &str) -> Program { program_for(work) }

const PPM: &[u8] = b"P3 1 1 255 255 0 0";

fn until(mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(20), "it did not happen");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_page_process_gives_the_results_of_the_decoders() {
    let page = Page::new();
    let go = || Ok(());
    let number = page.answers();
    assert_ne!(number, std::process::id());
    let address = "data:image/x-portable-pixmap,P3%201%201%20255%20255%200%200";
    assert_eq!(decode(page.side, DataAddress::Picture(address.into()), &go).unwrap(), PPM);
    assert_eq!(page.picture(Picture(b"none".as_slice().into())).err(), image::decode_asset_checked(b"none", &go).err());
    let deflate = b"\x78\x9c\xcbH\xcd\xc9\xc9\x07\x00\x06\x2c\x02\x15";
    let packed = |decoded| Packed { body: deflate.to_vec(), codings: vec![ContentCoding::Deflate], decoded, packed: 0 };
    assert_eq!(decode(page.side, packed(5), &go).unwrap(), b"hello");
    assert!(decode(page.side, packed(4), &go).unwrap_err().starts_with("HTTP deflate content decoding failed: "));
    let plain = Packed { body: b"plain".to_vec(), codings: vec![ContentCoding::Identity], decoded: 0, packed: 0 };
    assert_eq!(decode(page.side, plain, &go).unwrap(), b"plain");
    let script = |limit| decode(page.side, Script { bytes: b"var a;".as_slice().into(), content_type: "text/javascript".into(),
        fallback: Encoding::UTF8, limit, integrity: None, comparable: true }, &go);
    assert_eq!(script(6).unwrap(), "var a;");
    assert!(script(5).unwrap_err().contains("Decoded text exceeds"));
    // A drawing brings its source with its first frame.
    let drawing = b"<svg xmlns='http://www.w3.org/2000/svg' width='3' height='2'><rect width='3' height='2' fill='red'/></svg>";
    let drawing = page.picture(Picture(drawing.as_slice().into())).unwrap();
    assert_eq!((drawing.bitmap.width, drawing.bitmap.height, drawing.animation.unwrap().film.is_some()), (3, 2, true));
    assert_eq!(page.answers(), number, "all of it ran in one process");
}

#[test]
fn a_page_process_that_ends_takes_only_its_own_orders_with_it() {
    let (page, others) = (Page::new(), [Page::new(), Page::new()]);
    let before = page.answers();
    let numbers = others.each_ref().map(Page::answers);
    std::thread::scope(|scope| {
        // One order of this process waits when another one ends it.
        let waits = scope.spawn(|| page.picture(wrong("never")).err());
        let process = held(&PROCESSES)[&page.side].running.upgrade().unwrap();
        until(|| !held(&process.waiting).open.is_empty());
        for what in ["end", "exit"] { assert_eq!(page.picture(wrong(what)).err().as_deref(), Some(ENDED), "{what}"); }
        assert_eq!(waits.join().unwrap().as_deref(), Some(ENDED));
    });
    assert_eq!(others.each_ref().map(Page::answers), numbers);
    // The next order has a new process.
    assert_ne!(page.answers(), before);
}

#[test]
fn a_message_without_meaning_ends_the_process_that_sent_it() {
    let (page, other) = (Page::new(), Page::new());
    let number = other.answers();
    for what in ["another number", "no number", "nothing", "too long", "cut", "more", "wrong choice", "neither", "question", "question of nobody", "wrong pixels", "no pixels", "too large"] {
        let before = page.answers();
        assert_eq!(page.picture(wrong(what)).err().as_deref(), Some(BROKEN), "{what}");
        assert_eq!(running(page.side), None, "{what}");
        assert_ne!(page.answers(), before, "{what}");
        assert_eq!(other.answers(), number, "{what}");
    }
    // The first result is good. The second one belongs to no order.
    page.picture(wrong("twice")).unwrap();
    until(|| running(page.side).is_none());
    assert_eq!(other.answers(), number);
}

#[test]
fn a_result_has_to_fit_its_order() {
    let address = DataAddress::Font("data:,abc".into());
    assert_eq!(address.expected(), 9);
    assert!(DataAddress::fits(&9, &vec![0; 9]) && !DataAddress::fits(&9, &vec![0; 10]));
    let packed = |codings| Packed { body: vec![0; 3], codings, decoded: 7, packed: 5 }.expected();
    assert_eq!((packed(vec![]), packed(vec![ContentCoding::Identity]), packed(vec![ContentCoding::Gzip, ContentCoding::Identity])), (3, 3, 7));
    assert!(Packed::fits(&7, &vec![0; 7]) && !Packed::fits(&7, &vec![0; 8]));
    assert!(Script::fits(&2, &"ab".into()) && !Script::fits(&2, &"abc".into()));
}

#[test]
fn a_stop_ends_one_order_and_nobody_waits_for_its_work() {
    let page = Page::new();
    let number = page.answers();
    let process = held(&PROCESSES)[&page.side].running.upgrade().unwrap();
    for what in ["wait", "never"] {
        let start = Instant::now();
        let stop = || if held(&process.waiting).open.is_empty() || start.elapsed() < Duration::from_millis(30) { Ok(()) } else { Err("stopped".to_owned()) };
        assert_eq!(decode(page.side, wrong(what), &stop).err().as_deref(), Some("stopped"), "{what}");
        assert_eq!(page.answers(), number);
        // The page side has heard of the stop, if it looks for one.
        if what == "wait" { until(|| held(&process.waiting).open.is_empty()); }
    }
    assert_eq!(held(&process.waiting).open.len(), 1);
    // An order that nobody wants starts no process.
    let side = Side::new();
    assert_eq!(decode(side, Picture(PPM.into()), &|| Err("too late".into())).err().as_deref(), Some("too late"));
    assert!(!held(&PROCESSES).contains_key(&side));
}

#[test]
fn a_page_process_goes_with_its_owner_and_without_one_after_its_order() {
    let page = Page::new();
    page.answers();
    let (side, waiting) = (page.side, held(&PROCESSES)[&page.side].running.upgrade().unwrap().waiting.clone());
    assert!(held(&waiting).ended.is_none());
    drop(page);
    // The pipe closes when the process has ended.
    until(|| held(&waiting).ended == Some(ENDED));
    assert!(!held(&PROCESSES).contains_key(&side));
    let side = Side::new();
    assert_eq!(decode(side, Picture(PPM.into()), &|| Ok(())).unwrap().bitmap.pixels, [0xffff_0000]);
    assert_eq!(running(side), None);
}

#[test]
fn a_process_that_does_not_listen_is_ended_too() {
    let start = |work: &str| Process::start(Side::new(), &program_for(work)).unwrap();
    // It sends a result that nobody has ordered.
    let babbles = start("babble");
    until(|| babbles.ended() == Some(BROKEN));
    until(|| babbles.child.has_ended());
    let deaf = start("silence");
    let waiting = deaf.waiting.clone();
    assert!(deaf.ended().is_none());
    drop(deaf);
    // Its pipe closes only when it has ended.
    until(|| held(&waiting).ended == Some(ENDED));
}

#[test]
fn many_orders_share_one_process() {
    let page = Page::new();
    let number = page.answers();
    std::thread::scope(|scope| for shade in 0..24u32 {
        let page = &page;
        scope.spawn(move || {
            let picture = format!("P3 1 1 255 {shade} 0 0");
            let pixels = &page.picture(Picture(picture.as_bytes().into())).unwrap().bitmap.pixels;
            assert_eq!(pixels, &[0xff00_0000 | shade << 16]);
        });
    });
    assert_eq!(page.answers(), number);
}

#[test]
fn only_the_same_program_is_a_page_process() {
    let listened = |bytes: &[&[u8]]| listen(&mut bytes.concat().as_slice(), &Mutex::default(), &Half::window(), &lines::Lines::default());
    assert_eq!(listened(&[b"noise", START, GREETING.as_bytes()]), ENDED);
    let other = GREETING.replace(env!("CARGO_PKG_VERSION"), &"9".repeat(env!("CARGO_PKG_VERSION").len()));
    assert!(listened(&[START, other.as_bytes()]).contains("another version"));
    assert_eq!(listened(&[START, &GREETING.as_bytes()[..5]]), ENDED);
    assert_eq!(listened(&[START, GREETING.as_bytes(), &[1, 2]]), ENDED);
    assert_eq!(listened(&[START, GREETING.as_bytes(), &(MAX_MESSAGE as u64 + 1).to_le_bytes()]), BROKEN);
}

#[test]
fn a_page_process_ends_at_an_order_without_meaning() {
    let served = |orders: &[u8]| work(&mut &*orders, io::sink()).map_err(|error| error.kind());
    let stop = framed(|out| Ask::Stop { number: 4, reason: "late".into() }.write(out));
    assert_eq!(served(&[]), Ok(()));
    assert_eq!(served(&stop), Ok(()));
    assert_eq!(served(&stop[..stop.len() - 1]), Err(io::ErrorKind::UnexpectedEof));
    let more = framed(|out| { Ask::Stop { number: 4, reason: "late".into() }.write(out); out.push(0); });
    assert_eq!(served(&more), Err(io::ErrorKind::InvalidData));
    assert_eq!(served(&framed(|out| out.push(9))), Err(io::ErrorKind::InvalidData));
    assert_eq!(served(&u64::MAX.to_le_bytes()), Err(io::ErrorKind::InvalidData));
    let large = Half::page();
    assert!(begin(Kind::Picture, 1, &[0xff; 9], &large).is_err());
    assert!(begin(Kind::Script, 1, &[], &large).is_err());
    // It keeps no film with this name.
    let frame = framed(|out| { Ask::Order { number: 1, kind: Kind::Frame }.write(out); out.push(3); [0u8; 25].write(out); });
    assert_eq!(served(&frame), Err(io::ErrorKind::InvalidData));
    // An answer or a stop can come after the end of its order.
    assert_eq!(served(&framed(|out| Ask::Answer { number: 4 }.write(out))), Ok(()));
    assert_eq!(served(&framed(|out| Ask::Gone(Gone::default()).write(out))), Ok(()));
}

#[test]
fn orders_and_stops_survive_as_bytes() {
    let mut pick = crate::wire::Pick::default();
    for _ in 0..80 {
        crate::wire::check(&Ask::any(&mut pick), Ask::write, Ask::read);
        crate::wire::check(&Said::any(&mut pick), Said::write, Said::read);
        crate::wire::check(&lines::Setup::any(&mut pick), lines::Setup::write, lines::Setup::read);
    }
    assert_eq!(pick.unseen(), [""; 0]);
}

const SCENE: &[u8] = include_bytes!("../tools/fixtures/scene-intra.ivf");
const TONE: &[u8] = include_bytes!("../tools/fixtures/original-tone.wav");
const MUXED: &[u8] = include_bytes!("../tools/fixtures/scene-inter-av.mkv");

fn go() -> Result<(), String> { Ok(()) }
fn film(bytes: &[u8], audio: Option<audio::Limits>) -> Film { Film { bytes: bytes.to_vec(), limits: media::Limits::default(), audio } }

impl Page {
    fn process(&self) -> Arc<Process> { held(&PROCESSES)[&self.side].running.upgrade().unwrap() }
    fn keeps(&self) -> usize { self.picture(wrong("count")).unwrap().bitmap.width - 1 }
    fn film(&self) -> Arc<media::Clip> { decode(self.side, film(SCENE, None), &go).unwrap().0.clip }
}

#[test]
fn fonts_and_drawings_of_a_page_are_read_in_its_process() {
    let page = Page::new();
    let number = page.answers();
    let file = crate::font::tests::fixture_font();
    let font = decode(page.side, Font { bytes: file.as_slice().into(), part: None }, &go).unwrap();
    let direct = crate::font::Font::parse(&file).unwrap();
    assert_eq!((font.size(), font.opened().unwrap().glyph_index('A')), (file.len(), direct.glyph_index('A')));
    assert_eq!(decode(page.side, Font { bytes: b"none".as_slice().into(), part: None }, &go).err(), crate::font::Font::parse(b"none").err());
    let drawing = b"<svg xmlns='http://www.w3.org/2000/svg' width='3' height='2'><rect id='a' width='3' height='2'/></svg>".as_slice();
    let elements = decode(page.side, SvgFile(drawing.into()), &go).unwrap();
    assert!(elements.bytes() == drawing.len() && elements.elements().unwrap().find("a").is_some());
    let picture = |bytes: &'static [u8]| decode(page.side, SvgPicture(bytes.into()), &go).unwrap();
    assert_eq!(format!("{:?} {:?}", picture(PPM), picture(drawing)), "picture of 1 by 1 picture of 3 by 2");
    assert_eq!((picture(PPM).bytes(), picture(drawing).bytes()), (4, drawing.len()));
    assert_eq!(page.answers(), number);
    // Nobody names them later, so the page process keeps none.
    assert_eq!(page.process().large.count(), 0);
}

#[test]
fn a_film_crosses_once_and_its_frames_come_from_the_page_process() {
    let page = Page::new();
    let (picture, sound) = decode(page.side, film(MUXED, Some(audio::Limits::default())), &go).unwrap();
    let (clip, sound) = (picture.clip, sound.unwrap());
    let direct = crate::matroska::load(MUXED.to_vec(), media::Limits::default(), audio::Limits::default(), &go).unwrap();
    assert_eq!(picture.first.pixels, direct.video.first.pixels);
    for index in [0, 5, 23] {
        let shown = decode(page.side, Frame { clip: clip.clone(), index }, &go).unwrap();
        assert_eq!(shown.pixels, direct.video.clip.decode(index, &go).unwrap().pixels);
    }
    assert_eq!(decode(page.side, Frame { clip: clip.clone(), index: 24 }, &go).err(), direct.video.clip.decode(24, &go).err());
    for (from, count) in [(0, 4096), (sound.frames - 7, 4096), (sound.frames, 1), (0, usize::MAX)] {
        assert_eq!(decode(page.side, Sound { clip: sound.clone(), from, count }, &go), direct.audio.decode(from, count, &go));
    }
    // The process knows them, so an order has their names only.
    let process = page.process();
    let bytes = |clip: &Arc<media::Clip>| { let mut out = Output::on(On::order(&process.large, 1000)); Frame { clip: clip.clone(), index: 0 }.write(&mut out); out.len() };
    assert!(bytes(&clip) < 40);
    // A film that the window has read itself comes along with its first order.
    let own = media::Clip::load(SCENE.to_vec(), media::Limits::default(), &go).unwrap().clip;
    assert!(bytes(&own) > SCENE.len() / 2);
    let shown = decode(page.side, Frame { clip: own.clone(), index: 1 }, &go).unwrap();
    assert_eq!(shown.pixels, own.decode(1, &go).unwrap().pixels);
    assert!(bytes(&own) < 40);
    let own = Arc::new(audio::Clip::parse(TONE.to_vec(), audio::Limits::default(), &go).unwrap());
    assert_eq!(decode(page.side, Sound { clip: own.clone(), from: 3, count: 50 }, &go), own.decode(3, 50, &go));
}

/// One file of each kind ends the process that reads it.
#[test]
fn every_kind_of_file_ends_its_own_process_only() {
    let (page, other) = (Page::new(), Page::new());
    let number = other.answers();
    fn ends<O: Order + Away<Question = Never, Gives = <O as Order>::Result>>(page: &Page, order: O) {
        let before = page.answers();
        assert_eq!(decode(page.side, order, &go).err().as_deref(), Some(ENDED), "{:?}", O::KIND);
        assert_ne!(page.answers(), before, "{:?}", O::KIND);
    }
    let text = std::str::from_utf8(ENDS).unwrap();
    ends(&page, DataAddress::Font(text.into()));
    ends(&page, Packed { body: ENDS.to_vec(), codings: vec![ContentCoding::Gzip], decoded: 9, packed: 9 });
    ends(&page, Picture(ENDS.into()));
    ends(&page, Script { bytes: ENDS.into(), content_type: "text/javascript".into(), fallback: Encoding::UTF8, limit: 99, integrity: None, comparable: true });
    ends(&page, SvgFile(ENDS.into()));
    ends(&page, SvgPicture(ENDS.into()));
    ends(&page, Font { bytes: ENDS.into(), part: None });
    ends(&page, film(ENDS, None));
    // A film and a sound that are read can still break their decoder.
    let clip = |bytes: &[u8]| { let mut bytes = bytes.to_vec(); let end = bytes.len() - ENDS.len(); bytes[end..].copy_from_slice(ENDS); bytes };
    ends(&page, Frame { clip: Arc::new(media::Clip::parse(clip(SCENE), media::Limits::default(), &go).unwrap()), index: 0 });
    ends(&page, Sound { clip: Arc::new(audio::Clip::parse(clip(TONE), audio::Limits::default(), &go).unwrap()), from: 0, count: 1 });
    let whole = sheet(&css(text, "main.css")).whole(page.side, &mut |_| panic!("nothing is imported"), &go);
    assert_eq!(whole.err().as_deref(), Some(ENDED));
    assert_eq!(other.answers(), number);
}

#[test]
fn a_new_process_gets_a_film_again() {
    let page = Page::new();
    let clip = page.film();
    let before = running(page.side);
    assert_eq!(page.picture(wrong("end")).err().as_deref(), Some(ENDED));
    let shown = decode(page.side, Frame { clip: clip.clone(), index: 1 }, &go).unwrap();
    assert_eq!(shown.pixels, clip.decode(1, &go).unwrap().pixels);
    assert_ne!(running(page.side), before);
}

#[test]
fn a_page_process_lets_go_what_its_window_has_no_more() {
    let page = Page::new();
    let clip = page.film();
    let process = page.process();
    // The film and its first frame, which is gone already.
    assert_eq!(process.large.count(), 2);
    assert_eq!((page.keeps(), process.large.count()), (1, 1));
    decode(page.side, Frame { clip: clip.clone(), index: 0 }, &go).unwrap();
    drop(clip);
    assert_eq!((page.keeps(), process.large.count()), (0, 0));
    // A result that comes too late is let go as well.
    let start = Instant::now();
    let late = || if start.elapsed() < Duration::from_millis(15) { Ok(()) } else { Err("late".to_owned()) };
    let _ = decode(page.side, film(SCENE, None), &late);
    until(|| held(&process.waiting).open.is_empty());
    assert_eq!((page.keeps(), process.large.count()), (0, 0));
    // Nobody waits for this one from the start.
    held(&process.waiting).open.insert(900, None);
    process.send(&mut framed(|out| { Ask::Order { number: 900, kind: Kind::Film }.write(out); film(SCENE, None).write(out); }), false).unwrap();
    until(|| held(&process.waiting).open.is_empty());
    until(|| page.keeps() == 0);
    // One that has come, but that nobody reads.
    let (line, result) = mpsc::channel();
    held(&process.waiting).open.insert(901, Some(line));
    process.send(&mut framed(|out| { Ask::Order { number: 901, kind: Kind::Film }.write(out); film(SCENE, None).write(out); }), false).unwrap();
    result.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(page.keeps(), 2);
    process.leave(901, "late");
    assert_eq!(page.keeps(), 0);
}

fn css(text: &str, name: &str) -> SheetFile {
    let base = crate::navigation::address(&format!("https://sheets.test/{name}"), &Location::home()).unwrap();
    SheetFile { bytes: text.as_bytes().to_vec(), content_type: "text/css".into(), base, incomplete: false }
}

fn sheet(file: &SheetFile) -> Sheet<'_> {
    Sheet { file: Cow::Borrowed(file), environment: Encoding::UTF8, limit: 1000, integrity: None, comparable: true, inline: false }
}

#[test]
fn a_page_process_asks_its_window_for_imported_sheets() {
    let page = Page::new();
    let own = std::thread::current().id();
    let mut asked = Vec::new();
    let main = css("@import 'one.css';@import 'none.css';a{left:0}", "main.css");
    let whole = sheet(&main).whole(page.side, &mut |question| {
        assert_eq!(std::thread::current().id(), own);
        Ok(question.wanted.iter().map(|wanted| {
            let name = wanted.target.url.as_ref().unwrap().path.trim_start_matches('/').to_owned();
            asked.push(name.clone());
            match &*name { "one.css" => Ok(css("@import 'two.css?a=%20b#c';b{left:1px}", &name)), "two.css" => Ok(css("i{left:2px}", &name)), _ => Err("no file".into()) }
        }).collect())
    }, &go).unwrap();
    assert_eq!(whole.text.unwrap().unwrap(), "i{left:2px}b{left:1px}a{left:0}");
    assert_eq!((asked, whole.events), (vec!["one.css".into(), "none.css".into(), "two.css".to_owned()], vec!["IMPORTED STYLESHEET https://sheets.test/[path omitted]: no file".to_owned()]));
    // An error of the window ends the sheet and not the process.
    let number = running(page.side);
    assert_eq!(sheet(&main).whole(page.side, &mut |_| Err("stopped".into()), &go).unwrap().text, Err("stopped".into()));
    assert_eq!(sheet(&css("a{left:0}", "a.css")).whole(page.side, &mut |_| panic!("nothing is imported"), &go).unwrap().text, Ok(None));
    assert!(number.is_some() && running(page.side) == number);
}

#[test]
fn a_question_that_the_order_cannot_have_ends_the_process() {
    let (page, other) = (Page::new(), Page::new());
    let number = other.answers();
    for what in ["more room", "line break", "no question", "wrong choice"] {
        page.answers();
        let main = css(&format!("{}{what}", std::str::from_utf8(WRONG).unwrap()), "main.css");
        let whole = sheet(&main).whole(page.side, &mut |_| panic!("the window fetches for {what}"), &go);
        assert_eq!(whole.err().as_deref(), Some(BROKEN), "{what}");
        assert_eq!(running(page.side), None, "{what}");
    }
    assert_eq!(other.answers(), number);
}

#[test]
fn a_stop_reaches_a_sheet_that_waits_for_its_imports() {
    let page = Page::new();
    page.answers();
    let process = page.process();
    let main = css("@import 'one.css';", "main.css");
    let stopped = std::cell::Cell::new(false);
    let check = || if stopped.get() { Err("stopped".to_owned()) } else { Ok(()) };
    // The question comes, and instead of an answer the process hears of the stop.
    let (line, inbox) = mpsc::channel();
    held(&process.waiting).open.insert(900, Some(line));
    process.send(&mut framed(|out| { Ask::Order { number: 900, kind: Kind::Sheet }.write(out); sheet(&main).write(out); }), false).unwrap();
    assert_eq!(<(u64, Said)>::read(&mut Input::new(&inbox.recv_timeout(Duration::from_secs(20)).unwrap())), Ok((900, Said::Question)));
    process.leave(900, "stopped");
    until(|| held(&process.waiting).open.is_empty());
    // One that is stopped while the window fetches gives the reason too.
    let whole = sheet(&main).whole(page.side, &mut |_| { stopped.set(true); std::thread::sleep(Duration::from_millis(1)); Ok(vec![Ok(css("@import 'two.css';", "one.css"))]) }, &check);
    assert!(whole.is_err_and(|error| error == "stopped"));
    page.answers();
}

#[test]
fn a_file_has_only_results_that_belong_to_it() {
    let clip = |bytes: &[u8]| media::Clip::load(bytes.to_vec(), media::Limits::default(), &go).unwrap();
    let limits = media::Limits::default();
    let fits = |asset: media::Asset, sound, limits, audio| Film::fits(&(limits, audio), &(asset, sound));
    assert!(fits(clip(SCENE), None, limits, None));
    assert!(!fits(clip(SCENE), None, media::Limits { pixels: limits.pixels - 1, ..limits }, None));
    assert!(!fits(clip(SCENE), None, limits, Some(audio::Limits::default())), "the sound is missing");
    let tone = || Arc::new(audio::Clip::parse(TONE.to_vec(), audio::Limits::default(), &go).unwrap());
    assert!(!fits(clip(SCENE), Some(tone()), limits, None), "nobody asked for sound");
    assert!(fits(clip(SCENE), Some(tone()), limits, Some(audio::Limits::default())));
    let other = audio::Limits { block_frames: 5, ..audio::Limits::default() };
    assert!(!fits(clip(SCENE), Some(tone()), limits, Some(other)), "the sound has other limits");
    let mut other = clip(SCENE);
    other.initial_index = other.clip.frame_count();
    assert!(!fits(other, None, limits, None));
    let mut other = clip(SCENE);
    other.first = Arc::new(image::Bitmap { width: 1, height: 1, pixels: vec![0] });
    assert!(!fits(other, None, limits, None));
    let bitmap = |width, height| Arc::new(image::Bitmap { width, height, pixels: vec![0; width * height] });
    assert!(Frame::fits(&(2, 3), &bitmap(2, 3)) && !Frame::fits(&(2, 3), &bitmap(3, 2)));
    let sound = tone();
    let channels = usize::from(sound.channels);
    let expected = Sound { clip: sound, from: 0, count: 4 }.expected();
    assert_eq!(expected, (4 * channels, channels));
    assert!(Sound::fits(&(4, 2), &vec![0; 4]) && !Sound::fits(&(4, 2), &vec![0; 6]) && !Sound::fits(&(4, 2), &vec![0; 3]));
    let whole = |text: Option<&str>| Whole { text: Ok(text.map(Into::into)), events: Vec::new() };
    assert!(Sheet::fits(&2, &whole(Some("ab"))) && Sheet::fits(&2, &whole(None)) && !Sheet::fits(&2, &whole(Some("abc"))));
    let drawing = decode(Side::TEST, SvgFile(b"<svg xmlns='http://www.w3.org/2000/svg'/>".as_slice().into()), &go).unwrap();
    assert!(SvgFile::fits(&41, &drawing) && !SvgFile::fits(&40, &drawing));
}

/// The value with other bytes at one place, as a page process could send it.
fn changed<T: Wire>(value: &T, at: impl Fn(usize) -> usize, new: &[u8]) -> T {
    let mut bytes = Output::new();
    value.write(&mut bytes);
    let at = at(bytes.len());
    bytes[at..at + new.len()].copy_from_slice(new);
    whole(Input::new(&bytes)).unwrap()
}

#[test]
fn fonts_and_pictures_have_only_numbers_that_belong_to_them() {
    let file = crate::font::tests::fixture_font();
    let font = crate::font::Font::parse(&file).unwrap().sealed();
    assert!(Font::fits(&(), &font));
    // The length and the file stand before the start of the font and its units.
    let start = 8 + file.len();
    let with = |at: usize, new: [u8; 8]| Arc::new(changed(&*font, |_| start + at, &new));
    assert!(Font::fits(&(), &with(0, 0u64.to_le_bytes())));
    assert!(!Font::fits(&(), &with(0, (file.len() as u64).to_le_bytes())));
    for units in [0.0, -1.0, f64::NAN, f64::INFINITY] { assert!(!Font::fits(&(), &with(8, units.to_le_bytes())), "{units}"); }
    let drawing = b"<svg xmlns='http://www.w3.org/2000/svg' width='3' height='2'/>".as_slice();
    for file in [PPM, drawing] {
        let picture = image::SvgPicture::decode(file, &go).unwrap();
        // Its size in memory comes last.
        let wrong = Arc::new(changed(&picture, |length| length - 8, &9u64.to_le_bytes()));
        assert!(SvgPicture::fits(&file.len(), &Arc::new(picture)) && !SvgPicture::fits(&file.len(), &wrong));
    }
    let picture = image::SvgPicture::decode(drawing, &go).unwrap();
    // The size of a drawing stands before that.
    let wrong = Arc::new(changed(&picture, |length| length - 16, &f64::NAN.to_le_bytes()));
    assert!(!SvgPicture::fits(&drawing.len(), &wrong) && !SvgPicture::fits(&(drawing.len() - 1), &Arc::new(picture)));
}

/// What the page process of a side tells about itself.
pub(crate) fn told(side: Side, what: &str) -> u64 { decode(side, wrong(what), &|| Ok(())).err().unwrap().parse().unwrap() }

/// Tells when the process of a page side, which runs now, has no owner any more.
pub(crate) fn watch(side: Side) -> impl Fn() -> bool {
    let process = held(&PROCESSES)[&side].running.clone();
    assert!(process.strong_count() > 0);
    move || process.strong_count() == 0
}

/// A page side whose pages are in its process.
fn with_pages() -> Page {
    let page = Page::new();
    lines::move_pages(page.side);
    page
}

#[test]
fn a_line_without_meaning_ends_the_process_that_speaks_there() {
    let (page, other) = (with_pages(), with_pages());
    let number = other.answers();
    for what in ["line of nobody", "player", "record and more", "end of nobody", "line without number"] {
        let before = page.answers();
        assert_eq!(page.picture(wrong(what)).err().as_deref(), Some(BROKEN), "{what}");
        assert!(matches!(lines::to_page(page.side), Some(None)), "{what}");
        assert_ne!(page.answers(), before, "{what}");
        assert_eq!(other.answers(), number, "{what}");
    }
}

#[test]
fn an_address_that_no_parser_writes_ends_the_process_that_sends_it() {
    let page = with_pages();
    let number = page.answers();
    assert_eq!(page.picture(wrong("cookies at an address")).map(drop), Ok(()));
    assert_eq!(page.answers(), number);
    assert_eq!(page.picture(wrong("cookies at a wrong address")).err().as_deref(), Some(BROKEN));
    assert!(matches!(lines::to_page(page.side), Some(None)));
}

#[test]
fn a_page_process_gets_no_file_that_is_not_of_its_documents() {
    let page = with_pages();
    let number = page.answers();
    assert!(std::fs::metadata(std::env::current_exe().unwrap()).is_ok());
    assert_eq!(page.picture(wrong("file of a folder")).err().as_deref(), Some(crate::navigation::OUTSIDE));
    assert_eq!(page.picture(wrong("file itself")).err().as_deref(), Some("A page process opens no files."));
    assert_eq!(page.picture(wrong("font of nobody")).err().as_deref(), Some("false"));
    assert_eq!(page.answers(), number, "the same process goes on");
}

#[test]
fn both_sides_have_one_time_and_numbers_of_their_own() {
    // The window has had its time for a while.
    let first = crate::wire::Clock::now().elapsed();
    std::thread::sleep(Duration::from_millis(400));
    let pages = [with_pages(), with_pages()];
    for page in &pages {
        let before = crate::wire::Clock::now().elapsed();
        assert!(before >= first + Duration::from_millis(400));
        let there = Duration::from_micros(told(page.side, "time"));
        let after = crate::wire::Clock::now().elapsed();
        let near = Duration::from_millis(30);
        assert!(there + near >= before && there <= after + near, "{before:?} {there:?} {after:?}");
    }
    let [one, two] = pages.each_ref().map(|page| told(page.side, "next number"));
    assert!(one != two && one % (1 << 32) == 1 && two % (1 << 32) == 1 && one > 1 << 32 && two > 1 << 32, "{one} {two}");
    assert_eq!(crate::loader::numbered::next(&std::sync::atomic::AtomicU64::new(0)), 1);
}

#[test]
fn a_page_process_has_the_local_time_of_its_window() {
    let page = with_pages();
    assert_eq!(page.picture(wrong("local time")).err().unwrap(), crate::scripting::script_timezone::times());
}

#[test]
fn a_line_is_heard_until_its_speaker_ends_it() {
    let heard = Arc::new(Mutex::new(Vec::new()));
    let lines = lines::Lines::default();
    let (own, owner) = (heard.clone(), Arc::new(()));
    let line = lines.number(2);
    assert_eq!((line, lines.number(1)), (16, 18));
    let kept = owner.clone();
    lines.hear(line, Box::new(move |input| { let _ = &kept; held(&own).push(u8::read(input)?); Ok(()) }));
    let say = |line, bytes: &[u8]| lines.arrive(line, Input::new(bytes));
    assert_eq!((say(line, &[1]), say(line, &[2])), (Ok(true), Ok(true)));
    assert_eq!((say(line, &[]), Arc::strong_count(&owner)), (Err(Broken::Short), 1), "a line ends with its first mistake");
    // A message can still be on its way to a line that has ended.
    assert_eq!((say(line + 1, &[3]), say(19, &[3])), (Ok(false), Err(Broken::Value)));
    let kept = owner.clone();
    lines.hear(17, Box::new(move |input| { let _ = &kept; u8::read(input).map(drop) }));
    assert_eq!(say(17, &[1, 2]), Err(Broken::Long));
    let kept = owner.clone();
    lines.hear(18, Box::new(move |_| { let _ = &kept; Ok(()) }));
    assert_eq!((lines.shut(18), Arc::strong_count(&owner)), (Ok(()), 1));
    assert_eq!((lines.shut(18), lines.shut(19)), (Ok(()), Err(Broken::Value)));
    let (now, later) = (owner.clone(), owner.clone());
    lines.hear(17, Box::new(move |_| { let _ = &now; Ok(()) }));
    lines.end();
    lines.hear(18, Box::new(move |_| { let _ = &later; Ok(()) }));
    assert_eq!(Arc::strong_count(&owner), 1, "nobody hears a side that has gone");
    assert_eq!(*held(&heard), [1, 2]);
}

/// Ends the process of a page side, as a defect in it would.
pub(crate) fn kill(side: Side) { if let Some(process) = held(&PROCESSES).get(&side).and_then(|entry| entry.running.upgrade()) { process.kill(); } }
