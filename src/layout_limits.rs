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
            Self::Boxes => "524,288 boxes",
            Self::TextRuns => "1,048,576 pieces of text",
            Self::PaintItems => "2,097,152 painted items",
            Self::Height => "a height of 16,777,216 pixels",
            Self::Depth => "the memory for nested boxes",
            Self::PositionedBoxes => "262,144 positioned boxes",
            Self::FlexItems => "262,144 items in one flex container",
            Self::FlexWork => "the work for flexible sizes",
            Self::FlexRepeat => "the work for repeated layout",
            Self::Controls => "the number of form controls",
            Self::TableSize => "the size of one table",
            Self::Measurements => "524,288 measured boxes",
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
        if self.leaves.runs.len() >= budget().runs {
            Some(LayoutLimit::TextRuns)
        } else if self.drawn >= budget().items {
            Some(LayoutLimit::PaintItems)
        } else if self.flow.y >= MAX_HEIGHT {
            Some(LayoutLimit::Height)
        } else if self.visits >= budget().visits {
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
        if let Some(node) = self.geometry.incomplete_grid_nodes.iter().position(|&incomplete| incomplete) {
            self.reached(LayoutLimit::Grid, node);
        }
    }
}

/// What one page can use of the limits that grow with its content.
#[derive(Clone, Copy)]
pub(super) struct Budget {
    /// For placing and once more for measuring.
    pub visits: usize,
    pub runs: usize,
    pub items: usize,
    /// In one table, flexible box or grid, and the positioned boxes of the page.
    pub entries: usize,
}

pub(super) const BUDGET_OF_A_PAGE: Budget = Budget { visits: MAX_VISITS, runs: MAX_RUNS, items: MAX_ITEMS, entries: MAX_ENTRIES };

#[cfg(test)]
thread_local! {
    /// No practical page needs this much work, so a test lowers the budgets.
    pub(super) static BUDGET: std::cell::Cell<Budget> = const { std::cell::Cell::new(BUDGET_OF_A_PAGE) };
    /// What the last layout used, for placing and for measuring.
    pub(super) static VISITED: std::cell::Cell<[usize; 2]> = const { std::cell::Cell::new([0; 2]) };
    pub(super) static FLEX_WORK: std::cell::Cell<usize> = const { std::cell::Cell::new(MAX_FLEX_WORK) };
}

pub(super) fn budget() -> Budget {
    #[cfg(test)]
    return BUDGET.get();
    #[cfg(not(test))]
    BUDGET_OF_A_PAGE
}

pub(super) fn flex_work() -> usize {
    #[cfg(test)]
    return FLEX_WORK.get();
    #[cfg(not(test))]
    MAX_FLEX_WORK
}
