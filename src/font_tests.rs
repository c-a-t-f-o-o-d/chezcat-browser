//! Original geometric font fixtures. These bytes are authored here rather than
//! copied from an installed or downloaded font. Set CHEZCAT_FONT_FIXTURES to a
//! scratch folder to export the TTF/WOFF test faces for a local @font-face demo.
use super::*;

pub(super) fn put16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_be_bytes());
}
pub(super) fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
}
fn push16(bytes: &mut Vec<u8>, value: i16) {
    bytes.extend_from_slice(&value.to_be_bytes());
}

type Vertex = (i16, i16, bool);
fn simple(contours: &[Vec<Vertex>]) -> Vec<u8> {
    let points: Vec<_> = contours.iter().flatten().copied().collect();
    let mut bytes = Vec::new();
    push16(&mut bytes, contours.len() as i16);
    for value in [
        points.iter().map(|p| p.0).min().unwrap_or(0),
        points.iter().map(|p| p.1).min().unwrap_or(0),
        points.iter().map(|p| p.0).max().unwrap_or(0),
        points.iter().map(|p| p.1).max().unwrap_or(0),
    ] {
        push16(&mut bytes, value);
    }
    if contours.is_empty() {
        return bytes;
    }
    let mut end = 0usize;
    for contour in contours {
        end += contour.len();
        push16(&mut bytes, (end - 1) as i16);
    }
    push16(&mut bytes, 0); // No instructions.
    bytes.extend(points.iter().map(|p| u8::from(p.2)));
    for axis in 0..2 {
        let mut previous = 0;
        for &(x, y, _) in &points {
            let value = if axis == 0 { x } else { y };
            push16(&mut bytes, value - previous);
            previous = value;
        }
    }
    bytes
}
fn polygon(points: &[(i16, i16)]) -> Vec<Vertex> {
    points.iter().map(|&(x, y)| (x, y, true)).collect()
}

pub(super) fn tables() -> BTreeMap<[u8; 4], Vec<u8>> { tables_mapping(&[]) }

/// The glyphs also stand for further characters.
fn tables_mapping(more: &[(u32, u32)]) -> BTreeMap<[u8; 4], Vec<u8>> {
    let missing = simple(&[
        polygon(&[(40, 0), (40, 700), (640, 700), (640, 0)]),
        polygon(&[(150, 110), (530, 110), (530, 590), (150, 590)]),
    ]);
    let a = simple(&[
        polygon(&[
            (30, 0),
            (280, 700),
            (400, 700),
            (650, 0),
            (520, 0),
            (455, 200),
            (225, 200),
            (160, 0),
        ]),
        polygon(&[(265, 320), (415, 320), (340, 560)]),
    ]);
    let v = simple(&[polygon(&[
        (20, 700),
        (150, 700),
        (335, 150),
        (520, 700),
        (650, 700),
        (405, 0),
        (265, 0),
    ])]);
    let o = simple(&[
        vec![
            (50, 350, true),
            (50, 650, false),
            (300, 650, true),
            (550, 650, false),
            (550, 350, true),
            (550, 50, false),
            (300, 50, true),
            (50, 50, false),
        ],
        vec![
            (180, 350, true),
            (180, 180, false),
            (300, 180, true),
            (420, 180, false),
            (420, 350, true),
            (420, 520, false),
            (300, 520, true),
            (180, 520, false),
        ],
    ]);
    let accent = simple(&[polygon(&[(240, 740), (330, 900), (460, 900), (330, 740)])]);
    let mut composite = Vec::new();
    for value in [-1, 50, 50, 550, 900, 0x23, 4, 0, 0, 3, 5, 0, 0] {
        push16(&mut composite, value);
    }
    let symbol = simple(&[
        polygon(&[(50, 350), (350, 700), (650, 350), (350, 0)]),
        polygon(&[(230, 350), (350, 180), (470, 350), (350, 520)]),
    ]);
    let glyphs = [missing, Vec::new(), a, v, o, accent, composite, symbol];
    let mut glyf = Vec::new();
    let mut loca = Vec::new();
    for glyph in &glyphs {
        loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
        glyf.extend_from_slice(glyph);
        if glyf.len() % 2 != 0 {
            glyf.push(0);
        }
    }
    loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
    let mut head = vec![0u8; 54];
    put32(&mut head, 0, 0x00010000);
    put32(&mut head, 4, 0x00010000);
    put32(&mut head, 12, 0x5f0f3cf5);
    put16(&mut head, 18, 1000);
    put16(&mut head, 40, 650);
    put16(&mut head, 42, 900);
    put16(&mut head, 46, 8);
    put16(&mut head, 48, 2);
    put16(&mut head, 50, 1);
    let mut maxp = vec![0u8; 32];
    put32(&mut maxp, 0, 0x00010000);
    put16(&mut maxp, 4, glyphs.len() as u16);
    for (at, value) in [
        (6, 48),
        (8, 8),
        (10, 64),
        (12, 8),
        (14, 1),
        (28, 2),
        (30, 1),
    ] {
        put16(&mut maxp, at, value);
    }
    let mut hhea = vec![0u8; 36];
    put32(&mut hhea, 0, 0x00010000);
    for (at, value) in [
        (4, 900i16),
        (6, -200),
        (8, 100),
        (10, 700),
        (16, 700),
        (18, 1),
        (34, 8),
    ] {
        put16(&mut hhea, at, value as u16);
    }
    let mut hmtx = Vec::new();
    for advance in [700i16, 300, 680, 680, 600, 0, 600, 700] {
        push16(&mut hmtx, advance);
        push16(&mut hmtx, 0);
    }
    let mut mappings = vec![
        (32u32, 1u32),
        (65, 2),
        (86, 3),
        (111, 4),
        (233, 6),
        (0x1f600, 7),
    ];
    mappings.extend_from_slice(more);
    mappings.sort_unstable();
    let mut cmap = vec![0u8; 12 + 16 + mappings.len() * 12];
    put16(&mut cmap, 2, 1);
    put16(&mut cmap, 4, 3);
    put16(&mut cmap, 6, 10);
    put32(&mut cmap, 8, 12);
    put16(&mut cmap, 12, 12);
    put32(&mut cmap, 16, (16 + mappings.len() * 12) as u32);
    put32(&mut cmap, 24, mappings.len() as u32);
    for (index, &(code, glyph)) in mappings.iter().enumerate() {
        let at = 28 + index * 12;
        put32(&mut cmap, at, code);
        put32(&mut cmap, at + 4, code);
        put32(&mut cmap, at + 8, glyph);
    }
    let mut kern = vec![0u8; 24];
    put16(&mut kern, 2, 1);
    put16(&mut kern, 6, 20);
    put16(&mut kern, 8, 1);
    put16(&mut kern, 10, 1);
    put16(&mut kern, 12, 6);
    put16(&mut kern, 18, 2);
    put16(&mut kern, 20, 3);
    put16(&mut kern, 22, (-80i16) as u16);
    let names = [
        (1u16, "ChezCat Geometry"),
        (2, "Regular"),
        (4, "ChezCat Geometry"),
        (6, "ChezCatGeometry"),
    ];
    let mut name = vec![0u8; 6 + names.len() * 12];
    put16(&mut name, 2, names.len() as u16);
    put16(&mut name, 4, (6 + names.len() * 12) as u16);
    let mut strings = Vec::new();
    for (index, &(id, text)) in names.iter().enumerate() {
        let at = 6 + index * 12;
        let value: Vec<_> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        for (pos, item) in [
            (0, 3),
            (2, 1),
            (4, 0x409),
            (6, id),
            (8, value.len() as u16),
            (10, strings.len() as u16),
        ] {
            put16(&mut name, at + pos, item);
        }
        strings.extend(value);
    }
    name.extend(strings);
    let mut post = vec![0u8; 32];
    put32(&mut post, 0, 0x00030000);
    let mut os2 = vec![0u8; 96];
    for (at, value) in [
        (0, 4u16),
        (2, 600),
        (4, 400),
        (6, 5),
        (62, 0xc0),
        (64, 32),
        (66, 0xffff),
        (68, 900),
        (70, (-200i16) as u16),
        (72, 100),
        (74, 900),
        (76, 200),
        (86, 500),
        (88, 700),
        (92, 32),
        (94, 2),
    ] {
        put16(&mut os2, at, value);
    }
    put32(&mut os2, 42, 1);
    BTreeMap::from([
        (*b"head", head),
        (*b"maxp", maxp),
        (*b"hhea", hhea),
        (*b"hmtx", hmtx),
        (*b"loca", loca),
        (*b"glyf", glyf),
        (*b"cmap", cmap),
        (*b"kern", kern),
        (*b"name", name),
        (*b"post", post),
        (*b"OS/2", os2),
    ])
}

/// The test font with sequences. A with U+FE00 looks like V.
pub(crate) fn sequence_fixture(math: bool) -> Vec<u8> {
    let mut all = tables();
    if math { all.insert(*b"MATH", math_table()); }
    cmap::tests::fixture_sequences(all)
}

pub(crate) fn positive_boundary_fixture() -> Vec<u8> {
    let mut data = tables();
    let cmap = data.get_mut(b"cmap").unwrap();
    put32(cmap, 28, 46); // Reuse the space outline/advance for a test period.
    put32(cmap, 32, 46);
    let kern = data.get_mut(b"kern").unwrap();
    put16(kern, 20, 1); // A followed by a period has positive kerning.
    put16(kern, 22, 100);
    sfnt(data)
}

pub(super) fn sfnt(tables: BTreeMap<[u8; 4], Vec<u8>>) -> Vec<u8> {
    let n = tables.len();
    let mut out = vec![0u8; 12 + n * 16];
    put32(&mut out, 0, 0x00010000);
    put16(&mut out, 4, u16::try_from(n).unwrap());
    let power = 1usize << n.ilog2();
    put16(&mut out, 6, u16::try_from(power * 16).unwrap());
    put16(&mut out, 8, u16::try_from(power.ilog2()).unwrap());
    put16(&mut out, 10, u16::try_from(n * 16 - power * 16).unwrap());
    let mut head = None;
    for (index, (tag, data)) in tables.into_iter().enumerate() {
        let at = 12 + index * 16;
        let start = out.len();
        out[at..at + 4].copy_from_slice(&tag);
        put32(&mut out, at + 4, checksum(&data, &tag == b"head"));
        put32(&mut out, at + 8, start as u32);
        put32(&mut out, at + 12, data.len() as u32);
        if &tag == b"head" {
            head = Some(start);
        }
        out.extend(data);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
    }
    if let Some(head) = head {
        let adjustment = 0xb1b0afbau32.wrapping_sub(checksum(&out, false));
        put32(&mut out, head + 8, adjustment);
    }
    out
}

pub(crate) fn fixture_font() -> Vec<u8> {
    sfnt(tables())
}

pub(crate) fn fixture_font_mapping(more: &[(u32, u32)]) -> Vec<u8> {
    sfnt(tables_mapping(more))
}

/// The font with more tables, such as rules for its glyphs.
pub(crate) fn fixture_font_with(more: &[(u32, u32)], tables: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> {
    let mut all = tables_mapping(more);
    all.extend(tables);
    sfnt(all)
}

/// Other measures, a place on the axes and the text form of signs belong to a
/// font and not to its file.
#[test]
fn a_font_that_crosses_keeps_what_differs_from_its_file() {
    let sent = |font: &Font| {
        let sealed = crate::wire::across_line(crate::loader::numbered::Side::new(), font.sealed());
        assert!(sealed.read.get().is_none() && sealed.size() == font.size(), "only the file crosses");
        sealed.opened().unwrap()
    };
    let same = |one: &Font, two: &Font| (1..5).all(|glyph| one.advance(glyph, 20.0) == two.advance(glyph, 20.0)
        && one.rasterize(glyph, 20.0).unwrap().coverage == two.rasterize(glyph, 20.0).unwrap().coverage)
        && (0..3).all(|line| one.own_line(line) == two.own_line(line)) && one.place() == two.place();
    let plain = Arc::new(Font::parse(&variable_fixture()).unwrap());
    let heavy = Arc::new(plain.instance(&[(*b"wght", 900.0)]).unwrap());
    let measured = heavy.measured(1.5, [Some(0.5), None, Some(0.25)]);
    for font in [&plain, &heavy, &measured] { assert!(same(font, &sent(font)) && font.file() != sent(font).file()); }
    assert!(!same(&plain, &sent(&heavy)) && !same(&heavy, &sent(&measured)));
    let signs = Font::parse(&fixture_font_with(&[], super::one_document())).unwrap();
    assert!(sent(&signs).documents.is_some() && sent(&signs.without_colors()).documents.is_none());
    // A place that the axes do not have, and a file that is cut.
    let refused = |change: &dyn Fn(&mut Sealed)| {
        let mut sealed = Sealed { file: heavy.bytes.clone(), directory: 0, units: 1000.0, lines: [None; 3], place: heavy.place().to_vec(), uncolored: false, read: OnceLock::new() };
        change(&mut sealed);
        Arc::new(sealed).opened().is_none()
    };
    assert!(!refused(&|_| {}) && refused(&|font| font.place.push(0)) && refused(&|font| font.directory = usize::MAX - 3) && refused(&|font| font.file = font.file[..40].into()));
}

pub(super) fn woff_from_sfnt(font: &[u8]) -> Vec<u8> {
    let n = usize::from(u16_at(font, 4).unwrap());
    let mut out = vec![0u8; 44 + n * 20];
    out[..4].copy_from_slice(b"wOFF");
    put32(&mut out, 4, 0x00010000);
    put16(&mut out, 12, n as u16);
    put32(&mut out, 16, font.len() as u32);
    put16(&mut out, 20, 1);
    for index in 0..n {
        let source = 12 + index * 16;
        let target = 44 + index * 20;
        let start = u32_at(font, source + 8).unwrap() as usize;
        let len = u32_at(font, source + 12).unwrap() as usize;
        let offset = out.len();
        out[target..target + 4].copy_from_slice(&font[source..source + 4]);
        put32(&mut out, target + 4, offset as u32);
        put32(&mut out, target + 8, len as u32);
        put32(&mut out, target + 12, len as u32);
        put32(&mut out, target + 16, u32_at(font, source + 4).unwrap());
        out.extend_from_slice(&font[start..start + len]);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
    }
    let len = out.len();
    put32(&mut out, 8, len as u32);
    out
}

pub(crate) fn fixture_woff() -> Vec<u8> {
    woff_from_sfnt(&fixture_font())
}

fn tables_with_directory_count(count: usize) -> BTreeMap<[u8; 4], Vec<u8>> {
    let mut data = tables();
    assert!(count >= data.len());
    // Original custom tables use distinct printable, uppercase tags and a
    // four-byte payload. BTreeMap keeps the actual directory in tag order.
    for index in 0..count - data.len() {
        let tag: [u8; 4] = format!("X{index:03X}").as_bytes().try_into().unwrap();
        assert!(data.insert(tag, (index as u32).to_be_bytes().to_vec()).is_none());
    }
    data
}

#[test]
fn font_directory_capacity_restores_glyphs_and_search_fields_above_256() {
    let baseline = Font::parse(&fixture_font()).unwrap();
    let expected_raster = baseline.rasterize(2, 37.0).unwrap();
    for (count, search_fields) in [(257, [4096, 8, 16]), (4095, [32768, 11, 32752])] {
        let ttf = sfnt(tables_with_directory_count(count));
        let woff = woff_from_sfnt(&ttf);
        let restored = decode_woff(&woff).unwrap();
        assert_eq!(restored, ttf, "All tables survive WOFF reconstruction at {count}");
        assert_eq!(u16_at(&restored, 4).unwrap(), count as u16);
        for (index, expected) in search_fields.into_iter().enumerate() {
            assert_eq!(u16_at(&restored, 6 + index * 2).unwrap(), expected);
        }
        for encoded in [&ttf, &woff] {
            let font = Font::parse(encoded).unwrap();
            assert_eq!(font.glyph_index('A'), 2);
            assert_eq!(font.glyph_index('😀'), 7);
            assert!((font.advance(2, 20.0) - 13.6).abs() < 0.001);
            assert!((font.kerning(2, 3, 20.0) + 1.6).abs() < 0.001);
            assert_eq!(font.metrics(20.0).ascent, 18.0);
            let raster = font.rasterize(2, 37.0).unwrap();
            assert_eq!((raster.left, raster.top, raster.width, raster.height),
                (expected_raster.left, expected_raster.top, expected_raster.width, expected_raster.height));
            assert_eq!(raster.coverage, expected_raster.coverage);
        }
    }
}

#[test]
fn font_directory_capacity_rejects_unrepresentable_search_fields_before_expansion() {
    let ttf = sfnt(tables_with_directory_count(4095));
    let woff = woff_from_sfnt(&ttf);
    for count in [0, 4096, u16::MAX] {
        let expected = if count == 0 { "at least one table" } else { "sfnt search fields" };
        // These counts cannot describe a reconstructable sfnt search header;
        // reject that representation before reserving a declared directory.
        let mut invalid_ttf = ttf.clone();
        put16(&mut invalid_ttf, 4, count);
        assert!(Font::parse(&invalid_ttf).unwrap_err().contains(expected));
        let mut invalid_woff = woff.clone();
        put16(&mut invalid_woff, 12, count);
        assert!(Font::parse(&invalid_woff).unwrap_err().contains(expected));
    }
}

#[test]
fn font_directory_capacity_keeps_late_sfnt_record_validation() {
    let count = 4095;
    let original = sfnt(tables_with_directory_count(count));
    let directory_end = 12 + count * 16;
    assert!(Font::parse(&original[..directory_end - 1]).unwrap_err().contains("Truncated font data"));
    let last = 12 + (count - 1) * 16;
    for (at, value, expected) in [
        (last, u32_at(&original, 12).unwrap(), "Invalid or duplicate TrueType table"),
        (last + 8, u32::MAX, "Truncated font data"),
        (last + 8, u32_at(&original, last + 8).unwrap() - 1, "Invalid or duplicate TrueType table"),
        (last + 8, u32_at(&original, 20).unwrap(), "Overlapping TrueType tables"),
        (last + 12, u32::MAX, "Truncated font data"),
    ] {
        let mut invalid = original.clone();
        put32(&mut invalid, at, value);
        assert!(Font::parse(&invalid).unwrap_err().contains(expected), "offset={at}: {expected}");
    }
}

#[test]
fn font_directory_capacity_keeps_late_woff_extent_order_and_checksum_validation() {
    let count = 4095;
    let original = woff_from_sfnt(&sfnt(tables_with_directory_count(count)));
    let last = 44 + (count - 1) * 20;
    for (at, value, expected) in [
        (last, u32_at(&original, 44).unwrap(), "Invalid WOFF table directory"),
        (last, u32::from_be_bytes(*b"AAAA"), "Invalid WOFF table directory"),
        (last + 4, u32::MAX & !3, "Truncated font data"),
        (last + 4, u32_at(&original, last + 4).unwrap() - 1, "Invalid WOFF table directory"),
        (last + 4, u32_at(&original, 48).unwrap(), "Overlapping WOFF blocks"),
        (last + 8, u32_at(&original, last + 12).unwrap() + 1, "Invalid WOFF table directory"),
        (last + 16, u32_at(&original, last + 16).unwrap() ^ 1, "WOFF table checksum"),
    ] {
        let mut invalid = original.clone();
        put32(&mut invalid, at, value);
        assert!(Font::parse(&invalid).unwrap_err().contains(expected), "offset={at}: {expected}");
    }
    let directory_end = 44 + count * 20;
    let mut truncated = original[..directory_end - 1].to_vec();
    let len = truncated.len();
    put32(&mut truncated, 8, len as u32);
    assert!(Font::parse(&truncated).unwrap_err().contains("Truncated font data"));
}

#[test]
fn font_directory_capacity_keeps_font_byte_admission_and_decoded_size_validation() {
    assert!(Font::parse(&vec![0; MAX_FONT_BYTES + 1]).unwrap_err().contains("16 MiB limit"));
    let original = woff_from_sfnt(&sfnt(tables_with_directory_count(257)));
    for (size, expected) in [
        ((MAX_FONT_BYTES + 4) as u32, "16 MiB limit"),
        (u32_at(&original, 16).unwrap() + 4, "totalSfntSize"),
    ] {
        let mut invalid = original.clone();
        put32(&mut invalid, 16, size);
        assert!(Font::parse(&invalid).unwrap_err().contains(expected));
    }
}

#[test]
fn font_directory_capacity_preserves_existing_required_table_and_raw_header_behavior() {
    let mut stored_fields = sfnt(tables_with_directory_count(257));
    stored_fields[6..12].fill(0xff);
    // The raw reader derives admissibility from numTables and continues to
    // ignore the stored optimization fields rather than trusting or using them.
    assert_eq!(Font::parse(&stored_fields).unwrap().glyph_index('A'), 2);
    let mut missing = tables_with_directory_count(4095);
    missing.remove(b"head");
    assert!(Font::parse(&sfnt(missing)).unwrap_err().contains("Missing TrueType head table"));
    // An empty table of axes leaves a font without any.
    let mut variable = tables_with_directory_count(4095);
    variable.remove(b"X000");
    variable.insert(*b"fvar", Vec::new());
    assert_eq!(Font::parse(&sfnt(variable)).unwrap().axis(b"wght"), None);
}

/// A zlib stream of one zero byte and copies of 258 bytes of it.
fn packed_zeros(copies: usize) -> Vec<u8> {
    let mut bits = vec![true, true, false];
    // The fixed codes of byte 0, length 258 with distance 1, and the end.
    bits.extend([0, 0, 1, 1, 0, 0, 0, 0].map(|bit| bit == 1));
    for _ in 0..copies { bits.extend([1, 1, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0].map(|bit| bit == 1)); }
    bits.extend([false; 7]);
    let mut out = vec![0x78, 1];
    out.extend(bits.chunks(8).map(|bits| bits.iter().enumerate().map(|(at, bit)| u8::from(*bit) << at).sum::<u8>()));
    out.extend((((1 + 258 * copies) as u32) << 16 | 1).to_be_bytes());
    out
}

#[test]
fn woff_restores_literal_and_compressed_tables() {
    let mut all = tables();
    all.insert(*b"ZERO", vec![0; 1 + 258 * 9]);
    let source = sfnt(all);
    let mut woff = woff_from_sfnt(&source);
    let record = (0..12).map(|index| 44 + 20 * index).find(|at| woff[*at..].starts_with(b"ZERO")).unwrap();
    let place = u32_at(&woff, record + 4).unwrap() as usize;
    let packed = packed_zeros(9);
    woff[place..place + packed.len()].copy_from_slice(&packed);
    put32(&mut woff, record + 8, packed.len() as u32);
    // One table is compressed, and the other ones are literal.
    assert_eq!(decode_woff(&woff).unwrap(), source);
    assert_eq!(Font::parse(&woff).unwrap().glyph_index('A'), 2);
    for (at, value, expected) in [
        (record + 8, packed.len() as u32 - 4, ""),
        (record + 12, 2 + 258 * 9, ""),
        (record + 12, 258 * 9, ""),
        (record + 16, 1, "checksum"),
        (place, 0x7802_0000, ""),
        (place + 4, u32::MAX, ""),
    ] {
        let mut wrong = woff.clone();
        put32(&mut wrong, at, value);
        let error = Font::parse(&wrong).unwrap_err();
        assert!(error.contains(expected), "{at}: {error}");
    }
    // A literal table is not decompressed, also when it looks like a stream.
    let mut all = tables();
    all.insert(*b"ZERO", packed.clone());
    let source = sfnt(all);
    assert_eq!(decode_woff(&woff_from_sfnt(&source)).unwrap(), source);
}

#[test]
fn original_ttf_and_woff_share_unicode_advances_and_rasters() {
    let ttf = fixture_font();
    let woff = fixture_woff();
    let a = Font::parse(&ttf).unwrap();
    let b = Font::parse(&woff).unwrap();
    assert_eq!(a.glyph_index('A'), 2);
    assert_eq!(a.glyph_index('😀'), 7);
    assert_eq!(a.glyph_index('z'), 0);
    assert!((a.advance(a.glyph_index('A'), 20.0) - 13.6).abs() < 0.001);
    assert!((a.kerning(2, 3, 20.0) + 1.6).abs() < 0.001);
    assert_eq!(a.metrics(20.0).ascent, 18.0);
    assert_eq!(a.metrics(20.0).descent, 4.0);
    assert_eq!(a.metrics(20.0).line_gap, 2.0);
    let space = a.rasterize(a.glyph_index(' '), 20.0).unwrap();
    assert!(space.coverage.is_empty());
    assert_eq!(space.advance, 6.0);
    for character in ['A', 'V', 'o', 'é', '😀'] {
        let one = a.rasterize(a.glyph_index(character), 37.0).unwrap();
        let two = b.rasterize(b.glyph_index(character), 37.0).unwrap();
        assert_eq!(
            (one.left, one.top, one.width, one.height),
            (two.left, two.top, two.width, two.height)
        );
        assert_eq!(one.coverage, two.coverage);
        assert!(one.coverage.iter().any(|&value| value > 0 && value < 255));
    }
    if let Some(folder) = std::env::var_os("CHEZCAT_FONT_FIXTURES") {
        let folder = std::path::PathBuf::from(folder);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("chezcat-geometry.ttf"), ttf).unwrap();
        std::fs::write(folder.join("chezcat-geometry.woff"), woff).unwrap();
    }
}

#[test]
fn quadratic_holes_and_composite_accents_preserve_outline_geometry() {
    let font = Font::parse(&fixture_font()).unwrap();
    let o = font.rasterize(font.glyph_index('o'), 100.0).unwrap();
    let x = (30 - o.left) as usize;
    let y = (-35 - o.top) as usize;
    assert_eq!(
        o.coverage[y * o.width + x],
        0,
        "the opposite-winding inner contour stays empty"
    );
    assert!(o.coverage.contains(&255));
    let accented = font.rasterize(font.glyph_index('é'), 100.0).unwrap();
    assert!(
        accented.top < o.top - 15,
        "accent component appears above the base curve"
    );
    for row in 0..o.height {
        for col in 0..o.width {
            let target_y = (o.top + row as i32 - accented.top) as usize;
            let target_x = (o.left + col as i32 - accented.left) as usize;
            assert_eq!(
                o.coverage[row * o.width + col],
                accented.coverage[target_y * accented.width + target_x]
            );
        }
    }
}

#[test]
fn cmap_four_supports_delta_and_glyph_array_mappings() {
    let mut data = vec![0u8; 12 + 16 + 3 * 8 + 2];
    put16(&mut data, 2, 1);
    put16(&mut data, 4, 3);
    put16(&mut data, 6, 1);
    put32(&mut data, 8, 12);
    let sub = &mut data[12..];
    put16(sub, 0, 4);
    let len = sub.len();
    put16(sub, 2, len as u16);
    put16(sub, 6, 6);
    for (i, end) in [65u16, 86, 65535].into_iter().enumerate() {
        put16(sub, 14 + i * 2, end);
        put16(sub, 22 + i * 2, end);
    }
    put16(sub, 28, (2u16).wrapping_sub(65));
    put16(sub, 30, 1);
    put16(sub, 32, 1);
    put16(sub, 36, 4); // Field at36 plus4 reaches first glyph word.
    put16(sub, 40, 2); // Apply delta1 -> glyph3.
    let mut font_tables = tables();
    font_tables.insert(*b"cmap", data);
    let font = Font::parse(&sfnt(font_tables)).unwrap();
    assert_eq!(font.glyph_index('A'), 2);
    assert_eq!(font.glyph_index('V'), 3);
    assert_eq!(font.glyph_index('😀'), 0);
}

fn cmap_record(data: &mut [u8], index: usize, platform: u16, encoding: u16, offset: usize) {
    let at = 4 + index * 8;
    put16(data, at, platform);
    put16(data, at + 2, encoding);
    put32(data, at + 4, u32::try_from(offset).unwrap());
}

// Synthetic parser-capacity fixtures: unsupported encoding IDs fill the
// directory. These are not claims that every ID is a registered cmap encoding.
fn cmap_records(count: usize, subtable: &[u8]) -> Vec<u8> {
    assert!((1..=usize::from(u16::MAX)).contains(&count));
    let directory_end = 4 + count * 8;
    let mut data = vec![0; directory_end];
    put16(&mut data, 2, count as u16);
    for index in 0..count {
        cmap_record(&mut data, index, 1, index as u16, directory_end);
    }
    cmap_record(&mut data, count - 1, 3, 10, directory_end);
    data.extend_from_slice(subtable);
    data
}

fn cmap_a_mapping(format: u16, glyph: u16) -> Vec<u8> {
    if format == 12 {
        let mut data = vec![0; 28];
        put16(&mut data, 0, 12);
        put32(&mut data, 4, 28);
        put32(&mut data, 12, 1);
        put32(&mut data, 16, 65);
        put32(&mut data, 20, 65);
        put32(&mut data, 24, u32::from(glyph));
        data
    } else {
        assert_eq!(format, 4);
        let mut data = vec![0; 32];
        put16(&mut data, 0, 4);
        put16(&mut data, 2, 32);
        put16(&mut data, 6, 4);
        put16(&mut data, 8, 4);
        put16(&mut data, 10, 1);
        for (at, value) in [(14, 65), (16, u16::MAX), (20, 65), (22, u16::MAX),
                            (24, glyph.wrapping_sub(65)), (26, 1)] {
            put16(&mut data, at, value);
        }
        data
    }
}

#[test]
fn cmap_metadata_record_capacity_reaches_the_tail_and_full_u16_count() {
    for count in [257, usize::from(u16::MAX)] {
        let mut font_tables = tables();
        let subtable = font_tables[b"cmap"][12..].to_vec();
        font_tables.insert(*b"cmap", cmap_records(count, &subtable));
        let font = Font::parse(&sfnt(font_tables)).unwrap();
        assert_eq!(font.glyph_index('A'), 2);
        assert_eq!(font.glyph_index('😀'), 7);
        assert!((font.advance(font.glyph_index('A'), 20.0) - 13.6).abs() < 0.001);
    }
}

#[test]
fn cmap_metadata_record_capacity_preserves_format_platform_and_offset_preference() {
    // Deliberately vary record order to cover the existing parser's selection
    // behavior; this does not add directory-order conformance requirements.
    for (later_format, first_platform, last_platform, higher_offset_first, expected) in [
        (4, 0, 3, false, 2),  // Format 12 precedes platform preference.
        (12, 3, 0, false, 3), // The Unicode platform precedes platform 3.
        (12, 0, 3, false, 2),
        (12, 0, 0, true, 3),  // Equal format/platform prefer the higher offset.
    ] {
        let first_offset = 4 + 257 * 8;
        let mut data = cmap_records(257, &cmap_a_mapping(12, 2));
        let later_offset = data.len();
        data.extend_from_slice(&cmap_a_mapping(later_format, 3));
        let (first, last) = if higher_offset_first {
            (later_offset, first_offset)
        } else {
            (first_offset, later_offset)
        };
        cmap_record(&mut data, 0, first_platform, if first_platform == 0 { 6 } else { 10 }, first);
        cmap_record(&mut data, 256, last_platform, if last_platform == 0 { 4 } else { 10 }, last);
        let mut font_tables = tables();
        font_tables.insert(*b"cmap", data);
        let font = Font::parse(&sfnt(font_tables)).unwrap();
        assert_eq!(font.glyph_index('A'), expected);
    }
}

#[test]
fn cmap_metadata_record_capacity_keeps_directory_and_selected_tail_validation() {
    let directory_end = 4 + 257 * 8;
    let mut data = cmap_records(257, &cmap_a_mapping(12, 2));
    cmap_record(&mut data, 0, 0, 4, directory_end);
    assert!(cmap::read(&data[..directory_end - 1], 0).unwrap_err().contains("Truncated font data"));

    let mut invalid_offset = data.clone();
    cmap_record(&mut invalid_offset, 256, 3, 10, data.len());
    // A record that leads out of the table is passed over for the other one.
    assert!(cmap::read(&invalid_offset, 0).is_ok());
    cmap_record(&mut invalid_offset, 0, 1, 0, directory_end);
    assert!(cmap::read(&invalid_offset, 0).unwrap_err().contains("Truncated font data"));

    let invalid_tail = data.len();
    let mut selected = cmap_a_mapping(12, 3);
    put16(&mut selected, 2, 1); // Reserved field in the selected format-12 table.
    data.extend_from_slice(&selected);
    cmap_record(&mut data, 256, 3, 10, invalid_tail);
    assert!(cmap::read(&data, 0).is_ok());
    cmap_record(&mut data, 0, 1, 0, directory_end);
    assert!(cmap::read(&data, 0).unwrap_err().contains("Invalid cmap format 12 groups"));

    put16(&mut data, 2, 0);
    assert!(cmap::read(&data, 0).is_err());
}

fn cmap_with_many_groups(count: usize) -> Vec<u8> {
    assert!((65_537..=100_000).contains(&count));
    let mut data = vec![0; 28 + count * 12];
    put16(&mut data, 2, 1);
    cmap_record(&mut data, 0, 3, 10, 12);
    put16(&mut data, 12, 12);
    put32(&mut data, 16, (16 + count * 12) as u32);
    put32(&mut data, 24, count as u32);
    for index in 0..count - 2 {
        // Skip surrogate code points, while keeping distinct scalar aliases
        // for the fixture's small original glyph set.
        let code = index as u32 + if index >= 0xd800 { 0x800 } else { 0 };
        let glyph = match code {
            86 => 3,
            111 => 4,
            233 => 6,
            _ => 2,
        };
        let at = 28 + index * 12;
        put32(&mut data, at, code);
        put32(&mut data, at + 4, code);
        put32(&mut data, at + 8, glyph);
    }
    // A sequential mapping and a final Unicode scalar beyond the old count.
    let at = 28 + (count - 2) * 12;
    put32(&mut data, at, 0x1f600);
    put32(&mut data, at + 4, 0x1f601);
    put32(&mut data, at + 8, 6);
    put32(&mut data, at + 12, 0x10ffff);
    put32(&mut data, at + 16, 0x10ffff);
    put32(&mut data, at + 20, 3);
    data
}

fn font_with_cmap(cmap: Vec<u8>) -> Vec<u8> {
    let mut font_tables = tables();
    font_tables.insert(*b"cmap", cmap);
    sfnt(font_tables)
}

#[test]
fn cmap_group_capacity_positive_tail_mapping_and_real_pixels_in_ttf_and_woff() {
    let baseline = Font::parse(&fixture_font()).unwrap();
    let ttf = font_with_cmap(cmap_with_many_groups(65_537));
    let woff = woff_from_sfnt(&ttf);
    for encoded in [&ttf, &woff] {
        let font = Font::parse(encoded).unwrap();
        for (character, glyph) in [('A', 2), ('V', 3), ('é', 6), ('😀', 6), ('😁', 7), ('\u{10ffff}', 3)] {
            assert_eq!(font.glyph_index(character), glyph);
            assert_eq!(font.advance(glyph, 37.0), baseline.advance(glyph, 37.0));
            let actual = font.rasterize(font.glyph_index(character), 37.0).unwrap();
            let expected = baseline.rasterize(glyph, 37.0).unwrap();
            assert!(actual.coverage.iter().any(|&pixel| pixel != 0));
            assert_eq!((actual.left, actual.top, actual.width, actual.height),
                (expected.left, expected.top, expected.width, expected.height));
            assert_eq!(actual.coverage, expected.coverage);
        }
        assert_eq!(font.glyph_index('\u{1f602}'), 0);
        assert_eq!(font.glyph_index('\u{10fffe}'), 0);
        assert_eq!(font.kerning(2, 3, 37.0), baseline.kerning(2, 3, 37.0));
    }
}

#[test]
fn cmap_group_capacity_positive_selected_offset_and_owned_source_lifetime() {
    let bulk = cmap_with_many_groups(100_000);
    let mut cmap = cmap_records(2, &cmap_a_mapping(12, 3));
    let selected = cmap.len();
    cmap_record(&mut cmap, 0, 3, 10, 20);
    cmap_record(&mut cmap, 1, 0, 4, selected);
    cmap.extend_from_slice(&bulk[12..]);
    let ttf = font_with_cmap(cmap);
    let woff = woff_from_sfnt(&ttf);
    for mut encoded in [ttf, woff] {
        let font = Font::parse(&encoded).unwrap();
        // The validated range must refer to the retained sfnt, not the caller's
        // temporary buffer or a WOFF transport offset.
        encoded.fill(0);
        drop(encoded);
        assert_eq!(font.glyph_index('A'), 2);
        assert_eq!(font.glyph_index('\u{10800}'), 2);
        assert_eq!(font.glyph_index('😁'), 7);
        assert_eq!(font.glyph_index('\u{10ffff}'), 3);
        assert!(font.rasterize(font.glyph_index('😁'), 37.0).unwrap()
            .coverage.iter().any(|&pixel| pixel != 0));
    }
}

#[test]
fn cmap_group_capacity_keeps_late_range_and_glyph_validation() {
    let original = cmap_with_many_groups(65_537);
    let tail = original.len() - 12;
    for (start, end, glyph) in [
        (0x10ffff, 0x10fffe, 3), // Reversed range.
        (0x10ffff, 0x110000, 3), // Outside the Unicode address space.
        (0x1f601, 0x1f601, 3),   // Overlap with the preceding range.
        (65, 65, 3),            // Out of order.
        (0x10fffe, 0x10ffff, 0xffff), // Glyph range exceeds u16.
        (0x10ffff, 0x10ffff, u32::MAX),
    ] {
        let mut invalid = original.clone();
        put32(&mut invalid, tail, start);
        put32(&mut invalid, tail + 4, end);
        put32(&mut invalid, tail + 8, glyph);
        assert!(Font::parse(&font_with_cmap(invalid)).unwrap_err()
            .contains("Invalid cmap format 12 range"));
    }
}

#[test]
fn cmap_group_capacity_keeps_record_extent_and_reserved_checks() {
    let original = cmap_with_many_groups(65_537);
    let mut truncated = original.clone();
    truncated.pop();
    assert!(Font::parse(&font_with_cmap(truncated)).unwrap_err().contains("Truncated font data"));

    let mut short_subtable = original.clone();
    let declared = u32_at(&short_subtable, 16).unwrap();
    put32(&mut short_subtable, 16, declared - 12);
    assert!(Font::parse(&font_with_cmap(short_subtable)).unwrap_err().contains("Truncated font data"));

    let mut huge_count = original.clone();
    put32(&mut huge_count, 24, u32::MAX);
    assert!(Font::parse(&font_with_cmap(huge_count)).unwrap_err().contains("Truncated font data"));

    let mut reserved = original;
    put16(&mut reserved, 14, 1);
    assert!(Font::parse(&font_with_cmap(reserved)).unwrap_err()
        .contains("Invalid cmap format 12 groups"));
}

#[test]
fn cmap_group_capacity_keeps_empty_gaps_and_missing_glyph_fallback() {
    let mut empty = cmap_records(1, &cmap_a_mapping(12, 2));
    put32(&mut empty, 24, 0);
    let font = Font::parse(&font_with_cmap(empty)).unwrap();
    assert_eq!(font.glyph_index('A'), 0);
    assert_eq!(font.glyph_index('\u{10ffff}'), 0);

    let mut short = cmap_records(1, &cmap_a_mapping(12, 6));
    put32(&mut short, 32, 68); // A..D maps to 6..9; this font has glyphs 0..7.
    let font = Font::parse(&font_with_cmap(short)).unwrap();
    for (character, glyph) in [('@', 0), ('A', 6), ('B', 7), ('C', 0), ('D', 0), ('E', 0)] {
        assert_eq!(font.glyph_index(character), glyph);
    }
}

fn kern_subtable(pairs: &[(u32, i16)], override_existing: bool) -> Vec<u8> {
    assert!(pairs.len() <= usize::from(u16::MAX));
    let mut data = vec![0; 14 + pairs.len() * 6];
    let len = data.len();
    put16(&mut data, 2, len as u16);
    put16(&mut data, 4, if override_existing { 9 } else { 1 });
    put16(&mut data, 6, pairs.len() as u16);
    if !pairs.is_empty() {
        let power = 1usize << pairs.len().ilog2();
        put16(&mut data, 8, (power * 6) as u16);
        put16(&mut data, 10, power.ilog2() as u16);
        put16(&mut data, 12, ((pairs.len() - power) * 6) as u16);
    }
    for (index, &(key, value)) in pairs.iter().enumerate() {
        put32(&mut data, 14 + index * 6, key);
        put16(&mut data, 18 + index * 6, value as u16);
    }
    data
}

fn repeated_kern_subtables(subtable: &[u8], count: usize) -> Vec<u8> {
    assert!(count <= usize::from(u16::MAX));
    let mut data = vec![0; 4];
    put16(&mut data, 2, count as u16);
    for _ in 0..count {
        data.extend_from_slice(subtable);
    }
    data
}

#[test]
fn kern_metadata_record_capacity_keeps_late_additive_and_override_metrics() {
    let key = 0x0002_0003;
    let subtable = kern_subtable(&[(key, -1)], false);
    let mut data = repeated_kern_subtables(&subtable, 65);
    for expected in [-65.0, -7.0, -4.0] {
        let mut font_tables = tables();
        font_tables.insert(*b"kern", data.clone());
        let font = Font::parse(&sfnt(font_tables)).unwrap();
        assert_eq!(font.kerning(2, 3, 250.0), expected / 4.0);
        if expected == -65.0 {
            // The 65th subtable replaces all earlier contributions.
            let last = 4 + 64 * subtable.len();
            data[last..].copy_from_slice(&kern_subtable(&[(key, -7)], true));
        } else if expected == -7.0 {
            put16(&mut data, 2, 66);
            data.extend_from_slice(&kern_subtable(&[(key, 3)], false));
        }
    }
}

#[test]
fn kern_metadata_record_capacity_full_u16_count_keeps_i32_extremes() {
    let key = 0x0002_0003;
    for (value, expected) in [(i16::MIN, -2_147_450_880), (i16::MAX, 2_147_385_345)] {
        let data = repeated_kern_subtables(&kern_subtable(&[(key, value)], false), usize::from(u16::MAX));
        assert_eq!(kern::read(&data).unwrap().pairs(), vec![(key, expected)]);
    }
}

#[test]
fn kern_metadata_record_capacity_full_count_skips_unknown_formats_with_input_progress() {
    let mut subtable = vec![0; 6];
    put16(&mut subtable, 2, 6);
    put16(&mut subtable, 4, 0x0100);
    let data = repeated_kern_subtables(&subtable, usize::from(u16::MAX));
    assert!(kern::read(&data).unwrap().pairs().is_empty());
    assert!(kern::read(&data[..data.len() - 1]).unwrap_err().contains("Truncated font data"));
}

#[test]
fn kern_metadata_record_capacity_keeps_late_length_truncation_and_pair_order_checks() {
    let subtable = kern_subtable(&[(0x0002_0003, -1)], false);
    let data = repeated_kern_subtables(&subtable, 65);
    assert!(kern::read(&data[..data.len() - 1]).unwrap_err().contains("Truncated font data"));
    let mut invalid_length = data.clone();
    put16(&mut invalid_length, 4 + 64 * subtable.len() + 2, 0);
    assert!(kern::read(&invalid_length).unwrap_err().contains("Invalid kerning subtable length"));

    let mut unsorted = data[..4 + 64 * subtable.len()].to_vec();
    unsorted.extend_from_slice(&kern_subtable(&[(0x0002_0003, -1), (0x0002_0002, -1)], false));
    assert!(kern::read(&unsorted).unwrap_err().contains("Unsorted kerning pairs"));
}

#[test]
fn kern_metadata_record_capacity_retains_the_aggregate_pair_budget() {
    let pairs: Vec<_> = (0..1024).map(|key| (key, -1)).collect();
    let mut data = repeated_kern_subtables(&kern_subtable(&pairs, false), 256);
    let found = kern::read(&data).unwrap().pairs();
    assert_eq!(found.len(), 1024);
    assert_eq!(found.first(), Some(&(0, -256)));
    assert_eq!(found.last(), Some(&(1023, -256)));
    put16(&mut data, 2, 257);
    data.extend_from_slice(&kern_subtable(&[(0, -1)], false));
    assert!(kern::read(&data).unwrap_err().contains("Kerning pairs exceed their limit"));
}

#[test]
fn legacy_large_kern_wrap_is_checked_against_the_actual_table() {
    let count = 10_921usize;
    let len = 14 + count * 6;
    let mut data = vec![0; 4 + len];
    put16(&mut data, 2, 1);
    put16(&mut data, 6, len as u16);
    put16(&mut data, 8, 1);
    put16(&mut data, 10, count as u16);
    for index in 0..count {
        put32(&mut data, 18 + index * 6, index as u32);
        put16(&mut data, 22 + index * 6, (-7i16) as u16);
    }
    let pairs = kern::read(&data).unwrap().pairs();
    assert_eq!(pairs.len(), count);
    assert_eq!(pairs.last(), Some(&((count - 1) as u32, -7)));
    assert!(kern::read(&data[..data.len() - 1]).is_err());
    put16(&mut data, 6, (len - 2) as u16);
    assert!(kern::read(&data).is_err());
}

#[test]
fn malformed_tables_and_composite_cycles_fail_without_panics() {
    let original = fixture_font();
    for len in (0..original.len()).step_by(17) {
        assert!(Font::parse(&original[..len]).is_err());
    }
    let mut duplicate = original.clone();
    duplicate[28..32].copy_from_slice(&original[12..16]);
    assert!(Font::parse(&duplicate).is_err());
    let mut bad = tables();
    put32(bad.get_mut(b"loca").unwrap(), 4, u32::MAX);
    assert!(Font::parse(&sfnt(bad)).is_err());
    let mut cyclic = tables();
    let offset = u32_at(&cyclic[b"loca"], 6 * 4).unwrap() as usize;
    put16(cyclic.get_mut(b"glyf").unwrap(), offset + 12, 6);
    let font = Font::parse(&sfnt(cyclic)).unwrap();
    assert!(font.rasterize(6, 20.0).unwrap_err().contains("recursion"));
    let mut bad = tables();
    let offset = u32_at(&bad[b"loca"], 2 * 4).unwrap() as usize;
    let glyph = &mut bad.get_mut(b"glyf").unwrap()[offset..];
    glyph[16] = 9;
    glyph[17] = 255; // Repeat the first flag beyond this glyph's point count.
    assert!(Font::parse(&sfnt(bad)).unwrap().rasterize(2, 20.0).is_err());
}

#[test]
fn every_required_table_must_be_there_in_a_known_version() {
    let with = |tag: &[u8; 4], change: &dyn Fn(&mut Vec<u8>)| {
        let mut all = tables();
        change(all.get_mut(tag).unwrap());
        Font::parse(&sfnt(all))
    };
    for tag in [b"head", b"hhea", b"hmtx", b"maxp", b"cmap", b"name", b"OS/2", b"post", b"loca", b"glyf"] {
        let mut all = tables();
        all.remove(tag);
        assert!(Font::parse(&sfnt(all)).unwrap_err().contains("Missing TrueType"), "{tag:?}");
        if tag != b"glyf" {
            assert!(with(tag, &|table| table.truncate(4)).is_err(), "{tag:?}");
        }
    }
    let mut all = tables();
    all.remove(b"kern");
    assert!(Font::parse(&sfnt(all)).is_ok());
    // A later minor version keeps what is known, and a major one does not.
    for (tag, minor, major) in [(b"head", 1, 2), (b"hhea", 9, 2), (b"maxp", 1, 2), (b"post", 1, 4)] {
        assert!(with(tag, &|table| put16(table, 2, minor)).is_ok(), "{tag:?}");
        assert!(with(tag, &|table| put16(table, 0, major)).is_err(), "{tag:?}");
    }
    for (tag, at, value) in [(b"head", 12, 0), (b"head", 18, 15), (b"head", 18, 16_385), (b"head", 50, 2), (b"head", 52, 1), (b"hhea", 32, 1),
        (b"hhea", 34, 0), (b"hhea", 34, 9), (b"maxp", 0, 0), (b"maxp", 4, 0), (b"maxp", 4, 9)] {
        assert!(with(tag, &|table| put16(table, at, value)).is_err(), "{tag:?} {at}");
    }
    // The first version of OS/2 ends before the typographic metrics.
    let short = with(b"OS/2", &|table| table.truncate(68)).unwrap();
    assert_eq!((short.metrics(10.0).ascent, short.os2(68)), (9.0, None));
}

#[test]
fn damaged_kerning_leaves_the_font_in_use() {
    for (at, value) in [(6, 5), (10, 9), (2, 2)] {
        let mut all = tables();
        put16(all.get_mut(b"kern").unwrap(), at, value);
        let font = Font::parse(&sfnt(all)).unwrap();
        assert_eq!((font.glyph_index('A'), font.kerning(2, 3, 20.0)), (2, 0.0), "at {at}");
    }
}

#[test]
fn unusual_composite_flags_keep_the_glyph() {
    let base = Font::parse(&fixture_font()).unwrap().contours(6).unwrap();
    // The flags of the first part, which has no scale, and then the reserved
    // bits. Offsets with both or none of their flags are not scaled.
    for more in [0x0800, 0x1000, 0x1800, 0xe000, 0x0010] {
        let mut all = tables();
        let offset = u32_at(&all[b"loca"], 6 * 4).unwrap() as usize;
        let glyf = all.get_mut(b"glyf").unwrap();
        let flags = u16_at(glyf, offset + 10).unwrap();
        put16(glyf, offset + 10, flags | more);
        assert_eq!(Font::parse(&sfnt(all)).unwrap().contours(6).unwrap(), base, "{more:x}");
    }
    // The second part at half its size, with an offset of 100 and 200.
    let first = |more: u16| {
        let mut all = tables();
        let offset = u32_at(&all[b"loca"], 6 * 4).unwrap() as usize;
        let glyf = all.get_mut(b"glyf").unwrap();
        put16(glyf, offset + 10, 0x000b | more);
        for (at, value) in [(12, 5), (14, 100), (16, 200), (18, 0x2000)] { put16(glyf, offset + at, value); }
        Font::parse(&sfnt(all)).unwrap().contours(6).unwrap()[0][0]
    };
    for (more, place) in [(0, (0.22, 0.57)), (0x1000, (0.22, 0.57)), (0x1800, (0.22, 0.57)), (0x0800, (0.17, 0.47))] {
        let point = first(more);
        assert!((point.0 - place.0).abs() < 1e-6 && (point.1 - place.1).abs() < 1e-6, "{more:x}: {point:?}");
    }
}

#[test]
fn unsupported_formats_and_raster_limits_are_explicit() {
    assert!(Font::parse(b"wOF2").unwrap_err().contains("WOFF2"));
    assert!(Font::parse(b"OTTO").unwrap_err().contains("Truncated"));
    assert!(Font::parse(b"ttcf").unwrap_err().contains("damaged font collection"));
    let mut variable = tables();
    variable.insert(*b"fvar", vec![0; 16]);
    assert_eq!(Font::parse(&sfnt(variable)).unwrap().contours(2), Font::parse(&fixture_font()).unwrap().contours(2));
    let font = Font::parse(&fixture_font()).unwrap();
    for size in [f32::NAN, f32::INFINITY, -1.0, 0.0, 513.0] {
        assert!(font.rasterize(2, size).is_err());
    }
    assert!(font.rasterize(u16::MAX, 20.0).is_err());
    let mut woff = fixture_woff();
    let last = woff.len() - 4;
    woff[last] ^= 1;
    assert!(Font::parse(&woff).is_err());
}

#[test]
fn contours_expose_em_unit_points_for_vector_text() {
    let font = Font::parse(&fixture_font()).unwrap();
    let v = font.contours(font.glyph_index('V')).unwrap();
    assert_eq!(v.len(), 1);
    assert_eq!((v[0].len(), v[0][0], v[0][5]), (7, (0.02, 0.7, true), (0.405, 0.0, true)));
    let o = font.contours(font.glyph_index('o')).unwrap();
    assert_eq!((o.len(), o[1][1]), (2, (0.18, 0.18, false)));
    // The composite glyph includes its base outline.
    assert!(font.contours(font.glyph_index('é')).unwrap().len() > 1);
    assert!(font.contours(font.glyph_index(' ')).unwrap().is_empty());
    assert!(font.contours(u16::MAX).is_err());
}

/// Bytes with holes that later offsets fill, for one MATH table.
fn math_table() -> Vec<u8> {
    let mut data = vec![0u8; 10 + 214];
    put16(&mut data, 0, 1);
    put16(&mut data, 4, 10);
    for (at, value) in [(0, 70i16), (2, 50), (6, 1200), (12, 250), (16, 450), (24, 200), (28, 350), (32, 100), (36, 400), (40, 300),
        (44, 120), (48, 380), (52, 160), (56, 350), (60, 50), (64, 110), (68, 160), (72, 120), (76, 300), (80, 420), (84, 640),
        (88, 380), (92, 720), (96, 130), (100, 330), (104, 300), (108, 320), (112, 110), (116, 120), (120, 400), (124, 600),
        (128, 500), (132, 700), (136, 50), (140, 100), (144, 40), (148, 50), (152, 100), (164, 150), (172, 40), (176, 160), (184, 40),
        (188, 60), (192, 150), (196, 40), (200, 50), (204, 270), (208, -400), (212, 60)] {
        put16(&mut data, 10 + at, value as u16);
    }
    let words = |values: &[i16]| values.iter().flat_map(|value| value.to_be_bytes()).collect::<Vec<u8>>();
    // Glyph 3 is slanted and has its accent point right of its center.
    let info = data.len() as u16;
    put16(&mut data, 6, info);
    data.extend(words(&[8, 22, 0, 0, /* italics */ 8, 1, 100, 0, 1, 1, 3, /* accents */ 8, 1, 400, 0, 1, 1, 3]));
    let variants = data.len() as u16;
    put16(&mut data, 8, variants);
    // Glyphs 3 and 7 grow vertically, glyph 4 horizontally.
    data.extend(words(&[50, 16, 24, 2, 1, 30, 30, 78, /* vertical */ 1, 2, 3, 7, /* horizontal */ 1, 1, 4,
        /* construction */ 12, 2, 3, 700, 7, 1000, /* assembly */ 60, 0, 3, 3, 0, 100, 700, 0, 4, 100, 100, 600, 1, 3, 100, 0, 700, 0,
        /* construction */ 12, 2, 4, 600, 2, 680, 60, 0, 1, 4, 100, 100, 600, 1]));
    data
}

/// The geometric font with mathematical data and a few operator characters.
pub(crate) use super::names::tests::fixture as named_fixture;
pub(crate) use super::variations::tests::{damaged_variable_fixture, variable_fixture, wide_and_slanted_fixture};
pub(crate) use super::woff2::tests::fixture_woff2;

pub(crate) fn math_fixture() -> Vec<u8> {
    let mut data = tables();
    let mappings = [(32u32, 1u32), (40, 3), (41, 3), (43, 4), (49, 2), (65, 2), (86, 3), (102, 3), (111, 4), (0x2192, 4), (0x2211, 7),
        (0x221a, 7), (0x1d453, 3)];
    let cmap = data.get_mut(b"cmap").unwrap();
    cmap.truncate(28);
    put32(cmap, 16, (16 + mappings.len() * 12) as u32);
    put32(cmap, 24, mappings.len() as u32);
    for (code, glyph) in mappings {
        for value in [code, code, glyph] { cmap.extend(value.to_be_bytes()); }
    }
    data.insert(*b"MATH", math_table());
    sfnt(data)
}

/// Two faces that share one file. Only the second one has the MATH table.
fn collection() -> Vec<u8> {
    let (plain, math) = (fixture_font(), math_fixture());
    let mut out = b"ttcf\0\x01\0\0\0\0\0\x02".to_vec();
    let starts = [20usize, 20 + plain.len()];
    for start in starts { out.extend((start as u32).to_be_bytes()); }
    for (start, face) in starts.into_iter().zip([plain, math]) {
        let at = out.len();
        out.extend(&face);
        for index in 0..usize::from(u16_at(&face, 4).unwrap()) {
            let record = 12 + 16 * index + 8;
            put32(&mut out, at + record, u32_at(&face, record).unwrap() + start as u32);
        }
    }
    out
}

#[test]
fn font_collection_supplies_the_face_with_mathematical_data() {
    let font = Font::parse_math(&collection()).unwrap();
    let single = Font::parse_math(&math_fixture()).unwrap();
    assert_eq!(font.math_data(), single.math_data());
    assert_eq!(font.glyph_index('√'), 7);
    assert_eq!(font.bounds(7), Some([0.05, 0.0, 0.65, 0.7]));
    assert_eq!(font.rasterize(7, 30.0).unwrap().coverage, single.rasterize(7, 30.0).unwrap().coverage);
    assert!(Font::parse_math(&fixture_font()).unwrap_err().contains("MATH"));
    // Without a name, a page gets the first font.
    assert!(Font::parse(&collection()).unwrap().math_data().is_none());
    let mut damaged = collection();
    put32(&mut damaged, 16, u32::MAX);
    assert!(Font::parse_math(&damaged).is_err());
    for length in [0, 3, 8, 14, 19, 30, 400] { assert!(Font::parse_math(&collection()[..length]).is_err(), "{length}"); }
}

#[test]
fn font_collection_gives_the_font_that_is_named_and_no_other() {
    let mut data = collection();
    let name: Vec<u8> = "ChezCatGeometry".encode_utf16().flat_map(u16::to_be_bytes).collect();
    let at = data.windows(name.len()).rposition(|part| part == name).unwrap();
    data[at + name.len() - 1] = b'Z';
    for (name, math) in [(None, false), (Some("ChezCatGeometry"), false), (Some("ChezCatGeometrZ"), true)] {
        assert_eq!(Font::parse_named(&data, name).unwrap().math_data().is_some(), math, "{name:?}");
    }
    // Another name is no reason to take the first font.
    for name in ["Other", "ChezCat Geometry", "chezcatgeometry", "ChezCatGeometr"] {
        assert_eq!(Font::parse_named(&data, Some(name)).err().unwrap(), NO_FACE, "{name}");
    }
}

/// A WOFF file with metadata and private bytes behind its tables. `length` is
/// the size that the metadata claims to have when it is decompressed.
fn with_blocks(metadata: &[u8], length: u32, private: &[u8]) -> Vec<u8> {
    let mut out = fixture_woff();
    for (field, block) in [(24, metadata), (36, private)] {
        if block.is_empty() { continue; }
        out.resize(out.len().next_multiple_of(4), 0);
        let start = out.len() as u32;
        put32(&mut out, field, start);
        put32(&mut out, field + 4, block.len() as u32);
        out.extend_from_slice(block);
    }
    if !metadata.is_empty() { put32(&mut out, 32, length); }
    let size = out.len() as u32;
    put32(&mut out, 8, size);
    out
}

#[test]
fn woff_metadata_and_private_bytes_do_not_change_the_font() {
    let plain = decode_woff(&fixture_woff()).unwrap();
    let other = fixture_woff();
    let zeros = packed_zeros(9);
    for (metadata, length, private) in [
        // No stream at all, a stream of another size, and one that ends early.
        (&b"<metadata"[..], 9, &b""[..]), (&zeros, 7, b""), (&zeros[..5], 1 + 258 * 9, b""), (&[0xff; 64], u32::MAX, b""), (&[0], 1, b"\0"),
        // Private bytes that look like a font, a table or a header.
        (b"", 0, &other), (b"", 0, b"glyf"), (&zeros, 1 + 258 * 9, &other), (&other, 5, &other), (b"", 0, b"wOFF\0\x01\0\0"),
    ] {
        let file = with_blocks(metadata, length, private);
        assert_eq!(decode_woff(&file).unwrap(), plain, "{} {length} {}", metadata.len(), private.len());
        let font = Font::parse(&file).unwrap();
        assert_eq!((font.glyph_index('A'), font.rasterize(2, 37.0).unwrap().coverage), (2, Font::parse(&fixture_font()).unwrap().rasterize(2, 37.0).unwrap().coverage));
    }
}

#[test]
fn woff_metadata_and_private_bytes_have_their_own_places() {
    let good = with_blocks(b"metadata", 20, b"private!");
    let (metadata, private) = (u32_at(&good, 24).unwrap(), u32_at(&good, 36).unwrap());
    let table = u32_at(&good, 48).unwrap();
    assert!(Font::parse(&good).is_ok());
    for (field, value, expected) in [
        (24, metadata + 1, "optional"), (24, metadata + 2, "optional"), (24, 0, "optional"), (24, metadata + 4, "Overlapping"), (24, table, "Overlapping"), (24, 40, "Overlapping"), (24, u32::MAX - 3, "Truncated"),
        (28, 0, "optional"), (28, 9, "Overlapping"), (28, u32::MAX, "Truncated"), (32, 0, "optional"),
        (36, private + 1, "optional"), (36, 0, "optional"), (36, metadata, "Overlapping"), (36, table, "Overlapping"), (36, private + 4, "Truncated"), (40, 0, "optional"), (40, 9, "Truncated"),
    ] {
        let mut wrong = good.clone();
        put32(&mut wrong, field, value);
        let error = Font::parse(&wrong).unwrap_err();
        assert!(error.contains(expected), "{field} {value}: {error}");
    }
}
