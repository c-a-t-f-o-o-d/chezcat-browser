//! Leaves of the box tree: text, controls and images, and the link targets and
//! anchors found on the way. Layout reads, moves and discards them here. The
//! pass after layout hands them to the result, each at the place in the display
//! list that it took when it was made.
use super::*;

pub(super) struct ImageLeaf {
    pub(super) node: usize,
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) padding: [i32; 4],
    pub(super) border: [i32; 4],
    pub(super) presentation: crate::paint::ImagePresentation,
    pub(super) radius: f32,
}

impl ImageLeaf {
    pub(super) fn outer_width(&self) -> i32 {
        self.width + self.padding[1] + self.padding[3] + self.border[1] + self.border[3]
    }

    pub(super) fn client_box(&self) -> ClientBox {
        let Self { padding, border, .. } = *self;
        ClientBox {
            width: self.width + padding[3] + padding[1],
            height: self.height + padding[0] + padding[2],
            left: border[3], top: border[0], right: border[1], bottom: border[2],
            padding,
        }
    }

    fn item(self) -> PaintItem {
        let Self { node, x, y, width, height, presentation, radius, .. } = self;
        PaintItem::Image { node, x, y, width, height, presentation, radius }
    }
}

/// Leaves of one kind in the order in which they were made, with their places
/// in the display list.
pub(super) struct Placed<T> {
    leaves: Vec<T>,
    places: Vec<usize>,
}

impl<T> Default for Placed<T> {
    fn default() -> Self {
        Self { leaves: Vec::new(), places: Vec::new() }
    }
}

impl<T> std::ops::Deref for Placed<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.leaves
    }
}

impl<T> std::ops::DerefMut for Placed<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.leaves
    }
}

impl<T> Placed<T> {
    fn push(&mut self, leaf: T, place: usize) -> usize {
        self.leaves.push(leaf);
        self.places.push(place);
        self.leaves.len() - 1
    }

    fn truncate(&mut self, len: usize) {
        self.leaves.truncate(len);
        self.places.truncate(len);
    }
}

pub(super) struct Anchor {
    node: usize,
    id: String,
    pub(super) x: i32,
    pub(super) y: i32,
}

#[derive(Default)]
pub(super) struct Leaves {
    pub(super) runs: Placed<TextRun>,
    pub(super) controls: Placed<ControlBox>,
    pub(super) images: Placed<ImageLeaf>,
    pub(super) anchors: Vec<Anchor>,
    links: Vec<(String, usize)>,
    /// The elements whose attributes give the images in pictures their size.
    pub(super) dimension_sources: HashMap<usize, usize>,
}

impl Leaves {
    /// No leaves yet, for images with these sources of their sizes.
    pub(super) fn new(dimension_sources: HashMap<usize, usize>) -> Self { Self { dimension_sources, ..Self::default() } }
}

/// How many leaves there are of each kind.
#[derive(Clone, Copy)]
pub(super) struct LeafCounts {
    pub(super) runs: usize,
    pub(super) controls: usize,
    pub(super) images: usize,
    pub(super) anchors: usize,
}

impl Leaves {
    pub(super) fn counts(&self) -> LeafCounts {
        LeafCounts { runs: self.runs.len(), controls: self.controls.len(), images: self.images.len(), anchors: self.anchors.len() }
    }

    /// The element that a link of the page belongs to.
    pub(super) fn link_node(&self, link: usize) -> Option<usize> { self.links.get(link).map(|link| link.1) }
    pub(super) fn links(&self) -> usize {
        self.links.len()
    }

    /// Discard the leaves made since there were this many.
    pub(super) fn truncate(&mut self, counts: LeafCounts, links: usize) {
        self.runs.truncate(counts.runs);
        self.controls.truncate(counts.controls);
        self.images.truncate(counts.images);
        self.anchors.truncate(counts.anchors);
        self.links.truncate(links);
    }

    /// Move the leaves between two counts.
    pub(super) fn shift(&mut self, start: LeafCounts, end: LeafCounts, mut shift: impl FnMut(&mut i32, &mut i32)) {
        for run in &mut self.runs[start.runs..end.runs] { shift(&mut run.x, &mut run.y); }
        for control in &mut self.controls[start.controls..end.controls] { shift(&mut control.x, &mut control.y); }
        for image in &mut self.images[start.images..end.images] { shift(&mut image.x, &mut image.y); }
        for anchor in &mut self.anchors[start.anchors..end.anchors] { shift(&mut anchor.x, &mut anchor.y); }
    }
}

impl Engine<'_> {
    /// Take the next place in the display list for a leaf.
    fn place(&mut self) -> usize {
        self.drawn += 1;
        self.drawn - 1
    }

    /// Keep places in the display list for text that is made later.
    pub(super) fn keep_places(&mut self, count: usize) -> usize {
        self.drawn += count;
        self.drawn - count
    }

    pub(super) fn text_leaf(&mut self, run: TextRun) -> usize {
        let place = self.place();
        self.text_leaf_at(run, place)
    }

    pub(super) fn text_leaf_at(&mut self, mut run: TextRun, place: usize) -> usize {
        run.separator_before = if self.leaves.runs.is_empty() { "" } else { self.pending_separator };
        self.pending_separator = "";
        self.leaves.runs.push(run, place)
    }

    /// Texts that were made after those of the page went to the result.
    pub(super) fn later_texts(&mut self) -> Vec<TextRun> { std::mem::take(&mut self.leaves.runs).leaves }

    pub(super) fn control_leaf(&mut self, control: ControlBox) -> usize {
        let place = self.place();
        self.leaves.controls.push(control, place)
    }

    pub(super) fn image_leaf(&mut self, image: ImageLeaf) -> usize {
        let place = self.place();
        self.leaves.images.push(image, place)
    }

    pub(super) fn anchor(&mut self, node: usize, id: &str, y: i32) {
        self.leaves.anchors.push(Anchor { node, id: id.to_owned(), x: self.flow.x, y });
        self.wait(margins::Waiting::Anchor(self.leaves.anchors.len() - 1));
    }

    pub(super) fn link(&mut self, node: usize, target: &str) -> usize {
        let whole = self.lines.whole(node);
        // The other part of a link that goes over the end of a first line.
        if let Some(known) = self.leaves.links.iter().rposition(|link| whole != node && link.1 == whole) { return known; }
        self.leaves.links.push((target.to_owned(), node));
        self.leaves.links.len() - 1
    }

    /// Hand the leaves to the result. The images are returned with their
    /// places, because only the display list holds them.
    pub(super) fn finish_leaves(&mut self) -> (Vec<usize>, Vec<usize>, impl Iterator<Item = (usize, PaintItem)>) {
        let Leaves { runs, controls, images, anchors, links, dimension_sources: _ } = std::mem::take(&mut self.leaves);
        self.layout.runs = runs.leaves;
        self.layout.controls = controls.leaves;
        for Anchor { node, id, y, .. } in anchors {
            self.layout.anchors.push((id, y));
            self.layout.anchor_nodes.push(node);
        }
        (self.layout.targets, self.layout.target_nodes) = links.into_iter().unzip();
        (runs.places, controls.places, images.places.into_iter().zip(images.leaves.into_iter().map(ImageLeaf::item)))
    }
}
