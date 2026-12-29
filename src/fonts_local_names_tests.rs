use super::*;

/// The full name in US English and the PostScript name in the `name` table of a
/// font in a file.
#[cfg(windows)]
fn own_names(bytes: &[u8]) -> [String; 2] {
    let short = |at: usize| u16::from_be_bytes([bytes[at], bytes[at + 1]]) as usize;
    let long = |at: usize| short(at) << 16 | short(at + 2);
    let start = if bytes.starts_with(b"ttcf") { long(12) } else { 0 };
    let table = (0..short(start + 4)).map(|at| start + 12 + at * 16).find(|&at| bytes[at..].starts_with(b"name")).map(|at| long(at + 8)).unwrap();
    [4, 6].map(|wanted| {
        let record = (0..short(table + 2)).map(|at| table + 6 + at * 12).find(|&at| (short(at), short(at + 4), short(at + 6)) == (3, 0x409, wanted)).unwrap();
        let from = table + short(table + 4) + short(record + 10);
        String::from_utf16(&(0..short(record + 8) / 2).map(|at| short(from + at * 2) as u16).collect::<Vec<_>>()).unwrap()
    })
}

#[test]
#[cfg(windows)]
fn the_list_has_the_names_that_the_fonts_have() {
    let files: Vec<&str> = matching::SYSTEM.iter().flat_map(|family| family.files).chain(on_use::FONTS.iter().map(|own| own.file)).filter(|file| !file.is_empty()).collect();
    assert_eq!(files.len(), NAMES.len());
    let folder = super::super::system_fonts().unwrap();
    let mut seen = 0;
    for file in files {
        let (_, full, postscript) = NAMES.iter().find(|known| known.0 == file).unwrap();
        // A system can be without the fonts for some languages.
        let Ok(bytes) = std::fs::read(folder.join(file)) else { continue };
        assert_eq!(own_names(&bytes), [*full, *postscript], "{file}");
        seen += 1;
    }
    assert!(seen >= 38, "{seen}");
    // No name stands for two fonts.
    let mut names: Vec<(String, &str)> = NAMES.iter().flat_map(|(file, full, postscript)| [(full.to_lowercase(), *file), (postscript.to_lowercase(), *file)]).collect();
    names.sort_unstable();
    names.dedup();
    assert!(names.windows(2).all(|pair| pair[0].0 != pair[1].0));
}

#[test]
#[cfg(windows)]
fn both_names_lead_to_one_font() {
    let book = Book::system();
    for (name, family, weight, italic) in [
        ("Arial", "Arial", 400, false), ("ArialMT", "Arial", 400, false), ("arial BOLD", "Arial", 700, false), ("Arial-BoldMT", "Arial", 700, false),
        ("Arial Bold Italic", "Arial", 700, true), ("TimesNewRomanPS-ItalicMT", "Times New Roman", 400, true), ("Trebuchet-BoldItalic", "Trebuchet MS", 700, true),
        ("Tahoma Bold", "Tahoma", 700, false), ("Arial Black", "Arial", 900, false), ("SegoeUI-LightItalic", "Segoe UI", 300, true), ("Segoe UI Bold", "Segoe UI", 700, false),
    ] {
        let face = book.local(name).unwrap_or_else(|| panic!("{name}"));
        assert_eq!((face.family.as_str(), face.extent), (family, Extent::new(weight, italic)), "{name}");
    }
}

#[test]
fn families_and_other_names_lead_to_no_font() {
    let book = Book::system();
    // Names for a family, those of a family with a style, and translated ones.
    for name in ["Helvetica", "Times", "Courier", "sans-serif", "serif", "monospace", "system-ui", "cursive", "-apple-system", "Arial Regular", "Times New Roman Regular",
        "Arial Lihavoitu", "Arial Fett", "Arial,Bold", " Arial", "Arial ", "arial.ttf", "微软雅黑", "游ゴシック", ""] {
        assert!(book.local(name).is_none(), "{name}");
    }
    assert!(Book::empty().local("Arial").is_none() && Book::empty().local("Arial Black").is_none());
}
