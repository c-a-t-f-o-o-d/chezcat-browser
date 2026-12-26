//! Bounded native textarea editing and painting. The shared form value remains
//! authoritative; visual soft wraps never add characters to submitted values.
use super::*;
use crate::text_line::TextLine;
use std::ops::Range;

pub(super) fn hint_lines(text:&str)->impl Iterator<Item=&str>{
    let mut pending=Some(text);
    std::iter::from_fn(move||{let text=pending.take()?;if let Some(index)=text.find(['\r','\n']){let mut end=index+1;if text.as_bytes()[index]==b'\r'&&text.as_bytes().get(end)==Some(&b'\n'){end+=1;}pending=Some(&text[end..]);Some(&text[..index])}else{Some(text)}})
}
pub(super) fn single_line_hint(text:&str)->std::borrow::Cow<'_,str>{
    if text.contains(['\r','\n']){std::borrow::Cow::Owned(text.chars().filter(|&ch|ch!='\r'&&ch!='\n').collect())}else{std::borrow::Cow::Borrowed(text)}
}

fn line_height(rect: &layout::ControlBox) -> i32 {
    rect.text_font
        .as_ref()
        .map_or((GLYPH_HEIGHT + 2) * rect.scale, |font| font.height() + 2)
        .max(1)
}

fn lines(rect: &layout::ControlBox, value: &Editor) -> Vec<Range<usize>> {
    let available = (rect.width - 12).max(1);
    let mut rows = Vec::new();
    let (mut start, mut width) = (0, 0);
    let mut pen = crate::text::Pen::default();
    let mut joined = joined_advances(rect, value, 0);
    for (index, &ch) in value.chars.iter().enumerate() {
        if ch == '\n' {
            rows.push(start..index);
            start = index + 1;
            width = 0;
            pen = crate::text::Pen::default();
            joined = joined_advances(rect, value, start);
            continue;
        }
        if let Some((first, advances)) = &joined {
            if index > start && advances[index + 1 - first] - advances[start - first] > available {
                let end = crate::text_graphemes::floor(&value.chars, index);
                if end > start {
                    rows.push(start..end);
                    start = end;
                }
            }
            continue;
        }
        let next = rect.text_font.as_ref().map_or_else(
            || width + GLYPH_ADVANCE * rect.scale,
            |font| font.advance_pen(&mut pen, ch),
        );
        // A row ends before a whole character of the reader.
        let end = if next > available { crate::text_graphemes::floor(&value.chars, index) } else { start };
        if end > start {
            rows.push(start..end);
            start = end;
            pen = crate::text::Pen::default();
            width = 0;
            for &ch in &value.chars[start..=index] {
                width = rect.text_font.as_ref().map_or_else(|| width + GLYPH_ADVANCE * rect.scale, |font| font.advance_pen(&mut pen, ch));
            }
        } else {
            width = next;
        }
    }
    rows.push(start..value.chars.len());
    rows
}

fn paragraph(value: &Editor, index: usize) -> Range<usize> {
    let start = value.chars[..index].iter().rposition(|&ch| ch == '\n').map_or(0, |at| at + 1);
    let end = value.chars[index..].iter().position(|&ch| ch == '\n').map_or(value.chars.len(), |at| index + at);
    start..end
}

/// The room that letters take which join each other or change their order.
/// Other text is measured letter by letter.
fn joined_advances(rect: &layout::ControlBox, value: &Editor, start: usize) -> Option<(usize, Vec<i32>)> {
    let font = rect.text_font.as_ref()?;
    let characters = &value.chars[paragraph(value, start)];
    crate::bidi::needed(characters).then(|| (start, font.line(&characters.iter().collect::<String>(), rect.rtl).advances()))
}

/// A row of a paragraph, whose letters all count for the order of the row.
fn row_line(rect: &layout::ControlBox, value: &Editor, row: &Range<usize>) -> Option<TextLine> {
    let font = rect.text_font.as_ref()?;
    let paragraph = paragraph(value, row.start);
    let characters = &value.chars[paragraph.clone()];
    let needed = crate::bidi::needed(characters);
    let rtl = rect.rtl.unwrap_or_else(|| needed && crate::bidi::begins_right_to_left(characters));
    if !needed && !rtl { return Some(font.line(&row_text(value, row), Some(false))); }
    let levels = crate::bidi::levels(characters, Some(rtl));
    let row = row.start - paragraph.start..row.end - paragraph.start;
    Some(font.leveled_line(&characters[row.clone()], &levels[row], rtl))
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

fn row_text(value: &Editor, row: &Range<usize>) -> String {
    value.chars[row.clone()].iter().collect()
}

fn x_at(rect: &layout::ControlBox, value: &Editor, row: &Range<usize>, index: usize) -> i32 {
    let offset = index.saturating_sub(row.start).min(row.len());
    row_line(rect, value, row)
        .map_or(offset as i32 * GLYPH_ADVANCE * rect.scale, |line| row_left(rect, &line) + line.x(offset))
}

fn hit(rect: &layout::ControlBox, value: &Editor, row: &Range<usize>, x: i32) -> usize {
    row.start
        + row_line(rect, value, row)
            .map_or_else(
                || (x.max(0) / (GLYPH_ADVANCE * rect.scale).max(1)) as usize,
                |line| line.hit(x - row_left(rect, &line)),
            )
            .min(row.len())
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
}

fn row_at(rect: &layout::ControlBox, value: &Editor, document_y: i32) -> Range<usize> {
    let mut rows = lines(rect, value);
    let row = (value.offset + ((document_y - rect.y - 4).max(0) / line_height(rect)) as usize)
        .min(rows.len() - 1);
    rows.swap_remove(row)
}

pub(super) fn character_at(
    rect: &layout::ControlBox,
    value: &Editor,
    x: i32,
    document_y: i32,
) -> usize {
    hit(rect, value, &row_at(rect, value, document_y), x - rect.x - 6)
}

/// The character that is drawn at a place.
pub(super) fn character_under(rect: &layout::ControlBox, value: &Editor, x: i32, document_y: i32) -> usize {
    let row = row_at(rect, value, document_y);
    let x = x - rect.x - 6;
    let Some(line) = row_line(rect, value, &row) else { return hit(rect, value, &row, x); };
    row.start + line.under(x - row_left(rect, &line)).min(row.len())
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
        let value = &self.forms.controls[&node].value;
        let rows = lines(rect, value);
        let index = row_for(&rows, value.cursor);
        let position = match key {
            0x24 => rows[index].start,
            0x23 => rows[index].end,
            _ => {
                let next = if key == 0x26 {
                    index.saturating_sub(1)
                } else {
                    (index + 1).min(rows.len() - 1)
                };
                let x = x_at(rect, value, &rows[index], value.cursor);
                hit(rect, value, &rows[next], x)
            }
        };
        self.forms
            .controls
            .get_mut(&node)
            .unwrap()
            .value
            .move_to(position, shift);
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
        for (index,hint) in hint_lines(placeholder).take(available_rows).enumerate(){
            let top=y+4+index as i32*height;
            if let Some(font)=&rect.text_font{let line=font.line(&font.fit(hint,(rect.width-12).max(0)),rect.rtl);line.draw(canvas,rect.x+6+row_left(rect,&line),top,0x75818b);}
            else{let cells=((rect.width-12)/(GLYPH_ADVANCE*rect.scale).max(1)).max(0)as usize;canvas.text(rect.x+6,top,&fit_text(hint,cells),rect.scale,0x75818b);}
        }
    }
    for (index, row) in rows
        .iter()
        .enumerate()
        .skip(value.offset)
        .take(available_rows)
    {
        let top = y + 4 + (index - value.offset) as i32 * height;
        let line = row_line(rect, value, row);
        let left = rect.x + 6 + line.as_ref().map_or(0, |line| row_left(rect, line));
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
            canvas.text(left, top, &row_text(value, row), rect.scale, color);
        }
        if focused && caret_row == index {
            canvas.fill_rect(
                rect.x + 6 + x_at(rect, value, row, value.cursor),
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
}
