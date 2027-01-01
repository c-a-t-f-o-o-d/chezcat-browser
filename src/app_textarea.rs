//! Bounded native textarea editing and painting. The shared form value remains
//! authoritative; visual soft wraps never add characters to submitted values.
use super::*;
use crate::text_breaks::{SEPARATORS, SOFT_HYPHEN};
use crate::text_line::{Stand, TextLine};
use std::ops::Range;

pub(super) fn hint_lines(text:&str)->impl Iterator<Item=&str>{
    let mut pending=Some(text);
    std::iter::from_fn(move||{let text=pending.take()?;if let Some(index)=text.find(['\r','\n']){let mut end=index+1;if text.as_bytes()[index]==b'\r'&&text.as_bytes().get(end)==Some(&b'\n'){end+=1;}pending=Some(&text[end..]);Some(&text[..index])}else{Some(text)}})
}
pub(super) fn single_line_hint(text:&str)->std::borrow::Cow<'_,str>{
    if text.contains(['\r','\n']){std::borrow::Cow::Owned(text.chars().filter(|&ch|ch!='\r'&&ch!='\n').collect())}else{std::borrow::Cow::Borrowed(text)}
}

/// More characters than this take no more room without a font.
const MAX_ROOM: usize = 100_000;

fn line_height(rect: &layout::ControlBox) -> i32 {
    rect.text_font
        .as_ref()
        .map_or((GLYPH_HEIGHT + 2) * rect.scale, |font| font.height() + 2)
        .max(1)
}

/// The room for the text of a row.
fn room(rect: &layout::ControlBox) -> i32 { (rect.width - 12).max(1) }

/// Rows end where the lines of a page can end, and at the end of a paragraph.
fn rows(rect: &layout::ControlBox, characters: &[char]) -> Vec<Range<usize>> {
    let hyphen = rect.text_font.as_ref().filter(|_| characters.contains(&SOFT_HYPHEN)).map_or(0, |font| font.hyphen().width());
    let (mut rows, mut start) = (Vec::new(), 0);
    let places = rect.text_font.as_ref().and_then(|font| font.control_lines());
    for paragraph in characters.split(|&character| character == '\n') {
        let advances = rect.text_font.as_ref().map_or_else(
            || (0..=paragraph.len()).map(|at| (at.min(MAX_ROOM) as i32).saturating_mul(GLYPH_ADVANCE * rect.scale)).collect(),
            |font| font.loose_line(&paragraph.iter().collect::<String>(), rect.rtl).advances(),
        );
        // Wide letters have lines end beside them as ideographs do.
        let shown = rect.text_font.as_ref().filter(|font| font.transforms()).map(|font| font.transformed(paragraph)).filter(|shown| shown.len() == paragraph.len());
        let shown = shown.map(|shown| shown.iter().zip(paragraph).map(|(shown, &own)| if own == ' ' { own } else { shown.0 }).collect::<Vec<char>>());
        let available = |row: Range<usize>| room(rect) + places.map_or(0, |lines| lines.spare(&paragraph[row.clone()],
            stand(characters, start + row.start..start + row.end), |part| advances[row.start + part.end] - advances[row.start + part.start]));
        rows.extend(rect.rows.rows(shown.as_deref().unwrap_or(paragraph), &advances, available, hyphen).into_iter().map(|row| start + row.start..start + row.end));
        start += paragraph.len() + 1;
    }
    rows
}

/// Where a row stands in the text.
fn stand(all: &[char], row: Range<usize>) -> Stand {
    let forced = |at: usize| all.get(at).is_some_and(|character| *character == '\n' || SEPARATORS.contains(character));
    Stand { first: row.start == 0, begins: row.start == 0 || forced(row.start - 1), ends: row.end == all.len() || forced(row.end) || row.end > row.start && forced(row.end - 1), closes: row.end == all.len() }
}

fn lines(rect: &layout::ControlBox, value: &Editor) -> Vec<Range<usize>> { rows(rect, &value.chars) }

fn paragraph(characters: &[char], index: usize) -> Range<usize> {
    let start = characters[..index].iter().rposition(|&ch| ch == '\n').map_or(0, |at| at + 1);
    let end = characters[index..].iter().position(|&ch| ch == '\n').map_or(characters.len(), |at| index + at);
    start..end
}

/// The last place in a row. The one behind a space at its end is already the
/// first place in the next row, and so is the one behind a separator.
fn last_place(characters: &[char], row: &Range<usize>) -> usize {
    let goes_on = characters.get(row.end).is_some_and(|&next| next != '\n');
    let Some(last) = characters[row.clone()].last() else { return row.end };
    if SEPARATORS.contains(last) || goes_on && row.len() > 1 && *last == ' ' { row.end - 1 } else { row.end }
}

/// A row of a paragraph, whose letters all count for the order of the row.
fn row_line(rect: &layout::ControlBox, all: &[char], row: &Range<usize>) -> Option<TextLine> {
    let font = rect.text_font.as_ref()?;
    let paragraph = paragraph(all, row.start);
    let characters = &all[paragraph.clone()];
    let needed = crate::bidi::needed(characters);
    let rtl = rect.rtl.unwrap_or_else(|| needed && crate::bidi::begins_right_to_left(characters));
    let shown = |line: TextLine| {
        let line = if rect.rows.hyphenates(&all[row.clone()], all.get(row.end)) { line.hyphenated(font) } else { line };
        match font.control_lines() { Some(lines) => line.placed(lines, &all[row.clone()], stand(all, row.clone()), room(rect)), None => line }
    };
    let own = row.start - paragraph.start..row.end - paragraph.start;
    if !needed && !rtl {
        if font.transforms() { return Some(shown(font.part_line(characters, own, &vec![0; characters.len()], false))); }
        return Some(shown(font.loose_line(&row_text(all, row), Some(false))));
    }
    let levels = crate::bidi::levels(characters, Some(rtl));
    Some(shown(font.part_line(characters, own, &levels, rtl)))
}

/// Where a row begins inside of the text area.
fn row_left(rect: &layout::ControlBox, line: &TextLine) -> i32 { line.origin((rect.width - 12).max(0), 0) }

fn row_for(rows: &[Range<usize>], position: usize) -> usize {
    rows.iter()
        .enumerate()
        .find_map(|(index, row)| {
            (position < row.end
                || position == row.end
                    && rows.get(index + 1).is_none_or(|next| next.start > row.end))
            .then_some(index)
        })
        .unwrap_or(rows.len() - 1)
}

fn row_text(characters: &[char], row: &Range<usize>) -> String {
    characters[row.clone()].iter().collect()
}

fn x_at(rect: &layout::ControlBox, value: &Editor, row: &Range<usize>, index: usize) -> i32 {
    let offset = index.saturating_sub(row.start).min(row.len());
    let x = row_line(rect, &value.chars, row)
        .map_or(offset as i32 * GLYPH_ADVANCE * rect.scale, |line| row_left(rect, &line) + line.x(offset));
    // Spaces at the end of a row take no room, and the caret waits there.
    if rect.rows.hangs() && offset > 0 && value.chars[row.start + offset - 1..row.end].iter().all(|&character| character == ' ') { x.clamp(0, room(rect)) } else { x }
}

fn hit(rect: &layout::ControlBox, value: &Editor, row: &Range<usize>, x: i32) -> usize {
    row.start
        + row_line(rect, &value.chars, row)
            .map_or_else(
                || crate::text_graphemes::nearest(&value.chars[row.clone()], GLYPH_ADVANCE * rect.scale, x),
                |line| line.hit(x - row_left(rect, &line)),
            )
            .min(last_place(&value.chars, row) - row.start)
}

pub(super) fn sync(rect: &layout::ControlBox, value: &mut Editor) {
    let rows = lines(rect, value);
    let current = row_for(&rows, value.cursor);
    let visible = ((rect.height - 8) / line_height(rect)).max(1) as usize;
    value.offset = value.offset.min(rows.len().saturating_sub(visible));
    if current < value.offset {
        value.offset = current;
    } else if current >= value.offset + visible {
        value.offset = current + 1 - visible;
    }
    // Only a row that is wider than the box moves to the side.
    let x = x_at(rect, value, &rows[current], value.cursor);
    let whole = rect.rows.fits() || rect.text_font.as_ref().is_some_and(|font| font.control_lines().is_some())
        && row_line(rect, &value.chars, &rows[current]).is_some_and(|line| line.width() <= room(rect));
    let side = if whole { 0 } else { value.side };
    value.side = side.clamp(x.saturating_sub(room(rect)), x);
}

/// The upper side of a row, counted from the first visible one.
fn row_top(rect: &layout::ControlBox, y: i32, index: usize) -> i32 {
    let height = line_height(rect);
    if rect.mirrored { y + rect.height - 4 - (index as i32 + 1) * height } else { y + 4 + index as i32 * height }
}

fn row_at(rect: &layout::ControlBox, value: &Editor, document_y: i32) -> Range<usize> {
    let mut rows = lines(rect, value);
    let down = if rect.mirrored { rect.y + rect.height - 5 - document_y } else { document_y - rect.y - 4 };
    let row = (value.offset + (down.max(0) / line_height(rect)) as usize)
        .min(rows.len() - 1);
    rows.swap_remove(row)
}

pub(super) fn character_at(
    rect: &layout::ControlBox,
    value: &Editor,
    x: i32,
    document_y: i32,
) -> usize {
    hit(rect, value, &row_at(rect, value, document_y), x - rect.x - 6 + value.side)
}

/// The character that is drawn at a place.
pub(super) fn character_under(rect: &layout::ControlBox, value: &Editor, x: i32, document_y: i32) -> usize {
    let row = row_at(rect, value, document_y);
    let x = x - rect.x - 6 + value.side;
    let Some(line) = row_line(rect, &value.chars, &row) else {
        let place = (x.max(0) / (GLYPH_ADVANCE * rect.scale).max(1)) as usize;
        return crate::text_graphemes::floor(&value.chars, row.start + place.min(row.len()));
    };
    row.start + line.under(x - row_left(rect, &line)).min(row.len())
}

/// The keys that move the caret by rows: up, down, home and end.
pub(super) fn row_key(rect: &layout::ControlBox, value: &mut Editor, key: u32, shift: bool) -> bool {
    if !matches!(key, 0x26 | 0x28 | 0x24 | 0x23) { return false; }
    let rows = lines(rect, value);
    let index = row_for(&rows, value.cursor);
    let position = match key {
        0x24 => rows[index].start,
        0x23 => last_place(&value.chars, &rows[index]),
        _ => {
            let next = if key == 0x26 { index.saturating_sub(1) } else { (index + 1).min(rows.len() - 1) };
            let x = x_at(rect, value, &rows[index], value.cursor);
            hit(rect, value, &rows[next], x)
        }
    };
    value.move_to(position, shift);
    true
}

impl App {
    pub(super) fn textarea_key(&mut self, node: usize, key: u32, shift: bool) -> bool {
        if key == 0x0d {
            self.paste("\n");
            return true;
        }
        if !matches!(key, 0x26 | 0x28 | 0x24 | 0x23) {
            return false;
        }
        let Some(rect) = self.page.controls.iter().find(|rect| rect.node == node) else {
            return true;
        };
        row_key(&rect.level(), &mut self.forms.controls.get_mut(&node).unwrap().value, key, shift);
        self.sync_editors();
        true
    }
}

pub(super) fn draw(
    canvas: &mut Canvas,
    rect: &layout::ControlBox,
    y: i32,
    control: &crate::forms::Control,
    placeholder: &str,
    focused: bool,
    color: u32,
) {
    let clip = canvas.clip();
    canvas.set_clip(Some(clip.intersect(crate::paint::ClipRect::new(
        rect.x + 2,
        y + 2,
        (rect.width - 4).max(0),
        (rect.height - 4).max(0),
    ))));
    let value = &control.value;
    let rows = lines(rect, value);
    let height = line_height(rect);
    let selected = value.range();
    let caret_row = row_for(&rows, value.cursor);
    let available_rows = ((rect.height - 4) / height).max(1) as usize + 1;
    if value.chars.is_empty() && !focused {
        let hint: Vec<char> = hint_lines(placeholder).collect::<Vec<_>>().join("\n").chars().collect();
        for (index, row) in self::rows(rect, &hint).iter().take(available_rows).enumerate() {
            let top = row_top(rect, y, index);
            match row_line(rect, &hint, row) {
                Some(line) => line.draw(canvas, rect.x + 6 + row_left(rect, &line), top, 0x75818b),
                None => canvas.text(rect.x + 6, top, &row_text(&hint, row), rect.scale, 0x75818b),
            }
        }
    }
    for (index, row) in rows
        .iter()
        .enumerate()
        .skip(value.offset)
        .take(available_rows)
    {
        let top = row_top(rect, y, index - value.offset);
        let line = row_line(rect, &value.chars, row);
        let left = rect.x + 6 - value.side + line.as_ref().map_or(0, |line| row_left(rect, line));
        let first = selected.start.max(row.start).min(row.end);
        let last = selected.end.max(row.start).min(row.end);
        if focused && first < last {
            let mut mark = |x: i32, width: i32| canvas.fill_rect(left + x, top, width.max(1), height, 0xb4d8fa);
            if let Some(line) = &line {
                line.ranges(first - row.start..last - row.start).for_each(|(x, width)| mark(x, width));
            } else {
                let advance = GLYPH_ADVANCE * rect.scale;
                mark((first - row.start) as i32 * advance, (last - first) as i32 * advance);
            }
        }
        if let Some(line) = &line {
            line.draw(canvas, left, top, color);
            if focused && first < last {
                line.draw_range(canvas, left, top, 0x203847, first - row.start..last - row.start);
            }
        } else {
            canvas.text(left, top, &row_text(&value.chars, row), rect.scale, color);
        }
        if focused && caret_row == index {
            canvas.fill_rect(
                rect.x + 6 - value.side + x_at(rect, value, row, value.cursor),
                top,
                1,
                height,
                color,
            );
        }
    }
    canvas.set_clip(Some(clip));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_end_before_whole_characters() {
        let mut app = App::new();
        app.document = html::parse("<textarea id=q cols=3 rows=2></textarea>");
        app.forms = Forms::new(&app.document);
        app.reflow();
        let mut rect = app.page.controls[0].clone();
        let mut value = Editor::default();
        // A flag, a letter with a mark, and the same between letters of the other direction.
        for text in ["x\u{1f1e9}\u{1f1ea}\u{1f1eb}\u{1f1f7}xe\u{301}x", "\u{5d0}\u{5d1}\u{5b8}\u{5d2}\u{1f1e9}\u{1f1ea}\u{5d0}"] {
            value.set(text);
            let starts: Vec<usize> = crate::text_graphemes::starts(&value.chars).collect();
            let mut divided = false;
            for width in 13..120 {
                rect.width = width;
                let rows = lines(&rect, &value);
                assert!(rows.iter().all(|row| starts.contains(&row.start)), "{width} {rows:?}");
                assert_eq!(rows.iter().map(|row| row.len()).sum::<usize>(), value.chars.len(), "{width}");
                divided |= rows.len() > 1;
            }
            assert!(divided);
        }
    }

    #[test]
    fn textarea_wraps_without_changing_values_and_hit_testing_tracks_visible_rows() {
        let document = html::parse("<textarea id=q cols=3 rows=2></textarea>");
        let mut app = App::new();
        app.document = document;
        app.forms = Forms::new(&app.document);
        app.reflow();
        let node = *app.forms.controls.keys().next().unwrap();
        let rect = app
            .page
            .controls
            .iter()
            .find(|rect| rect.node == node)
            .unwrap()
            .clone();
        app.forms.script_set_value(node, "abc\ndef\nghi").unwrap();
        let value = &mut app.forms.controls.get_mut(&node).unwrap().value;
        let before = value.text();
        sync(&rect, value);
        assert!(value.offset > 0, "caret on last line must scroll into view");
        assert_eq!(
            value.text(),
            before,
            "visual wrapping must not edit form data"
        );
        let rows = lines(&rect, value);
        let at = character_at(&rect, value, rect.x + 6, rect.y + 4);
        assert_eq!(at, rows[value.offset].start);
        value.move_to(0, false);
        sync(&rect, value);
        assert_eq!(value.offset, 0);
        assert_eq!(
            character_at(&rect, value, rect.x + 6, rect.y + 4 + line_height(&rect)),
            rows[1].start
        );
    }

    /// A text area whose rows hold this many letters of the built-in font.
    fn area(style: &str, attributes: &str, text: &str, letters: i32) -> (layout::ControlBox, Editor) {
        let mut app = App::new();
        app.document = html::parse(&format!("<style>textarea{{{style}}}</style><div style='white-space:nowrap'><textarea {attributes}></textarea></div>"));
        app.forms = Forms::new(&app.document);
        app.reflow();
        let mut rect = app.page.controls[0].clone();
        rect.text_font = None;
        rect.width = 12 + letters * GLYPH_ADVANCE * rect.scale;
        let mut value = Editor::default();
        value.chars = text.chars().collect();
        (rect, value)
    }

    fn rows_of(style: &str, attributes: &str, text: &str, letters: i32) -> Vec<String> {
        let (rect, value) = area(style, attributes, text, letters);
        lines(&rect, &value).iter().map(|row| row_text(&value.chars, row)).collect()
    }

    #[test]
    fn rows_end_between_words() {
        assert_eq!(rows_of("", "", "one two three", 7), ["one two ", "three"]);
        assert_eq!(rows_of("", "", "one two three", 8), ["one two ", "three"]);
        assert_eq!(rows_of("", "", "one   two", 3), ["one   ", "two"]);
        assert_eq!(rows_of("", "", "a\n\nb c\n", 9), ["a", "", "b c", ""]);
        // A word that fits into a row of its own stays whole.
        assert_eq!(rows_of("", "", "ab cdefgh ij", 6), ["ab ", "cdefgh ", "ij"]);
        assert_eq!(rows_of("", "", "ab cdefgh", 4), ["ab ", "cdef", "gh"]);
        assert_eq!(rows_of("", "", "well-known 日月火", 6), ["well-", "known ", "日月火"]);
        assert_eq!(rows_of("", "", "", 6), [""]);
        assert_eq!(rows_of("", "", "e\u{301}e\u{301}", 1), ["e\u{301}", "e\u{301}"]);
    }

    #[test]
    fn rows_follow_the_style_of_the_page() {
        assert_eq!(rows_of("word-break:break-all", "", "ab cdefgh", 4), ["ab c", "defg", "h"]);
        assert_eq!(rows_of("word-break:keep-all", "", "日月 火水", 3), ["日月 ", "火水"]);
        assert_eq!(rows_of("line-break:anywhere", "", "ab, cd", 2), ["ab", ", ", "cd"]);
        assert_eq!(rows_of("overflow-wrap:normal", "", "ab cdefgh ij", 4), ["ab ", "cdefgh ", "ij"]);
        assert_eq!(rows_of("white-space:break-spaces", "", "ab   c", 3), ["ab ", "  c"]);
        assert_eq!(rows_of("white-space:normal", "", "ab  cd\nef", 4), ["ab  ", "cd", "ef"]);
        for (style, attributes) in [("", "wrap=off"), ("", "wrap=OFF"), ("white-space:nowrap", ""), ("white-space:pre", "wrap=hard")] {
            assert_eq!(rows_of(style, attributes, "one two\nthree", 3), ["one two", "three"], "{style} {attributes}");
        }
        assert_eq!(rows_of("white-space:pre-wrap", "wrap=off", "one two", 3), ["one ", "two"]);
        for attributes in ["wrap=soft", "wrap=hard", "wrap"] { assert_eq!(rows_of("", attributes, "one two", 3), ["one ", "two"]); }
    }

    #[test]
    fn separators_end_the_rows_of_a_text_area() {
        for separator in SEPARATORS {
            for (style, attributes) in [("", ""), ("", "wrap=off"), ("white-space:break-spaces", "")] {
                assert_eq!(rows_of(style, attributes, &format!("ab{separator}cd{separator}{separator}"), 9), [format!("ab{separator}"), format!("cd{separator}"), separator.to_string(), String::new()]);
            }
            let (rect, value) = area("", "", &format!("ab{separator}cd"), 9);
            let rows = lines(&rect, &value);
            assert_eq!((last_place(&value.chars, &rows[0]), last_place(&value.chars, &rows[1]), row_for(&rows, 3)), (2, 5, 1));
        }
    }

    #[test]
    fn soft_hyphens_divide_the_words_of_a_text_area() {
        let (rect, value) = area("", "", "inter\u{ad}national", 9);
        let rows = lines(&rect, &value);
        assert_eq!(rows, [0..6, 6..14]);
        assert!(rect.rows.hyphenates(&value.chars[rows[0].clone()], value.chars.get(rows[0].end)));
        assert_eq!(rows_of("hyphens:none", "", "in\u{ad}ter\u{ad}n", 8), ["in\u{ad}ter\u{ad}n"]);
        let (rect, value) = area("hyphens:none", "", "in\u{ad}ter", 4);
        assert!(lines(&rect, &value).iter().all(|row| !rect.rows.hyphenates(&value.chars[row.clone()], value.chars.get(row.end))));
    }

    #[test]
    fn a_divided_word_keeps_its_direction_and_shows_its_hyphen_behind_it() {
        let hebrew: Vec<char> = "\u{5d0} in\u{ad}ter".chars().collect();
        let levels = crate::bidi::levels(&hebrew, Some(true));
        assert_eq!(crate::text_line::parts(&hebrew, &levels, true), [(0..2, 1), (2..8, 2)]);
        // The row that ends with the soft hyphen.
        assert_eq!(crate::text_line::parts(&hebrew[..5], &levels[..5], true), [(0..2, 1), (2..5, 2)]);
        assert_eq!(crate::text_line::parts(&hebrew[..2], &levels[..2], true), [(0..2, 1)]);
    }

    #[test]
    fn the_caret_stays_inside_and_in_its_row() {
        let (rect, mut value) = area("", "", "one   two", 3);
        let letter = GLYPH_ADVANCE * rect.scale;
        let rows = lines(&rect, &value);
        // Spaces hang at the end of the row, and the caret waits at its side.
        assert_eq!([2, 3, 4, 5].map(|at| x_at(&rect, &value, &rows[0], at)), [2 * letter, 3 * letter, 3 * letter, 3 * letter]);
        // Behind them the next row begins.
        assert_eq!((last_place(&value.chars, &rows[0]), row_for(&rows, 6), hit(&rect, &value, &rows[0], 900)), (5, 1, 5));
        assert_eq!((last_place(&value.chars, &rows[1]), hit(&rect, &value, &rows[1], 900)), (9, 9));
        value.cursor = 5;
        sync(&rect, &mut value);
        assert_eq!(value.side, 0);
    }

    #[test]
    fn text_without_wrapping_is_scrolled_to_the_caret() {
        let (mut rect, mut value) = area("", "wrap=off", "abcdefghij\nkl", 4);
        rect.height = 80;
        let letter = GLYPH_ADVANCE * rect.scale;
        let mut at = |cursor: usize| { value.cursor = cursor; sync(&rect, &mut value); value.side / letter };
        assert_eq!([at(3), at(4), at(7), at(5), at(3), at(2), at(10), at(12), at(0)], [0, 0, 3, 3, 3, 2, 6, 1, 0]);
        value.cursor = 10;
        sync(&rect, &mut value);
        // The pointer finds the letters where they are drawn.
        let (left, top) = (rect.x + 6, rect.y + 4);
        assert_eq!(character_at(&rect, &value, left + letter, top), 7);
        assert_eq!(character_at(&rect, &value, left, top), 6);
        value.set("");
        assert_eq!((value.side, value.offset), (0, 0));
    }

    #[test]
    fn long_texts_are_divided_quickly() {
        for text in ["word and word ".repeat(2_300), "日".repeat(32_000), "a".repeat(32_000), " ".repeat(32_000), "\u{ad}a".repeat(16_000)] {
            let (rect, value) = area("", "", &text, 40);
            let start = std::time::Instant::now();
            let rows = lines(&rect, &value);
            assert_eq!(rows.iter().map(|row| row.len()).sum::<usize>(), value.chars.len());
            assert!(start.elapsed().as_secs() < 5);
        }
    }
}
