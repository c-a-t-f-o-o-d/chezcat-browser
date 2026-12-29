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
            // Shorter ways do not count as a drag.
            if width < 12. { continue; }
            let y = (top + height / 2.) as i32 + app.content_top();
            let (from, to) = ((left + width / 4.) as i32, (left + width * 3. / 4.) as i32);
            for (from, to) in [(from, to), (to, from)] {
                // The next press is not the second one of a double click.
                app.end_series();
                app.pointer_down(from, y, false);
                app.pointer_move(to, y, true);
                app.pointer_up(to, y);
                assert_eq!(app.selected_text(), letter, "{markup} at {zoom}: {units:?} in {rects:?} of {} {:?} {:?}", app.width, app.selection.map(|part| (part.start.run, part.start.offset, part.end.run, part.end.offset)), app.page.runs.iter().map(|run| (run.x, run.width(), run.text.as_str())).collect::<Vec<_>>());
            }
            let area = [0, y - (height / 2.) as i32, app.width, y + (height / 2.) as i32];
            let columns = marks(&app.draw(), area).unwrap_or_else(|| panic!("{markup} at {zoom}: {letter:?} has no mark in {area:?} for {rects:?}"));
            assert!((f64::from(columns[0]) - left).abs() <= 1. && (f64::from(columns[2]) - left - width).abs() <= 1., "{markup} at {zoom}: {letter:?} {columns:?} {rects:?}");
            // Find marks the same letter, whichever of the equal ones it is.
            app.find.set(&letter);
            app.find_open = true;
            app.update_find(false);
            let place = |found: &Selection| { let run = &app.page.runs[found.start.run]; (run.node, run.y, run.part(found.start.offset, found.end.offset)) };
            assert!(app.matches.iter().map(place).any(|(at, y, (x, wide))| at == node && f64::from((y - scroll[1]).abs_diff(top.round() as i32)) <= 1. && (f64::from(x) - left).abs() <= 1. && (f64::from(wide) - width).abs() <= 1.),
                "{markup} at {zoom}: {letter:?} {rects:?}");
            app.find_open = false;
            count += 1;
        }
    }
    assert!(count > 1, "{markup}");
}

/// Text that runs down is the picture of ordinary text, turned, with its
/// lines, marks and places.
#[test]
fn vertical_text_is_drawn_marked_and_measured_like_its_twin() {
    const LENGTH: i32 = 330;
    const DEPTH: i32 = 200;
    let content = "o<u>fio</u> A<b>V</b> <span style='background:#fed;padding-block:2px;padding-inline:5px'>AV</span> <i>io</i> <span style='opacity:.5'>of AV</span> שלום fio";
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
