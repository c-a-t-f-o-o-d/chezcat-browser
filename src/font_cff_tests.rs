//! CFF tables that are written here from the text of their charstrings.
use super::super::tests::{fixture_font, sfnt, tables};
use super::super::Font;
use super::*;

const NAMES: [(&str, u16); 54] = [("hstem", 1), ("vstem", 3), ("vmoveto", 4), ("rlineto", 5), ("hlineto", 6), ("vlineto", 7), ("rrcurveto", 8),
    ("callsubr", 10), ("return", 11), ("endchar", 14), ("vsindex", 15), ("blend", 16), ("hstemhm", 18), ("hintmask", 19), ("cntrmask", 20),
    ("rmoveto", 21), ("hmoveto", 22), ("vstemhm", 23), ("rcurveline", 24), ("rlinecurve", 25), ("vvcurveto", 26), ("hhcurveto", 27),
    ("callgsubr", 29), ("vhcurveto", 30), ("hvcurveto", 31), ("dotsection", 0xc00), ("and", 0xc03), ("or", 0xc04), ("not", 0xc05), ("abs", 0xc09),
    ("add", 0xc0a), ("sub", 0xc0b), ("div", 0xc0c), ("neg", 0xc0e), ("eq", 0xc0f), ("drop", 0xc12), ("put", 0xc14), ("get", 0xc15), ("ifelse", 0xc16),
    ("random", 0xc17), ("mul", 0xc18), ("sqrt", 0xc1a), ("dup", 0xc1b), ("exch", 0xc1c), ("index", 0xc1d), ("roll", 0xc1e), ("hflex", 0xc22),
    ("flex", 0xc23), ("hflex1", 0xc24), ("flex1", 0xc25), ("unknown", 2), ("reserved", 9), ("unused", 0xc02), ("other", 0xc63)];

pub(super) fn number(value: i32) -> Vec<u8> {
    match value {
        -107..=107 => vec![(value + 139) as u8],
        108..=1131 => vec![((value - 108) / 256 + 247) as u8, ((value - 108) % 256) as u8],
        -1131..=-108 => vec![((-value - 108) / 256 + 251) as u8, ((-value - 108) % 256) as u8],
        _ => [&[28][..], &(value as i16).to_be_bytes()].concat(),
    }
}
/// Numbers, names of operators, and mask bytes as `#a0`.
pub(super) fn code(text: &str) -> Vec<u8> {
    text.split_whitespace().flat_map(|word| {
        if let Some(mask) = word.strip_prefix('#') { return vec![u8::from_str_radix(mask, 16).unwrap()]; }
        if let Ok(value) = word.parse() { return number(value); }
        if let Ok(value) = word.parse::<f64>() { return [&[255][..], &((value * 65536.0) as i32).to_be_bytes()].concat(); }
        let operator = NAMES.iter().find(|name| name.0 == word).unwrap_or_else(|| panic!("{word}")).1;
        if operator > 255 { vec![12, operator as u8] } else { vec![operator as u8] }
    }).collect()
}
fn index(objects: &[Vec<u8>], width: usize, two: bool) -> Vec<u8> {
    let mut out = (objects.len() as u32).to_be_bytes()[if two { 0 } else { 2 }..].to_vec();
    if objects.is_empty() { return out; }
    out.push(width as u8);
    let mut offset = 1u32;
    for size in std::iter::once(0).chain(objects.iter().map(Vec::len)) {
        offset += size as u32;
        out.extend(&offset.to_be_bytes()[4 - width..]);
    }
    out.extend(objects.concat());
    out
}
/// Numbers of five bytes, so that the size does not depend on them.
pub(super) fn entry(values: &[usize], operator: u16) -> Vec<u8> {
    let mut out = values.iter().flat_map(|value| [&[29][..], &(*value as u32).to_be_bytes()].concat()).collect::<Vec<_>>();
    if operator > 255 { out.push(12); }
    out.push(operator as u8);
    out
}

#[derive(Clone, Default)]
pub(super) struct Source {
    pub(super) two: bool,
    pub(super) glyphs: Vec<Vec<u8>>,
    pub(super) global: Vec<Vec<u8>>,
    /// Entries of the dictionary and the subroutines of each part.
    pub(super) parts: Vec<(Vec<u8>, Vec<Vec<u8>>)>,
    pub(super) select: Option<Vec<u8>>,
    pub(super) charset: Option<Vec<u8>>,
    pub(super) top: Vec<u8>,
    /// The variation store with its size before it.
    pub(super) store: Option<Vec<u8>>,
    /// Values for hints, for all parts.
    pub(super) values: Vec<u8>,
}

impl Source {
    pub(super) fn new(glyphs: &[&str]) -> Self {
        Self { glyphs: glyphs.iter().map(|text| code(text)).collect(), parts: vec![Default::default()], ..Self::default() }
    }
    pub(super) fn two(glyphs: &[&str]) -> Self { Self { two: true, ..Self::new(glyphs) } }
    fn local(mut self, texts: &[&str]) -> Self {
        self.parts[0].1 = texts.iter().map(|text| code(text)).collect();
        self
    }
    fn global(mut self, texts: &[&str]) -> Self {
        self.global = texts.iter().map(|text| code(text)).collect();
        self
    }
    fn top(&self, places: [usize; 6], private: usize) -> Vec<u8> {
        let [glyphs, charset, list, select, at, store] = places;
        let mut out = Vec::new();
        let several = self.two || self.select.is_some();
        if several && !self.two { out.extend(entry(&[391, 392, 0], COLLECTION)); }
        out.extend(&self.top);
        out.extend(entry(&[glyphs], CHAR_STRINGS));
        if self.charset.is_some() { out.extend(entry(&[charset], CHARSET)); }
        if several { out.extend(entry(&[list], PARTS)); } else { out.extend(entry(&[private, at], PRIVATE)); }
        if self.select.is_some() { out.extend(entry(&[select], SELECT)); }
        if self.store.is_some() { out.extend(entry(&[store], VARIATIONS)); }
        out
    }
    pub(super) fn build(&self) -> Vec<u8> {
        let head = |top: Vec<u8>| {
            let mut out = if self.two { [&[2, 0, 5][..], &(top.len() as u16).to_be_bytes(), &top].concat() } else {
                [&[1, 0, 4, 1][..], &index(&[b"Test".to_vec()], 1, false), &index(&[top], 1, false), &index(&[], 1, false)].concat()
            };
            out.extend(index(&self.global, 2, self.two));
            out
        };
        let mut out = head(self.top([0; 6], 0));
        let size = out.len();
        let mut places = [0; 6];
        places[0] = out.len();
        out.extend(index(&self.glyphs, 3, self.two));
        places[1] = out.len();
        out.extend(self.charset.iter().flatten());
        let mut parts = Vec::new();
        let mut private = 0;
        for (entries, local) in &self.parts {
            // The offset of the subroutines counts from the dictionary.
            let mut dict = self.values.clone();
            if !local.is_empty() { dict.extend(entry(&[self.values.len() + 6], SUBROUTINES)); }
            private = dict.len();
            places[4] = out.len();
            parts.push([entries.clone(), entry(&[dict.len(), out.len()], PRIVATE)].concat());
            out.extend(dict);
            if !local.is_empty() { out.extend(index(local, 4, self.two)); }
        }
        places[2] = out.len();
        out.extend(index(&parts, 1, self.two));
        places[3] = out.len();
        out.extend(self.select.iter().flatten());
        places[5] = out.len();
        out.extend(self.store.iter().flatten());
        out.splice(..size, head(self.top(places, private)));
        out
    }
    fn draw(&self, glyph: u16) -> Result<Vec<Vec<(f32, f32, bool)>>> {
        let table = self.build();
        let outline = Face::parse(&table, self.two, self.glyphs.len(), 1000)?.outline(&table, glyph, &[])?;
        let mut first = 0;
        Ok(outline.ends.iter().map(|&end| {
            let contour = outline.points[first..=end].iter().map(|point| (point.x, point.y, point.on)).collect();
            first = end + 1;
            contour
        }).collect())
    }
}
fn draw(text: &str) -> Result<Vec<Vec<(f32, f32, bool)>>> { Source::new(&[text]).draw(0) }

/// The tables of the project's test font with other outlines.
pub(super) fn font(source: &Source) -> Vec<u8> { font_with(source, Vec::new()) }

pub(super) fn font_with(source: &Source, more: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> {
    let mut all = tables();
    all.extend(more);
    all.remove(b"glyf");
    all.remove(b"loca");
    all.get_mut(b"maxp").unwrap().splice(.., [&[0, 0, 0x50, 0][..], &(source.glyphs.len() as u16).to_be_bytes()].concat());
    all.insert(if source.two { *b"CFF2" } else { *b"CFF " }, source.build());
    let mut out = sfnt(all);
    out[..4].copy_from_slice(b"OTTO");
    out
}
/// The letters A and V of the test font, and a diamond in a diamond.
fn letters(two: bool) -> Source {
    let end = if two { "" } else { " endchar" };
    let texts = ["40 0 rmoveto 700 600 -700 vlineto 110 -490 rmoveto -380 480 380 hlineto", "",
        "30 0 rmoveto 250 700 120 0 250 -700 -130 0 -65 200 -230 0 -65 -200 rlineto 105 320 rmoveto 150 0 -75 240 rlineto",
        "20 700 rmoveto 130 0 185 -550 185 550 130 0 -245 -700 -140 0 rlineto", "", "", "",
        "50 350 rmoveto 300 350 300 -350 -300 -350 rlineto -120 350 rmoveto 120 -170 120 170 -120 170 rlineto"].map(|text| format!("{text}{end}"));
    let source = Source::new(&texts.each_ref().map(String::as_str));
    Source { two, ..source }
}

/// The letters as a font file with either kind of table.
pub(in crate::font) fn letter_font(two: bool) -> Vec<u8> { font(&letters(two)) }
/// Letters with stems, a mask, counters and the values for hints.
pub(crate) fn hinted_fixture() -> Vec<u8> {
    let bars = "0 0 rmoveto 500 hlineto 80 vlineto -500 hlineto 0 230 rmoveto 500 hlineto 80 vlineto -500 hlineto 0 230 rmoveto 500 hlineto 80 vlineto -500 hlineto";
    let mut source = letters(false);
    source.glyphs[2] = code(&format!("0 80 230 80 230 80 hstemhm 0 80 vstemhm cntrmask #e0 hintmask #f0 {bars} endchar"));
    source.glyphs[3] = code(&format!("0 80 540 -20 hstem {bars} endchar"));
    source.values = [&[-15, 15, 547, 12, 141, 15].map(number).concat()[..], &[6], &number(82), &[10], &[60, 22].map(number).concat(), &[12, 12]].concat();
    font(&source)
}
pub(in crate::font) fn letter_font_with(two: bool, more: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> { font_with(&letters(two), more) }

#[test]
fn cff_letters_have_the_points_and_pixels_of_the_true_type_font() {
    let want = Font::parse(&fixture_font()).unwrap();
    for two in [false, true] {
        let plain = font(&letters(two));
        let got = Font::parse(&plain).unwrap();
        for text in ['A', 'V', '😀', ' '] {
            let glyph = want.glyph_index(text);
            assert_eq!(got.glyph_index(text), glyph);
            assert_eq!(got.contours(glyph).unwrap(), want.contours(glyph).unwrap(), "{text}");
            assert_eq!(got.bounds(glyph), want.bounds(glyph), "{text}");
            let (one, other) = (got.rasterize(glyph, 40.0).unwrap(), want.rasterize(glyph, 40.0).unwrap());
            assert_eq!((one.left, one.top, one.width, one.advance, one.coverage), (other.left, other.top, other.width, other.advance, other.coverage), "{text}");
        }
        assert_eq!(got.kerning(2, 3, 20.0), want.kerning(2, 3, 20.0));
        let mut woff = super::super::tests::woff_from_sfnt(&plain);
        woff[4..8].copy_from_slice(b"OTTO");
        assert_eq!(Font::parse(&woff).unwrap().contours(3).unwrap(), want.contours(3).unwrap());
    }
    assert!(Font::parse(&font(&Source::new(&["endchar"; 7]))).is_err(), "the metrics have eight glyphs");
    let mut all = tables();
    all.insert(*b"CFF ", Source::new(&["endchar"; 7]).build());
    let mut wrong = sfnt(all);
    wrong[..4].copy_from_slice(b"OTTO");
    assert!(Font::parse(&wrong).unwrap_err().contains("glyph count"));
}

#[test]
fn cff_operators_equal_their_general_forms() {
    let start = "100 200 rmoveto";
    for (short, general) in [
        ("10 20 30 hlineto", "10 0 0 20 30 0 rlineto"),
        ("10 20 30 40 hlineto", "10 0 0 20 30 0 0 40 rlineto"),
        ("10 20 30 vlineto", "0 10 20 0 0 30 rlineto"),
        ("1 2 3 4 5 6 7 8 rcurveline", "1 2 3 4 5 6 rrcurveto 7 8 rlineto"),
        ("1 2 3 4 5 6 7 8 9 10 rlinecurve", "1 2 3 4 rlineto 5 6 7 8 9 10 rrcurveto"),
        ("10 20 30 40 hhcurveto", "10 0 20 30 40 0 rrcurveto"),
        ("5 10 20 30 40 50 60 70 80 hhcurveto", "10 5 20 30 40 0 50 0 60 70 80 0 rrcurveto"),
        ("10 20 30 40 vvcurveto", "0 10 20 30 0 40 rrcurveto"),
        ("5 10 20 30 40 50 60 70 80 vvcurveto", "5 10 20 30 0 40 0 50 60 70 0 80 rrcurveto"),
        ("10 20 30 40 hvcurveto", "10 0 20 30 0 40 rrcurveto"),
        ("10 20 30 40 50 hvcurveto", "10 0 20 30 50 40 rrcurveto"),
        ("1 2 3 4 5 6 7 8 9 hvcurveto", "1 0 2 3 0 4 0 5 6 7 8 9 rrcurveto"),
        ("1 2 3 4 5 6 7 8 9 10 11 12 hvcurveto", "1 0 2 3 0 4 0 5 6 7 8 0 9 0 10 11 0 12 rrcurveto"),
        ("10 20 30 40 vhcurveto", "0 10 20 30 40 0 rrcurveto"),
        ("1 2 3 4 5 6 7 8 9 vhcurveto", "0 1 2 3 4 0 5 0 6 7 9 8 rrcurveto"),
        ("1 2 3 4 5 6 7 8 9 10 11 12 50 flex", "1 2 3 4 5 6 7 8 9 10 11 12 rrcurveto"),
        ("1 2 3 4 5 6 7 hflex", "1 0 2 3 4 0 5 0 6 -3 7 0 rrcurveto"),
        ("1 2 3 4 5 6 7 8 9 hflex1", "1 2 3 4 5 0 6 0 7 8 9 -14 rrcurveto"),
        ("10 2 30 4 50 6 70 8 90 10 11 flex1", "10 2 30 4 50 6 70 8 90 10 11 -30 rrcurveto"),
        ("1 20 3 40 5 60 7 80 9 100 11 flex1", "1 20 3 40 5 60 7 80 9 100 -25 11 rrcurveto"),
    ] {
        let want = draw(&format!("{start} {general} endchar")).unwrap();
        assert_eq!(draw(&format!("{start} {short} endchar")).unwrap(), want, "{short}");
        // The same operators exist in CFF2, where the end is not written.
        assert_eq!(Source::two(&[&format!("{start} {short}")]).draw(0).unwrap(), want, "{short}");
    }
    // Two contours, moved by each of the three operators.
    let want = vec![vec![(5.0, 0.0, true), (6.0, 1.0, true)], vec![(6.0, 8.0, true), (8.0, 8.0, true)], vec![(9.5, 9.0, true), (9.5, 8.0, true)]];
    assert_eq!(draw("5 hmoveto 1 1 rlineto 7 vmoveto 2 hlineto 1.5 1 rmoveto -1 vlineto endchar").unwrap(), want);
    for text in ["1 rmoveto", "hmoveto", "vmoveto", "1 rlineto", "rlineto", "hlineto", "1 2 3 4 5 rrcurveto", "1 2 3 4 5 6 rcurveline", "1 2 3 4 5 6 7 rlinecurve",
        "1 2 3 hhcurveto", "1 2 3 4 5 6 vvcurveto", "1 2 3 hvcurveto", "1 2 3 4 5 6 vhcurveto", "1 2 flex", "1 hflex", "1 hflex1", "1 flex1", "unknown", "unused"] {
        assert!(draw(&format!("0 0 rmoveto {text} endchar")).is_err(), "{text}");
    }
}

#[test]
fn cff_curves_stay_close_to_their_cubic_form() {
    // A circle of four curves with the usual distance of its control points.
    let circle = draw("500 200 rmoveto 165.6854 0 134.3146 134.3146 0 165.6854 rrcurveto 165.6854 -134.3146 134.3146 -165.6854 vhcurveto -165.6854 -134.3146 -134.3146 -165.6854 hvcurveto -165.6854 134.3146 -134.3146 165.6854 vhcurveto endchar").unwrap();
    let [contour] = &circle[..] else { panic!() };
    let mut widest = 0f32;
    for (at, point) in contour.iter().enumerate().filter(|(_, point)| !point.2) {
        let (a, c) = (contour[at - 1], contour[at + 1]);
        for step in 0..=8 {
            let t = step as f32 / 8.0;
            let mix = |a: f32, b: f32, c: f32| (1.0 - t) * (1.0 - t) * a + 2.0 * t * (1.0 - t) * b + t * t * c;
            widest = widest.max(((mix(a.0, point.0, c.0) - 500.0).hypot(mix(a.1, point.1, c.1) - 500.0) - 300.0).abs());
        }
    }
    // The cubic form leaves the circle by 0.08 units.
    assert!((0.05..0.14).contains(&widest), "{widest}");
    // One quadratic curve would be off by about 90 units here.
    let corners = [(0.0, 0.0), (0.0, 400.0), (300.0, -200.0), (500.0, 100.0)];
    let one = draw("0 0 rmoveto 0 400 300 -600 200 300 rrcurveto endchar").unwrap();
    for (at, point) in one[0].iter().enumerate().filter(|(_, point)| !point.2) {
        let (a, c) = (one[0][at - 1], one[0][at + 1]);
        let middle = ((a.0 + 2.0 * point.0 + c.0) / 4.0, (a.1 + 2.0 * point.1 + c.1) / 4.0);
        let nearest = (0..=20_000).map(|step| {
            let t = step as f32 / 20_000.0;
            let part = |p: fn(&(f32, f32)) -> f32| {
                let [a, b, c, d] = corners.each_ref().map(p);
                let s = 1.0 - t;
                s * s * s * a + 3.0 * s * s * t * b + 3.0 * s * t * t * c + t * t * t * d
            };
            (part(|point| point.0) - middle.0).hypot(part(|point| point.1) - middle.1)
        }).fold(f32::MAX, f32::min);
        assert!(nearest < 0.06, "{at}: {nearest}");
    }
    // The box follows the curve and not its control points.
    let mut source = letters(false);
    source.glyphs[2] = code("100 100 rmoveto 0 400 400 0 0 -400 rrcurveto endchar");
    let edges = Font::parse(&font(&source)).unwrap().bounds(2).unwrap();
    for (edge, want) in edges.into_iter().zip([0.1, 0.1, 0.5, 0.4]) { assert!((edge - want).abs() < 2e-4, "{edges:?}"); }
}

#[test]
fn cff_hints_and_widths_do_not_move_the_outline() {
    let want = draw("10 20 rmoveto 30 40 rlineto endchar").unwrap();
    for text in ["500 10 20 rmoveto", "1 2 hstem 10 20 rmoveto", "500 1 2 hstem 3 4 vstem 10 20 rmoveto",
        "500 1 2 hstemhm 3 4 5 6 vstemhm hintmask #e0 10 20 rmoveto", "1 2 3 4 hstemhm 5 6 7 8 cntrmask #15 hintmask #0a 10 20 rmoveto",
        // Nine stems have two bytes of mask.
        "1 1 1 1 1 1 1 1 1 1 hstemhm 1 1 1 1 1 1 1 1 vstemhm hintmask #15 #80 10 20 rmoveto", "dotsection 10 20 rmoveto"] {
        assert_eq!(draw(&format!("{text} 30 40 rlineto endchar")).unwrap(), want, "{text}");
        assert_eq!(Source::two(&[&format!("{} 30 40 rlineto", text.trim_start_matches("500 "))]).draw(0).unwrap(), want, "{text}");
    }
    assert_eq!(draw("500 endchar").unwrap(), draw("endchar").unwrap());
    assert!(draw("1 2 hstem hintmask").unwrap_err().contains("Truncated"));
}

#[test]
fn cff_arithmetic_changes_the_stack() {
    for (text, want) in [("3 4 add", 7.0), ("3 4 sub", -1.0), ("3 4 mul", 12.0), ("3 4 div", 0.75), ("-3 abs", 3.0), ("3 neg", -3.0), ("6.25 sqrt", 2.5),
        ("3 4 drop", 3.0), ("3 4 exch sub", 1.0), ("5 dup mul", 25.0), ("7 8 9 2 index sub sub exch drop", 6.0), ("7 8 -4 index sub exch drop", 0.0),
        ("1 2 3 3 1 roll 10 mul add 10 mul add", 213.0), ("1 2 3 3 -1 roll 10 mul add 10 mul add", 132.0), ("4 2 0 roll 0 5 roll", 4.0),
        ("42 31 put 31 get", 42.0), ("1 0 and 2 mul", 0.0), ("1 5 and", 1.0), ("0 5 or", 1.0), ("0 0 or", 0.0), ("0 not", 1.0), ("9 not", 0.0),
        ("2 2 eq", 1.0), ("2 3 eq", 0.0), ("8 9 1 2 ifelse", 8.0), ("8 9 2 2 ifelse", 8.0), ("8 9 3 2 ifelse", 9.0), ("random", 0.5)] {
        let text = text.replace("4 2 0 roll", "4 1 0 roll");
        assert_eq!(draw(&format!("{text} hmoveto 1 hlineto endchar")).unwrap()[0][0], (want, 0.0, true), "{text}");
    }
    for text in ["add", "1 add", "1 0 div", "-1 sqrt", "32 get", "1 -1 put", "1 1 index", "1 2 1 roll", "1 -1 1 roll", "1 2 3 ifelse", "drop", "other"] {
        assert!(draw(&format!("{text} hmoveto 1 hlineto endchar")).is_err(), "{text}");
    }
    // Without these operators, CFF2 clears its stack.
    assert_eq!(Source::two(&["3 4 add 5 hmoveto unknown reserved unused 1 hlineto"]).draw(0).unwrap()[0][0], (5.0, 0.0, true));
    assert!(Source::two(&["1 2 1 blend hmoveto"]).draw(0).unwrap_err().contains("Missing CFF variation store"));
}

#[test]
fn cff_subroutines_use_their_bias_and_limits() {
    let want = draw("5 6 rmoveto 7 8 rlineto endchar").unwrap();
    let source = Source::new(&["5 6 -107 callsubr -106 callgsubr"]).local(&["rmoveto 7 -107 callgsubr return"]).global(&["8 rlineto return", "endchar"]);
    assert_eq!(source.draw(0).unwrap(), want);
    let source = Source::two(&["5 6 -107 callsubr"]).local(&["rmoveto 7 -107 callgsubr"]).global(&["8 rlineto"]);
    assert_eq!(source.draw(0).unwrap(), want);
    for (count, bias) in [(1239, 107), (1240, 1131), (33_899, 1131), (33_900, 32_768)] {
        let mut source = Source::new(&[&format!("5 6 rmoveto 7 8 {} callsubr endchar", count - 1 - bias)]);
        source.parts[0].1 = vec![code("return"); count as usize];
        source.parts[0].1[count as usize - 1] = code("rlineto return");
        assert_eq!(source.draw(0).unwrap(), want, "{count}");
    }
    for number in ["-108", "-106", "-106.5"] {
        assert!(Source::new(&[&format!("{number} callsubr endchar")]).local(&["return"]).draw(0).is_err(), "{number}");
    }
    // Ten calls inside each other are allowed, and one more is not.
    let nested = |depth: i32| {
        let texts = (1..=depth).map(|next| if next == depth { "5 6 rmoveto 7 8 rlineto return".into() } else { format!("{} callsubr return", next - 107) }).collect::<Vec<_>>();
        Source::new(&["-107 callsubr endchar"]).local(&texts.iter().map(String::as_str).collect::<Vec<_>>()).draw(0)
    };
    assert_eq!(nested(10).unwrap(), want);
    assert!(nested(11).unwrap_err().contains("nested"));
    // Each level calls the next one a hundred times.
    let texts = (1..=9).map(|next| format!("{} callsubr ", next - 107).repeat(100) + "return").chain(["return".into()]).collect::<Vec<_>>();
    let error = Source::new(&["-107 callsubr endchar"]).local(&texts.iter().map(String::as_str).collect::<Vec<_>>()).draw(0).unwrap_err();
    assert!(error.contains("limit"), "{error}");
    assert!(draw(&format!("0 0 rmoveto {} endchar", "30000 hlineto ".repeat(40))).unwrap_err().contains("coordinate"));
}

/// The numbers of a font matrix as text in half bytes.
pub(super) fn matrix(values: [&str; 6]) -> Vec<u8> {
    let mut out = Vec::new();
    for value in values {
        let mut digits = value.bytes().map(|byte| match byte { b'.' => 10, b'E' => 11, b'e' => 12, b'-' => 14, digit => digit - b'0' }).collect::<Vec<_>>();
        digits.push(15);
        if digits.len() % 2 == 1 { digits.push(15); }
        out.push(30);
        out.extend(digits.chunks(2).map(|pair| pair[0] << 4 | pair[1]));
    }
    out.extend([12, 7]);
    out
}

#[test]
fn cff_font_dictionaries_give_subroutines_and_a_matrix() {
    let glyphs = ["-107 callsubr endchar"; 5];
    let local = |x: i32| vec![code(&format!("{x} hmoveto 10 20 rlineto return"))];
    let mut source = Source::new(&glyphs);
    source.parts = vec![(vec![], local(1)), (matrix(["2e3", "0", "0", ".002", "0", "0"]), local(2)), (matrix(["0.001", "0", "0.0005", "1E-3", ".1", "-.2"]), local(3))];
    let want = [vec![vec![(1.0, 0.0, true), (11.0, 20.0, true)]], vec![vec![(4.0, 0.0, true), (24.0, 40.0, true)]], vec![vec![(103.0, -200.0, true), (123.0, -180.0, true)]]];
    for select in [vec![0, 0, 1, 1, 2, 0], vec![3, 0, 4, 0, 0, 0, 0, 1, 1, 0, 3, 2, 0, 4, 0, 0, 5]] {
        source.select = Some(select);
        for (glyph, part) in [0, 1, 1, 2, 0].into_iter().enumerate() {
            let got = source.draw(glyph as u16).unwrap();
            for (a, b) in got[0].iter().zip(&want[part][0]) { assert!((a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3, "{glyph} {got:?}"); }
        }
    }
    // The matrix of the font applies after the one of the part.
    source.top = matrix(["10", "0", "0", "10", "0", "0"]);
    assert_eq!(source.draw(1).unwrap(), [[(40.0, 0.0, true), (240.0, 400.0, true)]]);
    for wrong in [vec![0, 0, 1, 1, 3, 0], vec![0, 0, 1], vec![1, 0], vec![3, 0, 0, 0, 5], vec![3, 0, 1, 0, 1, 0, 0, 5], vec![3, 0, 1, 0, 0, 0, 0, 4],
        vec![3, 0, 2, 0, 0, 0, 0, 0, 1, 0, 5], vec![3, 0, 1, 0, 0, 3, 0, 5], vec![4, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5]] {
        source.select = Some(wrong.clone());
        assert!(source.draw(0).is_err(), "{wrong:?}");
    }
    let mut two = Source::two(&["-107 callsubr"; 5]);
    two.parts = vec![(vec![], vec![code("1 hmoveto 10 20 rlineto")]), (vec![], vec![code("2 hmoveto 10 20 rlineto")])];
    assert!(two.draw(0).unwrap_err().contains("selection"));
    two.select = Some([&[4, 0, 0, 0, 2][..], &[0, 0, 0, 0, 0, 1], &[0, 0, 0, 3, 0, 0], &[0, 0, 0, 5]].concat());
    assert_eq!([0, 2, 3, 4].map(|glyph| two.draw(glyph).unwrap()[0][0].0), [2.0, 2.0, 1.0, 1.0]);
}

#[test]
fn cff_accents_find_their_glyphs_by_name() {
    // The names e and acute are numbers 70 and 125.
    let glyphs = ["endchar", "300 10 20 101 194 endchar", "1 2 rmoveto 3 4 rlineto endchar", "5 6 rmoveto 7 8 rlineto endchar", "0 0 101 101 endchar", "0 0 101 193 endchar", "0 0 1 300 endchar", "0 0 0 1 endchar"];
    let want = [draw(glyphs[2]).unwrap(), draw("15 26 rmoveto 7 8 rlineto endchar").unwrap()].concat();
    let mut source = Source::new(&glyphs);
    for charset in [vec![0, 0, 9, 0, 70, 0, 125, 1, 0, 1, 1, 1, 2, 1, 3], vec![1, 0, 9, 0, 0, 70, 0, 0, 125, 0, 1, 0, 200], vec![2, 0, 9, 0, 0, 0, 70, 0, 0, 0, 125, 0, 0, 1, 0, 0, 200]] {
        source.charset = Some(charset);
        assert_eq!(source.draw(1).unwrap(), want);
        for glyph in [5, 6, 7] { assert!(source.draw(glyph).unwrap_err().contains("missing glyph"), "{glyph}"); }
    }
    // The first predefined set has the names in order, so that a glyph with
    // number 70 has to exist.
    source.charset = None;
    assert!(source.draw(1).unwrap_err().contains("missing glyph"));
    let mut names = vec!["endchar"; 126];
    (names[1], names[70], names[125]) = (glyphs[1], glyphs[2], glyphs[3]);
    assert_eq!(Source::new(&names).draw(1).unwrap(), want);
    names[70] = glyphs[1];
    assert!(Source::new(&names).draw(1).unwrap_err().contains("nested"));
}

#[test]
fn cff_damage_ends_with_an_error() {
    let mut several = Source::new(&["-107 callsubr endchar"; 3]).local(&["1 hmoveto 10 20 rlineto return"]).global(&["return"]);
    several.select = Some(vec![3, 0, 1, 0, 0, 0, 0, 3]);
    for source in [letters(false), letters(true), several] {
        let count = source.glyphs.len();
        let table = source.build();
        let read = |table: &[u8]| {
            let face = Face::parse(table, source.two, count, 1000)?;
            (0..count as u16).map(|glyph| face.outline(table, glyph, &[]).map(|_| ())).collect::<Result<Vec<_>>>()
        };
        assert!(read(&table).is_ok());
        for length in 0..table.len() { let _ = read(&table[..length]); }
        let mut errors = 0;
        for at in 0..table.len() {
            for change in [1, 0x10, 0x80, 0xff] {
                let mut table = table.clone();
                table[at] ^= change;
                errors += usize::from(read(&table).is_err());
            }
        }
        assert!(errors > 60, "{errors}");
        assert!(Face::parse(&table, source.two, count + 1, 1000).unwrap_err().contains("glyph count"));
        assert!(Face::parse(&table, !source.two, count, 1000).unwrap_err().contains("version"));
    }
    let mut kind = letters(false);
    kind.top = entry(&[1], CHAR_STRING_TYPE);
    assert!(kind.draw(0).unwrap_err().contains("kind"));
    for wrong in [&[31][..], &[30, 0xd1, 0xff], &[30, 0x11], &[28, 1], &[30, 0xee, 0xff]] { assert!(Dict::parse(wrong).is_err(), "{wrong:?}"); }
    let numbers = Dict::parse(&[0x8b, 0xef, 0x27, 0xfa, 0x7c, 0xfe, 0x7c, 0x1c, 0x27, 0x10, 0x1d, 0xff, 0xfe, 0x79, 0x60, 0x1e, 0xe2, 0xa2, 0x5f, 0x1e, 0x0a, 0x14, 0x05, 0x41, 0xc3, 0xff, 5]).unwrap();
    assert_eq!(numbers.get(5).unwrap(), [0.0, 100.0, -100.0, 1000.0, -1000.0, 10_000.0, -100_000.0, -2.25, 0.140541e-3]);
}

/// Two regions of the first axis: one up to its highest value, and one with
/// its peak in the middle.
pub(super) fn variation_store() -> Vec<u8> {
    let store = variations::tests::store(&[&[[0.0, 1.0, 1.0]], &[[0.0, 0.5, 1.0]]], &[&[0, 0]]);
    [&(store.len() as u16).to_be_bytes()[..], &store].concat()
}

/// A CFF2 font with weights, whose letter A is a square.
fn blended_font() -> Vec<u8> {
    // The side and the place of the square depend on the weight.
    let text = "50 20 0 1 blend 0 rmoveto 500 700 100 8 -40 0 2 blend hlineto -500 -100 -8 1 blend hlineto";
    let mut source = Source::two(&["", "", text, "", "", "", "", ""]);
    source.store = Some(variation_store());
    let mut all = tables();
    all.remove(b"glyf");
    all.remove(b"loca");
    all.get_mut(b"maxp").unwrap().splice(.., [0, 0, 0x50, 0, 0, 8]);
    all.insert(*b"CFF2", source.build());
    all.insert(*b"fvar", variations::tests::fvar(&[(b"wght", [100.0, 400.0, 900.0])]));
    let mut file = sfnt(all);
    file[..4].copy_from_slice(b"OTTO");
    file
}

#[test]
fn cff2_blends_values_by_the_regions_of_the_instance() {
    let font = Font::parse(&blended_font()).unwrap();
    let corners = |weight: f64| {
        let font = font.instance(&[(*b"wght", weight)]).unwrap();
        font.contours(2).unwrap()[0].iter().map(|point| [point.0, point.1].map(|value| (value * 10_000.0).round() / 10.0)).collect::<Vec<_>>()
    };
    assert_eq!(corners(400.0), [[50.0, 0.0], [550.0, 0.0], [550.0, 700.0], [50.0, 700.0]]);
    assert_eq!(corners(100.0), corners(400.0));
    assert_eq!(corners(900.0), [[70.0, 0.0], [670.0, 0.0], [670.0, 660.0], [70.0, 660.0]]);
    // In the middle the second region counts in full and the first one half.
    assert_eq!(corners(650.0), [[60.0, 0.0], [618.0, 0.0], [618.0, 680.0], [60.0, 680.0]]);
}

#[test]
fn cff2_blending_checks_its_values() {
    let with = |text: &str| {
        let mut source = Source::two(&[text]);
        source.store = Some(variation_store());
        let table = source.build();
        let face = Face::parse(&table, true, 1, 1000)?;
        face.outline(&table, 0, &[0.5, 1.0]).map(|outline| outline.points.first().map(|point| (point.x, point.y)))
    };
    let end = "0 rmoveto 10 20 hlineto";
    assert_eq!(with(&format!("10 4 8 1 blend {end}")), Ok(Some((20.0, 0.0))));
    assert_eq!(with(&format!("0 vsindex 10 4 8 1 blend {end}")), Ok(Some((20.0, 0.0))));
    // A value can itself be the sum of an earlier one.
    assert_eq!(with(&format!("10 4 8 1 blend 2 1 1 blend {end}")), Ok(Some((22.0, 0.0))));
    for wrong in ["1 vsindex 10 4 8 1 blend", "-1 vsindex 10", "0.5 vsindex 10", "4 8 1 blend", "10 4 8 2 blend", "10 4 8 -1 blend", "10 4 8 0.5 blend", "blend", "10 4 8 600 blend"] {
        assert!(with(&format!("{wrong} {end}")).is_err(), "{wrong}");
    }
    // The dictionary of a part names the regions that its glyphs start with.
    let mut source = Source::two(&["10 4 8 1 blend 0 rmoveto 10 20 hlineto"]).local(&["return"]);
    source.store = Some(variation_store());
    let table = source.build();
    let at = table.windows(6).position(|bytes| bytes == [29, 0, 0, 0, 6, 19]).unwrap();
    let mut other = table;
    // The number of the regions replaces the subroutines.
    other[at..at + 6].copy_from_slice(&[29, 0, 0, 0, 1, 22]);
    assert!(Face::parse(&other, true, 1, 1000).unwrap().outline(&other, 0, &[0.5, 1.0]).is_err());
    other[at + 4] = 0;
    assert!(Face::parse(&other, true, 1, 1000).unwrap().outline(&other, 0, &[0.5, 1.0]).is_ok());
}
