//! Files that the drawings of a page name: SVG files whose elements `use`
//! elements draw, and pictures of `image` and `feImage` elements. Each file is
//! requested once for a document, under its content rules.
//! https://www.w3.org/TR/SVG2/linking.html#processingURL-fetch
use super::*;
use crate::image::{SvgPicture, SvgSprite};
use crate::scripting::DynamicImage;
use image_jobs::Slot;
use std::sync::Arc;

/// Files that one document may request. Other images have the same limit.
const MAX_FILES: usize = crate::scripting::MAX_IMAGE_REQUESTS;
/// The memory that the files of one document may keep.
const MAX_BYTES: usize = loader::MAX_DECODED_IMAGE_BYTES;

/// A reference as the page writes it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Wanted {
    /// Elements of an SVG file, which must come from the site of the page.
    Elements(String),
    /// A picture, which follows the rules of other images. Unmarked ones have
    /// no `crossorigin` attribute.
    Picture { address: String, unmarked: bool },
}

impl Wanted {
    fn address(&self) -> &str {
        match self { Self::Elements(address) | Self::Picture { address, .. } => address }
    }
    fn slot(&self) -> Slot {
        match self { Self::Elements(_) => Slot::SvgFile, Self::Picture { .. } => Slot::SvgPicture }
    }
    /// The same reference with the address of the file that it names.
    fn file(&self, base: &navigation::Location) -> Option<Self> {
        let address = file(&navigation::resolve(self.address(), base).ok()?);
        Some(match self {
            Self::Elements(_) => Self::Elements(address),
            Self::Picture { unmarked, .. } => Self::Picture { address, unmarked: *unmarked },
        })
    }
}

#[derive(Clone)]
pub(super) enum Resource {
    /// The address is that of the page itself.
    Document,
    File(Arc<SvgSprite>),
    Picture(Arc<SvgPicture>),
}

impl Resource {
    fn bytes(&self) -> usize {
        match self {
            Self::Document => 0,
            Self::File(sprite) => sprite.bytes(),
            Self::Picture(picture) => picture.bytes(),
        }
    }
}

/// What can be drawn now.
pub(super) type Available = Arc<HashMap<Wanted, Resource>>;

enum State {
    Loading(usize),
    Ready(Resource),
    /// Refused, failed or stopped. It is not requested again.
    Failed,
}

#[derive(Default)]
pub(super) struct Sprites {
    files: HashMap<Wanted, State>,
    /// The reference as written, and the file that it named at that time.
    wanted: Vec<(Wanted, Wanted)>,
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

    fn publish(&mut self, page: &Wanted) {
        self.available = Arc::new(self.wanted.iter().filter_map(|(written, file)| {
            let resource = match self.files.get(file) {
                _ if file == page => Resource::Document,
                Some(State::Ready(resource)) => resource.clone(),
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

    /// Follow the references that the page has now. True if what can be drawn
    /// has changed.
    pub(super) fn sync_svg_resources(&mut self, written: Vec<Wanted>) -> bool {
        let wanted: Vec<(Wanted, Wanted)> = written.into_iter()
            .filter_map(|written| { let file = written.file(&self.base_location)?; Some((written, file)) }).collect();
        if wanted == self.svg_sprites.wanted {
            return false;
        }
        let page = Wanted::Elements(file(&self.location));
        let before = std::mem::replace(&mut self.svg_sprites.wanted, wanted);
        let before: std::collections::HashSet<Wanted> = before.into_iter().map(|(_, file)| file).collect();
        // A response for an abandoned address must not come back later.
        let current: std::collections::HashSet<Wanted> = self.svg_sprites.wanted.iter().map(|(_, file)| file.clone()).collect();
        let worker = self.dynamic_images.as_ref();
        self.svg_sprites.files.retain(|file, state| match state {
            State::Loading(request) if !current.contains(file) => {
                if let Some(worker) = worker { worker.cancel_node(*request, file.slot()); }
                false
            }
            _ => true,
        });
        for (written, file) in self.svg_sprites.wanted.clone() {
            let known = self.svg_sprites.files.contains_key(&file);
            if file == page || known && before.contains(&file) {
                continue;
            }
            // A kept file obeys the rules that hold when it is named again.
            let admitted = self.svg_resource_request(&written).and_then(|request| {
                if known { return Ok(None); }
                let node = request.node;
                if node > MAX_FILES {
                    return Err(format!("SVG file request limit reached ({MAX_FILES} per document)."));
                }
                self.svg_sprites.requests = node;
                self.submit_svg_resource(written.slot(), request)?;
                Ok(Some(node))
            });
            match admitted {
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

    /// Check a reference against the current rules. The worker checks each
    /// redirect as well.
    fn svg_resource_request(&self, written: &Wanted) -> Result<DynamicImage, String> {
        if !self.images_enabled {
            return Err("Images disabled by user.".into());
        }
        let policy = &self.document_policy;
        let target = policy.upgrade_resource(usize::MAX, &navigation::resolve(written.address(), &self.base_location)?)?;
        let origin = self.location.url.as_ref();
        let unmarked = match written {
            Wanted::Elements(_) => {
                let origin = origin.ok_or("Only pages of a web site load SVG files for a use element.")?;
                if policy.form_post_opaque_origin()? {
                    return Err("A sandboxed page has no site of its own.".into());
                }
                if !target.url.as_ref().is_some_and(|url| origin.same_origin(url)) {
                    return Err("A use element cannot draw a file of another site.".into());
                }
                false
            }
            Wanted::Picture { unmarked, .. } => *unmarked,
        };
        match (origin, &target.url) {
            (Some(origin), Some(url)) => policy.check_network_image(usize::MAX, origin, url, unmarked)?,
            (None, None) => policy.allows_image(usize::MAX, &target)?,
            (None, Some(_)) => return Err("Local pages do not automatically fetch network images.".into()),
            (Some(_), None) => return Err("A web document cannot load local files.".into()),
        }
        let number = self.svg_sprites.requests + 1;
        Ok(DynamicImage {
            unmarked,
            node: number,
            generation: number as u64,
            source: written.address().to_owned(),
            base: self.base_location.clone(),
            origin: self.location.clone(),
            policy: policy.clone(),
        })
    }

    pub(super) fn finish_svg_resource(&mut self, request: &DynamicImage, result: Result<Resource, String>) {
        let Some(file) = self.svg_sprites.files.iter()
            .find(|(_, state)| matches!(state, State::Loading(node) if *node == request.node)).map(|(file, _)| file.clone())
        else { return };
        let used: usize = self.svg_sprites.files.values()
            .map(|state| if let State::Ready(resource) = state { resource.bytes() } else { 0 }).sum();
        let result = result.and_then(|resource| {
            if used + resource.bytes() > MAX_BYTES { Err("SVG file allowance reached (64 MiB per document).".into()) } else { Ok(resource) }
        });
        let state = match result {
            Ok(resource) => State::Ready(resource),
            Err(error) => {
                self.events.push(format!("SVG FILE: {error}"));
                State::Failed
            }
        };
        self.svg_sprites.files.insert(file, state);
        let page = Wanted::Elements(self::file(&self.location));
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
        for (file, state) in &mut self.svg_sprites.files {
            if let State::Loading(request) = *state {
                if let Some(worker) = &self.dynamic_images { worker.cancel_node(request, file.slot()); }
                *state = State::Failed;
            }
        }
    }
}

#[cfg(test)]
#[path = "app_svg_sprites_tests.rs"]
mod tests;
