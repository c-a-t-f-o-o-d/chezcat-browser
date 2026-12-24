//! SVG files that `use` elements of the page name. Each file is requested once
//! for a document, from its own site only and under its content rules.
//! https://www.w3.org/TR/SVG2/linking.html#processingURL-fetch
use super::*;
use crate::image::SvgSprite;
use crate::scripting::DynamicImage;
use std::sync::Arc;

/// Files that one document may request, and the bytes that they may keep.
const MAX_FILES: usize = 256;
const MAX_BYTES: usize = 32 * 1024 * 1024;

pub(super) enum Resource {
    /// The address is that of the page itself.
    Document,
    File(Arc<SvgSprite>),
}

/// What can be drawn now, by the address as the page writes it.
pub(super) type Available = Arc<HashMap<String, Resource>>;

enum State {
    Loading(usize),
    Ready(Arc<SvgSprite>),
    /// Refused, failed or stopped. It is not requested again.
    Failed,
}

#[derive(Default)]
pub(super) struct Sprites {
    files: HashMap<String, State>,
    /// The address as written, and the file that it named at that time.
    wanted: Vec<(String, String)>,
    available: Available,
    requests: usize,
}

impl Sprites {
    pub(super) fn available(&self) -> Available {
        self.available.clone()
    }

    pub(super) fn loading(&self) -> bool {
        self.files.values().any(|state| matches!(state, State::Loading(_)))
    }

    fn publish(&mut self, page: &str) {
        self.available = Arc::new(self.wanted.iter().filter_map(|(written, file)| {
            let resource = match self.files.get(file) {
                _ if file == page => Resource::Document,
                Some(State::Ready(sprite)) => Resource::File(sprite.clone()),
                _ => return None,
            };
            Some((written.clone(), resource))
        }).collect());
    }
}

/// An address without its fragment.
fn file(location: &navigation::Location) -> String {
    let mut location = location.clone();
    location.fragment = None;
    location.display()
}

impl App {
    /// Whether images that the page needs for its load event are missing.
    pub(super) fn page_images_pending(&self) -> bool {
        !self.pending_backgrounds.is_empty() || self.svg_sprites.loading()
    }

    /// Follow the addresses that the page names now. True if what can be
    /// drawn has changed.
    pub(super) fn sync_svg_sprites(&mut self, written: Vec<String>) -> bool {
        let wanted: Vec<(String, String)> = written.into_iter().filter_map(|written| {
            let file = file(&navigation::resolve(&written, &self.base_location).ok()?);
            Some((written, file))
        }).collect();
        if wanted == self.svg_sprites.wanted {
            return false;
        }
        let page = file(&self.location);
        let before = std::mem::replace(&mut self.svg_sprites.wanted, wanted);
        // A response for an abandoned address must not come back later.
        let current: std::collections::HashSet<String> = self.svg_sprites.wanted.iter().map(|(_, file)| file.clone()).collect();
        let abandoned: Vec<usize> = self.svg_sprites.files.iter()
            .filter(|(file, _)| !current.contains(*file))
            .filter_map(|(_, state)| if let State::Loading(request) = state { Some(*request) } else { None }).collect();
        self.svg_sprites.files.retain(|file, state| current.contains(file) || !matches!(state, State::Loading(_)));
        for request in abandoned {
            self.cancel_svg_sprite(request);
        }
        for (written, file) in self.svg_sprites.wanted.clone() {
            if file == page {
                continue;
            }
            let returning = !before.iter().any(|(_, old)| *old == file);
            let known = self.svg_sprites.files.contains_key(&file);
            if known && !returning {
                continue;
            }
            // A kept file obeys the rules that hold when it is named again.
            match self.svg_sprite_request(&written).and_then(|request| {
                if known { return Ok(None); }
                let node = request.node;
                if node > MAX_FILES {
                    return Err(format!("SVG file request limit reached ({MAX_FILES} per document)."));
                }
                self.svg_sprites.requests = node;
                self.submit_svg_sprite(request)?;
                Ok(Some(node))
            }) {
                Ok(None) => {}
                Ok(Some(request)) => { self.svg_sprites.files.insert(file, State::Loading(request)); }
                Err(error) => {
                    self.svg_sprites.files.insert(file, State::Failed);
                    self.events.push(format!("SVG FILE: {error}"));
                }
            }
        }
        self.svg_sprites.publish(&page);
        true
    }

    fn svg_sprite_request(&self, written: &str) -> Result<DynamicImage, String> {
        if !self.images_enabled {
            return Err("Images disabled by user.".into());
        }
        let origin = self.location.url.as_ref().ok_or("Only pages of a web site load SVG files for a use element.")?;
        if self.document_policy.form_post_opaque_origin()? {
            return Err("A sandboxed page has no site of its own.".into());
        }
        let target = self.document_policy.upgrade_resource(usize::MAX, &navigation::resolve(written, &self.base_location)?)?;
        let url = target.url.as_ref().filter(|url| origin.same_origin(url))
            .ok_or("A use element cannot draw a file of another site.")?;
        self.document_policy.check_network_image(usize::MAX, origin, url, false)?;
        let number = self.svg_sprites.requests + 1;
        Ok(DynamicImage {
            unmarked: false,
            node: number,
            generation: number as u64,
            source: written.to_owned(),
            base: self.base_location.clone(),
            origin: self.location.clone(),
            policy: self.document_policy.clone(),
        })
    }

    pub(super) fn finish_svg_sprite(&mut self, request: &DynamicImage, result: Result<Arc<SvgSprite>, String>) {
        let Some(file) = self.svg_sprites.files.iter()
            .find(|(_, state)| matches!(state, State::Loading(node) if *node == request.node)).map(|(file, _)| file.clone())
        else { return };
        let used: usize = self.svg_sprites.files.values()
            .map(|state| if let State::Ready(sprite) = state { sprite.bytes() } else { 0 }).sum();
        let result = result.and_then(|sprite| {
            if used + sprite.bytes() > MAX_BYTES { Err("SVG file allowance reached (32 MiB per document).".into()) } else { Ok(sprite) }
        });
        let state = match result {
            Ok(sprite) => State::Ready(sprite),
            Err(error) => {
                self.events.push(format!("SVG FILE: {error}"));
                State::Failed
            }
        };
        self.svg_sprites.files.insert(file, state);
        let page = self::file(&self.location);
        self.svg_sprites.publish(&page);
        let pending = self.page_images_pending();
        if let Some(page) = &mut self.scripting {
            page.set_background_pending(pending);
        }
        if self.native_page_active() {
            self.acknowledge_native_backgrounds();
            self.request_native_presentation();
        } else {
            self.reflow();
        }
        if self.view == View::Resources {
            self.refresh_resource_view();
        }
    }

    /// Stop waiting. Stopped files are not requested again by a new layout.
    pub(super) fn cancel_svg_sprites(&mut self) {
        for state in self.svg_sprites.files.values_mut() {
            if let State::Loading(request) = *state {
                if let Some(worker) = &self.dynamic_images { worker.cancel_node(request, image_jobs::Slot::SvgFile); }
                *state = State::Failed;
            }
        }
    }

    fn cancel_svg_sprite(&self, request: usize) {
        if let Some(worker) = &self.dynamic_images { worker.cancel_node(request, image_jobs::Slot::SvgFile); }
    }
}

#[cfg(test)]
#[path = "app_svg_sprites_tests.rs"]
mod tests;
