//! Original signed tracking witnesses for existing independent horizontal glyphs.
use super::*;
use std::collections::HashMap;

fn scalars() -> Vec<char> {
    (0xa0..=0xac).chain(0xae..=0xff).chain([0x2018, 0x2019, 0x201c, 0x201d])
        .map(|c| char::from_u32(c).unwrap()).collect()
}

#[test]
fn latin_tracking_original_bitmap_positions_and_line_edges() {
    let units = scalars();
    assert_eq!(units.len(), 99);
    for c in units { for spacing in [-3, 0, 2] {
        let text = format!("A{c}B");
        let shape = Shape::bitmap_word_spaced(&text, 2, 0, false, false).with_letter_spacing(spacing);
        assert_eq!((0..=3).map(|i| shape.x(i)).collect::<Vec<_>>(),
            [0, 12 + spacing, 24 + 2 * spacing, 36 + 2 * spacing], "{c:?}/{spacing}");
        assert_eq!(shape.width(), 36 + 2 * spacing);
        for i in 0..=3 { assert_eq!(shape.hit(shape.x(i)), i); }
    }}
}

#[test]
fn latin_tracking_original_native_pen_kerning_and_paint() {
    let font = fixture();
    for c in scalars() { for spacing in [-3, 0, 2] {
        let text = format!("A{c}V");
        let base = font.shape(&text);
        let shape = font.shape(&text).with_letter_spacing(spacing);
        for i in 0..=3 {
            assert_eq!(shape.x(i), base.x(i) + i.min(2) as i32 * spacing, "{c:?}/{spacing}/{i}");
        }
        let mut pen = Pen::default();
        let mut width = 0;
        for c in text.chars() { width = font.advance_pen_letter_spaced(&mut pen, c, 0, spacing); }
        assert_eq!(width, shape.width());
        let mut actual = Canvas::new(240, 80); actual.pixels.fill(0xffffff);
        let clip = crate::paint::ClipRect::new(14, 8, 170, 55);
        actual.set_clip(Some(clip)); shape.draw(&mut actual, 20, 10, 0xa02030);
        let mut expected = Canvas::new(240, 80); expected.pixels.fill(0xffffff);
        expected.set_clip(Some(clip));
        for i in 0..3 { base.draw_range(&mut expected, 20 + i as i32 * spacing, 10, 0xa02030, i, i + 1); }
        assert_eq!(actual.pixels, expected.pixels, "native ink/clip {c:?}/{spacing}");
        assert_eq!(actual.clip(), clip);
    }}
}

fn page(content: &str, rules: &str) -> (crate::html::Document, crate::layout::Layout) {
    let doc = crate::html::parse(&format!("<style>html,body{{margin:0;padding:0;font-size:16px}}#host{{margin-left:80px;width:1000px;line-height:24px;{rules}}}</style><div id=host>{content}</div>"));
    let layout = crate::layout::build_viewport(&doc, 1280, 360, 1.0, &HashMap::new(), &HashMap::new());
    (doc, layout)
}
fn points(layout: &crate::layout::Layout) -> Vec<(char, i32, i32)> {
    layout.runs.iter().flat_map(|r| r.text.chars().enumerate()
        .map(move |(i, c)| (c, r.x + r.character_x(i), r.y))).collect()
}

#[test]
fn latin_tracking_original_inline_fragment_and_whitespace_matrix() {
    for c in scalars() { for mode in ["normal", "nowrap", "pre-line", "pre", "pre-wrap", "break-spaces"] {
        for spacing in [-3, 0, 2] { for content in [format!("A{c}B"), format!("A<span>{c}</span>B"),
            format!("A{c}<span>B</span>"), format!("<a href='#tracking'>A</a><span>{c}B</span>")] {
            let (_, layout) = page(&content, &format!("white-space:{mode};letter-spacing:{spacing}px"));
            let v = points(&layout); assert_eq!(v.len(), 3);
            assert_eq!(v.iter().map(|g| g.0).collect::<String>(), format!("A{c}B"));
            for (i, (_, x, y)) in v.iter().enumerate() {
                assert_eq!((*x, *y - v[0].2), (80 + (12 + spacing) * i as i32, 0), "{c:?}/{mode}/{spacing}/{content}");
            }
        }}
    }}
}

#[test]
fn latin_tracking_original_mixed_inline_lengths_average_at_boundary() {
    let (_, layout) = page("A<span style='letter-spacing:6px'>é</span><span style='letter-spacing:-2px'>B</span>", "letter-spacing:2px");
    let v = points(&layout);
    assert_eq!(v.iter().map(|g| g.1).collect::<Vec<_>>(), [80, 96, 110]);
}

#[test]
fn latin_tracking_original_word_wrap_and_intrinsic_consumers() {
    for (word, width, minimum) in [("Caf<span>é</span>", 95, 54), ("“Dé<span>jà”</span>", 119, 82)] {
        for mode in ["normal", "pre-line", "pre-wrap", "break-spaces"] {
            let (_, layout) = page(&format!("AA {word}"), &format!("width:{width}px;white-space:{mode};letter-spacing:2px"));
            let v = points(&layout).into_iter().filter(|g| !g.0.is_ascii_whitespace()).collect::<Vec<_>>();
            println!("tracking wrap {mode}/{word}: observed={v:?}");
            for (i, (_, x, y)) in v.iter().enumerate() {
                let (column, row) = if i < 2 { (i, 0) } else { (i - 2, 24) };
                assert_eq!((*x, *y - v[0].2), (80 + 14 * column as i32, row), "{word}/{mode}/{i}");
            }
            for display in ["display:flex", "display:grid;grid-template-columns:1fr"] {
                let (doc, p) = page(&format!("<span id=item>{word}</span>"), &format!("width:1px;{display};white-space:{mode};letter-spacing:2px"));
                let node = (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some("item")).unwrap();
                assert_eq!(p.border_rects[node].unwrap().width, minimum, "{word}/{mode}/{display}");
            }
        }
    }
}

#[test]
fn latin_tracking_original_utf8_run_storage_continuity() {
    for mode in ["normal", "nowrap", "pre", "pre-wrap", "break-spaces"] {
        let (_, p) = page(&"é".repeat(4098), &format!("white-space:{mode};letter-spacing:3px"));
        let v = points(&p); assert_eq!(v.len(), 4098);
        for i in [0, 1, 2047, 2048, 4095, 4096, 4097] {
            assert_eq!((v[i].1, v[i].2 - v[0].2), (80 + 15 * i as i32, 0), "{mode}/{i}");
        }
        for r in &p.runs {
            if mode == "nowrap" {
                assert!(r.text.chars().count() <= MAX_SHAPED_CHARACTERS);
            } else {
                assert!(r.text.len() <= 4096, "storage producer/{mode}");
            }
        }
    }
}

#[test]
fn latin_tracking_keeps_whole_characters_and_zero_spacing() {
    // Marks and letters that join stay together, and hidden characters and tabs change nothing.
    for (text, rooms) in [("A\u{301}B", [0, 0, 1].as_slice()), ("A\u{200b}B", &[0, 0, 1]), ("A\tB", &[0; 3]), ("العربية", &[0; 7]), ("é漢字", &[0, 1, 2])] {
        let base = Shape::bitmap_word_spaced(text, 2, 0, false, false);
        for spacing in [-3, 2] {
            let s = Shape::bitmap_word_spaced(text, 2, 0, false, false).with_letter_spacing(spacing);
            assert_eq!(s.width(), base.width() + spacing * rooms[rooms.len() - 1], "{text}/{spacing}");
            for (i, &room) in rooms.iter().enumerate() { assert_eq!(s.x(i), base.x(i) + spacing * room, "{text}/{spacing}/{i}"); }
        }
    }
    // Spacing is added as if a soft hyphen did not exist.
    // https://www.w3.org/TR/css-text-4/#letter-spacing-property
    for spacing in [-3, 2] {
        let [plain, hidden] = ["AB", "A\u{ad}B"].map(|text| Shape::bitmap_word_spaced(text, 2, 0, false, false).with_letter_spacing(spacing));
        assert_eq!([0, 2, 3].map(|at| hidden.x(at)), [0, 1, 2].map(|at| plain.x(at)), "{spacing}");
        assert_eq!(hidden.width(), 24 + spacing);
    }
    for text in ["Café", "“Déjà”", "A\u{a0}B"] {
        let a = Shape::bitmap_word_spaced(text, 2, 5, false, false);
        let b = Shape::bitmap_word_spaced(text, 2, 5, false, false).with_letter_spacing(0);
        assert_eq!(a.width(), b.width());
        for i in 0..=a.len() { assert_eq!(a.x(i), b.x(i)); }
    }
}
