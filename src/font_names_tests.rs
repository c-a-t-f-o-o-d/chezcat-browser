//! Fonts with named instances that are written here.
use super::super::tests::fixture_font_with;
use super::super::variations::tests::{fvar, long, variable, weight_table, words};
use super::*;

/// Records of a name table: platform, encoding, language, number and text.
pub(crate) type Record<'a> = (i32, i32, i32, i32, &'a [u8]);

pub(crate) fn wide(text: &str) -> Vec<u8> { text.encode_utf16().flat_map(u16::to_be_bytes).collect() }

pub(crate) fn table(records: &[Record<'_>]) -> Vec<u8> {
    let mut out = words(&[0, records.len() as i32, 6 + 12 * records.len() as i32]);
    let mut at = 0;
    for (platform, encoding, language, number, text) in records {
        out.extend(words(&[*platform, *encoding, *language, *number, text.len() as i32, at]));
        at += text.len() as i32;
    }
    records.iter().for_each(|record| out.extend(record.4));
    out
}

/// The axes with instances behind them: the number of the name, and a value
/// for each axis.
pub(crate) fn instances(axes: &[(&[u8; 4], [f64; 3])], all: &[(i32, &[f64])], more: usize) -> Vec<u8> {
    let mut out = fvar(axes);
    let size = 4 + 4 * axes.len() + more;
    out[12..14].copy_from_slice(&(all.len() as u16).to_be_bytes());
    out[14..16].copy_from_slice(&(size as u16).to_be_bytes());
    for (number, values) in all {
        out.extend(words(&[*number, 0]));
        values.iter().for_each(|value| out.extend(long((value * 65536.0) as i32 as u32)));
        out.resize(out.len() + more, 0);
    }
    out
}

const WEIGHT: &[(&[u8; 4], [f64; 3])] = &[(b"wght", [100.0, 400.0, 900.0])];

/// The test font whose A is wider in heavier weights, with the instances
/// Heavy at 900, Middle at 650, and one called auto that is beyond the axis.
pub(crate) fn fixture() -> Vec<u8> {
    let names = [wide("Heavy"), wide("Schwer"), wide("Middle"), wide("Auto")];
    variable(WEIGHT, &[(b"gvar", weight_table()), (b"fvar", instances(WEIGHT, &[(256, &[900.0]), (257, &[650.0]), (258, &[5000.0])], 0)),
        (b"name", table(&[(3, 1, 0x409, 256, &names[0]), (3, 1, 0x407, 256, &names[1]), (3, 1, 0x409, 257, &names[2]), (3, 1, 0x409, 258, &names[3])]))])
}

#[test]
fn names_differ_only_by_case() {
    let equal = |one: &str, other: &str| same(one.chars(), other);
    for (one, other) in [("Bold", "bOLD"), ("Straße", "STRASSE"), ("ẞ", "ss"), ("ΌΣΟΣ", "όσος"), ("ſ", "S"), ("\u{212a}", "k"), ("ŉ", "\u{2bc}N"), ("ﬃ", "FFI"), ("İ", "i\u{307}"),
        ("ЖИРНЫЙ", "жирный"), ("Ꭰ", "ꭰ"), ("𐐀", "𐐨"), ("粗体", "粗体"), ("", "")] {
        assert!(equal(one, other) && equal(other, one), "{one} {other}");
    }
    for (one, other) in [("ı", "i"), ("I", "ı"), ("İ", "i"), ("å", "a\u{30a}"), ("Bold", "Bold "), ("Bold", "Bol"), ("Fett", "Bold"), ("ａ", "a"), ("", " ")] {
        assert!(!equal(one, other) && !equal(other, one), "{one} {other}");
    }
}

#[test]
fn names_count_in_every_language_and_encoding() {
    for (platform, encoding, text, name) in [
        (0, 3, wide("Fett"), "fett"), (3, 1, wide("Gras 𐐀"), "GRAS 𐐨"), (3, 10, wide("Fett"), "Fett"), (3, 0, wide("Fett"), "Fett"), (1, 0, b"Demi-Fett \x8a".to_vec(), "demi-fett Ä"),
        (1, 1, vec![0x91, 0xbe], "太"), (3, 2, vec![0x91, 0xbe], "太"), (1, 2, vec![0xb2, 0xca], "粗"), (3, 4, vec![0xb2, 0xca], "粗"), (1, 25, vec![0xb4, 0xd6], "粗"), (3, 3, vec![0xb4, 0xd6], "粗"),
        (1, 3, vec![0xb1, 0xbd], "굵"), (3, 5, vec![0xb1, 0xbd], "굵"), (1, 7, vec![0x86], "Ж"),
    ] {
        // The records before it have another name, or none that can be read.
        let names = |record| table(&[(3, 1, 0x409, 300, &wide("Other")), (3, 1, 0x409, 301, &[0xd8]), (9, 9, 0, 302, b"x"), record]);
        assert_eq!(numbers(&names((platform, encoding, 0x411, 303, &text)), name), Ok(vec![303]), "{platform} {encoding}");
        assert_eq!(numbers(&names((platform, encoding, 0x411, 303, &text)), "Fremd"), Ok(vec![]));
    }
    let long = [b'a'; 60_000];
    assert_eq!(numbers(&table(&[(1, 0, 0, 1, &long), (1, 0, 0, 2, b"aa")]), "AA"), Ok(vec![2]));
    // A text outside of the table is no name, and the others stay.
    let mut damaged = table(&[(1, 0, 0, 1, b"A"), (1, 0, 0, 2, b"A")]);
    damaged[16..18].copy_from_slice(&[0xff, 0xff]);
    assert_eq!(numbers(&damaged, "a"), Ok(vec![2]));
    for length in [0, 5, 17] { assert!(numbers(&damaged[..length], "a").is_err(), "{length}"); }
}

#[test]
fn an_instance_has_a_value_for_each_axis() {
    let axes: &[(&[u8; 4], [f64; 3])] = &[(b"wght", [100.0, 400.0, 900.0]), (b"slnt", [-20.0, 0.0, 0.0])];
    let read = variations::axes(&fvar(axes), None).unwrap();
    let texts = ["Bold", "Fett", "Light", "Fett"].map(wide);
    let names = table(&[(3, 1, 0x409, 2, &texts[0]), (3, 1, 0x407, 2, &texts[1]), (3, 1, 0x409, 300, &texts[2]), (3, 1, 0x409, 301, &texts[3])]);
    // The name of a style of the family can be that of an instance too, and
    // the first instance counts. Two bytes more are a PostScript name.
    for more in [0, 2] {
        let fvar = instances(axes, &[(299, &[1.0, 1.0]), (300, &[250.5, 0.0]), (301, &[800.0, -20.0]), (2, &[700.0, 0.0])], more);
        let of = |name: &str| instance(&fvar, &names, &read, name).unwrap();
        assert_eq!(of("LIGHT"), Some(vec![(*b"wght", 250.5), (*b"slnt", 0.0)]));
        assert_eq!(of("bold"), Some(vec![(*b"wght", 700.0), (*b"slnt", 0.0)]));
        assert_eq!(of("fett"), Some(vec![(*b"wght", 800.0), (*b"slnt", -20.0)]));
        assert_eq!((of("Lighter"), of("")), (None, None));
        assert!(instance(&fvar[..fvar.len() - 1], &names, &read, "bold").is_err());
    }
    let mut small = instances(axes, &[(300, &[250.0, 0.0])], 0);
    small[15] = 11;
    assert!(instance(&small, &names, &read, "light").is_err());
    // Fonts without axes, instances or names have none.
    assert_eq!(Font::parse(&fixture_font_with(&[], vec![])).unwrap().named_instance("Regular"), None);
    assert_eq!(Font::parse(&super::super::tests::variable_fixture()).unwrap().named_instance("Regular"), None);
    assert_eq!(Font::parse(&fixture()).unwrap().named_instance("schwer"), Some(vec![(*b"wght", 900.0)]));
}
