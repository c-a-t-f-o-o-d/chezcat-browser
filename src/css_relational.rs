//! Native scope and relative matching over the same checked tree as ordinary
//! selectors. No retained descendant index or alternate DOM is introduced.
//! https://www.w3.org/TR/2026/WD-selectors-4-20260122/#relational
use super::*;

pub(super) fn scope_root(doc: &Document, scope: Option<usize>) -> Option<usize> {
    let root = scope.unwrap_or(0);
    match doc.nodes.get(root).map(|node| &node.kind) {
        Some(NodeKind::Element { tag, .. }) if tag == "#document" =>
            doc.nodes[root].children.iter().copied().find(|&child|
                doc.nodes.get(child).is_some_and(|node| matches!(node.kind,NodeKind::Element {..}))),
        Some(NodeKind::Element {..} | NodeKind::DocumentFragment) if scope.is_some() => Some(root),
        _ => None,
    }
}

fn charge(budget: &mut usize) -> bool {
    if *budget == 0 { return false; }
    *budget -= 1;
    true
}

pub(super) fn anchored(relation: Relation, node: usize, context: &MatchContext<'_>, budget: &mut usize) -> bool {
    let Some(anchor) = context.relative_anchor else { return false; };
    match relation {
        Relation::Child => charge(budget) && context.parents.get(node) == Some(&Some(anchor)),
        Relation::Descendant => {
            let mut parent = context.parents.get(node).copied().flatten();
            while let Some(node) = parent {
                if !charge(budget) { return false; }
                if node == anchor { return true; }
                parent = context.parents.get(node).copied().flatten();
            }
            false
        }
        Relation::AdjacentSibling => context.previous_element(node,budget) == Some(anchor),
        Relation::GeneralSibling => {
            let mut previous = context.previous_element(node,budget);
            while let Some(node) = previous {
                if !charge(budget) { return false; }
                if node == anchor { return true; }
                previous = context.previous_element(node,budget);
            }
            false
        }
    }
}

fn next_sibling(node: usize, context: &MatchContext<'_>, budget: &mut usize) -> Option<usize> {
    if !charge(budget) { return None; }
    let parent = context.parents.get(node).copied().flatten()?;
    let children = &context.doc.nodes.get(parent)?.children;
    let slot = if let Some(slots) = context.sibling_slots {
        let slot = *slots.get(node)?;
        if children.get(slot) != Some(&node) { return None; }
        slot
    } else if let Some(positions) = context.positions {
        positions.slot(context.doc, node, budget)?
    } else {
        let mut slot = None;
        for (index,&child) in children.iter().enumerate() {
            if !charge(budget) { return None; }
            if child == node { slot = Some(index); break; }
        }
        slot?
    };
    let next = *children.get(slot.checked_add(1)?)?;
    (context.parents.get(next) == Some(&Some(parent))).then_some(next)
}

fn first_child(node: usize, context: &MatchContext<'_>, budget: &mut usize) -> Option<usize> {
    if !charge(budget) { return None; }
    let record = context.doc.nodes.get(node)?;
    // The parser preserves template source nodes, but those children belong
    // to the separate inert template-content owner, not the template Element.
    if context.doc.parked_template(node) { return None; }
    let child = *record.children.first()?;
    (context.parents.get(child) == Some(&Some(node))).then_some(child)
}

pub(super) fn matches(selector: &Selector, anchor: usize, context: &MatchContext<'_>, budget: &mut usize) -> bool {
    let Some(relation) = selector.relative else { return false; };
    // Leading sibling relations can continue into later siblings through
    // another combinator. Scan only that suffix, then let the shared matcher
    // prove the complete relationship back to this exact anchor.
    let (boundary,mut current) = match relation {
        Relation::Descendant | Relation::Child => (anchor, first_child(anchor,context,budget)),
        Relation::AdjacentSibling | Relation::GeneralSibling => {
            let Some(parent) = context.parents.get(anchor).copied().flatten() else { return false; };
            (parent,next_sibling(anchor,context,budget))
        }
    };
    let sideways = |relation: &Relation| matches!(relation, Relation::AdjacentSibling | Relation::GeneralSibling);
    // `+ a b` stays below the next element, and `> a > b` two levels deep.
    let one_branch = relation == Relation::AdjacentSibling && !selector.relations.iter().any(sideways);
    let levels = if relation == Relation::Descendant || selector.relations.contains(&Relation::Descendant) { usize::MAX }
        else { selector.relations.iter().filter(|&&relation| relation == Relation::Child).count() };
    let mut level = 0;
    let relative = MatchContext { relative_anchor: Some(anchor), ..*context };
    while let Some(node) = current {
        if !charge(budget) { return false; }
        if matches_selector(selector,node,&relative,budget) { return *budget != 0; }
        if *budget == 0 { return false; }
        if level < levels {
            if let Some(child) = first_child(node,context,budget) { current = Some(child); level += 1; continue; }
        }
        let mut cursor = node;
        current = loop {
            if *budget == 0 || cursor == boundary { break None; }
            if one_branch && level == 0 && matches!(context.doc.nodes[cursor].kind, NodeKind::Element {..}) { break None; }
            if let Some(sibling) = next_sibling(cursor,context,budget) { break Some(sibling); }
            let Some(parent) = context.parents.get(cursor).copied().flatten() else { break None; };
            cursor = parent;
            level = level.saturating_sub(1);
        };
    }
    false
}

// Option separates selectors a featureless node is permitted to match from
// permitted selectors that happen not to match. Negation must not turn a
// disallowed type/universal/class selector into a fragment match.
fn virtual_selector(selector: &Selector,node: usize,context: &MatchContext<'_>,budget: &mut usize) -> Option<bool> {
    if selector.target != SelectorTarget::Element || !charge(budget) { return None; }
    let result = virtual_compound(selector.parts.last()?,node,context,budget)?;
    Some(result && selector.parts.len() == 1 && selector.relative.is_none())
}

fn virtual_list(selectors: &[Selector],node: usize,context: &MatchContext<'_>,budget: &mut usize) -> Option<bool> {
    let mut allowed = false;
    let mut matched = false;
    for selector in selectors {
        if let Some(value) = virtual_selector(selector,node,context,budget) {
            allowed = true; matched |= value;
        }
        if *budget == 0 { return None; }
    }
    allowed.then_some(matched)
}

fn virtual_compound(part: &Compound,node: usize,context: &MatchContext<'_>,budget: &mut usize) -> Option<bool> {
    if !charge(budget) || part.universal || part.tag.is_some() || !part.ids.is_empty()
        || !part.classes.is_empty() || !part.attributes.is_empty() || part.root
        || part.checked || part.disabled || part.focus || part.focus_within || part.hover || part.target
        || !part.structural.is_empty() { return None; }
    let mut allowed = part.scope;
    let mut matched = !part.scope || context.scope == Some(node);
    for group in &part.groups {
        allowed = true; matched &= virtual_list(group,node,context,budget)?;
    }
    for group in &part.negations {
        allowed = true; matched &= !virtual_list(group,node,context,budget)?;
    }
    if !allowed { return None; }
    for group in &part.relational {
        matched &= group.iter().any(|selector|matches(selector,node,context,budget));
    }
    (*budget != 0).then_some(matched)
}

pub(super) fn virtual_scope_matches(part: &Compound,node: usize,context: &MatchContext<'_>,budget: &mut usize) -> bool {
    virtual_compound(part,node,context,budget) == Some(true)
}
