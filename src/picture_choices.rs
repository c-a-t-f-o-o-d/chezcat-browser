//! What the pictures of a document show after the window got a new size or
//! zoom. A picture keeps its file until the new one is ready, and keeps it for
//! good when the new one fails.
//! https://html.spec.whatwg.org/multipage/images.html#reacting-to-environment-changes
use super::{Environment, Selector};
use crate::html::Document;
use crate::navigation::Location;
use std::collections::HashMap;

/// How many files the pictures of one document may ask for in this way.
pub(crate) const MAX_ORDERS: usize = 4096;

#[derive(Clone, Debug, PartialEq)]
struct Choice { source: String, density: f64 }

/// A picture that does not show what it has chosen.
struct Behind {
    shown: Option<Choice>,
    chosen: Option<Choice>,
    /// The number of the order, while its answer is awaited.
    order: Option<u64>,
    /// The new choice is another density of the shown file.
    same_file: bool,
}

/// A file that a picture asks for because the window has changed. The page
/// lists its open orders with every frame.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Order {
    pub node: usize,
    pub number: u64,
    pub source: String,
    pub density: f64,
    pub marks: crate::http::image_request::ImageMarks,
    pub same_file: bool,
}

/// Each picture shows what it chooses in `environment`, unless it is `behind`.
#[derive(Default)]
pub(crate) struct Choices {
    environment: Option<Environment>,
    behind: HashMap<usize, Behind>,
    /// The orders that pictures have taken, until something changes them.
    taken: HashMap<usize, u64>,
    number: u64,
    /// The widths on the page of images with automatic sizes.
    pub(crate) widths: HashMap<usize, f64>,
}

fn choice(selector: &Selector, node: usize) -> Option<Choice> {
    selector.select(node).image.map(|image| Choice { source: image.url, density: image.density })
}

impl Environment {
    /// The environment of a page with this many pixels at this zoom.
    pub(crate) fn of_window(width: i32, height: i32, zoom: f32) -> Self {
        Self::of_page(crate::css::MediaEnvironment::desktop_viewport(width, height, zoom), zoom)
    }

    /// The environment of a page whose style sheets see this window.
    pub(crate) fn of_page(window: crate::css::MediaEnvironment, zoom: f32) -> Self {
        Self::new(window, f64::from((zoom * 1000.0).round().max(1.0) as u32) / 1000.0)
    }
}

impl Choices {
    pub(crate) fn environment(&self) -> Option<Environment> { self.environment }

    /// The environment in which the loader has chosen.
    pub(crate) fn begin(&mut self, environment: Environment) { self.environment.get_or_insert(environment); }

    /// Choose again for a new environment. `follows` names the images that
    /// take part, and `shows` those whose file is there and stays.
    pub(crate) fn follow(
        &mut self, doc: &Document, environment: Environment, follows: impl Fn(usize) -> bool, shows: impl Fn(usize) -> bool,
    ) -> Result<(), String> {
        let old = match self.environment.replace(environment) {
            Some(old) if old != environment => old,
            _ => return Ok(()),
        };
        let widths = std::mem::take(&mut self.widths);
        let (before, after) = (Selector::new(doc, old).with_widths(&widths), Selector::new(doc, environment).with_widths(&widths));
        let mut result = Ok(());
        for node in 0..doc.nodes.len() {
            if !after.environment_sensitive(node) || !follows(node) { continue; }
            let chosen = choice(&after, node);
            let previous = self.behind.get(&node).map_or_else(|| choice(&before, node), |behind| behind.chosen.clone());
            if previous == chosen { continue; }
            if let Err(error) = self.replace(node, previous, chosen, shows(node)) { result = Err(error); }
        }
        self.widths = widths;
        result
    }

    /// An image with automatic sizes has become wider on the page. Whether it
    /// asks for another file. A narrower image keeps its file.
    pub(crate) fn widen(&mut self, doc: &Document, node: usize, width: f64, shows: bool) -> Result<bool, String> {
        let Some(environment) = self.environment else { return Ok(false) };
        let old = self.widths.get(&node).copied();
        if old.is_some_and(|old| old >= width) { return Ok(false); }
        self.widths.try_reserve(1).map_err(|_| "Cannot reserve the width of an image.")?;
        let previous = match self.behind.get(&node) {
            Some(behind) => behind.chosen.clone(),
            None => choice(&Selector::new(doc, environment).with_widths(&self.widths), node),
        };
        self.widths.insert(node, width);
        let chosen = choice(&Selector::new(doc, environment).with_widths(&self.widths), node);
        if previous.as_ref().map(|choice| &choice.source) == chosen.as_ref().map(|choice| &choice.source) { return Ok(false); }
        self.replace(node, previous, chosen, shows)?;
        Ok(true)
    }

    /// The choice of this picture has changed.
    fn replace(&mut self, node: usize, previous: Option<Choice>, chosen: Option<Choice>, shows: bool) -> Result<(), String> {
        let shown = self.behind.remove(&node).map_or(previous, |behind| behind.shown);
        self.taken.remove(&node);
        if shown == chosen { return Ok(()); }
        self.behind.try_reserve(1).map_err(|_| "Cannot reserve the choice of a picture.")?;
        let order = chosen.is_some() && self.number < MAX_ORDERS as u64;
        let refused = chosen.is_some() && !order;
        if order { self.number += 1; }
        let same_file = shows && shown.as_ref().zip(chosen.as_ref()).is_some_and(|(shown, chosen)| shown.source == chosen.source);
        self.behind.insert(node, Behind { shown, chosen, order: order.then_some(self.number), same_file });
        if refused { return Err(format!("Pictures keep their files: a page may ask for {MAX_ORDERS} files after changes of the window.")); }
        Ok(())
    }

    /// Something else has chosen the file of this image.
    pub(crate) fn forget(&mut self, node: usize) {
        self.behind.remove(&node);
        self.taken.remove(&node);
    }

    /// Nobody answers the open orders any more.
    pub(crate) fn abandon(&mut self) { for behind in self.behind.values_mut() { behind.order = None; } }

    pub(crate) fn waits(&self, node: usize) -> bool { self.behind.get(&node).is_some_and(|behind| behind.order.is_some()) }

    /// The open orders in the order of the document's nodes.
    pub(crate) fn orders(&self, doc: &Document, base: &Location) -> Vec<Order> {
        let mut orders: Vec<_> = self.behind.iter().filter_map(|(&node, behind)| {
            let (number, chosen) = behind.order.zip(behind.chosen.as_ref())?;
            Some(Order {
                node, number, source: address(&chosen.source, base), density: chosen.density,
                marks: crate::http::image_request::ImageMarks::of(doc, node), same_file: behind.same_file,
            })
        }).collect();
        orders.sort_by_key(|order| order.node);
        orders
    }

    pub(crate) fn awaits(&self, node: usize, number: u64) -> bool { self.behind.get(&node).is_some_and(|behind| behind.order == Some(number)) }

    /// The answer to an open order has come. False if nobody waits for it.
    pub(crate) fn settle(&mut self, node: usize, number: u64, success: bool) -> bool {
        if !self.awaits(node, number) { return false; }
        if success {
            self.behind.remove(&node);
            self.taken.insert(node, number);
        } else if let Some(behind) = self.behind.get_mut(&node) { behind.order = None; }
        true
    }

    /// Whether the picture still shows the file of this order.
    pub(crate) fn shows(&self, node: usize, number: u64) -> bool { self.taken.get(&node) == Some(&number) }

    #[cfg(test)]
    pub(crate) fn spend_orders(&mut self) { self.number = MAX_ORDERS as u64; }
}

/// The address of a chosen file, or the text of one without an address.
pub(crate) fn address(source: &str, base: &Location) -> String {
    if source.trim().is_empty() { String::new() }
    else if crate::image_data::is_data(source) { source.to_owned() }
    else { crate::navigation::resolve(source, base).map(|target| target.display()).unwrap_or_else(|_| source.to_owned()) }
}

#[cfg(test)]
mod bytes {
    use super::*;
    crate::wire::wire!(struct Order { node, number, source, density, marks, same_file });
}

#[cfg(test)]
#[path = "picture_choices_tests.rs"]
mod tests;
