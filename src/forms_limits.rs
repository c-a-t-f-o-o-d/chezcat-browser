//! What the forms of one page may hold.
//!
//! A control, an option and a group are elements, so the limits for them are
//! the one for the elements of a page. The text of all controls together has
//! a limit of its own, because scripts can set values that are in no element.
//!
//! Counting that text means reading all of it. A page can have thousands of
//! controls and scripts can change each of them, so a count also remembers how
//! much may still be added. The next one comes when that room is used up.
use super::*;
use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    pub(crate) controls: usize,
    /// Names, values, defaults and the texts of lists.
    pub(crate) text: usize,
    /// The options of all lists.
    pub(crate) options: usize,
    pub(crate) list_options: usize,
    /// Options and groups of one list.
    pub(crate) list_rows: usize,
    /// The elements and texts in one list.
    pub(crate) list_nodes: usize,
    /// The encoded body of a request.
    pub(crate) body: usize,
}

const NODES: usize = crate::html::MAX_LOADED_DOCUMENT_NODES;
const OF_A_PAGE: Limits = Limits { controls: NODES, text: 64 * 1024 * 1024, options: NODES, list_options: NODES, list_rows: NODES, list_nodes: NODES, body: crate::http::MAX_FORM_BYTES };

/// Little enough that a test can go over each of them.
#[cfg(test)]
pub(crate) const SMALL: Limits = Limits { controls: 512, text: 128 * 1024, options: 4096, list_options: 512, list_rows: 1024, list_nodes: 8192, body: 128 * 1024 };

#[cfg(test)]
thread_local! { static LIMITS: Cell<Limits> = const { Cell::new(OF_A_PAGE) }; }

pub(crate) fn limits() -> Limits {
    #[cfg(test)]
    return LIMITS.get();
    #[cfg(not(test))]
    OF_A_PAGE
}

/// Other limits for as long as the guard lives.
#[cfg(test)]
pub(crate) struct Lowered(Limits);
#[cfg(test)]
impl Drop for Lowered { fn drop(&mut self) { LIMITS.set(self.0); } }
#[cfg(test)]
pub(crate) fn lowered(limits: Limits) -> Lowered { Lowered(LIMITS.replace(limits)) }
#[cfg(test)]
pub(crate) fn small() -> Lowered { lowered(SMALL) }

/// Less room than this is not worth remembering: every change counts again.
/// It is more than one change of a script usually adds, which has paid for the
/// text that it brings but not for a count.
const STEP: usize = 1024 * 1024;

/// How many bytes and options may be added before the next count.
#[derive(Debug, Default)]
pub(super) struct Room(Cell<(usize, usize)>);

/// What a change adds and takes away.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Growth {
    pub(super) bytes: usize,
    pub(super) options: usize,
    pub(super) freed: usize,
    pub(super) freed_options: usize,
}

impl Growth {
    /// A text of `old` bytes becomes one of `new` bytes.
    pub(super) fn replaced(old: usize, new: usize) -> Self { Self { bytes: new, freed: old, ..Self::default() } }
}

impl Forms {
    /// Whether the texts of the page may grow like this. `kept` ends the
    /// message and says what was not changed.
    pub(super) fn admit(&self, growth: Growth, kept: &str) -> Result<(), String> {
        let limits = limits();
        if self.limited || self.controls.len() > limits.controls {
            return Err(format!("Native form limits already exceeded; {kept}."));
        }
        let (bytes, options) = self.room.0.get();
        if bytes >= STEP {
            if let (Some(bytes), Some(options)) = (bytes.checked_sub(growth.bytes), options.checked_sub(growth.options)) {
                self.room.0.set((bytes, options));
                return Ok(());
            }
        }
        let (mut bytes, mut options) = (0usize, 0usize);
        for control in self.controls.values() {
            if control.name.len() > MAX_QUERY { return Err(format!("A form control name exceeds 8192 bytes; {kept}.")); }
            bytes = bytes.saturating_add(text_inputs::control_payload(control)?);
            options += control.select.as_ref().map_or(0, |select| select.options.len());
        }
        bytes = bytes.saturating_sub(growth.freed).saturating_add(growth.bytes);
        options = options.saturating_sub(growth.freed_options).saturating_add(growth.options);
        if bytes > limits.text {
            return Err(format!("Combined form names, values and defaults exceed {} KiB; {kept}.", limits.text / 1024));
        }
        if growth.options != 0 && options > limits.options {
            return Err(format!("The lists of a page are limited to {} options; {kept}.", limits.options));
        }
        self.room.0.set((limits.text - bytes, limits.options.saturating_sub(options)));
        Ok(())
    }

    /// Count now, so that the next changes find how much room there is.
    pub(crate) fn count_texts(&self) -> Result<(), String> { self.admit(Growth::default(), "nothing was changed") }

    /// The bytes of all texts.
    #[cfg(test)]
    pub(super) fn payload(&self) -> usize { self.controls.values().map(|control| text_inputs::control_payload(control).unwrap()).sum() }

    /// The work of the count that the next change makes, or 1 when it makes none.
    pub(crate) fn default_scan_work(&self) -> usize {
        if self.room.0.get().0 >= STEP { 1 } else { self.whole_scan_work() }
    }

    /// The work of reading the texts of all controls. The number of items
    /// counts even when all names, values and labels are empty.
    pub(crate) fn whole_scan_work(&self) -> usize {
        self.controls.values().fold(self.controls.len().saturating_add(1), |work, control| {
            let mut work = work.saturating_add(control.name.len()).saturating_add(control.initial.len())
                .saturating_add(control.value.chars.len().saturating_mul(std::mem::size_of::<char>()));
            if let Some(select) = &control.select {
                work = work.saturating_add(select.options.len()).saturating_add(select.rows.len());
                for option in &select.options {
                    work = work.saturating_add(option.value.len()).saturating_add(option.label.len());
                }
                for row in &select.rows {
                    if let SelectRow::Group { label, .. } = row { work = work.saturating_add(label.len()); }
                }
            }
            work
        })
    }
}

#[cfg(test)]
#[path = "forms_limits_tests.rs"]
mod tests;
