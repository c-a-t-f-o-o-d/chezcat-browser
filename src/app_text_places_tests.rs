//! Every consumer of a text names the same characters: what the page paints,
//! the boxes that scripts get, the pointer, the caret and the copied text.
use super::super::*;
use crate::font::layout::tests::{definitions_of, ligatures, lookup, marks_on, table};
use crate::font::tests::fixture_font_with;
use crate::script_geometry::Geometry;
use std::sync::Arc;

const MARK: u32 = 0xb4d8fa;
/// A ligature, a mark, both directions, characters of the second font and some
/// that no font has.
const TEXTS: [&str; 7] = ["ofio AV", "Ao\u{301}V o\u{301}", "A שלום V", "שלום fi אב", "או 12.5 שV", "fi\u{4e2d}fi \u{4e2d}\u{301}V", "o\u{200d}V A\u{ad}V"];

/// Two families: Latin letters with rules for f and i and for the acute
/// accent, and Hebrew letters and digits.
fn app(markup: &str, fonts: bool) -> App {
    let latin = fixture_font_with(&[(0x66, 6), (0x69, 4), (0x301, 5)], vec![
        (*b"GDEF", definitions_of(&[[1, 4, 1], [5, 5, 3], [6, 7, 1]])),
        (*b"GSUB", table(b"latn", &[(b"liga", &[0])], vec![lookup(4, 8, vec![ligatures(&[(6, &[(&[4], 7)])])])])),
        (*b"GPOS", table(b"latn", &[(b"mark", &[0])], vec![lookup(4, 0, vec![marks_on(&[(5, [350, 740])], &[(2, [340, 700]), (4, [300, 600])])])])),
    ]);
    let hebrew: Vec<(u32, u32)> = (0x5d0..=0x5ea).map(|code| (code, 2 + code % 3)).chain((0x30..=0x39).map(|code| (code, 4))).chain([(0x2e, 3)]).collect();
    let mut app = App::new();
    for (family, data) in [("First", latin), ("Second", fixture_font_with(&hebrew, Vec::new()))].into_iter().filter(|_| fonts) {
        app.base_fonts.add(family.into(), 400, false, Arc::new(crate::font::Font::parse(&data).unwrap())).unwrap();
    }
    app.fonts = app.base_fonts.clone();
    app.resize(900, 420);
    app.document = html::parse(&format!("<!DOCTYPE html><style>body{{margin:10px;font:40px First,Second}}p{{margin:0}}</style><body>{markup}"));
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}

/// The characters of the reader as parts of the text in UTF-16 units.
fn letters(text: &str) -> Vec<([usize; 2], String)> {
    let characters: Vec<char> = text.chars().collect();
    let starts: Vec<usize> = crate::text_graphemes::starts(&characters).chain([characters.len()]).collect();
    let units = |count: usize| characters[..count].iter().map(|character| character.len_utf16()).sum::<usize>();
    starts.windows(2).map(|pair| ([units(pair[0]), units(pair[1])], characters[pair[0]..pair[1]].iter().collect())).collect()
}

fn texts(app: &App) -> Vec<(usize, String)> {
    (0..app.document.nodes.len()).filter_map(|node| match &app.document.nodes[node].kind {
        html::NodeKind::Text(text) if app.page.runs.iter().any(|run| run.node == node) => Some((node, text.to_string())),
        _ => None,
    }).collect()
}

/// All pixels of a selection in a part of the window.
fn marks(canvas: &Canvas, [left, top, right, bottom]: [i32; 4]) -> Option<[i32; 4]> {
    let found: Vec<(i32, i32)> = (top.max(0)..bottom.min(canvas.height as i32)).flat_map(|y| (left.max(0)..right.min(canvas.width as i32)).map(move |x| (x, y)))
        .filter(|(x, y)| canvas.pixels[*y as usize * canvas.width + *x as usize] == MARK).collect();
    Some([found.iter().map(|at| at.0).min()?, found.iter().map(|at| at.1).min()?, found.iter().map(|at| at.0).max()? + 1, found.iter().map(|at| at.1).max()? + 1])
}

fn page_agrees(markup: &str, zoom: f32, fonts: bool) { page_agrees_at(markup, zoom, fonts, [0, 0]); }

fn page_agrees_at(markup: &str, zoom: f32, fonts: bool, scroll: [i32; 2]) {
    let mut app = app(markup, fonts);
    // Lines that run down need the height.
    if markup.contains("writing-mode") { app.resize(900, 1000); }
    app.set_zoom(zoom);
    app.set_scroll_x(scroll[0]);
    app.set_scroll(scroll[1]);
    assert_eq!([app.scroll_x, app.scroll], scroll);
    let mut geometry = Geometry::new(app.width - 12, app.viewport_height(), zoom, &HashMap::new(), HashMap::new(), &app.fonts);
    let mut count = 0;
    for (node, text) in texts(&app) {
        for (units, letter) in letters(&text) {
            let rects = geometry.text_rects(&app.document, &app.forms, node, units, &mut 1_000_000, &mut 1_000_000).unwrap();
            if letter.trim().is_empty() { continue; }
            assert_eq!(rects.len(), 1, "{markup} {letter:?} {units:?} {rects:?}");
            let [left, top, width, height] = rects[0].map(|value| value * f64::from(zoom));
            let (left, top) = (left - f64::from(scroll[0]), top - f64::from(scroll[1]));
            let (middle, bar) = ([left + width / 2., top + height / 2.], f64::from(app.content_top()));
            let lies = app.page.runs.iter().find(|run| run.node == node && crate::paint::ClipRect::new(run.x, run.y - scroll[1], run.width(), run.height()).contains(middle[0] as i32, middle[1] as i32)).is_some_and(|run| run.lies());
            // Shorter ways do not count as a drag.
            if (if lies { height } else { width }) < 12. { continue; }
            let y = middle[1] as i32 + app.content_top();
            let at = |part: f64| if lies { (middle[0] as i32, (top + height * part + bar) as i32) } else { ((left + width * part) as i32, y) };
            for (from, to) in [(at(0.25), at(0.75)), (at(0.75), at(0.25))] {
                // The next press is not the second one of a double click.
                app.end_series();
                app.pointer_down(from.0, from.1, false);
                app.pointer_move(to.0, to.1, true);
                app.pointer_up(to.0, to.1);
                assert_eq!(app.selected_text(), letter, "{markup} at {zoom}: {units:?} in {rects:?} of {} {:?} {:?}", app.width, app.selection.map(|part| (part.start.run, part.start.offset, part.end.run, part.end.offset)), app.page.runs.iter().map(|run| (run.x, run.width(), run.text.as_str())).collect::<Vec<_>>());
            }
            let area = if lies { [(left + 1.) as i32, app.content_top(), (left + width - 1.) as i32, app.content_bottom()] } else { [0, y - (height / 2.) as i32, app.width, y + (height / 2.) as i32] };
            let columns = marks(&app.draw(), area).unwrap_or_else(|| panic!("{markup} at {zoom}: {letter:?} has no mark in {area:?} for {rects:?}"));
            let (sides, start, size) = if lies { ([columns[1], columns[3]], top + bar, height) } else { ([columns[0], columns[2]], left, width) };
            assert!((f64::from(sides[0]) - start).abs() <= 1. && (f64::from(sides[1]) - start - size).abs() <= 1., "{markup} at {zoom}: {letter:?} {columns:?} {rects:?}");
            // Find marks the same letter, whichever of the equal ones it is.
            app.find.set(&letter);
            app.find_open = true;
            app.update_find(false);
            let place = |found: &Selection| { let run = &app.page.runs[found.start.run]; (run.node, run.area(found.start.offset, found.end.offset)) };
            assert!(app.matches.iter().map(place).any(|(at, area)| at == node && f64::from((area.top - scroll[1]).abs_diff(top.round() as i32)) <= 1. && (f64::from(area.left) - left).abs() <= 1.
                && if lies { (f64::from(area.bottom - area.top) - height).abs() <= 1. } else { (f64::from(area.right - area.left) - width).abs() <= 1. }),
                "{markup} at {zoom}: {letter:?} {rects:?}");
            app.find_open = false;
            count += 1;
        }
    }
    assert!(count > 1, "{markup}");
}

/// Letters of a stretched line are where they are painted, for the pointer,
/// the marks of the selection, find and scripts.
#[test]
fn stretched_lines_are_drawn_marked_and_selected_where_they_stand() {
    for zoom in [0.75, 1., 1.5] {
        for method in ["auto", "inter-character"] {
            for text in ["ofio AV A 12 VA fi", "A שלום V אב A", "fi\u{4e2d}fi \u{4e2d}\u{4e2d}V\u{4e2d}A", "Ao\u{301}V&nbsp;o<b>fi</b> A"] {
                for (style, fonts) in [("", true), ("direction:rtl", true), ("", false), ("white-space:pre-wrap", true)] {
                    page_agrees(&format!("<p style='width:230px;text-align:justify-all;text-justify:{method};{style}'>{text}"), zoom, fonts);
                }
            }
        }
    }
    let app = app("<p style='width:230px;text-align:justify'>ofio AV A V fi", true);
    let first: Vec<_> = app.page.runs.iter().filter(|run| run.y == app.page.runs[0].y).collect();
    assert!(first.len() > 1 && first.len() < app.page.runs.len());
    assert_eq!((first[0].x, first[first.len() - 1].x + first[first.len() - 1].width()), (10, 240));
}

#[test]
fn hanging_signs_are_drawn_marked_and_selected_where_they_stand() {
    for zoom in [0.75, 1., 1.5] {
        for (style, fonts) in [("", true), ("text-align:right", true), ("text-align:justify", true), ("direction:rtl", true), ("", false), ("white-space:pre-wrap", true), ("writing-mode:vertical-rl;height:230px", true)] {
            for text in ["\u{201c}AV ofio, VA fi\u{201d}", "\u{300c}\u{4e2d}\u{4e2d}\u{3002}\u{4e2d}\u{4e2d}\u{3001}\u{4e2d}\u{300d}", "(<b>AV</b> \u{5e9}\u{5dc}\u{5d5}\u{5dd}, fi)"] {
                page_agrees(&format!("<p style='padding:40px;width:180px;hanging-punctuation:first force-end last;{style}'>{text}"), zoom, fonts);
            }
        }
    }
}

/// Letters that show as others are the text of the document for the pointer,
/// marks, find, scripts and copies.
#[test]
fn transformed_letters_are_drawn_marked_and_selected_where_they_stand() {
    for zoom in [0.75, 1., 1.5] {
        for (style, fonts) in [("", true), ("text-align:justify-all;text-justify:inter-character", true), ("direction:rtl", true), ("", false), ("white-space:pre-wrap", true), ("writing-mode:vertical-rl;height:330px", true), ("writing-mode:vertical-rl;text-orientation:upright;height:330px", true)] {
            for text in ["ofio \u{df}AV i\u{307}\u{301}o", "fi<b>\u{df}</b>o \u{5e9}\u{5dc}\u{5d5}\u{5dd} A", "\u{ff67}\u{4e2d}a 12"] {
                for change in ["uppercase", "capitalize", "lowercase full-width full-size-kana"] {
                    page_agrees(&format!("<p lang=lt style='width:330px;text-transform:{change};{style}'>{text}"), zoom, fonts);
                }
            }
        }
    }
}

#[test]
fn first_letters_are_drawn_marked_and_selected_where_they_stand() {
    for zoom in [0.75, 1., 1.5] {
        for letter in ["color:red;font-size:200%", "float:left;font-size:60px;line-height:50px;padding:3px 8px;background:lime", "float:right;font-size:40px", "margin-right:20px;border:3px solid"] {
            for (style, fonts) in [("", true), ("", false), ("direction:rtl", true), ("text-align:justify", true), ("text-transform:uppercase", true), ("writing-mode:vertical-rl;height:330px", true)] {
                page_agrees(&format!("<style>div::first-letter{{{letter}}}</style><div style='width:330px;font-size:20px;line-height:25px;{style}'>Once upon a <b>time</b> there was a wide browser window.</div>"), zoom, fonts);
            }
        }
    }
}

/// An annotation is a text of its own for the pointer, marks, find, scripts and
/// copies.
#[test]
fn large_initials_are_drawn_marked_and_selected_where_they_stand() {
    for letter in ["initial-letter:3", "initial-letter:3 2;color:red", "initial-letter:2 1", "initial-letter:3;initial-letter-wrap:all;padding:2px 5px;border:1px solid"] {
        for style in ["", "text-align:center", "text-align:justify;text-indent:20px"] {
            for (zoom, fonts) in [(1.0, false), (1.0, true), (1.5, true)] {
                page_agrees(&format!("<style>div::first-letter{{{letter}}}div::first-letter::prefix{{font-size:50%}}</style><div style='width:330px;font-size:20px;line-height:25px;{style}'>\u{201c}Once upon a <b>time</b> there was a wide browser window,\u{201d} they said.</div>"), zoom, fonts);
            }
        }
    }
}

#[test]
fn annotated_texts_are_drawn_marked_and_selected_where_they_stand() {
    for zoom in [0.75, 1., 1.5] {
        for (style, fonts) in [("", true), ("text-align:justify-all;text-justify:inter-character", true), ("direction:rtl", true), ("", false), ("ruby-position:under;ruby-align:start", true), ("writing-mode:vertical-rl;height:330px", true)] {
            for text in ["AV<ruby>ofi<rt>fi AV fi o</rt>VA<rt>\u{4e2d}</rt></ruby> fio", "<ruby><rb>\u{4e2d}\u{4e2d}<rb>A<rt>fiVAoA<rt>o\u{301}A<rtc>AVA oooo AVA</ruby>A", "\u{5e9}\u{5dc} <ruby>\u{5d5}\u{5dd}<rt>AVA o</ruby> A"] {
                page_agrees(&format!("<p style='padding:30px;width:330px;{style}'>{text}"), zoom, fonts);
            }
        }
    }
}

#[test]
fn annotated_texts_on_several_lines_are_drawn_marked_and_selected_where_they_stand() {
    for zoom in [1., 1.25, 1.5] {
        for (style, fonts) in [("", true), ("text-align:justify", true), ("direction:rtl", true), ("", false), ("ruby-position:under", true), ("writing-mode:vertical-rl;height:80px;width:200px", true)] {
            for text in ["AV<ruby><rb>\u{4e2d}A<rb>\u{4e2d}<rb>\u{4e2d}\u{4e2d}<rb>o<rt>AV<rt>fio<rt>A<rt>VAVA</ruby> fio", "<ruby style='white-space:normal'>AV oo fi AVA<rt style='white-space:normal'>\u{4e2d}A\u{4e2d} o VA</ruby> A"] {
                page_agrees(&format!("<p style='padding:10px;margin:0;font-size:20px;line-height:22px;width:80px;ruby-merge:merge;{style}'>{text}"), zoom, fonts);
            }
        }
    }
}

#[test]
fn transformed_letters_have_the_picture_of_those_that_they_show() {
    let drawn = |markup: &str, fonts: bool| app(markup, fonts).draw().pixels;
    for fonts in [true, false] {
        for style in ["", "letter-spacing:3px", "width:150px", "writing-mode:vertical-rl", "text-align:justify-all;text-justify:inter-character", "font-weight:700", "text-decoration:underline"] {
            for (change, own, shown) in [("uppercase", "a\u{df}\u{fb01}v <b>v</b>a", "ASSFIV <b>V</b>A"), ("lowercase", "OFiO \u{130}", "ofio i\u{307}"), ("capitalize", "a<b>v</b> v\u{e9}", "A<b>v</b> V\u{e9}"), ("full-width", "a1 o", "\u{ff41}\u{ff11} \u{ff4f}")] {
                let page = |change: &str, text: &str| drawn(&format!("<p style='text-transform:{change};{style}'>{text}"), fonts);
                assert!(page(change, own) == page("none", shown), "{change} {style} {fonts}");
                assert!(page(change, own) != page("none", own), "{change} {style} {fonts}");
            }
        }
    }
    // Controls start without it and take it from their own rules.
    for (own, shown) in [("<button style='font:40px First;text-transform:uppercase'>a\u{df}v</button>", "<button style='font:40px First'>ASSV</button>"),
        ("<input type=submit style='font:40px First;text-transform:uppercase' value='ofa'>", "<input type=submit style='font:40px First' value='OFA'>"),
        ("<div style='text-transform:uppercase'><button style='font:40px First'>av</button></div>", "<div><button style='font:40px First'>av</button></div>"),
        ("<input style='font:40px First;text-transform:uppercase' value='a\u{df}v'>", "<input style='font:40px First' value='ASSV'>"),
        ("<textarea style='font:40px First;width:200px;height:150px;text-transform:uppercase'>a\u{df}v va\u{df}a</textarea>", "<textarea style='font:40px First;width:200px;height:150px'>ASSV VASSA</textarea>"),
        // A word that is longer than a row has one large letter.
        ("<textarea style='font:40px First;width:100px;height:250px;text-transform:capitalize'>vaaaaaaa va</textarea>", "<textarea style='font:40px First;width:100px;height:250px'>Vaaaaaaa Va</textarea>")] {
        assert!(drawn(own, true) == drawn(shown, true), "{own}");
    }
}

#[test]
fn fields_with_transformed_letters_paint_select_and_copy_their_own() {
    let (mut wrong, mut count) = (Vec::new(), 0);
    for (start, end) in [("<input", ">"), ("<textarea", "></textarea>")] {
        for zoom in [1., 1.5] {
            for text in ["ofio \u{df}AV", "\u{fb01}a \u{5e9}\u{5dc} v", "ao\u{301}v \u{df}\u{df}"] {
                for change in ["uppercase", "capitalize", "full-width"] {
                    for style in ["width:500px", "width:160px", "width:500px;direction:rtl"] {
                        count += field_agrees(&format!("{start} style='font:40px First,Second;height:140px;text-transform:{change};{style}'{end}"), text, zoom, true, &mut wrong);
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty() && count > 300, "{count}, {} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// Every alignment of a field and a text area puts letters, marks, the caret
/// and the places for the pointer together.
#[test]
fn placed_lines_of_fields_paint_select_and_copy_their_letters() {
    let (mut wrong, mut count) = (Vec::new(), 0);
    for (start, end) in [("<input", ">"), ("<textarea", "></textarea>")] {
        for zoom in [1., 1.5] {
            for text in ["ofio AV", "AV \u{5e9}\u{5dc}\u{5d5}\u{5dd} fi 12", "(ofi AV, Vo)"] {
                for style in ["text-align:right", "text-align:end;direction:rtl", "text-align:center", "text-align-last:justify", "text-align:justify-all;text-justify:inter-character", "text-indent:50px", "text-indent:30px;text-align:center;direction:rtl",
                    "letter-spacing:4px;word-spacing:9px", "text-align:right;letter-spacing:3px", "hanging-punctuation:first last force-end;text-align:right", "text-align:right;width:130px", "text-align:center;width:150px;letter-spacing:2px"] {
                    count += field_agrees(&format!("{start} style='font:40px First,Second;height:150px;width:500px;{style}'{end}"), text, zoom, true, &mut wrong);
                }
            }
        }
    }
    assert!(wrong.is_empty() && count > 300, "{count}, {} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// A control draws its line where a block with the same style has it.
#[test]
fn controls_place_their_lines_like_the_blocks_of_a_page() {
    let ink = |markup: &str, control: bool| {
        let app = app(markup, true);
        let canvas = app.draw();
        let (left, top, right, bottom) = if control { let rect = &app.page.controls[0]; (rect.x + 3, rect.y + 3, rect.x + rect.width - 3, rect.y + rect.height - 3) } else { (0, 0, 900, 200) };
        let dark = |x: i32, y: i32| { let pixel = canvas.pixels[(y + app.content_top()) as usize * canvas.width + x as usize]; [pixel >> 16 & 255, pixel >> 8 & 255, pixel & 255].iter().all(|part| *part < 110) };
        let columns: Vec<i32> = (left..right).filter(|&x| (top..bottom).any(|y| dark(x, y))).collect();
        [columns[0], columns[columns.len() - 1]]
    };
    for style in ["", "text-align:right", "text-align:center", "text-align:justify-all", "text-align-last:end", "text-indent:60px", "text-align:right;letter-spacing:6px", "word-spacing:20px", "hanging-punctuation:last;text-align:right", "direction:rtl", "direction:rtl;text-align:center;text-indent:40px"] {
        // The room of a control begins 6 pixels inside of it.
        let block = ink(&format!("<div style='margin-left:6px;width:488px;{style}'>AV oAV</div>"), false);
        for (start, end) in [("<input value='AV oAV'", ">"), ("<textarea", ">AV oAV</textarea>"), ("<button", ">AV oAV</button>")] {
            let style = if start == "<button" && !style.contains("text-align:") { format!("text-align:start;{style}") } else { style.to_string() };
            let own = ink(&format!("{start} style='margin:0;padding:0;border:0;color:#000;font:40px First;width:500px;height:120px;{style}'{end}"), true);
            assert!(own.iter().zip(block).all(|(own, block)| own.abs_diff(block) <= 1), "{start} {style}: {own:?} {block:?}");
        }
    }
}

/// Text that runs down is the picture of ordinary text, turned, with its
/// lines, marks and places.
#[test]
fn vertical_text_is_drawn_marked_and_measured_like_its_twin() {
    const LENGTH: i32 = 330;
    const DEPTH: i32 = 200;
    // An underline has the same place in both directions only where the font wants it.
    let content = "o<u style='text-underline-position:from-font'>fio</u> A<b>V</b> <span style='background:#fed;padding-block:2px;padding-inline:5px'>AV</span> <i>io</i> <span style='opacity:.5'>of AV</span> שלום fio";
    for fonts in [true, false] {
        let page = |mode: &str| {
            let mut app = app(&format!("<div style='position:absolute;left:0;top:0;inline-size:{LENGTH}px;block-size:{DEPTH}px;line-height:50px;text-orientation:sideways;writing-mode:{mode}'>{content}</div>"), fonts);
            app.resize(900, 700);
            app.reflow();
            assert!(app.viewport_height() > LENGTH);
            app.selection = Some(Selection { start: TextPoint { run: 0, offset: 0 }, end: TextPoint { run: 2, offset: 1 } });
            app.find.set("fio");
            app.find_open = true;
            app.update_find(false);
            assert!(!app.matches.is_empty());
            app
        };
        let level = page("horizontal-tb");
        let picture = level.draw();
        let mut own = Geometry::new(level.width - 12, level.viewport_height(), 1., &HashMap::new(), HashMap::new(), &level.fonts);
        for (mode, quarters) in [("vertical-rl", 1), ("sideways-rl", 1), ("sideways-lr", 3)] {
            let app = page(mode);
            assert_eq!(app.page.runs.iter().map(|run| (run.text.as_str(), run.quarters)).collect::<Vec<_>>(), level.page.runs.iter().map(|run| (run.text.as_str(), quarters)).collect::<Vec<_>>());
            let turned = app.draw();
            let place = |x: i32, y: i32| if quarters == 1 { (DEPTH - 1 - y, x) } else { (y, LENGTH - 1 - x) };
            let (top, mut ink) = (app.content_top(), 0);
            for y in 0..DEPTH { for x in 0..LENGTH {
                let (across, down) = place(x, y);
                let expected = picture.pixels[((top + y) * picture.width as i32 + x) as usize];
                assert_eq!(turned.pixels[((top + down) * turned.width as i32 + across) as usize], expected, "{mode} {fonts}: {x} {y}");
                ink += usize::from(expected != 0xffffff);
            } }
            assert!(ink > 1000);
            let mut geometry = Geometry::new(app.width - 12, app.viewport_height(), 1., &HashMap::new(), HashMap::new(), &app.fonts);
            for (node, text) in texts(&app) {
                for (units, letter) in letters(&text) {
                    let mut rects = |geometry: &mut Geometry, app: &App| geometry.text_rects(&app.document, &app.forms, node, units, &mut 1_000_000, &mut 1_000_000).unwrap();
                    let expected: Vec<[f64; 4]> = rects(&mut own, &level).into_iter().map(|[x, y, width, height]|
                        if quarters == 1 { [f64::from(DEPTH) - y - height, x, height, width] } else { [y, f64::from(LENGTH) - x - width, height, width] }).collect();
                    assert_eq!(rects(&mut geometry, &app), expected, "{mode} {letter:?} {units:?}");
                }
            }
        }
    }
}

#[test]
fn page_text_ranges_pointer_paint_and_copies_agree() {
    for zoom in [1., 1.5, 2.] {
        for text in TEXTS {
            for (start, end) in [("<p>", ""), ("<p dir=rtl>", ""), ("<p style='letter-spacing:3px'>", ""), ("<p style='width:130px'>", ""), ("<p style='text-align:center'><b>", "</b>"), ("<pre style='font:40px First,Second;margin:0'>", "</pre>")] {
                page_agrees(&format!("{start}{text}{end}"), zoom, true);
            }
        }
        page_agrees("<p>of<b>io A</b>V<i>ש</i>לום", zoom, true);
        page_agrees_at("<div style='height:3000px;width:3000px'></div><p style='margin-left:750px;white-space:nowrap'>ofio שלום 12</p><div style='height:900px'>", zoom, true, [700., 2900.].map(|way| (way * zoom) as i32));
        // Without a font the letters come from the small one of the browser.
        for text in TEXTS { page_agrees(&format!("<p>{text}"), zoom, false); }
    }
}

#[test]
fn vertical_text_ranges_pointer_paint_and_copies_agree() {
    for mode in ["vertical-rl", "vertical-lr", "sideways-rl", "sideways-lr"] {
        for zoom in [1., 1.5] {
            for text in TEXTS {
                for (own, style) in [("", ""), (" dir=rtl", ""), ("", "text-orientation:upright"), ("", "letter-spacing:3px"), ("", "height:130px")] {
                    page_agrees(&format!("<p{own} style='writing-mode:{mode};{style}'>{text}"), zoom, true);
                }
            }
            page_agrees(&format!("<p style='writing-mode:{mode}'>of<b>io A</b>V<i>ש</i>לום"), zoom, true);
            page_agrees(&format!("<p>of V</p><p style='writing-mode:{mode}'>A 12 \u{4e2d}</p><p>AV"), zoom, true);
        }
        for text in TEXTS { page_agrees(&format!("<p style='writing-mode:{mode}'>{text}"), 1., false); }
    }
    page_agrees_at("<div style='height:2000px;width:2500px'></div><p style='margin-left:750px;writing-mode:vertical-rl'>ofio שלום 12</p><div style='height:1500px'>", 1., true, [700, 1950]);
}

/// Digits that share a room are selected together, from any part of it.
#[test]
fn combined_digits_are_selected_and_copied_as_one() {
    for zoom in [1., 1.5] {
        for spaces in ["", " "] {
            let mut app = app(&format!("<p style='writing-mode:vertical-rl;text-combine-upright:digits 2;height:300px'>\u{4e2d}{spaces}12{spaces}\u{4e2d}"), true);
            app.resize(900, 1000);
            app.set_zoom(zoom);
            let run = app.page.runs.iter().find(|run| run.text.contains("12")).unwrap();
            let first = run.text.chars().position(|character| character == '1').unwrap();
            let room = run.area(first, first + 2);
            let (height, top) = (room.bottom - room.top, app.content_top());
            assert_eq!(height, (40. * zoom) as i32);
            let y = |part: i32| room.top + top + height * part / 8;
            for (from, to) in [([1, 1], [6, 7]), ([7, 7], [1, 1]), ([6, 1], [1, 7])] {
                let at = |[x, along]: [i32; 2]| (room.left + (room.right - room.left) * x / 8, y(along));
                app.end_series();
                app.pointer_down(at(from).0, at(from).1, false);
                app.pointer_move(at(to).0, at(to).1, true);
                app.pointer_up(at(to).0, at(to).1);
                assert_eq!(app.selected_text(), "12", "{zoom} {spaces:?} {from:?} {to:?}");
            }
            let marks = marks(&app.draw(), [room.left + 1, top, room.right - 1, app.content_bottom()]).unwrap();
            assert_eq!([marks[1], marks[3]], [room.top + top, room.bottom + top]);
        }
    }
}

/// Outside of the letters the nearest line counts: the nearest column of lines
/// that run down, and the nearest row of the others.
#[test]
fn a_press_beside_vertical_text_finds_its_nearest_column() {
    let mut app = app("<div style='position:absolute;left:100px;top:50px;height:200px;font-size:16px;line-height:40px;writing-mode:vertical-rl'>first<br>second line<br>third</div>
        <div style='position:absolute;left:400px;top:50px;font-size:16px;line-height:40px'>level<br>second level<br>last</div>", false);
    let run = |app: &App, text: &str| { let run = app.page.runs.iter().find(|run| run.text == text).unwrap_or_else(|| panic!("{text}")); (run.x, run.y, run.width(), run.height()) };
    let chosen = |app: &mut App, from: (i32, i32), to: (i32, i32)| {
        let top = app.content_top();
        app.end_series();
        app.pointer_down(from.0, from.1 + top, false);
        app.pointer_move(to.0, to.1 + top, true);
        app.pointer_up(to.0, to.1 + top);
        app.selected_text()
    };
    let (first, second, third) = (run(&app, "first"), run(&app, "second"), run(&app, "third"));
    assert!(first.0 > second.0 && second.0 > third.0 && first.3 > first.2);
    // Below a column, far from its end, and above another one.
    assert_eq!(chosen(&mut app, (third.0 + 3, third.1 + 1), (third.0 + 3, third.1 + third.3 + 60)), "third");
    assert_eq!(chosen(&mut app, (first.0 + 3, first.1 + 1), (first.0 + 3, first.1 + first.3 + 40)), "first");
    // The room between two columns belongs to the nearer one.
    assert_eq!(chosen(&mut app, (first.0 - 3, first.1 - 20), (first.0 - 3, first.1 + first.3 + 20)), "first");
    assert_eq!(chosen(&mut app, (third.0 + third.2 + 3, third.1 - 20), (third.0 + third.2 + 3, third.1 + third.3 + 20)), "third");
    // From one column to the next, in the order of the text and against it.
    let ends = [(first.0 + 3, first.1 - 9), (second.0 + 3, second.1 + second.3 - 1)];
    assert_eq!(chosen(&mut app, ends[0], ends[1]), "first\nsecond");
    assert_eq!(chosen(&mut app, ends[1], ends[0]), "first\nsecond");
    // Level lines are found by their row, beside vertical ones too.
    let level = run(&app, "last");
    assert_eq!(chosen(&mut app, (level.0 + 1, level.1 + 4), (level.0 + 300, level.1 + 4)), "last");
}

#[test]
fn isolated_and_overridden_text_agrees_too() {
    for zoom in [1., 1.25, 2.] {
        for body in ["<p>of <bdi>שלום 12</bdi> 12 AV", "<p dir=rtl>של <bdi dir=ltr>of ש A</bdi> ום", "<p>A <bdo dir=rtl>of 12 ש</bdo> V", "<p dir=rtl>של <bdo dir=ltr>שלום A</bdo> V",
            "<p>A <b style='padding:0 9px 0 20px'>שלום של AV</b> ש V", "<p dir=rtl>ש <b style='padding:0 9px 0 20px;border:3px solid'>AV of</b> של", "<p>A <span style='unicode-bidi:embed;direction:rtl'>of <i>שלום</i> !</span> 12",
            "<p>ש <img width=20 height=20 style='unicode-bidi:embed'> של A", "<p style='width:150px'>A <bdi dir=rtl><b style='padding-right:15px'>of io</b> AV</bdi> V ש", "<p dir=rtl>\u{2067}ש A\u{2069} 12<br>A ש",
            "<table dir=rtl><td>של A<td>V ש</table>", "<div dir=rtl style='display:flex'><p>של A<p>V ש</div>"] {
            page_agrees(body, zoom, true);
        }
    }
}

#[test]
fn raised_text_ranges_pointer_paint_and_copies_agree() {
    for zoom in [1., 1.25, 2.] {
        for value in ["super", "sub", "30px", "-20%", "text-top", "middle", "top", "bottom", "center"] {
            page_agrees(&format!("<p>of<span style='font-size:24px;vertical-align:{value}'>V<b>AV</b></span>io<i style='display:inline-block;width:9px;height:120px'></i>A"), zoom, true);
        }
        page_agrees("<p style='width:130px'>of <span style='vertical-align:12px'>AV AשV</span>", zoom, true);
        page_agrees("<table><td style='height:150px;vertical-align:bottom'>AV<td>V</table>", zoom, true);
    }
}

/// Scripts read the property as it counts.
#[test]
fn scripts_read_which_letters_share_a_room() {
    let path = std::env::temp_dir().join(format!("chezcat-combined-{}.html", std::process::id()));
    std::fs::write(&path, "<!doctype html><html><head><title>-</title></head><body style='writing-mode:vertical-rl;text-combine-upright:DIGITS'><p id=p>12</p><script>
        var p=document.getElementById('p'),out=[],look=function(){out.push(getComputedStyle(p).textCombineUpright,getComputedStyle(p).getPropertyValue('text-combine-upright'))};
        look();p.style.textCombineUpright='digits   4';look();p.style.textCombineUpright='digits 1';look();p.style.textCombineUpright='all';look();p.style.textCombineUpright='';look();
        document.title=out.join()</script></body></html>").unwrap();
    let mut app = App::new();
    app.resize(840, 400);
    app.set_javascript_enabled(true);
    app.open(&path);
    let _ = std::fs::remove_file(&path);
    assert_eq!(app.document.title, "digits 2,digits 2,digits 4,digits 4,digits 4,digits 4,all,all,digits 2,digits 2", "{}", app.status);
}

/// Digits that share the room of a letter are the picture of level ones, in the
/// middle of the room, and scripts get the room for them.
#[test]
fn combined_digits_are_drawn_level_in_their_room() {
    for zoom in [1., 1.5] {
        let page = |mode: &str| {
            let mut app = app(&format!("<div style='position:absolute;left:50px;top:20px;inline-size:200px;line-height:60px;writing-mode:{mode};text-combine-upright:digits 2;font-size:60px'><span>12</span></div>"), true);
            app.resize(900, 700);
            app.set_zoom(zoom);
            app
        };
        let ink = |app: &App| {
            let (canvas, top) = (app.draw(), app.content_top());
            let found: Vec<(i32, i32)> = (top..top + 400).flat_map(|y| (0..600).map(move |x| (x, y))).filter(|(x, y)| canvas.pixels[*y as usize * canvas.width + *x as usize] != 0xffffff).collect();
            [found.iter().map(|at| at.0).min().unwrap(), found.iter().map(|at| at.1).min().unwrap() - top, found.iter().map(|at| at.0).max().unwrap() + 1, found.iter().map(|at| at.1).max().unwrap() + 1 - top]
        };
        let (level, app) = (ink(&page("horizontal-tb")), page("vertical-rl"));
        let own = ink(&app);
        let mut geometry = Geometry::new(app.width - 12, app.viewport_height(), zoom, &HashMap::new(), HashMap::new(), &app.fonts);
        let node = app.page.runs.iter().find(|run| run.text == "12").unwrap().node;
        let mut rect = |units| geometry.text_rects(&app.document, &app.forms, node, units, &mut 1_000_000, &mut 1_000_000).unwrap()[0].map(|value| value * f64::from(zoom));
        let (whole, first) = (rect([0, 2]), rect([0, 1]));
        assert_eq!((whole, whole[3].round()), (first, f64::from(60. * zoom)));
        // Letters that are wider than the room become narrow, no lower.
        assert!((own[3] - own[1] - (level[3] - level[1])).abs() <= 1 && own[2] - own[0] <= (60. * zoom) as i32 + 1, "{own:?} {level:?}");
        assert!(own[2] - own[0] <= level[2] - level[0] + 1, "{own:?} {level:?}");
        assert!(f64::from(own[1]) >= whole[1] - 1. && f64::from(own[3]) <= whole[1] + whole[3] + 1., "{own:?} {whole:?}");
        let middle = f64::from(own[0] + own[2]) / 2.;
        assert!((middle - whole[0] - whole[2] / 2.).abs() <= 6. * f64::from(zoom), "{own:?} {whole:?}");
    }
}

/// The column of the caret: the only thing that focus changes in these rows.
/// It has the color of the letters, so that not each row shows it.
fn caret(app: &mut App, [left, _, right, _]: [i32; 4], [top, bottom]: [i32; 2]) -> Option<i32> {
    let focused = app.draw();
    let focus = std::mem::replace(&mut app.focus, Focus::Page);
    let plain = app.draw();
    app.focus = focus;
    (left + 5..right - 3).find(|x| (top..bottom).any(|y| { let at = y as usize * plain.width + *x as usize; plain.pixels[at] != focused.pixels[at] }))
}

fn field_agrees(markup: &str, text: &str, zoom: f32, fonts: bool, wrong: &mut Vec<String>) -> usize {
    let mut app = app(markup, fonts);
    app.set_zoom(zoom);
    let node = app.page.controls[0].node;
    app.forms.script_set_value(node, text).unwrap();
    app.focus_control(node);
    app.sync_editors();
    let mut count = 0;
    let characters: Vec<char> = text.chars().collect();
    let starts: Vec<usize> = crate::text_graphemes::starts(&characters).chain([characters.len()]).collect();
    let rtl = app.page.controls[0].rtl.unwrap_or_else(|| crate::bidi::begins_right_to_left(&characters));
    let (levels, base) = (crate::bidi::levels(&characters, Some(rtl)), u8::from(rtl));
    for pair in starts.windows(2) {
        if characters[pair[0]].is_whitespace() { continue; }
        let value = &mut app.forms.controls.get_mut(&node).unwrap().value;
        (value.anchor, value.cursor) = (pair[0], pair[1]);
        app.sync_editors();
        let rect = &app.page.controls[0];
        let top = rect.y + app.content_top() - app.scroll;
        let area = [rect.x, top, rect.x + rect.width, top + rect.height];
        let Some([left, top, right, bottom]) = marks(&app.draw(), area) else { continue };
        // Shorter ways do not count as a drag, and a press on a letter that the
        // side of the field cuts moves the text.
        if right - left < 12 || left < area[0] + 6 || right > area[2] - 6 { continue; }
        let quarter = (right - left) / 4;
        let y = (top + bottom) / 2;
        for (from, to) in [(left + quarter, right - quarter), (right - quarter, left + quarter)] {
            // The next press is not the second one of a double click.
            app.end_series();
            app.pointer_down(from, y, false);
            app.pointer_move(to, y, true);
            app.pointer_up(to, y);
            let chosen = app.forms.controls[&node].value.range();
            let copied = match app.key(0x43, true, false, false) { PlatformAction::Copy(text) => text, _ => String::new() };
            if copied.chars().ne(characters[pair[0]..pair[1]].iter().copied()) { wrong.push(format!("{markup} {text:?} at {zoom}: {pair:?} copies {copied:?}")); }
            if chosen != (pair[0]..pair[1]) { wrong.push(format!("{markup} {text:?} at {zoom}: {pair:?} is painted at {left} to {right}, and {from} to {to} selects {chosen:?}")); }
        }
        // A press next to an edge puts the caret there.
        for x in [left + 2, right - 3].into_iter().filter(|_| zoom == 1.5) {
            app.end_series();
            app.pointer_down(x, y, false);
            app.pointer_up(x, y);
            app.sync_editors();
            let place = app.forms.controls[&node].value.cursor;
            let found = caret(&mut app, area, [top, bottom]);
            // Where the direction turns, one place in the text has two on the
            // line. The caret is at the one of the next character. A space at
            // the end of a row has the direction of the paragraph.
            let turns = place > 0 && place < levels.len() && (levels[place - 1] != levels[place] || characters[place] == ' ' && levels[place - 1] != base) || place == levels.len() && levels.last().is_some_and(|last| *last != base);
            if !pair.contains(&place) || !turns && !found.is_some_and(|found| (found - x).abs() <= 3) { wrong.push(format!("{markup} {text:?} at {zoom}: a press at {x} puts the caret of {place} at {found:?}")); }
        }
        count += 1;
    }
    count
}

const STYLES: [&str; 7] = ["width:400px", "width:400px;padding:9px 17px 5px 40px", "width:400px;padding:12px;border:7px solid red", "width:120px", "width:400px;direction:rtl",
    "width:300px;direction:rtl;padding:3px 50px 3px 8px", "width:400px;text-align:center"];

fn controls_agree(start: &str, end: &str) {
    let (mut wrong, mut count) = (Vec::new(), 0);
    for zoom in [1., 1.5, 2.] {
        for text in TEXTS {
            for style in STYLES { count += field_agrees(&format!("{start} style='font:40px First,Second;height:140px;{style}'{end}"), text, zoom, true, &mut wrong); }
            count += field_agrees(&format!("{start} style='font-size:32px;width:400px;height:90px'{end}"), text, zoom, false, &mut wrong);
        }
    }
    assert!(wrong.is_empty() && count > 800, "{count}, {} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn fields_paint_select_and_copy_the_same_letters() { controls_agree("<input", ">"); }

#[test]
fn text_areas_paint_select_and_copy_the_same_letters() { controls_agree("<textarea", "></textarea>"); }

/// Controls in lines that run down or up, and one of them with the focus.
fn upright_page(mode: &str, more: &str, fonts: bool) -> App {
    let content = "<p><input value='of AV io' style='inline-size:200px;padding:0'></p><p><textarea style='inline-size:180px;block-size:140px'>AVo fio AV of io</textarea></p><p><select><option>fio</select></p><p><button style='padding-inline:4px 20px;padding-block:9px 2px'>AV of</button></p>";
    let mut app = app(&format!("<style>input,textarea,select,button{{font:30px First,Second}}</style><div style='position:absolute;left:0;top:0;inline-size:330px;block-size:460px;writing-mode:{mode};{more}'>{content}</div>"), fonts);
    app.resize(900, 700);
    app.reflow();
    app
}

/// A control in lines that run down is the picture of the level one, turned.
#[test]
fn vertical_controls_are_drawn_like_their_level_twins() {
    let [length, depth]: [i32; 2] = [330, 460];
    for fonts in [true, false] {
        for focused in 0..2 {
            let page = |mode: &str| {
                let mut app = upright_page(mode, "text-orientation:sideways", fonts);
                let node = app.page.controls[focused].node;
                app.focus_control(node);
                let value = &mut app.forms.controls.get_mut(&node).unwrap().value;
                (value.anchor, value.cursor) = (1, 6);
                app.sync_editors();
                app
            };
            let level = page("horizontal-tb");
            let picture = level.draw();
            for (mode, quarters) in [("vertical-rl", 1), ("sideways-rl", 1), ("sideways-lr", 3)] {
                let app = page(mode);
                assert!(app.page.controls.iter().all(|control| control.quarters == quarters));
                let (turned, top) = (app.draw(), app.content_top());
                let mut ink = 0;
                for y in 0..depth { for x in 0..length {
                    let (across, down) = if quarters == 1 { (depth - 1 - y, x) } else { (y, length - 1 - x) };
                    let expected = picture.pixels[((top + y) * picture.width as i32 + x) as usize];
                    assert_eq!(turned.pixels[((top + down) * turned.width as i32 + across) as usize], expected, "{mode} {fonts} {focused}: {x} {y}");
                    ink += usize::from(expected != 0xffffff);
                } }
                assert!(ink > 3000);
            }
        }
    }
}

/// Each letter of a field is selected by the pointer where it is painted.
#[test]
fn vertical_fields_paint_select_and_copy_the_same_letters() {
    for mode in ["vertical-rl", "vertical-lr", "sideways-rl", "sideways-lr"] {
        for more in ["", "text-orientation:upright"] {
            for fonts in [true, false] {
                let mut app = upright_page(mode, more, fonts);
                for field in 0..2 {
                    let node = app.page.controls[field].node;
                    app.focus_control(node);
                    let characters = app.forms.controls[&node].value.chars.clone();
                    let (mut count, mut columns) = (0, std::collections::BTreeSet::new());
                    for at in (0..characters.len()).filter(|&at| characters[at] != ' ') {
                        // A ligature is one picture, and its parts are too short here.
                        let value = &mut app.forms.controls.get_mut(&node).unwrap().value;
                        (value.anchor, value.cursor) = (at, at + 1);
                        app.sync_editors();
                        let rect = &app.page.controls[field];
                        let top = rect.y + app.content_top() - app.scroll;
                        let area = [rect.x, top, rect.x + rect.width, top + rect.height];
                        let Some([left, top, right, bottom]) = marks(&app.draw(), area) else { continue };
                        if bottom - top < 12 || top < area[1] + 6 || bottom > area[3] - 6 { continue; }
                        columns.insert(left);
                        let (x, quarter) = ((left + right) / 2, (bottom - top) / 4);
                        for (from, to) in [(top + quarter, bottom - quarter), (bottom - quarter, top + quarter)] {
                            app.end_series();
                            app.pointer_down(x, from, false);
                            app.pointer_move(x, to, true);
                            app.pointer_up(x, to);
                            assert_eq!(app.forms.controls[&node].value.range(), at..at + 1, "{mode} {more} {fonts} {field}: {:?} from {from} to {to}", characters[at]);
                        }
                        count += 1;
                    }
                    assert!(count >= 4, "{mode} {more} {fonts} {field}: {count}");
                    // The lines of a text area are beside each other.
                    assert_eq!(columns.len() > 1, field == 1, "{mode} {more} {fonts}: {columns:?}");
                }
            }
        }
    }
}

/// The arrow keys move the caret the way that they show.
#[test]
fn arrow_keys_move_the_caret_in_vertical_fields() {
    let [left, up, right, down]: [u32; 4] = [0x25, 0x26, 0x27, 0x28];
    for (mode, [next, before, row, back]) in [("vertical-rl", [down, up, left, right]), ("vertical-lr", [down, up, right, left]), ("sideways-lr", [up, down, right, left]), ("horizontal-tb", [right, left, down, up])] {
        let mut app = upright_page(mode, "", true);
        for field in 0..2 {
            let node = app.page.controls[field].node;
            app.focus_control(node);
            app.forms.controls.get_mut(&node).unwrap().value.move_to(0, false);
            app.sync_editors();
            let mut press = |key: u32, shift: bool| { app.key(key, false, shift, false); let value = &app.forms.controls[&node].value; (value.anchor, value.cursor) };
            assert_eq!([press(next, false), press(next, false), press(before, false), press(next, true)], [(1, 1), (2, 2), (1, 1), (1, 2)], "{mode} {field}");
            if field == 1 {
                let (_, below) = press(row, false);
                assert!(below > 3, "{mode}: {below}");
                assert_eq!(press(back, false).1, 2, "{mode}");
                let end = press(0x23, false).1;
                assert!(end > 3 && press(0x24, false).1 == 0, "{mode}: {end}");
            }
        }
    }
}

#[test]
fn first_lines_are_drawn_marked_and_selected_where_they_stand() {
    for zoom in [0.75, 1., 1.5] {
        for line in ["color:red;font-size:170%", "text-transform:uppercase;letter-spacing:2px", "font-weight:bold;line-height:60px;background:lime"] {
            for (style, fonts) in [("", true), ("", false), ("direction:rtl", true), ("text-align:justify", true), ("white-space:pre-wrap", true), ("writing-mode:vertical-rl;height:330px", true)] {
                page_agrees(&format!("<style>div::first-line{{{line}}}</style><div style='width:330px;font-size:20px;line-height:25px;{style}'>Once upon <b>a time there was a wide</b> browser window.</div>"), zoom, fonts);
            }
        }
    }
}
