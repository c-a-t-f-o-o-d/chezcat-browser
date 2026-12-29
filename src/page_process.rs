//! The process of the page side of a tab. It is this program again, started
//! with one argument, and it has two pipes to the window: one for orders and
//! one for results. It does what page data can break. When it ends, only the
//! orders that it had fail, and the next order gets a new process.
//!
//! The window trusts nothing that comes back. A message that no page process
//! writes, or a result that its order cannot have, ends the process.
use super::numbered::Side;
use super::page_decode::{Check, DataAddress, Order, Packed, Picture, Script};
use crate::{http::ContentCoding, image::DecodedImage};
use crate::wire::{Broken, Input, Output, Wire};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::Duration;

/// The only argument of a page process.
pub(crate) const ARGUMENT: &str = "--page-process";
/// What a page process says first. The bytes of messages have no version, so
/// both sides have to be the same program.
const GREETING: &str = concat!("chezcat page process ", env!("CARGO_PKG_VERSION"), "\n");
/// More than any result or order has: pictures end at 64 MiB of pixels.
const MAX_MESSAGE: usize = 256 * 1024 * 1024;
/// How often the side that waits looks for a stop.
const STOP_CHECK: Duration = Duration::from_millis(10);

const ENDED: &str = "The page process has ended.";
const BROKEN: &str = "The page process sent a message that has no meaning. It was ended.";

/// An order that a page process can run.
pub(crate) trait Away: Order + Wire where Self::Result: Wire {
    const KIND: Kind;
    /// What the window keeps of the order to check its result.
    type Expected;
    fn expected(&self) -> Self::Expected;
    /// Whether the order can have this result.
    fn fits(expected: &Self::Expected, result: &Self::Result) -> bool;
}

/// Which order the bytes of a message are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind { DataAddress, Packed, Picture, Script }
crate::wire::wire!(enum Kind { DataAddress, Packed, Picture, Script });

impl Away for DataAddress<'_> {
    const KIND: Kind = Kind::DataAddress;
    type Expected = usize;
    fn expected(&self) -> usize { let (Self::Picture(address) | Self::Font(address)) = self; address.len() }
    fn fits(address: &usize, bytes: &Vec<u8>) -> bool { bytes.len() <= *address }
}

impl Away for Packed {
    const KIND: Kind = Kind::Packed;
    type Expected = usize;
    fn expected(&self) -> usize {
        if self.codings.iter().all(|coding| *coding == ContentCoding::Identity) { self.body.len() } else { self.decoded }
    }
    fn fits(limit: &usize, body: &Vec<u8>) -> bool { body.len() <= *limit }
}

impl Away for Picture<'_> {
    const KIND: Kind = Kind::Picture;
    type Expected = ();
    fn expected(&self) {}
    fn fits((): &(), picture: &DecodedImage) -> bool { picture.retained_bytes().is_ok() }
}

impl Away for Script<'_> {
    const KIND: Kind = Kind::Script;
    type Expected = usize;
    fn expected(&self) -> usize { self.limit }
    fn fits(limit: &usize, text: &String) -> bool { text.len() <= *limit }
}

/// What the window sends beside the bytes of an order.
enum Ask { Order { number: u64, kind: Kind }, Stop { number: u64, reason: String } }
crate::wire::wire!(enum Ask { Order { number, kind }, Stop { number, reason } });

fn held<T>(slot: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every change is complete before its lock ends.
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A message with its length before it.
fn framed(write: impl FnOnce(&mut Output)) -> Output {
    let mut bytes = Output::new();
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

struct Process { child: Mutex<Child>, orders: Mutex<Box<dyn Write + Send>>, waiting: Arc<Mutex<Waiting>> }

impl Process {
    fn start(command: &mut Command) -> Result<Arc<Self>, String> {
        let failed = |error: io::Error| format!("Cannot start the page process: {error}");
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(failed)?;
        let (orders, results) = (child.stdin.take(), child.stdout.take());
        let waiting = Arc::<Mutex<Waiting>>::default();
        let process = Arc::new(Self { child: Mutex::new(child), orders: Mutex::new(Box::new(orders.ok_or(ENDED)?)), waiting: waiting.clone() });
        let mut results = results.ok_or(ENDED)?;
        let owner = Arc::downgrade(&process);
        std::thread::Builder::new().name("page-results".into()).spawn(move || {
            let reason = listen(&mut results, &waiting);
            let mut waiting = held(&waiting);
            // Whoever ended it has said why.
            waiting.ended.get_or_insert(reason);
            waiting.open.clear();
            drop(waiting);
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

    fn send(&self, message: &Output) -> Result<(), String> {
        let mut pipe = held(&self.orders);
        if pipe.write_all(message).and_then(|()| pipe.flush()).is_ok() { return Ok(()); }
        drop(pipe);
        self.end(ENDED);
        Err(self.ended().unwrap_or(ENDED).into())
    }

    fn run<O: Away>(&self, order: O, check: Check<'_>) -> Result<O::Result, String> where O::Result: Wire {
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
        let message = framed(|out| { Ask::Order { number, kind: O::KIND }.write(out); order.write(out); });
        drop(order);
        if message.len() > MAX_MESSAGE {
            held(&self.waiting).open.remove(&number);
            return Err("The file is too large for the page process.".into());
        }
        self.send(&message)?;
        drop(message);
        let bytes = loop {
            match result.recv_timeout(STOP_CHECK) {
                Ok(bytes) => break bytes,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(self.ended().unwrap_or(ENDED).into()),
            }
            if let Err(reason) = check() {
                // Nobody waits for the work to end.
                if let Some(line) = held(&self.waiting).open.get_mut(&number) { *line = None; }
                let _ = self.send(&framed(|out| Ask::Stop { number, reason: reason.clone() }.write(out)));
                return Err(reason);
            }
        };
        match whole::<Result<O::Result, String>>(Input::new(&bytes[size_of::<u64>()..])) {
            Ok(Ok(value)) if !O::fits(&expected, &value) => {}
            Ok(result) => return result,
            Err(_) => {}
        }
        self.end(BROKEN);
        Err(BROKEN.into())
    }
}

/// Without its window a page process has nothing to do.
impl Drop for Process {
    fn drop(&mut self) { self.kill(); }
}

/// Hands each result to the thread that waits for it. Returns why there are
/// no more.
fn listen(results: &mut impl Read, waiting: &Mutex<Waiting>) -> &'static str {
    match greeted(results) { Ok(true) => {} Ok(false) => return "The page process belongs to another version of the browser. Start the browser again.", Err(_) => return ENDED }
    loop {
        let message = match receive(results) {
            Ok(Some(message)) => message,
            Err(error) if error.kind() == io::ErrorKind::InvalidData => return BROKEN,
            _ => return ENDED,
        };
        let Ok(number) = u64::read(&mut Input::new(&message)) else { return BROKEN };
        // An order has one result, and there is none without an order.
        let Some(line) = held(waiting).open.remove(&number) else { return BROKEN };
        if let Some(line) = line { let _ = line.send(message); }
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
    let process = Process::start(&mut command()?)?;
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
/// and looks whether it is still wanted.
pub(crate) fn run<O: Away>(side: Side, order: O, check: Check<'_>) -> Result<O::Result, String> where O::Result: Wire {
    // Nothing starts for a page that is stopped already.
    check()?;
    #[cfg(test)]
    super::page_decode::tests::sent::<O>();
    process(side)?.run(order, check)
}

// The side of the page.

/// The reasons to stop the orders that run here.
type Halts = Mutex<BTreeMap<u64, Arc<OnceLock<String>>>>;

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
    let (results, halts) = (Arc::new(Mutex::new(results)), Arc::new(Halts::default()));
    let meaningless = |_: Broken| io::Error::from(io::ErrorKind::InvalidData);
    while let Some(message) = receive(orders)? {
        let mut input = Input::new(&message);
        let (number, kind) = match Ask::read(&mut input).map_err(meaningless)? {
            Ask::Order { number, kind } => (number, kind),
            Ask::Stop { number, reason } => {
                input.end().map_err(meaningless)?;
                // The order can have ended meanwhile.
                if let Some(halt) = held(&halts).get(&number) { let _ = halt.set(reason); }
                continue;
            }
        };
        let start = message.len() - input.left();
        let halt = Arc::<OnceLock<String>>::default();
        held(&halts).insert(number, halt.clone());
        let (line, open) = (results.clone(), halts.clone());
        let started = std::thread::Builder::new().name("page-decode".into()).spawn(move || {
            let result = result(kind, number, &message[start..], &|| halt.get().map_or(Ok(()), |reason| Err(reason.clone())));
            held(&open).remove(&number);
            // No result and no window: this process has no more use.
            let Some(result) = result else { std::process::exit(1) };
            if held(&line).write_all(&result).is_err() { std::process::exit(1) }
        });
        if let Err(error) = started {
            held(&halts).remove(&number);
            // The form of a failure is the same for every order.
            let failed = Result::<(), String>::Err(format!("Cannot start the decoder of the page: {error}"));
            held(&results).write_all(&framed(|out| { number.write(out); failed.write(out); }))?;
        }
    }
    Ok(())
}

/// The message with the result of an order, or None if it is no order.
fn result(kind: Kind, number: u64, bytes: &[u8], check: Check<'_>) -> Option<Output> {
    fn of<O: Away>(number: u64, bytes: &[u8], check: Check<'_>) -> Option<Output> where O::Result: Wire {
        let result = whole::<O>(Input::new(bytes)).ok()?.run(check);
        Some(framed(|out| { number.write(out); result.write(out); }))
    }
    #[cfg(test)]
    if let Some(wrong) = tests::instead(number, bytes, check) { return Some(wrong); }
    match kind {
        Kind::DataAddress => of::<DataAddress<'_>>(number, bytes, check),
        Kind::Packed => of::<Packed>(number, bytes, check),
        Kind::Picture => of::<Picture<'_>>(number, bytes, check),
        Kind::Script => of::<Script<'_>>(number, bytes, check),
    }
}

#[cfg(test)]
#[path = "page_process_tests.rs"]
pub(crate) mod tests;
