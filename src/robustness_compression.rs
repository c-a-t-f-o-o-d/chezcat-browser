//! The decompressor as a robustness target: the zlib and gzip streams of
//! response bodies, pictures and packed fonts, each with a limit on its output.

use super::*;
use crate::compression::{crc32, gzip, zlib};
use std::sync::OnceLock;

/// No stream of the target may give more than this. The stylesheet among
/// the seeds gives more, so the unchanged seed already meets the limit.
const MOST_OUTPUT: usize = 1 << 20;
/// Enough for every seed.
const MOST_SEED_OUTPUT: usize = 8 << 20;

/// The compressed picture data of a PNG file, which is one zlib stream.
fn stream_of_png(file: &[u8]) -> Vec<u8> {
    let mut stream = Vec::new();
    let mut at = 8;
    while at + 8 <= file.len() {
        let length = u32::from_be_bytes([file[at], file[at + 1], file[at + 2], file[at + 3]]) as usize;
        if &file[at + 4..at + 8] == b"IDAT" {
            stream.extend_from_slice(&file[at + 8..at + 8 + length]);
        }
        at += 12 + length;
    }
    stream
}

/// The same data as a gzip member, with or without a file name in its header.
fn gzip_of_zlib(stream: &[u8], name: Option<&[u8]>) -> Vec<u8> {
    let plain = zlib(stream, MOST_OUTPUT, &|| Ok(())).expect("every seed stream is well formed");
    let mut member = vec![0x1f, 0x8b, 8, if name.is_some() { 8 } else { 0 }, 0, 0, 0, 0, 0, 3];
    if let Some(name) = name {
        member.extend_from_slice(name);
        member.push(0);
    }
    member.extend_from_slice(&stream[2..stream.len() - 4]);
    member.extend_from_slice(&crc32(&plain).to_le_bytes());
    member.extend_from_slice(&(plain.len() as u32).to_le_bytes());
    member
}

/// Streams that the project's own files hold: three pictures with different
/// kinds of data, a compressed stylesheet, and gzip members made from the pictures.
fn seeds() -> &'static [&'static [u8]] {
    static SEEDS: OnceLock<Vec<&'static [u8]>> = OnceLock::new();
    SEEDS.get_or_init(|| {
        let pictures: [&[u8]; 3] = [
            include_bytes!("../pages/images/format-adam7-palette.png"),
            include_bytes!("../pages/images/area-pattern.png"),
            include_bytes!("../pages/images/format-rgba16.png"),
        ];
        let streams: Vec<Vec<u8>> = pictures.iter().map(|picture| stream_of_png(picture)).collect();
        let mut seeds: Vec<Vec<u8>> = vec![
            include_bytes!("../tools/fixtures/large-tail.css.gz").to_vec(),
            // One block that is stored, not compressed: "seed".
            b"\x78\x01\x01\x04\x00\xfb\xffseed\x04\x2d\x01\xa2".to_vec(),
            gzip_of_zlib(&streams[0], None),
            gzip_of_zlib(&streams[1], Some(b"pattern")),
        ];
        seeds.extend(streams);
        // The driver keeps its seeds for the whole run.
        seeds.into_iter().map(|seed| &*Box::leak(seed.into_boxed_slice())).collect()
    })
}

static TOKENS: &[&[u8]] = &[
    // Stream headers: zlib at three levels, zlib with a preset dictionary, gzip.
    b"\x78\x01",
    b"\x78\x9c",
    b"\x78\xda",
    b"\x78\xbb",
    b"\x1f\x8b\x08",
    // gzip header flags: text, header check, extra field, name, comment, all.
    b"\x1f\x8b\x08\x02",
    b"\x1f\x8b\x08\x04",
    b"\x1f\x8b\x08\x10",
    b"\x1f\x8b\x08\x1f",
    // A stored block of no bytes, and one that claims the longest length.
    b"\x00\x00\x00\xff\xff",
    b"\x01\x00\x00\xff\xff",
    b"\x00\xff\xff\x00\x00",
    // The start of a last block with fixed codes, and of one with its own codes.
    b"\x03\x00",
    b"\x05",
    b"\xed\xfd",
    // The block kind that does not exist.
    b"\x07",
    b"\x00\x00\x00\x00",
    b"\xff\xff\xff\xff",
];

fn inflate(input: &[u8]) {
    let _ = zlib(input, MOST_OUTPUT, &|| Ok(()));
    let _ = gzip(input, MOST_OUTPUT, &|| Ok(()));
    // A caller that expects little, as a picture with few pixels does.
    let _ = zlib(input, 64, &|| Ok(()));
    // A caller that gives up: the stream must end with its refusal.
    let _ = gzip(input, MOST_OUTPUT, &|| Err("Stopped.".to_string()));
}

fn target(name: &'static str, parse: fn(&[u8])) -> Target {
    Target {
        name,
        seeds: seeds(),
        tokens: TOKENS,
        longest: 32 * 1024,
        // A test build on a busy machine. The seeds take a few milliseconds.
        time: Duration::from_secs(10),
        hang: Duration::from_secs(300),
        // The output limit, with room for the tables of a block and for growth of the output.
        memory: 16 << 20,
        parse,
    }
}

/// What a stream gives, by either reading, as one number (FNV-1a).
fn fingerprint(input: &[u8]) -> Option<u64> {
    let plain = zlib(input, MOST_SEED_OUTPUT, &|| Ok(())).or_else(|_| gzip(input, MOST_SEED_OUTPUT, &|| Ok(()))).ok()?;
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in &plain {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    Some(hash ^ plain.len() as u64)
}

fn seed_outputs() -> &'static Vec<u64> {
    static OUTPUTS: OnceLock<Vec<u64>> = OnceLock::new();
    OUTPUTS.get_or_init(|| seeds().iter().map(|seed| fingerprint(seed).expect("every seed is a well-formed stream")).collect())
}

/// How often the zlib reading asks whether to go on. It asks once before it
/// starts, and again only when its blocks have given output.
fn questions(input: &[u8]) -> u32 {
    let asked = std::cell::Cell::new(0u32);
    let _ = zlib(input, MOST_OUTPUT, &|| {
        asked.set(asked.get() + 1);
        Ok(())
    });
    asked.get()
}

/// Planted in the test, not in the decompressor: a changed stream whose
/// blocks give output counts as a defect.
fn inflate_and_refuse_output(input: &[u8]) {
    assert!(seeds().contains(&input) || questions(input) < 2, "output from a changed stream");
}

#[test]
fn every_compressed_seed_is_well_formed() {
    assert_eq!(seed_outputs().len(), 7);
    // A picture stream is long enough for the decompressor to ask whether to go on.
    assert!(seeds()[4..].iter().any(|seed| questions(seed) >= 3));
    // The stored block reads as written, and a gzip member gives what its zlib stream gives.
    assert_eq!(zlib(seeds()[1], 64, &|| Ok(())).unwrap(), b"seed");
    assert_eq!(seed_outputs()[2], seed_outputs()[4]);
    assert_eq!(seed_outputs()[3], seed_outputs()[5]);
    assert!(gzip(seeds()[0], MOST_OUTPUT, &|| Ok(())).is_err() && gzip(seeds()[0], MOST_SEED_OUTPUT, &|| Ok(())).is_ok());
    for seed in seeds() {
        inflate(seed);
    }
}

#[test]
fn changed_compressed_streams_do_not_break_the_decompressor() {
    let target = target("compressed data", inflate);
    let count = inputs(3_000);
    let report = run(&target, seed(0xdef1), count);
    println!("{}", report.describe());
    assert!(report.failures.is_empty(), "{}", report.describe());
    assert_eq!(report.inputs, count);
}

#[test]
fn the_compressed_target_reaches_blocks_that_give_output() {
    // The changes are not all refused at the header: many leave blocks that
    // the decompressor reads and writes out before it meets the damage.
    let target = target("compressed data planted output", inflate_and_refuse_output);
    let report = run(&target, 0xdef1, 3_000);
    assert!(!report.failures.is_empty(), "{}", report.describe());
    for failure in &report.failures {
        assert!(matches!(&failure.kind, Kind::Panic(words) if words.contains("output from a changed stream")), "{}", report.describe());
        assert!(!seeds().contains(&failure.input.as_slice()) && questions(&failure.input) >= 2);
        if let Some(kept) = &failure.kept {
            let _ = std::fs::remove_file(kept);
        }
    }
}
