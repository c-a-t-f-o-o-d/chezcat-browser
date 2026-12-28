//! Files that the drawings of a page name: SVG files whose elements `use`
//! elements, paints and effects need, and pictures of `image` and `feImage`
//! elements. Each file is
//! requested once for a document, under its content rules.
//! https://www.w3.org/TR/SVG2/linking.html#processingURL-fetch
use super::*;
use crate::image::SvgPicture;
use crate::loader::page_decode::SvgElements;
use crate::scripting::DynamicImage;
use image_jobs::Slot;
use std::sync::Arc;

/// SVG files that one document may request, and the memory they may keep.
const MAX_FILES: (usize, usize) = (256, 32 * 1024 * 1024);
/// The same for pictures. Other images have these limits.
const MAX_PICTURES: (usize, usize) = (crate::scripting::MAX_IMAGE_REQUESTS, loader::MAX_DECODED_IMAGE_BYTES);

/// A reference as the page writes it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Wanted {
    /// Elements of an SVG file, which must come from the site of the page. The
    /// address is relative to the style sheet that names it, if there is one.
    Elements { address: String, sheet: Option<usize> },
    /// A picture, which follows the rules of other images. The mode is
    /// that of its `crossorigin` attribute.
    Picture { address: String, cors: crate::http::CorsSettingsMode },
}

impl Wanted {
    fn address(&self) -> &str {
        match self { Self::Elements { address, .. } | Self::Picture { address, .. } => address }
    }
    fn slot(&self) -> Slot {
        match self { Self::Elements { .. } => Slot::SvgFile, Self::Picture { .. } => Slot::SvgPicture }
    }
    fn limits(&self) -> (usize, usize) {
        match self { Self::Elements { .. } => MAX_FILES, Self::Picture { .. } => MAX_PICTURES }
    }
    /// The same reference with the address of the file that it names.
    fn file(&self, base: &navigation::Location) -> Option<Self> {
        let address = file(&navigation::resolve(self.address(), base).ok()?);
        Some(match self {
            Self::Elements { .. } => Self::Elements { address, sheet: None },
            Self::Picture { cors, .. } => Self::Picture { address, cors: *cors },
        })
    }
}

#[derive(Clone)]
pub(super) enum Resource {
    /// The address is that of the page itself.
    Document,
    File(Arc<SvgElements>),
    Picture(Arc<SvgPicture>),
}

impl Resource {
    fn bytes(&self) -> usize {
        match self {
            Self::Document => 0,
            Self::File(file) => file.bytes(),
            Self::Picture(picture) => picture.bytes(),
        }
    }
}

/// What can be drawn now.
pub(super) type Available = Arc<HashMap<Wanted, Resource>>;

/// Whether both have the same files, also when one is a copy.
pub(super) fn same(one: &Available, two: &Available) -> bool {
    Arc::ptr_eq(one, two) || one.len() == two.len() && one.iter().all(|(wanted, file)| two.get(wanted).is_some_and(|other| match (file, other) {
        (Resource::Document, Resource::Document) => true,
        (Resource::File(one), Resource::File(two)) => Arc::ptr_eq(one, two),
        (Resource::Picture(one), Resource::Picture(two)) => Arc::ptr_eq(one, two),
        _ => false,
    }))
}

#[cfg(test)]
mod bytes {
    use super::*;
    use crate::wire::wire;
    const DRAWING: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg' width='2' height='2'><rect id='a' width='2' height='2'/></svg>";
    wire!(enum Wanted { Elements { address, sheet }, Picture { address, cors } });
    wire!(enum Resource { Document, File(file), Picture(picture) });

    #[test]
    fn a_copy_has_the_same_files_until_one_changes() {
        let sprite = || Resource::File(Arc::new(SvgElements::read(DRAWING.to_vec(), &|| Ok(())).unwrap()));
        let picture = || Resource::Picture(Arc::new(SvgPicture::decode(DRAWING, &|| Ok(())).unwrap()));
        let name = |address: &str| Wanted::Elements { address: address.into(), sheet: None };
        let files: Available = Arc::new(HashMap::from([(name("a"), sprite()), (name("b"), picture()), (name("c"), Resource::Document)]));
        // The page gets the files that it had, and the window its own ones.
        let side = crate::loader::numbered::Side::new();
        let copy = crate::wire::across_line(side, files.clone());
        for (one, two) in [(&copy, &files), (&files, &copy)] {
            let again = crate::wire::across_line(side, two.clone());
            assert!(!Arc::ptr_eq(one, &again) && same(one, &again) && !same(two, &again));
        }
        assert!(same(&files, &files));
        // Only the bytes have crossed, and they can be read.
        let Some(Resource::File(file)) = copy.get(&name("a")) else { panic!("no file") };
        assert!(file.bytes() == DRAWING.len() && file.elements().is_some_and(|elements| elements.find("a").is_some()));
        let with = |address: &str, file: Resource| { let mut other = (*files).clone(); other.insert(name(address), file); Arc::new(other) };
        for other in [with("d", sprite()), with("a", sprite()), with("a", picture()), with("b", picture()), with("c", sprite())] {
            assert!(!same(&files, &other) && !same(&other, &files));
        }
        let mut renamed = (*files).clone();
        renamed.remove(&name("a"));
        renamed.insert(name("e"), sprite());
        assert!(!same(&files, &Arc::new(renamed)));
    }
}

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
    /// Requests for SVG files and for pictures.
    requests: [usize; 2],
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
    /// Whether images or fonts that the page needs for its load event are missing.
    pub(super) fn page_images_pending(&self) -> bool {
        self.late_fonts.pending() || !self.pending_backgrounds.is_empty() || self.svg_sprites.loading()
    }

    /// Follow the references that the page has now. True if what can be drawn
    /// has changed.
    pub(super) fn sync_svg_resources(&mut self, written: Vec<Wanted>) -> bool {
        let wanted: Vec<(Wanted, Wanted)> = written.into_iter()
            .filter_map(|written| { let file = written.file(self.svg_resource_base(&written))?; Some((written, file)) }).collect();
        if wanted == self.svg_sprites.wanted {
            return false;
        }
        let page = Wanted::Elements { address: file(&self.location), sheet: None };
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
                let (limit, _) = written.limits();
                let count = &mut self.svg_sprites.requests[usize::from(written.slot() == Slot::SvgPicture)];
                if *count >= limit {
                    return Err(format!("SVG file request limit reached ({limit} per document)."));
                }
                *count += 1;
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

    /// The base of an address: its style sheet, or the document.
    fn svg_resource_base(&self, written: &Wanted) -> &navigation::Location {
        let sheet = if let Wanted::Elements { sheet, .. } = written { *sheet } else { None };
        sheet.and_then(|owner| self.style_bases.get(&owner)).unwrap_or(&self.base_location)
    }

    /// Check a reference against the current rules. The worker checks each
    /// redirect as well.
    fn svg_resource_request(&self, written: &Wanted) -> Result<DynamicImage, String> {
        if !self.images_enabled {
            return Err("Images disabled by user.".into());
        }
        let policy = &self.document_policy;
        let base = self.svg_resource_base(written);
        let target = policy.upgrade_resource(usize::MAX, &navigation::resolve(written.address(), base)?)?;
        let origin = policy.web_origin(&self.location);
        let cors = match written {
            Wanted::Elements { .. } => {
                let origin = origin.as_ref().ok_or("Only pages of a web site load elements of SVG files.")?;
                if origin.is_opaque() {
                    return Err("A sandboxed page has no site of its own.".into());
                }
                if !target.url.as_ref().is_some_and(|url| origin.owns(url)) {
                    return Err("A drawing cannot use elements of a file of another site.".into());
                }
                crate::http::CorsSettingsMode::NoCors
            }
            Wanted::Picture { cors, .. } => *cors,
        };
        match (&origin, &target.url) {
            (Some(origin), Some(url)) => policy.check_network_image(usize::MAX, origin, url)?,
            (None, None) => policy.allows_image(usize::MAX, &target)?,
            (None, Some(_)) => return Err("Local pages do not automatically fetch network images.".into()),
            (Some(_), None) => return Err("A web document cannot load local files.".into()),
        }
        let number = self.svg_sprites.requests.iter().sum::<usize>() + 1;
        Ok(DynamicImage { outside: false, available: false,
            marks: crate::http::image_request::ImageMarks { cors, ..crate::http::image_request::ImageMarks::PLAIN },
            node: number,
            generation: number as u64,
            source: written.address().to_owned(),
            density: 1.0,
            base: base.clone(),
            origin: self.location.clone(),
            policy: policy.clone(),
        })
    }

    pub(super) fn finish_svg_resource(&mut self, request: &DynamicImage, result: Result<Resource, String>) {
        let Some(file) = self.svg_sprites.files.iter()
            .find(|(_, state)| matches!(state, State::Loading(node) if *node == request.node)).map(|(file, _)| file.clone())
        else { return };
        let (_, limit) = file.limits();
        let used: usize = self.svg_sprites.files.iter().filter(|(other, _)| other.slot() == file.slot())
            .map(|(_, state)| if let State::Ready(resource) = state { resource.bytes() } else { 0 }).sum();
        let result = result.map(|resource| match &resource {
            // Pictures without room for all frames show their first one.
            Resource::Picture(picture) if used + picture.bytes() > limit => picture.still().map_or(resource.clone(), |still| Resource::Picture(Arc::new(still))),
            _ => resource,
        }).and_then(|resource| {
            if used + resource.bytes() > limit { Err(format!("SVG file allowance reached ({} MiB per document).", limit >> 20)) } else { Ok(resource) }
        });
        let state = match result {
            Ok(resource) => State::Ready(resource),
            Err(error) => {
                self.events.push(format!("SVG FILE: {error}"));
                State::Failed
            }
        };
        self.svg_sprites.files.insert(file, state);
        let page = Wanted::Elements { address: self::file(&self.location), sheet: None };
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
