//! The driver is tried on small parsers with one planted defect each. It has
//! to find the defect, name its kind and keep the input that showed it.

use super::*;
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, Ordering};

const SLOW: Duration = Duration::from_millis(60);
/// Set when the test that plants a stuck input has its report.
static UNSTICK: AtomicBool = AtomicBool::new(false);

/// A length byte, then that many bytes.
static COUNTED: &[&[u8]] = &[b"\x03abc", b"\x00", b"\x08chezcat!"];
/// A count of four bytes, then text.
static SIZED: &[&[u8]] = &[b"\x10\x00\x00\x00sixteen bytes...", b"\x02\x00\x00\x00ok"];
static SHORT: &[&[u8]] = &[b"sixteen bytes...", b"short"];

fn target(name: &'static str, seeds: &'static [&'static [u8]], parse: fn(&[u8])) -> Target {
    Target {
        name,
        seeds,
        tokens: &[b"chezcat", b"\x00\x00\x00\x00"],
        longest: 8192,
        time: Duration::from_secs(20),
        hang: Duration::from_secs(120),
        memory: 1 << 20,
        parse,
    }
}

/// Planted: the length byte is believed.
fn believes_a_length(input: &[u8]) {
    if let Some((&length, rest)) = input.split_first() {
        black_box(&rest[..length as usize]);
    }
}

/// Planted: two bytes are added in a byte.
fn adds_in_a_byte(input: &[u8]) {
    if input.len() >= 2 {
        black_box(input[0] + input[1]);
    }
}

/// Planted: a long input is slow.
fn slow_when_long(input: &[u8]) {
    if input.len() > 64 {
        std::thread::sleep(SLOW);
    }
}

/// Planted: a long input does not return until the test lets it.
fn stuck_when_long(input: &[u8]) {
    while input.len() > 64 && !UNSTICK.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Planted: the input says how much memory to take.
fn takes_what_is_asked(input: &[u8]) {
    if let Some(count) = input.get(..4) {
        let count = u32::from_le_bytes(count.try_into().unwrap()) as usize;
        black_box(vec![0u8; count.min(64 << 20)]);
    }
}

/// No defect: every read is checked.
fn careful(input: &[u8]) {
    if let Some((&length, rest)) = input.split_first() {
        black_box(rest.get(..length as usize));
    }
    if input.len() >= 2 {
        black_box(input[0].checked_add(input[1]));
    }
}

fn panics(parse: fn(&[u8]), input: &[u8]) -> bool {
    std::panic::catch_unwind(|| parse(input)).is_err()
}

/// What every recorded failure must hold: the input can be made again from
/// the seed, and its file holds the same bytes. The files are removed.
fn check_kept(target: &Target, report: &Report) {
    assert!(!report.failures.is_empty(), "{}", report.describe());
    for failure in &report.failures {
        assert_eq!(nth_input(target, report.seed, failure.number), failure.input, "{}", report.describe());
        let path = failure.kept.as_ref().expect("the input of a failure is kept");
        assert_eq!(std::fs::read(path).unwrap(), failure.input);
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn this_build_checks_arithmetic_overflow() {
    // The targets rely on it: an overflow in a parser has to be a panic here.
    assert!(std::panic::catch_unwind(|| black_box(255u8) + black_box(1u8)).is_err());
}

#[test]
fn a_read_past_the_end_is_found_and_its_input_kept() {
    let target = target("planted length", COUNTED, believes_a_length);
    let report = run(&target, 1, 2_000);
    check_kept(&target, &report);
    for failure in &report.failures {
        assert!(matches!(&failure.kind, Kind::Panic(words) if words.contains("out of range")), "{:?}", failure.kind);
        assert!(panics(believes_a_length, &failure.input));
    }
}

#[test]
fn an_arithmetic_overflow_is_found_and_its_input_kept() {
    let target = target("planted overflow", COUNTED, adds_in_a_byte);
    let report = run(&target, 2, 2_000);
    check_kept(&target, &report);
    for failure in &report.failures {
        assert!(matches!(&failure.kind, Kind::Panic(words) if words.contains("overflow")), "{:?}", failure.kind);
        assert!(panics(adds_in_a_byte, &failure.input));
    }
}

#[test]
fn a_slow_input_is_found_and_its_input_kept() {
    let target = Target { time: SLOW / 3, ..target("planted slowness", SHORT, slow_when_long) };
    let report = run(&target, 3, 2_000);
    check_kept(&target, &report);
    // A busy machine may make another input slow as well. The planted one is among them.
    assert!(report.failures.iter().all(|failure| matches!(failure.kind, Kind::Time(_))), "{}", report.describe());
    assert!(report
        .failures
        .iter()
        .any(|failure| matches!(failure.kind, Kind::Time(took) if took >= SLOW) && failure.input.len() > 64));
    assert!(report.slowest >= SLOW);
}

#[test]
fn an_input_that_does_not_return_ends_the_run_and_is_kept() {
    let target = Target { hang: Duration::from_secs(5), ..target("planted hang", SHORT, stuck_when_long) };
    let report = run(&target, 4, 2_000);
    // The run came back while the input was still stuck. Its thread may end now.
    UNSTICK.store(true, Ordering::Relaxed);
    check_kept(&target, &report);
    let last = report.failures.last().unwrap();
    assert_eq!(last.kind, Kind::Hang);
    assert!(last.input.len() > 64);
    assert_eq!(report.failures.len(), 1);
}

#[test]
fn a_large_allocation_is_found_and_its_input_kept() {
    let target = target("planted allocation", SIZED, takes_what_is_asked);
    let report = run(&target, 5, 2_000);
    check_kept(&target, &report);
    for failure in &report.failures {
        assert!(matches!(failure.kind, Kind::Memory(bytes) if bytes > target.memory), "{:?}", failure.kind);
        let asked = u32::from_le_bytes(failure.input[..4].try_into().unwrap()) as usize;
        assert!(asked > target.memory);
    }
    assert!(report.most_memory > target.memory);
}

#[test]
fn a_careful_parser_passes_every_input() {
    let target = target("careful", COUNTED, careful);
    let report = run(&target, 6, 5_000);
    assert!(report.failures.is_empty(), "{}", report.describe());
    assert_eq!(report.inputs, 5_000);
}

#[test]
fn a_seed_fixes_every_input() {
    let target = target("repeatable", COUNTED, careful);
    let inputs = |seed| {
        let mut random = Random::new(seed);
        (0..500).map(|_| next_input(&mut random, &target)).collect::<Vec<_>>()
    };
    assert_eq!(inputs(7), inputs(7));
    assert_ne!(inputs(7), inputs(8));
    assert_eq!(nth_input(&target, 7, 499), inputs(7)[499]);
}

#[test]
fn inputs_vary_in_length_and_content_and_stay_within_the_longest() {
    let target = Target { longest: 300, ..target("varied", SHORT, careful) };
    let mut random = Random::new(9);
    let inputs: Vec<Vec<u8>> = (0..4_000).map(|_| next_input(&mut random, &target)).collect();
    assert!(inputs.iter().all(|input| input.len() <= 300));
    assert!(inputs.iter().any(|input| input.len() == 300));
    assert!(inputs.iter().any(Vec::is_empty));
    let has = |part: &[u8]| inputs.iter().any(|input| input.windows(part.len()).any(|window| window == part));
    // A token, pieces of both well-formed inputs in one, and a long run of one byte.
    assert!(has(b"chezcat"));
    assert!(inputs.iter().any(|input| {
        input.windows(5).any(|window| window == b"short") && input.windows(7).any(|window| window == b"sixteen")
    }));
    assert!(has(&[0xff; 64]));
    // Bytes with no form at all: none of the well-formed text is left.
    assert!(inputs.iter().any(|input| input.len() > 32 && !input.windows(3).any(|window| window == b"sho" || window == b"six")));
    let distinct: std::collections::BTreeSet<&Vec<u8>> = inputs.iter().collect();
    assert!(distinct.len() > 3_000, "{} distinct inputs", distinct.len());
}

#[test]
fn memory_of_the_measured_thread_is_counted() {
    let ((), most) = memory::measure(|| {
        black_box(vec![1u8; 1 << 20]);
    });
    assert!((1 << 20..2 << 20).contains(&most), "{most}");
    // What another thread takes meanwhile is not counted.
    let ((), most) = memory::measure(|| {
        std::thread::spawn(|| {
            black_box(vec![1u8; 8 << 20]);
        })
        .join()
        .unwrap();
    });
    assert!(most < 1 << 20, "{most}");
    // Memory that is given back and taken again counts once.
    let ((), most) = memory::measure(|| {
        for _ in 0..16 {
            black_box(vec![1u8; 1 << 20]);
        }
    });
    assert!((1 << 20..2 << 20).contains(&most), "{most}");
}

#[test]
fn a_report_names_the_input_and_its_file() {
    let target = target("planted report", COUNTED, believes_a_length);
    let report = run(&target, 10, 2_000);
    let words = report.describe();
    let first = &report.failures[0];
    assert!(words.starts_with("planted report: "), "{words}");
    assert!(words.contains(&format!("input {} (", first.number)), "{words}");
    assert!(words.contains("planted-report-10-"), "{words}");
    check_kept(&target, &report);
}

#[test]
fn a_report_names_its_slowest_input() {
    let target = target("slowest", SHORT, slow_when_long);
    // A busy machine can hold up a short input once; it does not do so in every run.
    let named = (1..=3).any(|seed| {
        let report = run(&target, seed, 400);
        let slowest = nth_input(&target, seed, report.slowest_input);
        report.describe().contains(&format!("(input {})", report.slowest_input))
            && report.slowest >= SLOW
            && slowest.len() > 64
    });
    assert!(named);
}
