//! The first limit that kept layout from placing the whole page. A cancelled
//! layout is discarded by its caller and is not a limit.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayoutLimit {
    Boxes,
    TextRuns,
    PaintItems,
    Height,
    Depth,
    PositionedBoxes,
    FlexItems,
    FlexWork,
    FlexRepeat,
    Controls,
    TableSize,
    Measurements,
    Grid,
}

impl LayoutLimit {
    /// Whether content is left out. The other limits stop a calculation, so
    /// that everything is shown but sizes and places can be wrong.
    pub(crate) fn leaves_content_out(self) -> bool {
        !matches!(self, Self::FlexWork | Self::FlexRepeat | Self::Measurements)
    }

    /// What the page has too much of, for the page status and reports.
    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::Boxes => "40,000 boxes",
            Self::TextRuns => "100,000 pieces of text",
            Self::PaintItems => "250,000 painted items",
            Self::Height => "a height of 1,000,000 pixels",
            Self::Depth => "128 nested boxes",
            Self::PositionedBoxes => "2,048 positioned boxes",
            Self::FlexItems => "2,048 items in one flex container",
            Self::FlexWork => "the work for flexible sizes",
            Self::FlexRepeat => "the work for wrapped columns",
            Self::Controls => "the number of form controls",
            Self::TableSize => "the size of one table",
            Self::Measurements => "40,000 measured boxes",
            Self::Grid => "the work or size of a grid",
        }
    }
}

/// The limit, and the node that layout had reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReachedLimit {
    pub limit: LayoutLimit,
    pub node: usize,
}

impl Engine<'_> {
    /// Keep the first limit only: later ones usually follow from it.
    #[cold]
    pub(super) fn reached(&self, limit: LayoutLimit, node: usize) {
        if self.layout.reached_limit.get().is_none() {
            self.layout.reached_limit.set(Some(ReachedLimit { limit, node }));
        }
    }

    /// The page-wide limit that is used up, if any.
    pub(super) fn exhausted(&self) -> Option<LayoutLimit> {
        if self.layout.runs.len() >= MAX_RUNS {
            Some(LayoutLimit::TextRuns)
        } else if self.layout.items.len() >= MAX_ITEMS {
            Some(LayoutLimit::PaintItems)
        } else if self.flow.y >= MAX_HEIGHT {
            Some(LayoutLimit::Height)
        } else if self.visits >= MAX_VISITS {
            Some(LayoutLimit::Boxes)
        } else {
            None
        }
    }

    /// Whether leaving this node out removes something from the page.
    pub(super) fn has_box(&self, node: usize) -> bool {
        match &self.doc.nodes[node].kind {
            NodeKind::Text(text) | NodeKind::Cdata(text) => {
                !text.as_str().bytes().all(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0c))
            }
            NodeKind::Element { .. } => self.styles.get(node).is_some_and(|style| style.display != Display::None),
            _ => false,
        }
    }

    pub(super) fn finish_reached_limit(&self) {
        if let Some(node) = self.layout.incomplete_grid_nodes.iter().position(|&incomplete| incomplete) {
            self.reached(LayoutLimit::Grid, node);
        }
    }
}

#[cfg(test)]
thread_local! {
    /// No practical page needs this much work, so a test lowers the budget.
    pub(super) static FLEX_WORK: std::cell::Cell<usize> = const { std::cell::Cell::new(MAX_FLEX_WORK) };
}

pub(super) fn flex_work() -> usize {
    #[cfg(test)]
    return FLEX_WORK.get();
    #[cfg(not(test))]
    MAX_FLEX_WORK
}
