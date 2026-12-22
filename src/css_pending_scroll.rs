//! Native pending scroll-spacing components, separate from serialized text.
use std::collections::HashMap;

#[derive(Debug)]
pub(crate) struct Component {
    pub name: &'static str,
    pub source: String,
    pub important: bool,
}
pub(crate) type Store = HashMap<usize, Vec<Component>>;

pub(crate) fn side(name: &str) -> Option<(&'static str, [&'static str; 4], usize)> {
    let (family, names) = if name.starts_with("scroll-margin-") {
        ("scroll-margin", ["scroll-margin-top", "scroll-margin-right", "scroll-margin-bottom", "scroll-margin-left"])
    } else if name.starts_with("scroll-padding-") {
        ("scroll-padding", ["scroll-padding-top", "scroll-padding-right", "scroll-padding-bottom", "scroll-padding-left"])
    } else { return None; };
    Some((family, names, names.iter().position(|&n| n == name)?))
}
pub(crate) fn records_bytes(records: &Vec<Component>) -> usize {
    records.capacity().saturating_mul(std::mem::size_of::<Component>())
        .saturating_add(records.iter().map(|v| v.source.capacity()).sum::<usize>())
}
// Include spare hash buckets and control storage conservatively.
pub(crate) fn backing_bytes(capacity: usize) -> usize {
    capacity.saturating_mul(2 * (std::mem::size_of::<(usize, Vec<Component>)>() + 1))
}
pub(crate) fn store_bytes(store: &Store) -> usize {
    backing_bytes(store.capacity()).saturating_add(store.values().map(records_bytes).sum::<usize>())
}
pub(crate) fn copy_records(records: &[Component], charge: &mut impl FnMut(usize, usize) -> Result<(), String>) -> Result<Vec<Component>, String> {
    if records.len() > 8 { return Err("Pending scroll component inventory is invalid.".into()); }
    charge(records.len(), records.len().saturating_mul(std::mem::size_of::<Component>()))?;
    let mut result = Vec::new(); result.try_reserve_exact(records.len()).map_err(|_| "Cannot reserve pending scroll components.")?;
    for record in records {
        charge(record.source.len(), record.source.len())?;
        let mut source = String::new(); source.try_reserve_exact(record.source.len()).map_err(|_| "Cannot reserve pending scroll source.")?;
        source.push_str(&record.source); result.push(Component { name: record.name, source, important: record.important });
    }
    Ok(result)
}
pub(crate) fn copy_store(store: &Store, mut charge: impl FnMut(usize, usize) -> Result<(), String>) -> Result<Store, String> {
    charge(store.len(), backing_bytes(store.len()))?;
    let mut result = Store::new(); result.try_reserve(store.len()).map_err(|_| "Cannot reserve pending scroll owners.")?;
    charge(0, backing_bytes(result.capacity()).saturating_sub(backing_bytes(store.len())))?;
    for (&node, records) in store { result.insert(node, copy_records(records, &mut charge)?); }
    Ok(result)
}

/// Make a temporary parser view, or serialize pending component values as empty.
/// Only native records can substitute these entries; attribute writes clear them.
pub(crate) fn source(raw: &str, records: &[Component], empty: bool, mut charge: impl FnMut(usize, usize) -> Result<(), String>) -> Result<String, String> {
    if records.len() > 8 { return Err("Pending scroll component inventory is invalid.".into()); }
    charge(raw.len().saturating_mul(10).saturating_add(1), 0)?;
    let mut result = String::new();
    let mut append = |text: &str| -> Result<(), String> {
        charge(text.len(), text.len())?;
        result.try_reserve(text.len()).map_err(|_| "Cannot reserve pending scroll parser view.")?;
        result.push_str(text); Ok(())
    };
    let mut offset = 0;
    for item in super::declaration_items(raw) {
        offset += item.len(); let separator = offset < raw.len(); if separator { offset += 1; }
        let record = item.split_once(':').and_then(|(key, value)| records.iter().find(|v| key.trim() == v.name && (empty || super::declaration_priority(value).0.is_empty())));
        if let Some(record) = record {
            append(record.name)?; append(": ")?; if !empty { append(&record.source)?; }
            if record.important { append(" !important")?; } append(";")?;
        } else { append(item)?; if separator { append(";")?; } }
    }
    Ok(result)
}

pub(super) fn whole(record: &Component, stylesheet: Option<usize>, mut charge: impl FnMut(usize, usize) -> Result<(), String>) -> Result<super::Declaration, String> {
    let (family, _, _) = side(record.name).ok_or("Unknown pending scroll component.")?;
    charge(family.len().saturating_add(record.source.len()), family.len().saturating_add(record.source.len()))?;
    let mut name = String::new(); name.try_reserve_exact(family.len()).map_err(|_| "Cannot reserve pending scroll family.")?; name.push_str(family);
    let mut value = String::new(); value.try_reserve_exact(record.source.len()).map_err(|_| "Cannot reserve pending scroll shorthand.")?; value.push_str(&record.source);
    Ok(super::Declaration { name, value, important: record.important, stylesheet })
}
