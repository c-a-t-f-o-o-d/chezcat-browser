//! What the window knows about the content of a page: where text, controls,
//! links and pictures are, and what a pointer meets. The page makes this copy
//! of its layout for every frame. Everything else about a layout stays there.
use crate::css::BackgroundImage;
use crate::drawing_targets::Targets;
use crate::image::Placed;
use crate::layout::LayoutLimit;
use crate::paint::{ClipRect, GLYPH_ADVANCE};
use std::collections::HashMap;
use std::sync::Arc;

/// A text with one appearance on one line.
pub(crate) trait ShownText {
    /// The text of the document that it shows a part of.
    fn node(&self) -> usize;
    fn x(&self) -> i32;
    fn y(&self) -> i32;
    fn width(&self) -> i32;
    fn height(&self) -> i32;
    fn text(&self) -> &str;
    /// What stands between the text before and this one.
    fn separator(&self) -> &'static str;
    /// The nearest edge of a character of the reader, from the left side of
    /// the text before it is turned.
    fn character_at(&self, x: i32) -> usize;
    /// The left side and the width of a part of the text, before it is turned.
    fn part(&self, start: usize, end: usize) -> (i32, i32);
    /// How often the text is turned to the right, by a quarter each time.
    fn quarters(&self) -> u8;
    /// Whether its characters follow each other to the left, before it is turned.
    fn rtl(&self) -> bool;
    /// Whether the text runs up or down.
    fn lies(&self) -> bool { self.quarters() % 2 == 1 }
    /// The room of the text from its upper to its lower side, before it is turned.
    fn thickness(&self) -> i32 { if self.lies() { self.width() } else { self.height() } }
    /// Where a pixel of the page is in the text before it is turned: from its
    /// left side, and from its upper one.
    fn place(&self, x: i32, y: i32) -> (i32, i32) {
        let area = ClipRect::new(self.x(), self.y(), self.width(), self.height());
        let pixel = crate::paint::Quarters::new(area, self.quarters()).back(ClipRect::new(x, y, 1, 1));
        (pixel.left.saturating_sub(area.left), pixel.top.saturating_sub(area.top))
    }
    /// How far a pixel is from the text, beside it and above or below it.
    fn apart(&self, x: i32, y: i32) -> (i64, i64) {
        let far = |at: i32, start: i32, size: i32| {
            let (at, start) = (i64::from(at), i64::from(start));
            (start - at).max(at - start - i64::from(size)).max(0)
        };
        (far(x, self.x(), self.width()), far(y, self.y(), self.height()))
    }
}

/// The text that is meant by a pixel outside of all texts: the one on the
/// nearest line, and there the nearest one. Lines that run across the page and
/// lines that run down it are each searched in their own way.
pub(crate) fn nearest<'a>(texts: impl Iterator<Item = (usize, &'a dyn ShownText)>, x: i32, y: i32) -> Option<(usize, &'a dyn ShownText)> {
    let mut best: [Option<((i64, i64), usize, &dyn ShownText)>; 2] = [None; 2];
    for (index, text) in texts {
        let (beside, above) = text.apart(x, y);
        let far = if text.lies() { (beside, above) } else { (above, beside) };
        let best = &mut best[usize::from(text.lies())];
        if best.is_none_or(|best| far < best.0) { *best = Some((far, index, text)); }
    }
    let way = |far: (i64, i64)| i128::from(far.0) * i128::from(far.0) + i128::from(far.1) * i128::from(far.1);
    best.into_iter().flatten().min_by_key(|best| way(best.0)).map(|(_, index, text)| (index, text))
}

/// What the pointer meets. Node 0 stands for no element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Hit<'a> {
    pub(crate) node: usize,
    pub(crate) control: Option<usize>,
    pub(crate) link: Option<(usize, &'a str)>,
}

/// One painted thing, in paint order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub(crate) kind: PartKind,
    pub(crate) area: ClipRect,
    pub(crate) clip: Option<ClipRect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PartKind {
    /// The index of a text.
    Text(usize),
    /// The color behind an element, and whether the element is positioned.
    Color(bool),
    Image(usize),
    Background(usize),
    /// The element of a control, and the picture on it.
    Control(usize, Option<usize>),
}

/// The place of a control and what input has to know about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ControlPlace {
    pub(crate) node: usize,
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) scale: i32,
    /// Whether the text begins on the right side, if that is fixed.
    pub(crate) rtl: Option<bool>,
    /// Where the picture of an image button starts.
    pub(crate) image: Option<(i32, i32)>,
}

/// The content of a page on the screen.
pub(crate) trait ShownContent {
    fn height(&self) -> i32;
    fn scroll_width(&self) -> i32;
    /// The page starts at its right side and goes on to the left.
    fn from_right(&self) -> bool;
    /// Whether the user cannot scroll it sideways, and up and down.
    fn held(&self) -> [bool; 2];
    /// Whether a part stays in its place when the page scrolls.
    fn has_fixed_paint(&self) -> bool;
    /// The element that is met where no other one is.
    fn root(&self) -> Option<usize>;
    /// The limit that kept a part of the page out.
    fn reached_limit(&self) -> Option<LayoutLimit>;
    fn text_count(&self) -> usize;
    fn text(&self, index: usize) -> Option<&dyn ShownText>;
    fn text_clip(&self, index: usize) -> Option<ClipRect>;
    fn parts(&self) -> Box<dyn DoubleEndedIterator<Item = Part> + '_>;
    fn control(&self, node: usize) -> Option<ControlPlace>;
    fn backgrounds(&self) -> Box<dyn Iterator<Item = (usize, &BackgroundImage)> + '_>;
    fn hit(&self, x: i32, y: i32) -> Option<Hit<'_>>;
    /// Texts for the pointer on parts of formulas.
    fn hints(&self) -> &crate::mathml::action::Hints;

    fn element_node_at(&self, x: i32, y: i32) -> Option<usize> { self.hit(x, y).map(|hit| hit.node).filter(|node| *node != 0) }
    fn control_at(&self, x: i32, y: i32) -> Option<usize> { self.hit(x, y)?.control }
    fn link_node_at(&self, x: i32, y: i32) -> Option<usize> { self.hit(x, y)?.link.map(|(node, _)| node) }
    fn link_at(&self, x: i32, y: i32) -> Option<&str> { self.hit(x, y)?.link.map(|(_, address)| address) }
}

/// The texts of a page in source order.
pub(crate) fn texts(page: &dyn ShownContent) -> impl Iterator<Item = (usize, &dyn ShownText)> {
    (0..page.text_count()).filter_map(|index| Some((index, page.text(index)?)))
}

/// The copy of the window.
#[derive(Clone, Default)]
pub(crate) struct ShownPage {
    pub(crate) height: i32,
    pub(crate) scroll_width: i32,
    pub(crate) from_right: bool,
    pub(crate) held: [bool; 2],
    pub(crate) fixed: bool,
    pub(crate) root: Option<usize>,
    pub(crate) limit: Option<LayoutLimit>,
    pub(crate) texts: Arc<Vec<Text>>,
    pub(crate) parts: Arc<Vec<Part>>,
    pub(crate) controls: Vec<ControlPlace>,
    /// The summaries that are drawn.
    pub(crate) summaries: Vec<usize>,
    pub(crate) hints: Arc<crate::mathml::action::Hints>,
    pub(crate) backgrounds: Vec<(usize, BackgroundImage)>,
    pub(crate) aims: Aims,
}

#[derive(Clone, PartialEq)]
pub(crate) struct Text {
    pub(crate) node: usize,
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) text: String,
    pub(crate) separator: &'static str,
    pub(crate) clip: Option<ClipRect>,
    pub(crate) edges: Edges,
    pub(crate) quarters: u8,
}

/// Where the characters of a text are.
#[derive(Clone, PartialEq)]
pub(crate) enum Edges {
    /// Every character is as wide as this.
    Even(i32),
    Shaped {
        /// The room before each character, and that of the whole text.
        along: Vec<i32>,
        /// Where a character of the reader starts, unless each one does.
        starts: Option<Vec<usize>>,
        rtl: bool,
    },
}

/// What can be hit. Later regions lie above earlier ones.
#[derive(Clone, Default)]
pub(crate) struct Aims {
    pub(crate) regions: Arc<Vec<Region>>,
    /// Link elements with their addresses.
    pub(crate) links: Arc<Vec<(usize, String)>>,
    /// The targets of the drawings that the window shows.
    pub(crate) drawings: HashMap<usize, Arc<Targets>>,
    /// The elements of a formula with their boxes: left, top, width, height.
    pub(crate) formulas: HashMap<usize, Vec<(usize, [f64; 4])>>,
    pub(crate) insets: HashMap<usize, Vec<Inset>>,
}

#[derive(Clone, PartialEq)]
pub(crate) struct Region {
    pub(crate) node: usize,
    pub(crate) area: ClipRect,
    pub(crate) link: Option<usize>,
    pub(crate) control: Option<usize>,
    /// Where the content of an inline SVG or a formula starts.
    pub(crate) drawing: Option<(i32, i32)>,
    /// False if only the content of the drawing can be hit.
    pub(crate) own: bool,
}

/// The HTML in an element of an inline SVG.
#[derive(Clone)]
pub(crate) struct Inset {
    pub(crate) node: usize,
    pub(crate) aims: Aims,
    pub(crate) corner: (i32, i32),
    pub(crate) area: ClipRect,
    pub(crate) placed: Placed,
}

impl Aims {
    /// The same answer as that of the layout that this was made from.
    fn hit(&self, x: i32, y: i32) -> Option<Hit<'_>> {
        for region in self.regions.iter().rev().filter(|region| region.area.contains(x, y)) {
            let inside = |(left, top): (i32, i32)| (x.saturating_sub(left), y.saturating_sub(top));
            let link = || region.link.and_then(|index| self.links.get(index)).map(|(node, address)| (*node, address.as_str()));
            let hit = |node, link| Some(Hit { node, control: region.control, link });
            if let Some((x, y)) = region.drawing.map(inside) {
                let inset = |node: usize| self.insets.get(&region.node)?.iter().find(|inset| inset.node == node)?.hit(x, y);
                if let Some((node, inner)) = self.drawings.get(&region.node).and_then(|drawing| drawing.hit(x, y, &|node| inset(node).is_some())) {
                    if let Some(content) = inset(node) { return Some(Hit { link: content.link.or(inner).or_else(link), ..content }); }
                    return hit(node, inner.or_else(link));
                }
                let at = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                let part = self.formulas.get(&region.node).and_then(|parts| parts.iter().rev().find(|(_, [left, top, width, height])|
                    at.0 >= *left && at.1 >= *top && at.0 < left + width && at.1 < top + height));
                if let Some((node, _)) = part { return hit(*node, link()); }
            }
            if region.own { return hit(region.node, link()); }
        }
        None
    }
}

impl Inset {
    fn hit(&self, x: i32, y: i32) -> Option<Hit<'_>> {
        let (x, y) = self.placed.back((f64::from(x) + 0.5, f64::from(y) + 0.5));
        let (x, y) = ((x.floor() as i32).saturating_add(self.corner.0), (y.floor() as i32).saturating_add(self.corner.1));
        // The element itself is a target through the box in its drawing.
        if self.area.contains(x, y) { self.aims.hit(x, y).filter(|hit| hit.node != 0 && hit.node != self.node) } else { None }
    }
}

impl Text {
    fn length(&self) -> i32 { if self.lies() { self.height } else { self.width } }
    fn edge(&self, index: usize) -> i32 {
        if self.text == "\t" { return if index == 0 { 0 } else { self.length() }; }
        match &self.edges {
            Edges::Even(advance) => (index as i32).saturating_mul(*advance),
            Edges::Shaped { along, rtl, .. } => {
                let end = along.last().copied().unwrap_or(0);
                let along = along.get(index).copied().unwrap_or(end);
                if *rtl { end.saturating_sub(along) } else { along }
            }
        }
    }
}

impl ShownText for Text {
    fn node(&self) -> usize { self.node }
    fn x(&self) -> i32 { self.x }
    fn y(&self) -> i32 { self.y }
    fn width(&self) -> i32 { self.width }
    fn height(&self) -> i32 { self.height }
    fn text(&self) -> &str { &self.text }
    fn separator(&self) -> &'static str { self.separator }
    fn quarters(&self) -> u8 { self.quarters }
    fn rtl(&self) -> bool { matches!(self.edges, Edges::Shaped { rtl: true, .. }) }
    fn part(&self, start: usize, end: usize) -> (i32, i32) {
        let (start, end) = (self.edge(start), self.edge(end));
        (self.x.saturating_add(start.min(end)), end.saturating_sub(start).saturating_abs())
    }
    fn character_at(&self, x: i32) -> usize {
        if self.text == "\t" { return usize::from(x.saturating_mul(2) >= self.length()); }
        match &self.edges {
            Edges::Even(advance) => crate::text_graphemes::nearest(&self.text.chars().collect::<Vec<_>>(), *advance, x),
            Edges::Shaped { along, starts, rtl } => {
                let x = if *rtl { along.last().map_or(0, |end| end.saturating_sub(x)) } else { x };
                let count = starts.as_ref().map_or(along.len(), Vec::len);
                let place = |index: usize| starts.as_ref().map_or(index, |starts| starts[index]);
                let edge = |index: usize| along[place(index)];
                if along.windows(2).any(|pair| pair[1] < pair[0]) {
                    // Signed spacing can move a later edge behind an earlier one.
                    let distance = |index: &usize| (i64::from(x) - i64::from(edge(*index))).abs();
                    return (0..count).rev().min_by_key(distance).map_or(0, place);
                }
                place((1..count).take_while(|&index| x >= edge(index - 1).saturating_add(edge(index).saturating_sub(edge(index - 1)) / 2)).count())
            }
        }
    }
}

impl Text {
    /// The even width of the characters of the small font.
    pub(crate) fn even(scale: i32) -> Edges { Edges::Even(GLYPH_ADVANCE * scale) }
}

impl ShownContent for ShownPage {
    fn height(&self) -> i32 { self.height }
    fn scroll_width(&self) -> i32 { self.scroll_width }
    fn from_right(&self) -> bool { self.from_right }
    fn held(&self) -> [bool; 2] { self.held }
    fn has_fixed_paint(&self) -> bool { self.fixed }
    fn root(&self) -> Option<usize> { self.root }
    fn reached_limit(&self) -> Option<LayoutLimit> { self.limit }
    fn text_count(&self) -> usize { self.texts.len() }
    fn text(&self, index: usize) -> Option<&dyn ShownText> { self.texts.get(index).map(|text| text as &dyn ShownText) }
    fn text_clip(&self, index: usize) -> Option<ClipRect> { self.texts.get(index)?.clip }
    fn parts(&self) -> Box<dyn DoubleEndedIterator<Item = Part> + '_> { Box::new(self.parts.iter().copied()) }
    fn control(&self, node: usize) -> Option<ControlPlace> { self.controls.iter().find(|control| control.node == node).copied() }
    fn backgrounds(&self) -> Box<dyn Iterator<Item = (usize, &BackgroundImage)> + '_> { Box::new(self.backgrounds.iter().map(|(node, image)| (*node, image))) }
    fn hit(&self, x: i32, y: i32) -> Option<Hit<'_>> { self.aims.hit(x, y) }
    fn hints(&self) -> &crate::mathml::action::Hints { &self.hints }
}

#[cfg(test)]
#[path = "shown_page_tests.rs"]
mod tests;
