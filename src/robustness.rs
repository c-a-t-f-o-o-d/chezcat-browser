//! Feeds generated and changed input to parsers of untrusted bytes and
//! records what breaks.
//!
//! Standard library only, and part of test builds only. One seed number fixes
//! every input of a run, so a failure can be repeated. A failure is
//!
//! - a panic, which in a test build includes arithmetic overflow and an index
//!   out of range,
//! - an input that takes longer than the time bound of its target, twice,
//! - an input that makes its thread hold more memory than the bound, or
//! - an input that does not return within the longer limit for a hang.
//!
//! The input of every failure is kept as a file. When a folder is named in
//! `CHEZCAT_ROBUSTNESS_KEEP`, each input is also written there before it runs,
//! so that an input which ends the whole process is not lost.

use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

#[path = "robustness_memory.rs"]
mod memory;

#[path = "robustness_certificates.rs"]
mod certificates;
#[path = "robustness_compression.rs"]
mod compression;
#[path = "robustness_css.rs"]
mod css;
#[path = "robustness_fonts.rs"]
mod fonts;
#[path = "robustness_html.rs"]
mod html;
#[path = "robustness_http.rs"]
mod http;
#[path = "robustness_images.rs"]
mod images;
#[path = "robustness_scripts.rs"]
mod scripts;
#[path = "robustness_tests.rs"]
mod tests;
#[path = "robustness_tls.rs"]
mod tls;
#[path = "robustness_urls.rs"]
mod urls;

/// Failures recorded before a run stops. More of them add no knowledge.
const MOST_FAILURES: usize = 8;
/// Numbers at the edges of the usual integer widths.
const EDGES: [u64; 16] = [
    0,
    1,
    2,
    0x7f,
    0x80,
    0xff,
    0x100,
    0x7fff,
    0x8000,
    0xffff,
    0x1_0000,
    0x7fff_ffff,
    0x8000_0000,
    0xffff_ffff,
    0x7fff_ffff_ffff_ffff,
    0xffff_ffff_ffff_ffff,
];

/// A repeatable stream of numbers (SplitMix64).
pub(crate) struct Random(u64);

impl Random {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub(crate) fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    /// A number below `limit`, or 0 when `limit` is 0.
    pub(crate) fn below(&mut self, limit: usize) -> usize {
        if limit == 0 {
            0
        } else {
            (self.next() % limit as u64) as usize
        }
    }
}

/// One parser of untrusted bytes with the input it starts from and its bounds.
#[derive(Clone, Copy)]
pub(crate) struct Target {
    pub(crate) name: &'static str,
    /// Well-formed inputs that the changes start from.
    pub(crate) seeds: &'static [&'static [u8]],
    /// Byte strings with a meaning in the format, inserted whole.
    pub(crate) tokens: &'static [&'static [u8]],
    /// No input is longer than this.
    pub(crate) longest: usize,
    /// An input that takes longer than this, twice, is a failure.
    pub(crate) time: Duration,
    /// An input that does not return within this is a hang, and ends the run.
    pub(crate) hang: Duration,
    /// An input that makes its thread hold more bytes than this is a failure.
    pub(crate) memory: usize,
    pub(crate) parse: fn(&[u8]),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Panic(String),
    Time(Duration),
    Memory(usize),
    Hang,
}

#[derive(Clone, Debug)]
pub(crate) struct Failure {
    pub(crate) kind: Kind,
    /// Which input of the run it was, counted from 0.
    pub(crate) number: u64,
    pub(crate) input: Vec<u8>,
    /// The file that holds the input, unless it could not be written.
    pub(crate) kept: Option<PathBuf>,
}

#[derive(Debug)]
pub(crate) struct Report {
    pub(crate) target: &'static str,
    pub(crate) seed: u64,
    /// Inputs that ran to their end.
    pub(crate) inputs: u64,
    pub(crate) failures: Vec<Failure>,
    pub(crate) slowest: Duration,
    /// Which input took that long, so that it can be made again from the seed.
    pub(crate) slowest_input: u64,
    pub(crate) most_memory: usize,
}

impl Report {
    /// The failures in words, for the message of a failed test.
    pub(crate) fn describe(&self) -> String {
        let mut text = format!(
            "{}: {} inputs with seed {}, {} failed; slowest {:?} (input {}), most memory {} bytes",
            self.target,
            self.inputs,
            self.seed,
            self.failures.len(),
            self.slowest,
            self.slowest_input,
            self.most_memory
        );
        for failure in &self.failures {
            let start: String = failure.input.iter().take(24).map(|byte| format!("{byte:02x}")).collect();
            let kept = match &failure.kept {
                Some(path) => path.display().to_string(),
                None => "not kept".to_string(),
            };
            text.push_str(&format!(
                "\n  input {} ({} bytes, starts {start}): {:?}; file: {kept}",
                failure.number,
                failure.input.len(),
                failure.kind
            ));
        }
        text
    }
}

/// How many inputs a test runs: `CHEZCAT_ROBUSTNESS_INPUTS`, or `usual`.
pub(crate) fn inputs(usual: u64) -> u64 {
    number_from("CHEZCAT_ROBUSTNESS_INPUTS").unwrap_or(usual)
}

/// The seed of a test: `CHEZCAT_ROBUSTNESS_SEED`, or `usual`.
pub(crate) fn seed(usual: u64) -> u64 {
    number_from("CHEZCAT_ROBUSTNESS_SEED").unwrap_or(usual)
}

fn number_from(variable: &str) -> Option<u64> {
    std::env::var(variable).ok()?.trim().parse().ok()
}

/// Where inputs are written before they run, when the caller asked for that.
fn folder_for_every_input() -> Option<PathBuf> {
    std::env::var_os("CHEZCAT_ROBUSTNESS_KEEP").map(PathBuf::from)
}

/// Where the inputs of failures are kept.
fn folder_for_failures() -> PathBuf {
    folder_for_every_input().unwrap_or_else(|| std::env::temp_dir().join("chezcat-robustness"))
}

fn file_name(target: &str, seed: u64, number: &str) -> String {
    let name: String = target
        .chars()
        .map(|letter| if letter.is_ascii_alphanumeric() { letter } else { '-' })
        .collect();
    format!("{name}-{seed}-{number}.bin")
}

fn keep(folder: &Path, name: &str, input: &[u8]) -> Option<PathBuf> {
    std::fs::create_dir_all(folder).ok()?;
    let path = folder.join(name);
    std::fs::write(&path, input).ok()?;
    Some(path)
}

/// A start and a length inside `length` bytes. Most ranges are short.
fn range(random: &mut Random, length: usize) -> (usize, usize) {
    if length == 0 {
        return (0, 0);
    }
    let start = random.below(length);
    let most = if random.below(8) == 0 { length - start } else { (length - start).min(16) };
    (start, 1 + random.below(most))
}

fn write_number(random: &mut Random, input: &mut [u8], value: u64) {
    let width = [1, 2, 4, 8][random.below(4)].min(input.len());
    if width == 0 {
        return;
    }
    let start = random.below(input.len() - width + 1);
    let mut bytes = value.to_le_bytes()[..width].to_vec();
    if random.below(2) == 0 {
        bytes.reverse();
    }
    input[start..start + width].copy_from_slice(&bytes);
}

fn one_change(random: &mut Random, input: &mut Vec<u8>, target: &Target) {
    let length = input.len();
    match random.below(11) {
        0 if length > 0 => {
            let at = random.below(length);
            input[at] ^= 1 << random.below(8);
        }
        1 if length > 0 => {
            let at = random.below(length);
            input[at] = random.next() as u8;
        }
        2 => {
            let value = EDGES[random.below(EDGES.len())];
            write_number(random, input, value);
        }
        3 if length > 0 => {
            // A count or an offset that is a little off.
            let at = random.below(length);
            let step = 1 + random.below(16) as u8;
            input[at] = if random.below(2) == 0 { input[at].wrapping_add(step) } else { input[at].wrapping_sub(step) };
        }
        4 if length > 0 => {
            let (start, count) = range(random, length);
            input.drain(start..start + count);
        }
        5 if length > 0 => {
            let (start, count) = range(random, length);
            let piece = input[start..start + count].to_vec();
            let copies = if random.below(4) == 0 { 1 + random.below(64) } else { 1 };
            let at = random.below(length + 1);
            let repeated = piece.repeat(copies);
            input.splice(at..at, repeated);
        }
        6 => {
            let count = 1 + random.below(16);
            let at = random.below(length + 1);
            let bytes: Vec<u8> = (0..count).map(|_| random.next() as u8).collect();
            input.splice(at..at, bytes);
        }
        7 if length > 0 => input.truncate(random.below(length)),
        8 if !target.seeds.is_empty() => {
            // A piece of another well-formed input, in place of or between bytes.
            let other = target.seeds[random.below(target.seeds.len())];
            let (start, count) = range(random, other.len());
            let at = random.below(length + 1);
            let end = if random.below(2) == 0 { at } else { (at + count).min(length) };
            input.splice(at..end, other[start..start + count].iter().copied());
        }
        9 if !target.tokens.is_empty() => {
            let token = target.tokens[random.below(target.tokens.len())];
            let at = random.below(length + 1);
            let end = if random.below(2) == 0 { at } else { (at + token.len()).min(length) };
            input.splice(at..end, token.iter().copied());
        }
        _ => {
            // A long run of one byte, as a careless length field would ask for.
            let count = 1 + random.below(4096);
            let at = random.below(length + 1);
            let byte = [0, 0xff, random.next() as u8][random.below(3)];
            input.splice(at..at, std::iter::repeat(byte).take(count));
        }
    }
}

/// The next input of a run: mostly a well-formed input with a few changes,
/// sometimes with many, sometimes bytes with no form at all.
pub(crate) fn next_input(random: &mut Random, target: &Target) -> Vec<u8> {
    let mut input = if target.seeds.is_empty() {
        Vec::new()
    } else {
        target.seeds[random.below(target.seeds.len())].to_vec()
    };
    match random.below(32) {
        0 => {
            // No form at all.
            let count = random.below(target.longest.min(512) + 1);
            input = (0..count).map(|_| random.next() as u8).collect();
        }
        1 => {
            // The opening of a well-formed input, then no form.
            input.truncate(random.below(33));
            let count = random.below(target.longest.min(512) + 1);
            input.extend((0..count).map(|_| random.next() as u8));
        }
        _ => {
            let changes = if random.below(8) == 0 { 1 + random.below(16) } else { 1 + random.below(3) };
            for _ in 0..changes {
                one_change(random, &mut input, target);
            }
        }
    }
    input.truncate(target.longest);
    input
}

/// What one input did, apart from not returning.
fn attempt(target: &Target, input: &[u8]) -> (Option<Kind>, Duration, usize) {
    let run = || {
        let began = Instant::now();
        let (result, most) = memory::measure(|| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (target.parse)(input)))
        });
        (result, began.elapsed(), most)
    };
    let (result, mut took, most) = run();
    if let Err(panic) = result {
        let words = panic
            .downcast_ref::<&str>()
            .map(|text| text.to_string())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "a panic without words".to_string());
        return (Some(Kind::Panic(words)), took, most);
    }
    if most > target.memory {
        return (Some(Kind::Memory(most)), took, most);
    }
    if took > target.time {
        // A busy machine can make one run slow. Only a second slow run counts.
        let (again, second, _) = run();
        if again.is_ok() {
            took = took.min(second);
        }
        if took > target.time {
            return (Some(Kind::Time(took)), took, most);
        }
    }
    (None, took, most)
}

struct Done {
    number: u64,
    kind: Option<Kind>,
    took: Duration,
    most: usize,
}

/// Runs `count` inputs of `target`. The same `seed` gives the same inputs.
pub(crate) fn run(target: &Target, seed: u64, count: u64) -> Report {
    let every = folder_for_every_input();
    let failures_folder = folder_for_failures();
    let current: Arc<Mutex<(u64, Vec<u8>)>> = Arc::new(Mutex::new((0, Vec::new())));
    let (send, receive) = mpsc::channel::<Done>();
    let worker_target = *target;
    let worker_current = Arc::clone(&current);
    let worker_every = every.clone();
    let worker = std::thread::Builder::new()
        .name(format!("robustness {}", target.name))
        // The thread that reads a page in the browser has this much stack.
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            let mut random = Random::new(seed);
            for number in 0..count {
                let input = next_input(&mut random, &worker_target);
                if let Some(folder) = &worker_every {
                    let _ = keep(folder, &file_name(worker_target.name, seed, "current"), &input);
                }
                *worker_current.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = (number, input.clone());
                let (kind, took, most) = attempt(&worker_target, &input);
                if send.send(Done { number, kind, took, most }).is_err() {
                    return;
                }
            }
        })
        .expect("the robustness worker thread starts");

    let mut report = Report {
        target: target.name,
        seed,
        inputs: 0,
        failures: Vec::new(),
        slowest: Duration::ZERO,
        slowest_input: 0,
        most_memory: 0,
    };
    let record = |report: &mut Report, kind: Kind, number: u64, input: Vec<u8>| {
        let kept = keep(&failures_folder, &file_name(target.name, seed, &number.to_string()), &input);
        report.failures.push(Failure { kind, number, input, kept });
    };
    let slot = || current.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
    loop {
        match receive.recv_timeout(target.hang) {
            Ok(done) => {
                report.inputs += 1;
                if done.took > report.slowest {
                    report.slowest = done.took;
                    report.slowest_input = done.number;
                }
                report.most_memory = report.most_memory.max(done.most);
                if let Some(kind) = done.kind {
                    // The worker waits for nothing, so the slot may already hold a later input.
                    let (number, input) = slot();
                    let input = if number == done.number { input } else { nth_input(target, seed, done.number) };
                    record(&mut report, kind, done.number, input);
                    if report.failures.len() >= MOST_FAILURES {
                        // The worker ends by itself when it finds nobody listening.
                        return report;
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // The thread cannot be stopped. It is left behind, and the run ends here.
                let (number, input) = slot();
                record(&mut report, Kind::Hang, number, input);
                return report;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    // A worker that ended early leaves `inputs` short of `count` for the caller to see.
    let _ = worker.join();
    report
}

/// The input with this number in a run, made again from the seed.
pub(crate) fn nth_input(target: &Target, seed: u64, number: u64) -> Vec<u8> {
    let mut random = Random::new(seed);
    let mut input = Vec::new();
    for _ in 0..=number {
        input = next_input(&mut random, target);
    }
    input
}
