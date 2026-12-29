//! The process of the page side of a tab. It is this program again, started
//! with one argument, and it has two pipes to the window: one for orders and
//! one for results. It does what page data can break. When it ends, only the
//! orders that it had fail, and the next order gets a new process.
//!
//! The window trusts nothing that comes back. A message that no page process
//! writes, or a result that its order cannot have, ends the process.
use super::numbered::Side;
use super::page_decode::{Check, DataAddress, Files, Film, Font, Frame, Imports, Order, Packed, Picture, Script, Sheet, Sound, SvgFile, SvgPicture, Whole};
use crate::{audio, http::ContentCoding, media};
use crate::wire::{halves::{Gone, Half, On}, Broken, Input, Output, Wire};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::Duration;

/// Pages themselves still run on threads of the window. Tests run them there.
#[cfg(test)]
#[path = "page_process_lines.rs"]
pub(crate) mod lines;

/// The only argument of a page process.
pub(crate) const ARGUMENT: &str = "--page-process";
/// What a page process says first. The bytes of messages have no version, so
/// both sides have to be the same program.
const GREETING: &str = concat!("chezcat page process ", env!("CARGO_PKG_VERSION"), "\n");
/// More than any result or order has: a film and its sound come from a file of
/// at most 512 MiB, and pictures end at 64 MiB of pixels.
const MAX_MESSAGE: usize = 1280 * 1024 * 1024;
/// How often the side that waits looks for a stop.
const STOP_CHECK: Duration = Duration::from_millis(10);

const ENDED: &str = "The page process has ended.";
const BROKEN: &str = "The page process sent a message that has no meaning. It was ended.";
const TOO_LARGE: &str = "The file is too large for the page process.";

/// An order that a page process can run.
pub(crate) trait Away: Wire + Send {
    const KIND: Kind;
    /// Whether later orders name large values of the result, so that the page
    /// process keeps them for as long as the window does.
    const KEEPS: bool = false;
    type Gives: Wire;
    /// What the page side can ask while it works, and what it hears then.
    type Question: Wire;
    type Answer: Wire;
    /// What the window keeps of the order to check its result.
    type Expected;
    fn expected(&self) -> Self::Expected;
    /// Whether the order can have this result.
    fn fits(expected: &Self::Expected, result: &Self::Gives) -> bool;
    /// Whether the order can ask this.
    fn may_ask(expected: &Self::Expected, question: &Self::Question) -> bool;
    fn work(self, ask: &dyn Fn(Self::Question) -> Result<Self::Answer, String>, check: Check<'_>) -> Result<Self::Gives, String>;
}

/// The question of an order that asks nothing. No bytes mean it.
pub(crate) enum Never {}

impl Wire for Never {
    fn write(&self, _: &mut Output) { match *self {} }
    fn read(_: &mut Input<'_>) -> Result<Self, Broken> { Err(Broken::Value) }
    #[cfg(test)]
    fn any(_: &mut crate::wire::Pick) -> Self { unreachable!("there is no such question") }
}

/// The part that is the same for all orders without questions.
macro_rules! simple {
    ($kind:ident) => {
        const KIND: Kind = Kind::$kind;
        type Gives = <Self as Order>::Result;
        type Question = Never;
        type Answer = ();
        fn may_ask(_: &Self::Expected, question: &Never) -> bool { match *question {} }
        fn work(self, _: &dyn Fn(Never) -> Result<(), String>, check: Check<'_>) -> Result<Self::Gives, String> { self.run(check) }
    };
}

/// Which order the bytes of a message are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind { DataAddress, Packed, Picture, Script, SvgFile, SvgPicture, Font, Sheet, Film, Frame, Sound }
crate::wire::wire!(enum Kind { DataAddress, Packed, Picture, Script, SvgFile, SvgPicture, Font, Sheet, Film, Frame, Sound });

impl Away for DataAddress<'_> {
    simple!(DataAddress);
    type Expected = usize;
    fn expected(&self) -> usize { let (Self::Picture(address) | Self::Font(address)) = self; address.len() }
    fn fits(address: &usize, bytes: &Vec<u8>) -> bool { bytes.len() <= *address }
}

impl Away for Packed {
    simple!(Packed);
    type Expected = usize;
    fn expected(&self) -> usize {
        if self.codings.iter().all(|coding| *coding == ContentCoding::Identity) { self.body.len() } else { self.decoded }
    }
    fn fits(limit: &usize, body: &Vec<u8>) -> bool { body.len() <= *limit }
}

impl Away for Picture<'_> {
    simple!(Picture);
    type Expected = ();
    fn expected(&self) {}
    fn fits((): &(), picture: &Self::Gives) -> bool { picture.retained_bytes().is_ok() }
}

impl Away for Script<'_> {
    simple!(Script);
    type Expected = usize;
    fn expected(&self) -> usize { self.limit }
    fn fits(limit: &usize, text: &String) -> bool { text.len() <= *limit }
}

impl Away for SvgFile<'_> {
    simple!(SvgFile);
    type Expected = usize;
    fn expected(&self) -> usize { self.0.len() }
    fn fits(file: &usize, elements: &Self::Gives) -> bool { elements.bytes() == *file }
}

impl Away for SvgPicture<'_> {
    simple!(SvgPicture);
    type Expected = usize;
    fn expected(&self) -> usize { self.0.len() }
    fn fits(file: &usize, picture: &Self::Gives) -> bool { picture.is_of(*file) }
}

impl Away for Font<'_> {
    simple!(Font);
    type Expected = ();
    fn expected(&self) {}
    fn fits((): &(), font: &Self::Gives) -> bool { font.is_new() }
}

impl Away for Sheet<'_> {
    const KIND: Kind = Kind::Sheet;
    type Gives = Whole;
    type Question = Imports;
    type Answer = Files;
    type Expected = usize;
    fn expected(&self) -> usize { self.limit }
    fn fits(limit: &usize, whole: &Whole) -> bool { !matches!(&whole.text, Ok(Some(text)) if text.len() > *limit) }
    /// Which files a page may have is the matter of whoever fetches them.
    fn may_ask(limit: &usize, question: &Imports) -> bool {
        question.limit <= *limit && question.wanted.iter().all(|wanted| wanted.target.url.as_ref().is_none_or(crate::url::HttpUrl::is_canonical))
    }
    fn work(self, ask: &dyn Fn(Imports) -> Result<Files, String>, check: Check<'_>) -> Result<Whole, String> { self.read(ask, check) }
}

impl Away for Film {
    simple!(Film);
    const KEEPS: bool = true;
    type Expected = (media::Limits, Option<audio::Limits>);
    fn expected(&self) -> Self::Expected { (self.limits, self.audio) }
    fn fits((limits, audio): &Self::Expected, (film, sound): &Self::Gives) -> bool {
        film.is_within(limits) && match (audio, sound) { (Some(limits), Some(sound)) => sound.is_within(limits), (None, None) => true, _ => false }
    }
}

impl Away for Frame {
    simple!(Frame);
    type Expected = (usize, usize);
    fn expected(&self) -> (usize, usize) { (self.clip.width, self.clip.height) }
    fn fits(size: &(usize, usize), frame: &Self::Gives) -> bool { (frame.width, frame.height) == *size }
}

impl Away for Sound {
    simple!(Sound);
    /// The largest number of samples, and how many belong together.
    type Expected = (usize, usize);
    fn expected(&self) -> (usize, usize) {
        let channels = usize::from(self.clip.channels);
        (self.count.saturating_mul(channels), channels)
    }
    fn fits((most, channels): &(usize, usize), samples: &Vec<i16>) -> bool { samples.len() <= *most && samples.len().is_multiple_of(*channels) }
}

/// What the window sends. The bytes of an order or an answer come behind it.
enum Ask {
    Order { number: u64, kind: Kind }, Stop { number: u64, reason: String }, Answer { number: u64 }, Gone(Gone),
    /// Something is said on a line, or the last thing was.
    #[cfg(test)]
    Line { line: u64, number: u64 },
    #[cfg(test)]
    Shut { line: u64 },
}
#[cfg(not(test))]
crate::wire::wire!(enum Ask { Order { number, kind }, Stop { number, reason }, Answer { number }, Gone(gone) });
#[cfg(test)]
crate::wire::wire!(enum Ask { Order { number, kind }, Stop { number, reason }, Answer { number }, Gone(gone), Line { line, number }, Shut { line } });

/// What a page process sends behind the number of the order, or of the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Said {
    Result, Question,
    #[cfg(test)]
    Line,
    #[cfg(test)]
    Shut,
}
#[cfg(not(test))]
crate::wire::wire!(enum Said { Result, Question });
#[cfg(test)]
crate::wire::wire!(enum Said { Result, Question, Line, Shut });

fn held<T>(slot: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every change is complete before its lock ends.
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A message with its length before it.
fn framed(write: impl FnOnce(&mut Output)) -> Output { framed_in(Output::new(), write) }

fn framed_in(mut bytes: Output, write: impl FnOnce(&mut Output)) -> Output {
    0u64.write(&mut bytes);
    write(&mut bytes);
    let length = (bytes.len() - size_of::<u64>()) as u64;
    bytes[..size_of::<u64>()].copy_from_slice(&length.to_le_bytes());
    bytes
}

/// The next message, or None at the end of the pipe between two messages. The
/// room for it grows with the bytes that have come.
fn receive(pipe: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut length = [0; size_of::<u64>()];
    if pipe.read(&mut length[..1])? == 0 { return Ok(None); }
    pipe.read_exact(&mut length[1..])?;
    let length = usize::try_from(u64::from_le_bytes(length)).ok().filter(|length| *length <= MAX_MESSAGE).ok_or(io::ErrorKind::InvalidData)?;
    let mut message = Vec::new();
    pipe.take(length as u64).read_to_end(&mut message)?;
    if message.len() == length { Ok(Some(message)) } else { Err(io::ErrorKind::UnexpectedEof.into()) }
}

/// Reads one value that takes all bytes that are left.
fn whole<T: Wire>(mut input: Input<'_>) -> Result<T, Broken> {
    let value = T::read(&mut input)?;
    input.end()?;
    Ok(value)
}

// The side of the window.

/// Orders that wait for their results. An order that was stopped stays here
/// without its line, because its result still comes.
#[derive(Default)]
struct Waiting { ended: Option<&'static str>, last: u64, open: BTreeMap<u64, Option<mpsc::Sender<Vec<u8>>>> }

/// Bytes for the page process, and whether nothing may be left of them here.
type Message = (Vec<u8>, bool);

struct Process {
    child: Mutex<Child>,
    /// Whoever sends something does not wait until the process reads it.
    orders: mpsc::Sender<Message>,
    waiting: Arc<Mutex<Waiting>>,
    large: Arc<Half>,
    #[cfg(test)]
    lines: Arc<lines::Lines>,
}

impl Process {
    fn start(#[cfg_attr(not(test), allow(unused_variables))] side: Side, command: &mut Command) -> Result<Arc<Self>, String> {
        let failed = |error: io::Error| format!("Cannot start the page process: {error}");
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(failed)?;
        let (orders, results) = (child.stdin.take(), child.stdout.take());
        let (waiting, large) = (Arc::<Mutex<Waiting>>::default(), Half::window());
        let (sender, messages) = mpsc::channel::<Message>();
        #[cfg(test)]
        let lines = Arc::<lines::Lines>::default();
        let process = Arc::new(Self { child: Mutex::new(child), orders: sender, waiting: waiting.clone(), large: large.clone(), #[cfg(test)] lines: lines.clone() });
        let mut pipe = orders.ok_or(ENDED)?;
        let owner = Arc::downgrade(&process);
        std::thread::Builder::new().name("page-orders".into()).spawn(move || while let Ok((mut message, secret)) = messages.recv() {
            let sent = pipe.write_all(&message).and_then(|()| pipe.flush());
            if secret { crate::password_store::erase_vec(&mut message); }
            if sent.is_err() {
                if let Some(process) = owner.upgrade() { process.end(ENDED); }
                return;
            }
        }).map_err(failed)?;
        let mut results = results.ok_or(ENDED)?;
        let owner = Arc::downgrade(&process);
        std::thread::Builder::new().name("page-results".into()).spawn(move || {
            let reason = listen(&mut results, &waiting, &large, #[cfg(test)] &lines);
            let mut waiting = held(&waiting);
            // Whoever ended it has said why.
            waiting.ended.get_or_insert(reason);
            waiting.open.clear();
            drop(waiting);
            #[cfg(test)]
            lines::ended(side, &lines);
            if let Some(process) = owner.upgrade() { process.kill(); }
        }).map_err(failed)?;
        Ok(process)
    }

    fn kill(&self) { let _ = held(&self.child).kill(); }

    fn end(&self, reason: &'static str) {
        held(&self.waiting).ended.get_or_insert(reason);
        self.kill();
    }

    fn ended(&self) -> Option<&'static str> { held(&self.waiting).ended }

    /// Takes the bytes of a message. They go in this order.
    fn send(&self, message: &mut Output, secret: bool) -> Result<(), String> {
        if message.len() > MAX_MESSAGE { return Err(TOO_LARGE.into()); }
        if self.orders.send((std::mem::take(&mut **message), secret)).is_ok() { return Ok(()); }
        self.end(ENDED);
        Err(self.ended().unwrap_or(ENDED).into())
    }

    /// Nobody waits any more for the order with this number.
    fn leave(&self, number: u64, reason: &str) {
        match held(&self.waiting).open.get_mut(&number) {
            Some(line) => *line = None,
            // The result has come meanwhile, and nobody reads it.
            None => self.large.unread(number),
        }
        let _ = self.send(&mut framed(|out| Ask::Stop { number, reason: reason.to_owned() }.write(out)), false);
    }

    /// This thread answers the questions of the order.
    fn run<O: Away>(&self, order: O, answer: &mut dyn FnMut(O::Question) -> O::Answer, check: Check<'_>) -> Result<O::Gives, String> {
        let expected = order.expected();
        let (line, result) = mpsc::channel();
        let number = {
            let mut waiting = held(&self.waiting);
            if let Some(reason) = waiting.ended { return Err(reason.into()); }
            waiting.last += 1;
            let number = waiting.last;
            waiting.open.insert(number, Some(line));
            number
        };
        if let Some(gone) = self.large.gone() { self.send(&mut framed(|out| Ask::Gone(gone).write(out)), false)?; }
        let mut message = framed_in(Output::on(On::order(&self.large, number)), |out| { Ask::Order { number, kind: O::KIND }.write(out); order.write(out); });
        drop(order);
        if let Err(error) = self.send(&mut message, false) {
            held(&self.waiting).open.remove(&number);
            return Err(error);
        }
        message.settle();
        drop(message);
        loop {
            match result.recv_timeout(STOP_CHECK) {
                Ok(bytes) => {
                    let mut input = Input::on(On::result(&self.large, number), &bytes[size_of::<u64>()..]);
                    match Said::read(&mut input) {
                        Ok(Said::Result) => match whole::<Result<O::Gives, String>>(input) {
                            Ok(Ok(value)) if !O::fits(&expected, &value) => break,
                            Ok(result) => return result,
                            Err(_) => break,
                        },
                        Ok(Said::Question) => match whole::<O::Question>(input) {
                            Ok(question) if O::may_ask(&expected, &question) => {
                                let answer = answer(question);
                                let mut message = framed(|out| { Ask::Answer { number }.write(out); answer.write(out); });
                                if let Err(error) = self.send(&mut message, false) {
                                    self.leave(number, &error);
                                    return Err(error);
                                }
                            }
                            _ => break,
                        },
                        // The one who listens has taken everything else.
                        _ => break,
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(self.ended().unwrap_or(ENDED).into()),
            }
            if let Err(reason) = check() {
                self.leave(number, &reason);
                return Err(reason);
            }
        }
        self.end(BROKEN);
        Err(BROKEN.into())
    }
}

/// Without its window a page process has nothing to do.
impl Drop for Process {
    fn drop(&mut self) { self.kill(); }
}

/// Hands each result and each question to the thread that waits for it. Returns
/// why there are no more.
fn listen(results: &mut impl Read, waiting: &Mutex<Waiting>, large: &Arc<Half>, #[cfg(test)] lines: &lines::Lines) -> &'static str {
    match greeted(results) { Ok(true) => {} Ok(false) => return "The page process belongs to another version of the browser. Start the browser again.", Err(_) => return ENDED }
    loop {
        let message = match receive(results) {
            Ok(Some(message)) => message,
            Err(error) if error.kind() == io::ErrorKind::InvalidData => return BROKEN,
            _ => return ENDED,
        };
        let mut input = Input::new(&message);
        let Ok((number, said)) = <(u64, Said)>::read(&mut input) else { return BROKEN };
        // An order has one result, and there is nothing without an order.
        let line = match said {
            Said::Result => held(waiting).open.remove(&number),
            Said::Question => held(waiting).open.get(&number).cloned(),
            #[cfg(test)]
            Said::Line => {
                let Ok(value) = u64::read(&mut input) else { return BROKEN };
                match lines.arrive(number, Input::on(On::result(large, value), &message[message.len() - input.left()..])) {
                    Ok(true) => {}
                    Ok(false) => large.unread(value),
                    Err(_) => return BROKEN,
                }
                continue;
            }
            #[cfg(test)]
            Said::Shut => {
                if input.end().and_then(|()| lines.shut(number)).is_err() { return BROKEN; }
                continue;
            }
        };
        let Some(line) = line else { return BROKEN };
        let read = line.is_some_and(|line| line.send(message).is_ok());
        if !read && said == Said::Result { large.unread(number); }
    }
}

/// Whether this program is at the other end.
fn greeted(results: &mut impl Read) -> io::Result<bool> {
    #[cfg(test)]
    tests::skip_the_harness(results)?;
    let mut greeting = [0; GREETING.len()];
    results.read_exact(&mut greeting)?;
    Ok(greeting == *GREETING.as_bytes())
}

/// The processes that run. The owner of a page side keeps its process between
/// orders. A side without an owner has one as long as an order runs.
struct Entry { owned: bool, kept: Option<Arc<Process>>, running: Weak<Process> }

static PROCESSES: Mutex<BTreeMap<Side, Entry>> = Mutex::new(BTreeMap::new());

/// The tab or the load that a page side belongs to.
pub(crate) struct Owner(Side);

impl Owner {
    pub(crate) fn new(side: Side) -> Self {
        held(&PROCESSES).entry(side).or_insert(Entry { owned: false, kept: None, running: Weak::new() }).owned = true;
        Self(side)
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        let entry = held(&PROCESSES).remove(&self.0);
        // Nobody waits for the lock while the process goes.
        drop(entry);
    }
}

/// The process of a page side. The first order starts it, and so does the next
/// one after it has ended.
fn process(side: Side) -> Result<Arc<Process>, String> {
    let mut processes = held(&PROCESSES);
    processes.retain(|other, entry| entry.owned || *other == side || entry.running.strong_count() > 0);
    if let Some(process) = processes.get(&side).and_then(|entry| entry.running.upgrade()).filter(|process| process.ended().is_none()) { return Ok(process); }
    let process = Process::start(side, &mut command()?)?;
    #[cfg(test)]
    lines::prepare(side, &process);
    let entry = processes.entry(side).or_insert(Entry { owned: false, kept: None, running: Weak::new() });
    entry.running = Arc::downgrade(&process);
    let old = if entry.owned { entry.kept.replace(process.clone()) } else { None };
    drop(processes);
    drop(old);
    Ok(process)
}

#[cfg(not(test))]
fn command() -> Result<Command, String> {
    let mut command = Command::new(std::env::current_exe().map_err(|error| format!("Cannot find the program of the page process: {error}"))?);
    command.arg(ARGUMENT);
    Ok(command)
}
#[cfg(test)]
use tests::command;

/// Runs an order in the process of this page side. This thread waits for it,
/// answers its questions, and looks whether it is still wanted.
pub(crate) fn run<O: Away>(side: Side, order: O, answer: &mut dyn FnMut(O::Question) -> O::Answer, check: Check<'_>) -> Result<O::Gives, String> {
    // Nothing starts for a page that is stopped already.
    check()?;
    // The page that asks can be in its page process already.
    #[cfg(test)]
    if lines::to_window().is_some() {
        let answer = std::cell::RefCell::new(answer);
        return order.work(&|question| Ok((answer.borrow_mut())(question)), check);
    }
    #[cfg(test)]
    super::page_decode::tests::sent::<O>();
    process(side)?.run(order, answer, check)
}

// The side of the page.

/// An order that runs here: the reason to stop, once there is one, and the way
/// for its answers. Each is a whole message, with the place where it starts.
struct Running { halt: Arc<OnceLock<String>>, answers: mpsc::Sender<(Vec<u8>, usize)> }

/// What the threads of all orders share.
#[derive(Clone)]
struct Shared { results: Arc<Mutex<Box<dyn Write + Send>>>, running: Arc<Mutex<BTreeMap<u64, Running>>>, large: Arc<Half>, #[cfg(test)] lines: Arc<lines::Lines> }

impl Shared {
    /// Without its window this process has no more use.
    fn send(&self, message: &Output) { if held(&self.results).write_all(message).is_err() { std::process::exit(1) } }
}

/// One order on its thread.
struct Task { shared: Shared, number: u64, halt: Arc<OnceLock<String>>, answers: mpsc::Receiver<(Vec<u8>, usize)> }

impl Task {
    fn check(&self) -> Result<(), String> { self.halt.get().map_or(Ok(()), |reason| Err(reason.clone())) }

    /// Asks the window, and waits for its answer or a stop.
    fn ask<Q: Wire, A: Wire>(&self, question: &Q) -> Result<A, String> {
        self.check()?;
        self.shared.send(&framed(|out| { (self.number, Said::Question).write(out); question.write(out); }));
        loop {
            match self.answers.recv_timeout(STOP_CHECK) {
                // The window writes nothing else.
                Ok((message, start)) => return Ok(whole(Input::new(&message[start..])).unwrap_or_else(|_| std::process::exit(1))),
                Err(mpsc::RecvTimeoutError::Timeout) => self.check()?,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(ENDED.into()),
            }
        }
    }

    fn end<T: Wire>(&self, keeps: bool, result: &Result<T, String>) {
        let bytes = if keeps { Output::on(On::result(&self.shared.large, self.number)) } else { Output::new() };
        let mut message = framed_in(bytes, |out| { (self.number, Said::Result).write(out); result.write(out); });
        if message.len() > MAX_MESSAGE {
            message = framed(|out| { (self.number, Said::Result).write(out); Result::<T, String>::Err(TOO_LARGE.into()).write(out); });
        }
        message.settle();
        held(&self.shared.running).remove(&self.number);
        self.shared.send(&message);
    }
}

type Work = Box<dyn FnOnce(&Task) + Send>;

/// Reads an order, on the thread that gets all messages: an order can name a
/// value that the message before it has brought.
fn begin(kind: Kind, number: u64, bytes: &[u8], large: &Arc<Half>) -> Result<Work, Broken> {
    fn of<O: Away + 'static>(input: Input<'_>) -> Result<Work, Broken> {
        let order = whole::<O>(input)?;
        Ok(Box::new(move |task| task.end(O::KEEPS, &order.work(&|question| task.ask(&question), &|| task.check()))))
    }
    #[cfg(test)]
    if let Some(wrong) = tests::instead(bytes) { return Ok(wrong); }
    let input = Input::on(On::order(large, number), bytes);
    match kind {
        Kind::DataAddress => of::<DataAddress<'static>>(input),
        Kind::Packed => of::<Packed>(input),
        Kind::Picture => of::<Picture<'static>>(input),
        Kind::Script => of::<Script<'static>>(input),
        Kind::SvgFile => of::<SvgFile<'static>>(input),
        Kind::SvgPicture => of::<SvgPicture<'static>>(input),
        Kind::Font => of::<Font<'static>>(input),
        Kind::Sheet => of::<Sheet<'static>>(input),
        Kind::Film => of::<Film>(input),
        Kind::Frame => of::<Frame>(input),
        Kind::Sound => of::<Sound>(input),
    }
}

/// The whole work of a page process. It ends with its window: the pipe of the
/// orders closes then, whatever still runs.
pub(crate) fn serve() -> ! {
    quiet();
    let done = pipes().and_then(|(mut orders, mut results)| {
        results.write_all(GREETING.as_bytes())?;
        work(&mut orders, results)
    });
    std::process::exit(if done.is_ok() { 0 } else { 1 })
}

/// The pipes as files: the standard streams would look for lines in them.
fn pipes() -> io::Result<(File, File)> {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsHandle;
        Ok((io::stdin().as_handle().try_clone_to_owned()?.into(), io::stdout().as_handle().try_clone_to_owned()?.into()))
    }
    #[cfg(not(windows))]
    {
        use std::os::fd::AsFd;
        Ok((io::stdin().as_fd().try_clone_to_owned()?.into(), io::stdout().as_fd().try_clone_to_owned()?.into()))
    }
}

/// The window reports the end of this process, so Windows shows no message.
fn quiet() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" { fn SetErrorMode(mode: u32) -> u32; }
        const FAILCRITICALERRORS: u32 = 1;
        const NOGPFAULTERRORBOX: u32 = 2;
        // SAFETY: the call takes a set of flags and changes this process only.
        unsafe { SetErrorMode(FAILCRITICALERRORS | NOGPFAULTERRORBOX); }
    }
}

/// Takes orders until the window closes the pipe. Each one has a thread.
fn work(orders: &mut impl Read, results: impl Write + Send + 'static) -> io::Result<()> {
    let shared = Shared { results: Arc::new(Mutex::new(Box::new(results))), running: Arc::default(), large: Half::page(), #[cfg(test)] lines: Arc::default() };
    #[cfg(test)]
    lines::listen_for_window(&shared);
    let meaningless = |_: Broken| io::Error::from(io::ErrorKind::InvalidData);
    while let Some(message) = receive(orders)? {
        let mut input = Input::new(&message);
        let ask = Ask::read(&mut input).map_err(meaningless)?;
        let start = message.len() - input.left();
        let (number, kind) = match ask {
            Ask::Order { number, kind } => (number, kind),
            // The order of a stop or an answer can have ended meanwhile.
            Ask::Stop { number, reason } => {
                input.end().map_err(meaningless)?;
                if let Some(order) = held(&shared.running).get(&number) { let _ = order.halt.set(reason); }
                continue;
            }
            Ask::Answer { number } => {
                if let Some(order) = held(&shared.running).get(&number) { let _ = order.answers.send((message, start)); }
                continue;
            }
            Ask::Gone(gone) => {
                input.end().map_err(meaningless)?;
                shared.large.let_go(&gone);
                continue;
            }
            #[cfg(test)]
            Ask::Line { line, number } => {
                shared.lines.arrive(line, Input::on(On::order(&shared.large, number), &message[start..])).map_err(meaningless)?;
                continue;
            }
            #[cfg(test)]
            Ask::Shut { line } => {
                input.end().and_then(|()| shared.lines.shut(line)).map_err(meaningless)?;
                continue;
            }
        };
        let work = begin(kind, number, &message[start..], &shared.large).map_err(meaningless)?;
        drop(message);
        let (halt, (sender, answers)) = (Arc::<OnceLock<String>>::default(), mpsc::channel());
        held(&shared.running).insert(number, Running { halt: halt.clone(), answers: sender });
        let task = Task { shared: shared.clone(), number, halt, answers };
        if let Err(error) = std::thread::Builder::new().name("page-decode".into()).spawn(move || work(&task)) {
            held(&shared.running).remove(&number);
            // The form of a failure is the same for every order.
            let failed = Result::<(), String>::Err(format!("Cannot start the decoder of the page: {error}"));
            shared.send(&framed(|out| { (number, Said::Result).write(out); failed.write(out); }));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "page_process_tests.rs"]
pub(crate) mod tests;
