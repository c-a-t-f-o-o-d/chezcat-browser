use super::*;

#[derive(Default)]
pub(super) struct ItemOrder {
    children: Vec<Option<Vec<usize>>>,
    source: Vec<usize>,
    visual: Vec<usize>,
}

fn reserve<T>(count: usize) -> Result<Vec<T>, String> {
    let mut values = Vec::new();
    values.try_reserve_exact(count)
        .map_err(|_| "CSS item order storage allocation failed.")?;
    Ok(values)
}

fn effective<'a>(doc: &Document, styles: &'a [std::sync::Arc<Style>], node: usize,
    zero: &'a css::order::Value) -> &'a css::order::Value {
    match (doc.nodes.get(node), styles.get(node)) {
        (Some(node), Some(style))
            if matches!(node.kind, NodeKind::Element { .. })
                && !matches!(style.position, Position::Absolute | Position::Fixed) => &style.order,
        _ => zero,
    }
}

fn preorder(doc: &Document, parents: &[Option<usize>], contents: &contents::Contents,
    children: &[Option<Vec<usize>>]) -> Result<Vec<usize>, String> {
    let count = doc.nodes.len();
    let mut ranks = reserve(count)?;
    ranks.resize(count, usize::MAX);
    let mut stack = reserve(count)?;
    if count != 0 {
        stack.push(0);
        ranks[0] = usize::MAX - 1;
    }
    let mut next = 0;
    while let Some(node) = stack.pop() {
        ranks[node] = next;
        next += 1;
        let ordered = children.get(node).and_then(Option::as_deref)
            .unwrap_or_else(|| contents.children(node).unwrap_or(&doc.nodes[node].children));
        for &child in ordered.iter().rev() {
            if child < count && parents[child] == Some(node) && ranks[child] == usize::MAX {
                ranks[child] = usize::MAX - 1;
                stack.push(child);
            }
        }
    }
    Ok(ranks)
}

impl ItemOrder {
    pub(super) fn prepare(doc: &Document, styles: &[std::sync::Arc<Style>], parents: &[Option<usize>], contents: &contents::Contents,
        start: Option<&foreign::Start>, mut budget: Option<&mut css::CssBudget<'_>>) -> Result<Self, String> {
        if !styles.iter().any(|style| !style.order.is_zero()) {
            return Ok(Self::default());
        }
        let count = doc.nodes.len();
        if let Some(meter) = budget.as_deref_mut() {
            meter.work(count.saturating_mul(8))?;
            meter.copies(count.saturating_mul(
                std::mem::size_of::<Option<Vec<usize>>>() + 4 * std::mem::size_of::<usize>()))?;
        }
        let mut children = reserve(count)?;
        children.resize_with(count, || None);
        let mut top = Vec::new();
        if let Some(start) = start {
            children[0] = Some(start.nodes().to_vec());
            top.push(children[0].clone());
        }
        let zero = css::order::Value::default();
        let mut changed = false;
        for (node, parent) in doc.nodes.iter().enumerate() {
            let source = contents.children(node).unwrap_or(&parent.children);
            if !styles.get(node).is_some_and(|s| !s.skip_contents && (s.display.holds_items()))
                || source.len() < 2 {
                continue;
            }
            let length = source.len();
            let digits = source.iter()
                .map(|&child| effective(doc, styles, child, &zero).text().len()).max().unwrap_or(1);
            if let Some(meter) = budget.as_deref_mut() {
                let levels = length.ilog2() as usize + 1;
                meter.work(length.saturating_mul(levels).saturating_mul(digits.saturating_add(3))
                    .saturating_mul(2))?;
                meter.copies(length.saturating_mul(std::mem::size_of::<usize>()))?;
            }
            let mut indices = reserve(length)?;
            indices.extend(0..length);
            indices.sort_unstable_by(|&a, &b| {
                effective(doc, styles, source[a], &zero)
                    .cmp(effective(doc, styles, source[b], &zero))
                    .then_with(|| a.cmp(&b))
            });
            if indices.iter().enumerate().all(|(index, &value)| index == value) {
                continue;
            }
            for index in &mut indices {
                *index = source[*index];
            }
            children[node] = Some(indices);
            changed = true;
        }
        if !changed {
            return Ok(Self::default());
        }
        let source = preorder(doc, parents, contents, &top)?;
        let visual = preorder(doc, parents, contents, &children)?;
        Ok(Self { children, source, visual })
    }

    /// Rank the nodes by their place in the tree, where their numbers do not
    /// say it. Boxes that style sheets add, and nodes that scripts add, have
    /// higher numbers than all nodes before them.
    pub(super) fn rank(&mut self, doc: &Document, parents: &[Option<usize>], contents: &contents::Contents, start: Option<&foreign::Start>) -> Result<(), String> {
        if self.source.is_empty() {
            let top: Vec<_> = start.map(|start| Some(start.nodes().to_vec())).into_iter().collect();
            self.source = preorder(doc, parents, contents, &top)?;
        }
        Ok(())
    }

    pub(super) fn active(&self) -> bool {
        !self.visual.is_empty()
    }

    pub(super) fn reorders(&self, node: usize) -> bool {
        self.children.get(node).is_some_and(Option::is_some)
    }

    /// The children in their visual order, where it differs from the source.
    pub(super) fn children(&self, node: usize) -> Option<&[usize]> {
        self.children.get(node).and_then(Option::as_deref)
    }

    pub(super) fn source_rank(&self, node: usize) -> usize {
        self.source.get(node).copied().unwrap_or(node)
    }

    pub(super) fn visual_rank(&self, node: usize) -> usize {
        self.visual.get(node).copied().unwrap_or(node)
    }
}

impl Engine<'_> {
    pub(super) fn visual_children(&self, node: usize) -> &[usize] {
        if self.start.is_some() && node == 0 || self.styles[node].skip_contents || self.closed_details.contains_key(&node) {
            self.layout_children(node)
        } else {
            self.item_order.children(node).unwrap_or_else(|| self.layout_children(node))
        }
    }
}
