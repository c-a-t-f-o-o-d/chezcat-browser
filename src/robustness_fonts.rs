//! The font parser as a robustness target: the file itself, then what layout
//! and painting ask of a face that parsed.

use super::*;
use crate::font::Font;
use std::sync::OnceLock;

/// The project's own test face as a plain file and in its packed container,
/// the same face with further characters mapped, one with weights, a picture,
/// and contours that begin and end with control points, and one with CFF
/// outlines and hints.
fn seeds() -> &'static [&'static [u8]] {
    static SEEDS: OnceLock<Vec<&'static [u8]>> = OnceLock::new();
    SEEDS.get_or_init(|| {
        let mapped = crate::font::tests::fixture_font_mapping(&[(0x4e00, 1), (0x1_f601, 2)]);
        vec![
            include_bytes!("../pages/fonts/chezcat-geometry.ttf"),
            include_bytes!("../pages/fonts/chezcat-geometry.woff"),
            // The driver keeps its seeds for the whole run.
            Box::leak(mapped.into_boxed_slice()),
            Box::leak(crate::font::curved_fixture().into_boxed_slice()),
            Box::leak(crate::font::hinted_fixture().into_boxed_slice()),
        ]
    })
}

static TOKENS: &[&[u8]] = &[
    b"wOFF",
    b"wOF2",
    b"OTTO",
    b"ttcf",
    b"true",
    b"\x00\x01\x00\x00",
    b"cmap",
    b"glyf",
    b"head",
    b"hhea",
    b"hmtx",
    b"kern",
    b"loca",
    b"maxp",
    b"post",
    b"OS/2",
    b"MATH",
    b"fvar",
    b"sbix",
    // Table lengths, glyph counts and offsets at their edges.
    b"\x00\x00",
    b"\xff\xff",
    b"\x7f\xff",
    b"\x80\x00",
    b"\x00\x00\x00\x00",
    b"\xff\xff\xff\xff",
    b"\x7f\xff\xff\xff",
    b"\x80\x00\x00\x00",
    // Character map formats.
    b"\x00\x04",
    b"\x00\x0c",
    // A composite glyph, and one with the most contours a count can name.
    b"\xff\xff\x00\x00\x00\x00\x00\x00\x00\x00",
    b"\x7f\xff\x00\x00\x00\x00\x00\x00\x00\x00",
    // Component flags: more components follow, with words and a transform.
    b"\x00\x21",
    b"\x00\xa3",
];

const CHARACTERS: [char; 8] = ['A', 'V', 'o', '\u{e9}', ' ', '\u{4e00}', '\u{1f600}', '\u{10ffff}'];

/// The glyphs that the target asks about: the first few of the face, the
/// ones its character map names, and one past any table.
fn glyphs(font: &Font) -> Vec<u16> {
    let mut glyphs: Vec<u16> = (0..12).collect();
    glyphs.extend(CHARACTERS.iter().map(|&character| font.glyph_index(character)));
    glyphs.push(u16::MAX);
    glyphs
}

fn read(input: &[u8]) {
    let _ = Font::parse_math(input);
    let Ok(font) = Font::parse(input) else { return };
    let _ = font.metrics(16.0);
    let _ = font.units();
    let _ = font.underline_thickness();
    let _ = font.math_data();
    for at in [0, 2, 68, 86, 4096] {
        let _ = font.os2(at);
    }
    let glyphs = glyphs(&font);
    for &glyph in &glyphs {
        let _ = font.bounds(glyph);
        let _ = font.advance(glyph, 16.0);
        let _ = font.kerning(glyph, glyphs[1], 16.0);
        let _ = font.contours(glyph);
        let _ = font.rasterize(glyph, 24.0);
        let _ = font.coverage(glyph, [24.0, 18.0], [0.25, 0.5]);
        let _ = font.color_glyph(glyph, 24.0, 0);
    }
    if font.axis(b"wght").is_none() { return; }
    let Ok(font) = font.instance(&[(*b"wght", 900.0)]) else { return };
    for &glyph in &glyphs {
        let _ = font.bounds(glyph);
        let _ = font.contours(glyph);
        let _ = font.rasterize(glyph, 24.0);
    }
}

fn target(name: &'static str, parse: fn(&[u8])) -> Target {
    Target {
        name,
        seeds: seeds(),
        tokens: TOKENS,
        longest: 16 * 1024,
        // A test build on a busy machine. The seeds take well under a millisecond.
        time: Duration::from_secs(10),
        hang: Duration::from_secs(300),
        // A face keeps a copy of its tables, and a glyph at this size is a small raster.
        memory: 64 << 20,
        parse,
    }
}

/// A face as one number: its units, and where its glyphs sit (FNV-1a).
fn fingerprint(font: &Font) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut add = |value: u64| hash = (hash ^ value).wrapping_mul(0x0000_0100_0000_01b3);
    add(font.units().to_bits());
    for glyph in 0..8 {
        add(u64::from(font.advance(glyph, 1000.0).to_bits()));
        for edge in font.bounds(glyph).unwrap_or([f64::NAN; 4]) {
            add(edge.to_bits());
        }
        add(font.contours(glyph).map_or(u64::MAX, |contours| contours.iter().map(Vec::len).sum::<usize>() as u64));
    }
    hash
}

fn seed_faces() -> &'static Vec<u64> {
    static FACES: OnceLock<Vec<u64>> = OnceLock::new();
    FACES.get_or_init(|| {
        seeds().iter().map(|seed| fingerprint(&Font::parse(seed).expect("every seed is a well-formed font"))).collect()
    })
}

/// Planted in the test, not in the parser: a changed file that still parses,
/// to a face that no seed gives, counts as a defect.
fn read_and_refuse_new_faces(input: &[u8]) {
    if let Ok(font) = Font::parse(input) {
        assert!(seed_faces().contains(&fingerprint(&font)), "a new face");
    }
}

#[test]
fn every_font_seed_is_well_formed() {
    assert_eq!(seed_faces().len(), 5);
    for seed in seeds() {
        let font = Font::parse(seed).unwrap();
        // The seeds have outlines to change: a glyph of the face draws something.
        assert!(font.rasterize(font.glyph_index('A'), 24.0).unwrap().coverage.iter().any(|&cover| cover != 0));
        read(seed);
    }
}

#[test]
fn changed_font_files_do_not_break_the_parser() {
    let target = target("fonts", read);
    let count = inputs(4_000);
    let report = run(&target, seed(0xf0e7), count);
    println!("{}", report.describe());
    assert!(report.failures.is_empty(), "{}", report.describe());
    assert_eq!(report.inputs, count);
}

#[test]
fn the_font_target_reaches_faces_that_parse() {
    // The changes are not all refused at the table directory: many give a
    // file that parses to another face, which the planted check reports.
    let target = target("fonts planted face", read_and_refuse_new_faces);
    let report = run(&target, 0xf0e7, 4_000);
    assert!(!report.failures.is_empty(), "{}", report.describe());
    for failure in &report.failures {
        assert!(matches!(&failure.kind, Kind::Panic(words) if words.contains("a new face")), "{}", report.describe());
        let font = Font::parse(&failure.input).unwrap();
        assert!(!seed_faces().contains(&fingerprint(&font)));
        if let Some(kept) = &failure.kept {
            let _ = std::fs::remove_file(kept);
        }
    }
}
