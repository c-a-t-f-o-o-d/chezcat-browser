//! Page processes that really run. This test program is started again and runs
//! one test, which serves.
use super::*;
use crate::http::ContentCoding;
use crate::image;
use std::borrow::Cow;
use std::time::Instant;

const SERVES: &str = "CHEZCAT_TEST_PAGE_PROCESS";
/// The harness writes to the same pipe before a page process greets.
const START: &[u8] = b"\x01page process\x02";

pub(super) fn command() -> Result<Command, String> { command_for("orders") }

fn command_for(work: &str) -> Result<Command, String> {
    let mut command = Command::new(std::env::current_exe().map_err(|error| error.to_string())?);
    command.args(["loader::page_process::tests::a_page_process_serves", "--exact", "--nocapture", "--test-threads=1"]).env(SERVES, work);
    Ok(command)
}

#[test]
fn a_page_process_serves() {
    let Ok(work) = std::env::var(SERVES) else { return };
    let mut results = pipes().unwrap().1;
    results.write_all(START).unwrap();
    if work == "orders" { serve() }
    // This one never looks at its orders, and does not end with their pipe.
    results.write_all(GREETING.as_bytes()).unwrap();
    if work == "babble" { results.write_all(&framed(|out| 1u64.write(out))).unwrap(); }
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

/// Tests use page processes as the program does. Only this page side stays on
/// threads, for tests that hold a decoder at one of its looks for a stop.
pub(crate) fn has_process(side: Side) -> bool { side != Side::TEST }

/// The number of the process of a page side while it runs.
pub(crate) fn running(side: Side) -> Option<u32> {
    let process = held(&PROCESSES).get(&side)?.running.upgrade()?;
    let number = held(&process.child).id();
    process.ended().is_none().then_some(number)
}

/// Orders that make the page process do something wrong start with this.
const WRONG: &[u8] = b"test of a page process: ";
/// A picture that ends the process that decodes it.
pub(crate) const ENDS: &[u8] = b"test of a page process: end";

fn wrong(what: &str) -> Picture<'static> { Picture(Cow::Owned([WRONG, what.as_bytes()].concat())) }

/// What a page process sends for such an order in the place of its result.
pub(super) fn instead(number: u64, bytes: &[u8], check: Check<'_>) -> Option<Output> {
    let at = bytes.windows(WRONG.len()).position(|part| part == WRONG)?;
    let picture = |width: usize, height: usize, pixels: usize| Ok::<_, String>(image::DecodedImage {
        bitmap: Arc::new(image::Bitmap { width, height, pixels: vec![0; pixels] }), animation: None, notice: None });
    let answer = |result: Result<image::DecodedImage, String>| framed(|out| { number.write(out); result.write(out); });
    let raw = |bytes: &[u8]| { let mut out = Output::new(); out.extend_from_slice(bytes); out };
    Some(match std::str::from_utf8(&bytes[at + WRONG.len()..]).unwrap() {
        "end" => std::process::abort(),
        "exit" => std::process::exit(0),
        "wait" => loop {
            if let Err(reason) = check() { break answer(Err(reason)); }
            std::thread::sleep(Duration::from_millis(1));
        },
        "never" => loop { std::thread::sleep(Duration::from_secs(1)); },
        "another number" => framed(|out| { (number + 1000).write(out); picture(1, 1, 1).write(out); }),
        "no number" => framed(|out| out.extend_from_slice(&[1, 2, 3])),
        "nothing" => framed(|_| {}),
        "too long" => raw(&u64::MAX.to_le_bytes()),
        "cut" => { let whole = answer(picture(1, 1, 1)); framed(|out| out.extend_from_slice(&whole[8..whole.len() - 1])) }
        "more" => { let whole = answer(picture(1, 1, 1)); framed(|out| { out.extend_from_slice(&whole[8..]); out.push(0); }) }
        "wrong choice" => framed(|out| { number.write(out); out.push(7); }),
        "wrong pixels" => answer(picture(2, 2, 3)),
        "no pixels" => answer(picture(0, 5, 0)),
        "too large" => answer(picture(image::MAX_DIMENSION + 1, 1, image::MAX_DIMENSION + 1)),
        "twice" => { let mut whole = answer(picture(1, 1, 1)); let again = whole.to_vec(); whole.extend_from_slice(&again); whole }
        other => panic!("unknown: {other}"),
    })
}

/// A page side with a process for as long as this lives.
struct Page { side: Side, _owner: Owner }

impl Page {
    fn new() -> Self {
        let side = Side::new();
        Self { side, _owner: Owner::new(side) }
    }
    fn picture(&self, picture: Picture<'_>) -> Result<image::DecodedImage, String> { run(self.side, picture, &|| Ok(())) }
    /// Shows that this page side answers, and says in which process.
    fn answers(&self) -> u32 {
        assert_eq!(self.picture(Picture(PPM.into())).unwrap().bitmap.pixels, [0xffff_0000]);
        running(self.side).expect("the process of an owner goes on")
    }
}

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
    assert_eq!(run(page.side, DataAddress::Picture(address.into()), &go).unwrap(), PPM);
    assert_eq!(page.picture(Picture(b"none".as_slice().into())).err(), image::decode_asset_checked(b"none", &go).err());
    let deflate = b"\x78\x9c\xcbH\xcd\xc9\xc9\x07\x00\x06\x2c\x02\x15";
    let packed = |decoded| Packed { body: deflate.to_vec(), codings: vec![ContentCoding::Deflate], decoded, packed: 0 };
    assert_eq!(run(page.side, packed(5), &go).unwrap(), b"hello");
    assert!(run(page.side, packed(4), &go).unwrap_err().starts_with("HTTP deflate content decoding failed: "));
    let plain = Packed { body: b"plain".to_vec(), codings: vec![ContentCoding::Identity], decoded: 0, packed: 0 };
    assert_eq!(run(page.side, plain, &go).unwrap(), b"plain");
    let script = |limit| run(page.side, Script { bytes: b"var a;".as_slice().into(), content_type: "text/javascript".into(),
        fallback: crate::text_codec::Encoding::UTF8, limit, integrity: None, comparable: true }, &go);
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
    for what in ["another number", "no number", "nothing", "too long", "cut", "more", "wrong choice", "wrong pixels", "no pixels", "too large"] {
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
        assert_eq!(run(page.side, wrong(what), &stop).err().as_deref(), Some("stopped"), "{what}");
        assert_eq!(page.answers(), number);
        // The page side has heard of the stop, if it looks for one.
        if what == "wait" { until(|| held(&process.waiting).open.is_empty()); }
    }
    assert_eq!(held(&process.waiting).open.len(), 1);
    // An order that nobody wants starts no process.
    let side = Side::new();
    assert_eq!(run(side, Picture(PPM.into()), &|| Err("too late".into())).err().as_deref(), Some("too late"));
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
    assert_eq!(run(side, Picture(PPM.into()), &|| Ok(())).unwrap().bitmap.pixels, [0xffff_0000]);
    assert_eq!(running(side), None);
}

#[test]
fn a_process_that_does_not_listen_is_ended_too() {
    let start = |work: &str| Process::start(&mut command_for(work).unwrap()).unwrap();
    // It sends a result that nobody has ordered.
    let babbles = start("babble");
    until(|| babbles.ended() == Some(BROKEN));
    until(|| held(&babbles.child).try_wait().unwrap().is_some());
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
    let listened = |bytes: &[&[u8]]| listen(&mut bytes.concat().as_slice(), &Mutex::default());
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
    let go = || Ok(());
    assert!(result(Kind::Picture, 1, &[0xff; 9], &go).is_none());
    assert!(result(Kind::Script, 1, &[], &go).is_none());
}

#[test]
fn orders_and_stops_survive_as_bytes() {
    let mut pick = crate::wire::Pick::default();
    for _ in 0..20 { crate::wire::check(&Ask::any(&mut pick), Ask::write, Ask::read); }
    assert_eq!(pick.unseen(), [""; 0]);
}
