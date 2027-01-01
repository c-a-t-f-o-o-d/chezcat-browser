//! Selected text in terms of the document, so that it stays selected when the
//! page is laid out again. Lines, sizes and fonts change which runs a text has,
//! and with them the numbers that a selection names.
use super::{App, Selection, TextPoint};
use crate::app::page_presentation::shown_page::{texts, ShownContent};
use crate::wire::wire;

/// An edge between two characters of a text in the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) struct Place {
    node: usize,
    /// How many characters stand before it that are no white space. Lines leave
    /// white space out, and it can stand between two runs.
    letters: usize,
    /// How much white space stands behind the last one of them.
    spaces: usize,
    /// Tells whether the characters before it are still the same.
    before: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) struct Places { start: Place, end: Place }

/// What is selected when a page is painted.
#[derive(Clone, Copy)]
pub(in crate::app) enum Marked {
    /// In the runs of the layout that is painted.
    Points(Selection),
    /// In the document. The layout can be newer than the one of the window.
    Places(Places),
}

wire!(struct Place { node, letters, spaces, before });
wire!(struct Places { start, end });
wire!(enum Marked { Points(selection), Places(places) });

impl Place {
    fn first(node: usize) -> Self { Self { node, letters: 0, spaces: 0, before: 0xcbf2_9ce4_8422_2325 } }

    fn pass(&mut self, character: char) {
        if character.is_whitespace() { self.spaces += 1; return; }
        (self.letters, self.spaces) = (self.letters + 1, 0);
        // A page can show the same words in capitals.
        for part in character.to_lowercase() { self.before = (self.before ^ u64::from(part)).wrapping_mul(0x0100_0000_01b3); }
    }

    fn of(page: &dyn ShownContent, point: TextPoint) -> Option<Self> {
        let node = page.text(point.run)?.node();
        let mut place = Self::first(node);
        let mut first = true;
        for (index, run) in texts(page).take(point.run + 1).filter(|(_, run)| run.node() == node) {
            if !std::mem::take(&mut first) { run.separator().chars().for_each(|character| place.pass(character)); }
            let count = if index == point.run { point.offset } else { usize::MAX };
            run.text().chars().take(count).for_each(|character| place.pass(character));
        }
        Some(place)
    }

    /// The same edge in another layout. In a text that has changed before it,
    /// this is the start, as for the ends of a range in the document.
    fn find(&self, page: &dyn ShownContent) -> Option<TextPoint> {
        let mut at = Self::first(self.node);
        let (mut start, mut last) = (None, None);
        let found = 'found: {
            for (run, text) in texts(page).filter(|(_, run)| run.node() == self.node) {
                if last.is_some() { text.separator().chars().for_each(|character| at.pass(character)); }
                start.get_or_insert(TextPoint { run, offset: 0 });
                let mut offset = 0;
                for character in text.text().chars() {
                    if at.letters == self.letters && (at.spaces >= self.spaces || !character.is_whitespace()) { break 'found Some(TextPoint { run, offset }); }
                    at.pass(character);
                    offset += 1;
                }
                last = Some(TextPoint { run, offset });
                if at.letters == self.letters && at.spaces >= self.spaces { break; }
            }
            last
        };
        found.filter(|_| at.letters == self.letters && at.before == self.before).or(start)
    }
}

impl Places {
    pub(in crate::app) fn of(page: &dyn ShownContent, selection: Selection) -> Option<Self> {
        Some(Self { start: Place::of(page, selection.start)?, end: Place::of(page, selection.end)? })
    }

    /// Nothing, if the page does not show one of the texts any more.
    pub(in crate::app) fn find(&self, page: &dyn ShownContent) -> Option<Selection> {
        Some(Selection { start: self.start.find(page)?, end: self.end.find(page)? })
    }
}

impl Marked {
    pub(in crate::app) fn points(&self, page: &dyn ShownContent) -> Option<Selection> {
        match self {
            Self::Points(selection) => Some(*selection),
            Self::Places(places) => places.find(page),
        }
    }
}

impl App {
    /// What is selected in the content that the window shows.
    pub(in crate::app) fn selected_places(&self) -> Option<Places> {
        self.selection.and_then(|selection| Places::of(self.input_viewport()?, selection))
    }

    /// The same before the window lays out its page again. Another document or
    /// view has other texts.
    pub(in crate::app) fn places_to_keep(&self) -> Option<Places> {
        self.selected_places().filter(|_| self.laid_out == Some((self.script_epoch, self.view)))
    }
}

