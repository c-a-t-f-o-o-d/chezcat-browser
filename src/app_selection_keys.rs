//! Keys that select text of a page: Ctrl+A for all of it, and Shift with the
//! arrows, Home and End to move the end of what the user has begun to select.
use super::{App, Focus, Selection, TextPoint};
use crate::app::page_presentation::shown_page::{texts, ShownContent, ShownText};

/// The text around a point up to the next paragraphs. It can be this long at
/// each side.
const REACH: usize = 32_768;

pub(in crate::app) struct Paragraph {
    pub(in crate::app) text: Vec<char>,
    /// Where each character is. Spaces between two runs are in none.
    places: Vec<Option<TextPoint>>,
    /// The runs that it has.
    runs: std::ops::Range<usize>,
}

impl Paragraph {
    /// The lines of one paragraph, with the spaces that stand between runs,
    /// and the place of the point in them.
    pub(in crate::app) fn around(page: &dyn ShownContent, point: TextPoint) -> Option<(Self, usize)> {
        page.text(point.run)?;
        let first = (1..=point.run).rev().scan(0, |length, at| {
            *length += page.text(at - 1)?.text().len();
            (page.text(at)?.separator() != "\n" && *length <= REACH).then_some(at - 1)
        }).last().unwrap_or(point.run);
        let (mut own, mut place) = (Self { text: Vec::new(), places: Vec::new(), runs: first..first }, 0);
        for (index, run) in texts(page).skip(first) {
            if index > first {
                if index > point.run && (run.separator() == "\n" || own.text.len() - place > REACH) { break; }
                own.text.extend(run.separator().chars());
                own.places.resize(own.text.len(), None);
            }
            if index == point.run { place = own.text.len() + point.offset; }
            own.text.extend(run.text().chars());
            own.places.extend((0..own.text.len() - own.places.len()).map(|offset| Some(TextPoint { run: index, offset })));
            own.runs.end = index + 1;
        }
        Some((own, place))
    }

    /// The first and the last character of a part that a run has.
    pub(in crate::app) fn ends(&self, range: std::ops::Range<usize>) -> Option<(TextPoint, TextPoint)> {
        let mut own = self.places.get(range)?.iter().flatten();
        let first = *own.next()?;
        Some((first, own.next_back().copied().unwrap_or(first)))
    }

    /// The point at an edge of the text. Before a space that no run has, this
    /// is the end of the run there.
    fn point(&self, at: usize) -> Option<TextPoint> {
        if let Some(Some(point)) = self.places.get(at) { return Some(*point); }
        let before = (*self.places.get(at.checked_sub(1)?)?)?;
        Some(TextPoint { offset: before.offset + 1, ..before })
    }
}

fn last(run: &dyn ShownText) -> usize { run.text().chars().count() }
/// The room of a run across its line, and that along it.
fn rooms(run: &dyn ShownText) -> [[i32; 2]; 2] {
    let (across, along) = ([run.x(), run.x().saturating_add(run.width())], [run.y(), run.y().saturating_add(run.height())]);
    if run.lies() { [across, along] } else { [along, across] }
}
fn middle([start, end]: [i32; 2]) -> i32 { start + (end - start) / 2 }
/// Whether two runs stand on one line: the middle of one is in the other.
fn beside(one: &dyn ShownText, other: &dyn ShownText) -> bool {
    let (a, b) = (rooms(one)[0], rooms(other)[0]);
    one.lies() == other.lies() && ((b[0]..b[1]).contains(&middle(a)) || (a[0]..a[1]).contains(&middle(b)))
}

/// A pixel of the page at a point, in the middle of the line.
fn pixel(page: &dyn ShownContent, point: TextPoint) -> Option<[i32; 2]> {
    let run = page.text(point.run)?;
    let (from, to) = (run.part(0, 0).0, run.part(0, point.offset));
    let along = if point.offset == 0 { from } else if to.0 < from { to.0 } else { to.0.saturating_add(to.1) };
    let area = crate::paint::ClipRect::new(run.x(), run.y(), run.width(), run.height());
    let out = crate::paint::Quarters::new(area, run.quarters()).out(crate::paint::ClipRect::new(along, run.y().saturating_add(run.thickness() / 2), 1, 1));
    Some([out.left, out.top])
}

/// The nearest point of the next line in a direction of the screen. Lines
/// follow each other as they do in the document, so columns and cells keep
/// their order. The cells of a row can have several lines, so some more texts
/// are looked at for the same line. `aim` is where the first of these steps began.
fn other_line(page: &dyn ShownContent, from: TextPoint, aim: i32, [down, turned]: [bool; 2]) -> Option<TextPoint> {
    let own = page.text(from.run)?;
    let here = middle(rooms(own)[0]);
    let step = |forward: bool| {
        let next = |at: usize| if forward { Some(at + 1).filter(|&at| at < page.text_count()) } else { at.checked_sub(1) };
        let mut at = next(from.run)?;
        let passed = |run: &dyn ShownText| last(run) != 0 && run.lies() == turned && !beside(run, own) && (middle(rooms(run)[0]) > here) == down;
        while !page.text(at).is_some_and(passed) { at = next(at)?; }
        let line = page.text(at)?;
        let mut best: Option<(i32, usize)> = None;
        for _ in 0..512 {
            let run = page.text(at)?;
            let room = rooms(run)[1];
            let far = (room[0] - aim).max(aim - room[1]).max(0);
            if last(run) != 0 && beside(run, line) && best.is_none_or(|best| far < best.0) { best = Some((far, at)); }
            match next(at) { Some(following) => at = following, None => break }
        }
        Some((best?.1, (middle(rooms(line)[0]) - here).abs()))
    };
    // Lines that run down the page can follow each other to either side.
    let run = if turned { [step(true), step(false)].into_iter().flatten().min_by_key(|found| found.1)?.0 } else { step(down)?.0 };
    let text = page.text(run)?;
    let (x, y) = if turned { (middle(rooms(text)[0]), aim) } else { (aim, middle(rooms(text)[0])) };
    Some(TextPoint { run, offset: text.character_at(text.place(x, y).0).min(last(text)) })
}

/// The first or the last point of the line.
fn line_end(page: &dyn ShownContent, from: TextPoint, end: bool) -> Option<TextPoint> {
    let mut at = from.run;
    loop {
        let (next, before) = if end { (at + 1, at + 1) } else { (at.checked_sub(1).unwrap_or(usize::MAX), at) };
        let (Some(run), Some(own), Some(border)) = (page.text(next), page.text(at), page.text(before)) else { break };
        if border.separator() == "\n" || !beside(run, own) { break; }
        at = next;
    }
    Some(TextPoint { run: at, offset: if end { last(page.text(at)?) } else { 0 } })
}

/// The next edge of a character of the reader or of a word.
fn step(page: &dyn ShownContent, from: TextPoint, forward: bool, words: bool) -> Option<TextPoint> {
    let (own, at) = Paragraph::around(page, from)?;
    let edge = |at: usize| match (words, forward) {
        (true, true) => crate::text_words::after(&own.text, at),
        (true, false) => crate::text_words::before(&own.text, at),
        (false, true) => crate::text_graphemes::starts(&own.text).find(|&next| next > at).unwrap_or(own.text.len()),
        (false, false) => crate::text_graphemes::starts(&own.text).take_while(|&next| next < at).last().unwrap_or(0),
    };
    let to = edge(at);
    if to != at { return own.point(to); }
    // The end of this paragraph, so the next one begins.
    if forward {
        page.text(own.runs.end).map(|_| TextPoint { run: own.runs.end, offset: 0 })
    } else {
        let run = own.runs.start.checked_sub(1)?;
        Some(TextPoint { run, offset: last(page.text(run)?) })
    }
}

/// Where Shift and a key move the end of a selection. `aim` is the place along
/// the lines to which steps between lines keep.
fn extended(page: &dyn ShownContent, from: TextPoint, aim: i32, key: u32, ctrl: bool) -> Option<TextPoint> {
    let run = page.text(from.run)?;
    let (start, end) = (TextPoint { run: 0, offset: 0 }, page.text_count().checked_sub(1).and_then(|run| Some(TextPoint { run, offset: last(page.text(run)?) }))?);
    if matches!(key, 0x23 | 0x24) { return if ctrl { Some(if key == 0x23 { end } else { start }) } else { line_end(page, from, key == 0x23) }; }
    let (lies, forward) = (run.lies(), matches!(key, 0x27 | 0x28));
    if matches!(key, 0x26 | 0x28) != lies {
        return Some(other_line(page, from, aim, [forward, lies]).unwrap_or(if forward != lies { end } else { start }));
    }
    // Text that is turned twice or runs up goes the other way, and so do
    // letters from right to left.
    step(page, from, (forward != matches!(run.quarters(), 2 | 3)) != run.rtl(), ctrl)
}

impl App {
    /// Acts on a key that selects text of the page.
    pub(in crate::app) fn selection_key(&mut self, key: u32, ctrl: bool, shift: bool) -> bool {
        if self.focus != Focus::Page { return false; }
        let Some(page) = self.input_viewport() else { return false };
        if ctrl && !shift && key == 0x41 {
            let Some(run) = page.text_count().checked_sub(1) else { return true };
            let end = TextPoint { run, offset: page.text(run).map_or(0, last) };
            self.selection = Some(Selection { start: TextPoint { run: 0, offset: 0 }, end });
            self.request_native_presentation();
            return true;
        }
        let Some(selection) = self.selection.filter(|_| shift && matches!(key, 0x23..=0x28)) else { return false };
        let Some([x, y]) = pixel(page, selection.end) else { return false };
        let across = page.text(selection.end.run).is_some_and(|run| matches!(key, 0x26 | 0x28) != run.lies() && !matches!(key, 0x23 | 0x24));
        let here = if page.text(selection.end.run).is_some_and(|run| run.lies()) { y } else { x };
        let aim = self.selection_aim.filter(|aim| across && aim.0 == selection.end).map_or(here, |aim| aim.1);
        let Some(end) = extended(page, selection.end, aim, key, ctrl) else { return true };
        let row = page.text(end.run).and_then(|run| Some((pixel(page, end)?[1], if run.lies() { 1 } else { run.height() })));
        self.selection = Some(Selection { end, ..selection });
        self.selection_aim = across.then_some((end, aim));
        if let Some((y, height)) = row {
            let (top, bottom) = (y - height / 2, y + height - height / 2);
            if top < self.scroll { self.scroll_for_user(top); }
            else if bottom > self.scroll.saturating_add(self.viewport_height()) { self.scroll_for_user(bottom - self.viewport_height()); }
        }
        self.request_native_presentation();
        true
    }
}
