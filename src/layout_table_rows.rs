//! Anonymous rows for consecutive table-cell children of a table or row group.
//! Ordinary children that would need anonymous cells retain the older fallback.
//! https://www.w3.org/TR/CSS22/tables.html#anonymous-boxes
use super::*;

pub(super) const MAX_TABLE_VISITS: usize = 8_192;
const MAX_TABLE_ROWS: usize = 2_048;
const MAX_TABLE_CELLS: usize = 2_048;
const MAX_TABLE_COLUMNS: usize = 128;

struct Frame {
    parent: usize,
    next: usize,
    cells: Vec<usize>,
}

fn flush(rows: &mut Vec<TableRow>, frame: &mut Frame) {
    if !frame.cells.is_empty() && rows.len() < MAX_TABLE_ROWS {
        rows.push(TableRow {
            node: None,
            parent: frame.parent,
            cells: std::mem::take(&mut frame.cells),
        });
    }
}

impl Engine<'_> {
    fn table_ignores_child(&self, node: usize) -> bool {
        match &self.doc.nodes[node].kind {
            NodeKind::Comment(_) | NodeKind::ProcessingInstruction { .. }
            | NodeKind::DocumentFragment | NodeKind::DocumentType(_) => true,
            NodeKind::Text(text) | NodeKind::Cdata(text) => text.as_str().bytes()
                .all(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0c)),
            NodeKind::Element { tag, .. } => {
                self.styles[node].display == Display::None
                    || forms::kind(self.doc, node) == Some(Kind::Hidden)
                    || matches!(tag.as_str(), "head" | "title" | "script" | "style" | "link"
                        | "meta" | "base" | "template" | "iframe" | "object" | "datalist")
                    || self.doc.scripting_enabled && tag == "noscript"
            }
        }
    }

    fn table_supports_anonymous_rows(&self, root: usize) -> bool {
        // Decide for the whole table before admitting a new row: otherwise a
        // repaired row group could disable fallback and discard text elsewhere.
        // Frames retain only the current path, not every unvisited sibling.
        let mut pending = vec![(root, 0usize)];
        let mut visits = 0;
        while let Some((parent, next)) = pending.last_mut() {
            let Some(&node) = self.layout_children(*parent).get(*next) else {
                pending.pop();
                continue;
            };
            *next += 1;
            let row_parent = *parent;
            if visits == MAX_TABLE_VISITS {
                return false;
            }
            visits += 1;
            if self.table_ignores_child(node) {
                continue;
            }
            // Positioned children require anonymous inline/cell handling, not
            // a new in-flow column. Hidden/transparent boxes still take space.
            if matches!(self.styles[node].position, Position::Absolute | Position::Fixed) {
                return false;
            }
            match self.styles[node].display {
                Display::TableRow | Display::TableCell => {}
                Display::Block if row_parent == root
                    && self.styles[node].display_alias == Some("table-caption") => {}
                Display::TableRowGroup if row_parent == root && pending.len() < MAX_DEPTH => {
                    pending.push((node, 0));
                }
                _ => return false,
            }
        }
        true
    }

    pub(super) fn table_rows(&self, root: usize) -> Vec<TableRow> {
        let anonymous = self.table_supports_anonymous_rows(root);
        let mut pending = vec![Frame { parent: root, next: 0, cells: Vec::new() }];
        let mut rows = Vec::new();
        let (mut visits, mut cells) = (0usize, 0usize);
        while !pending.is_empty()
            && visits < MAX_TABLE_VISITS
            && rows.len() < MAX_TABLE_ROWS
            && cells < MAX_TABLE_CELLS
        {
            let index = pending.len() - 1;
            let parent = pending[index].parent;
            let Some(&node) = self.layout_children(parent).get(pending[index].next) else {
                let mut frame = pending.pop().unwrap();
                flush(&mut rows, &mut frame);
                continue;
            };
            pending[index].next += 1;
            visits += 1;
            if self.table_ignores_child(node) {
                continue;
            }
            match self.styles[node].display {
                Display::TableRow => {
                    flush(&mut rows, &mut pending[index]);
                    if rows.len() == MAX_TABLE_ROWS {
                        self.reached(LayoutLimit::TableSize, node);
                        break;
                    }
                    let admitted = MAX_TABLE_COLUMNS.min(MAX_TABLE_CELLS - cells);
                    let mut all = self.layout_children(node).iter().copied()
                        .filter(|&cell| self.styles[cell].display == Display::TableCell);
                    let row: Vec<_> = all.by_ref().take(admitted).collect();
                    if let Some(left_out) = all.next() { self.reached(LayoutLimit::TableSize, left_out); }
                    cells += row.len();
                    rows.push(TableRow { node: Some(node), parent, cells: row });
                }
                Display::TableRowGroup => {
                    flush(&mut rows, &mut pending[index]);
                    if pending.len() < MAX_DEPTH {
                        pending.push(Frame { parent: node, next: 0, cells: Vec::new() });
                    }
                }
                Display::Block if parent == root
                    && self.styles[node].display_alias == Some("table-caption") => {
                    flush(&mut rows, &mut pending[index]);
                }
                Display::TableCell if anonymous => {
                    if pending[index].cells.len() < MAX_TABLE_COLUMNS {
                        pending[index].cells.push(node);
                        cells += 1;
                    } else {
                        self.reached(LayoutLimit::TableSize, node);
                    }
                }
                _ => {}
            }
        }
        // Content that no frame has reached is left out of the table.
        for frame in &pending {
            let rest = self.layout_children(frame.parent).get(frame.next..).unwrap_or(&[]);
            if let Some(&node) = rest.iter().find(|&&node| !self.table_ignores_child(node)) {
                self.reached(LayoutLimit::TableSize, node);
                break;
            }
        }
        // An admitted prefix may end at the cell/visit limit, with its final
        // anonymous row still pending. Ancestors were flushed before descent.
        if let Some(frame) = pending.last_mut() {
            flush(&mut rows, frame);
        }
        self.table_order_groups(root, &mut rows);
        rows
    }

    fn table_order_groups(&self, root: usize, rows: &mut [TableRow]) {
        // Select roles from groups, including empty ones, rather than from
        // collected rows: an empty first group still consumes its role.
        let (mut header, mut footer) = (None, None);
        for &node in self.layout_children(root).iter().take(MAX_TABLE_VISITS) {
            if self.table_ignores_child(node)
                || self.styles[node].display != Display::TableRowGroup
            {
                continue;
            }
            match self.styles[node].display_alias {
                Some("table-header-group") if header.is_none() => header = Some(node),
                Some("table-footer-group") if footer.is_none() => footer = Some(node),
                _ => {}
            }
            if header.is_some() && footer.is_some() { break; }
        }
        if header.is_none() && footer.is_none() { return; }
        // Cache one bounded ancestry lookup per admitted row. Stable ordering
        // keeps rows within each group and all additional groups in sequence.
        // Nested tables are laid out separately; never reorder document nodes.
        rows.sort_by_cached_key(|row| {
            let mut ancestor = Some(row.parent);
            for _ in 0..MAX_DEPTH {
                let Some(node) = ancestor else { break };
                if node == root { break; }
                if self.parents[node] == Some(root) {
                    return if Some(node) == header { 0u8 }
                        else if Some(node) == footer { 2 } else { 1 };
                }
                ancestor = self.parents[node];
            }
            1
        });
    }
}
