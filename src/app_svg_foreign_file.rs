//! Foreign content of SVG files. Its document is inert: no script runs, no
//! event arrives, and only pictures inside the file itself are shown.
//! https://www.w3.org/TR/SVG2/conform.html#secure-static-mode
use super::*;
use crate::image::Place;
use crate::javascript::ExecutionInterrupt;
use std::sync::Arc;
use std::time::{Duration, Instant};

const TIME: Duration = Duration::from_secs(45);
/// Pixels of all pictures in the content of one file.
const MAX_PICTURES: usize = 8_000_000;

/// Pictures by their address. Repeated ones are decoded once.
struct Pictures<'a> {
    read: &'a dyn Fn(&str) -> Option<Bitmap>,
    found: HashMap<String, Option<Arc<Bitmap>>>,
    left: usize,
}

impl Pictures<'_> {
    fn get(&mut self, address: &str) -> Option<Arc<Bitmap>> {
        if let Some(found) = self.found.get(address) { return found.clone(); }
        let picture = (self.read)(address).and_then(|bitmap| {
            self.left = self.left.checked_sub(bitmap.pixels.len())?;
            Some(Arc::new(bitmap))
        });
        self.found.insert(address.into(), picture.clone());
        picture
    }
}

/// Lay out and paint the content of the foreign elements of a file. `read`
/// gives the pixels of an address, or nothing for one outside of the file.
/// `fonts` holds those of the file, if it has its own.
pub(crate) fn file_insets(document: &Document, places: &[Place], size: (usize, usize), fonts: Option<&crate::fonts::Book>, read: &dyn Fn(&str) -> Option<Bitmap>, interrupt: &ExecutionInterrupt) -> Result<Insets, String> {
    let started = Instant::now();
    let refused = || String::from(if interrupt.is_cancelled() { "Navigation canceled." } else { "SVG foreign content exceeds its work or memory limit." });
    let forms = Forms::new(document);
    let checked = css::control_states::Live::new(document, &forms, css::control_states::no_messages);
    let (mut work, mut copies) = (usize::MAX, usize::MAX);
    let mut budget = css::CssBudget::new(&mut work, &mut copies).with_deadline(Some(started + TIME)).with_interrupt(Some(interrupt.clone()));
    let outside = HashMap::new();
    let fonts = fonts.cloned().unwrap_or_else(crate::fonts::Book::system);
    let surroundings = css::glyph_units::Surroundings { window: document.media_environment, fonts: Some(&fonts) };
    let cascade = css::compute_with_environment_and_properties_budgeted(document, &outside, Some(&checked), surroundings, &mut budget)?;
    let mut pictures = Pictures { read, found: HashMap::new(), left: MAX_PICTURES };
    let mut images = Images::new();
    let mut roots = Vec::new();
    for place in places {
        let mut stack = document.nodes[place.node].children.clone();
        roots.extend_from_slice(&stack);
        while let Some(node) = stack.pop() {
            stack.extend_from_slice(&document.nodes[node].children);
            let picture = document.nodes[node].namespace == Namespace::Html && matches!(&document.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "img");
            let Some(address) = document.attr(node, "src").filter(|_| picture) else { continue };
            images.extend(pictures.get(address).map(|bitmap| (node, bitmap)));
        }
    }
    let (mut sources, mut files, mut status, mut cache) = (HashMap::new(), Files::default(), String::new(), None);
    let mut slot = Some(cascade);
    if !refresh_sources_in(roots, document, &checked, &outside, &mut cache, &fonts, &mut images, &mut sources, &mut files, &mut status, started, Some(interrupt), Some(&mut slot)) {
        return Err(if status.is_empty() { refused() } else { status });
    }
    let cascade = slot.ok_or_else(refused)?;
    let sizes = natural_sizes(&images, &HashMap::new(), &sources);
    let mut contents = layout::file_contents(document, &cascade, places, (size.0 as i32, size.1 as i32), &sizes, &fonts, Some(interrupt))?;
    let mut backgrounds = Images::new();
    for (node, image) in contents.iter().flat_map(|content| content.page.background_sources()) {
        backgrounds.extend(pictures.get(&image.url).map(|bitmap| (node, bitmap)));
    }
    let around = Surroundings { document, forms: &forms, scripting: None, backgrounds: &backgrounds, fonts: &fonts };
    let place = |node| places.iter().find(|place| place.node == node).map(|place| place.slot.element);
    let (insets, painted) = paint(&mut contents, &place, around, &mut images, &mut sources, &mut status, started, Some(interrupt));
    if interrupt.is_cancelled() || started.elapsed() > TIME || !painted { return Err(if status.is_empty() { refused() } else { status }); }
    Ok(insets)
}

#[cfg(test)]
#[path = "app_svg_foreign_file_tests.rs"]
mod tests;
