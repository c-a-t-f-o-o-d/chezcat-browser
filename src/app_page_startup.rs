//! Bind one admitted document to its native browsing context before any author script.
use super::{home_search, inline_svg, theme_home::HomeLook, App};
use crate::cookies;
use crate::embedded_video;
use crate::fonts::{Book, SentBook};
use crate::html::Document;
use crate::image::Bitmap;
use crate::loader::{numbered::Side, DocumentNumber};
use crate::navigation::Location;
use crate::network_trace::DocumentTiming;
use crate::script_geometry::{Geometry, Limits};
use crate::scripting::Page;
use crate::session_history;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

/// Which document starts, and what the window decided about it. The page side
/// takes the document from its store and applies the rest.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DocumentStart {
    pub(super) number: DocumentNumber,
    pub(super) scripting: bool,
    pub(super) environment: Option<crate::css::MediaEnvironment>,
    /// Set for the start page of the browser only.
    pub(super) home: Option<HomeLook>,
}

mod bytes {
    use super::*;
    use crate::wire::{wire, Broken, Input, Wire};
    #[cfg(test)]
    use crate::wire::Pick;
    type Startup = PageStartup<'static>;
    impl Wire for StartFonts<'static> {
        fn write(&self, out: &mut crate::wire::Output) { self.sent().write(out); }
        fn read(input: &mut Input<'_>) -> Result<Self, Broken> { SentBook::read(input).map(Self::Sent) }
        #[cfg(test)]
        fn any(pick: &mut Pick) -> Self { Self::Sent(SentBook::any(pick)) }
    }
    wire!(struct DocumentStart { number, scripting, environment, home });
    wire!(struct Startup {
        location, base, base_is_document_url, document_epoch, visible, cookies, timing, media, styles, image_sources, present_images,
        images_pending, native_background_scan, images_enabled, width, height, zoom, natural_sizes, fonts, style_bases, geometry_limits, image_environment,
    });
}

impl DocumentStart {
    pub(crate) fn open(self, side: Side) -> Result<Box<Document>, String> {
        let mut document = self.number.take(side)?;
        if let Some(look) = self.home {
            home_search::populate_build_version(&mut document);
            look.fill(&mut document);
        }
        document.media_environment = self.environment;
        document.scripting_enabled = self.scripting;
        Ok(document)
    }

    /// Lets a finished document wait until a test starts it.
    #[cfg(test)]
    pub(crate) fn of(side: Side, document: Document) -> Self {
        let (scripting, environment) = (document.scripting_enabled, document.media_environment);
        let waiting = std::mem::ManuallyDrop::new(crate::loader::WaitingDocument::new(side, document));
        Self { number: waiting.number(), scripting, environment, home: None }
    }
}

pub(crate) struct PageStartup<'a> {
    location: Cow<'a, Location>,
    base: Cow<'a, Location>,
    base_is_document_url: bool,
    document_epoch: u64,
    visible: bool,
    cookies: cookies::Door,
    timing: Option<DocumentTiming>,
    media: Option<embedded_video::Snapshot>,
    styles: Cow<'a, HashMap<usize, String>>,
    image_sources: HashMap<usize, String>,
    present_images: Cow<'a, HashMap<usize, Arc<Bitmap>>>,
    images_pending: bool,
    native_background_scan: bool,
    images_enabled: bool,
    width: i32,
    height: i32,
    zoom: f32,
    natural_sizes: HashMap<usize, (usize, usize)>,
    fonts: StartFonts<'a>,
    style_bases: Cow<'a, HashMap<usize, Location>>,
    geometry_limits: Limits,
    /// The environment in which the loader has chosen the pictures.
    image_environment: crate::image_selection::Environment,
}

impl App {
    /// Call after committing the loader's actual location, base, media, styles,
    /// images and fonts. Per-document CSP stays with the loader's startup scripts.
    pub(crate) fn page_startup(
        &self, timing: Option<DocumentTiming>, image_sources: HashMap<usize, String>, images_pending: bool,
    ) -> PageStartup<'_> {
        PageStartup {
            location: Cow::Borrowed(&self.location),
            base: Cow::Borrowed(&self.base_location),
            base_is_document_url: self.base_is_document_url,
            document_epoch: self.script_epoch,
            visible: self.visibility.visible,
            cookies: self.cookies.door(self.page_side, self.location.url.as_ref()),
            timing,
            media: self.embedded_video_snapshot(),
            styles: Cow::Borrowed(&self.styles),
            image_sources,
            present_images: Cow::Borrowed(&self.images),
            images_pending: images_pending && self.images_enabled,
            native_background_scan: self.native_page.enabled(),
            images_enabled: self.images_enabled,
            width: self.width - 12,
            height: self.viewport_height(),
            zoom: self.zoom,
            natural_sizes: inline_svg::page_sizes(&self.images, &self.image_densities, &self.inline_svg_sources, &self.animations),
            fonts: StartFonts::Here(&self.fonts),
            style_bases: Cow::Borrowed(&self.style_bases),
            geometry_limits: self.geometry_limits,
            image_environment: self.responsive_images.loaded(),
        }
    }
}

/// The fonts of a page that starts: those of its App, or what a page on its own
/// thread gets of them.
enum StartFonts<'a> { Here(&'a Book), Sent(SentBook) }

impl StartFonts<'_> {
    fn sent(&self) -> SentBook { match self { Self::Here(book) => book.sent(), Self::Sent(book) => book.clone() } }
    fn open(&self) -> Cow<'_, Book> { match self { Self::Here(book) => Cow::Borrowed(book), Self::Sent(book) => Cow::Owned(book.open(None)) } }
}

impl PageStartup<'_> {
    pub(crate) fn document_epoch(&self) -> u64 { self.document_epoch }
    pub(crate) fn document_location(&self) -> &Location { self.location.as_ref() }

    /// Move a captured startup configuration to the document owner. Inline
    /// startup borrows these same sources without copying the maps or font book.
    pub(crate) fn into_owned(self) -> PageStartup<'static> {
        PageStartup {
            location: Cow::Owned(self.location.into_owned()),
            base: Cow::Owned(self.base.into_owned()),
            base_is_document_url: self.base_is_document_url,
            document_epoch: self.document_epoch,
            visible: self.visible,
            cookies: self.cookies,
            timing: self.timing,
            media: self.media,
            styles: Cow::Owned(self.styles.into_owned()),
            image_sources: self.image_sources,
            present_images: Cow::Owned(self.present_images.into_owned()),
            images_pending: self.images_pending,
            native_background_scan: self.native_background_scan,
            images_enabled: self.images_enabled,
            width: self.width,
            height: self.height,
            zoom: self.zoom,
            natural_sizes: self.natural_sizes,
            fonts: StartFonts::Sent(self.fonts.sent()),
            style_bases: Cow::Owned(self.style_bases.into_owned()),
            geometry_limits: self.geometry_limits,
            image_environment: self.image_environment,
        }
    }

    /// The recipient supplies the one authoritative history for this tab on
    /// the local owner thread. No history stack is cloned or manufactured here.
    pub(crate) fn bind(self, page: &mut Page, document: &Document, history: &session_history::Shared) {
        page.set_initial_document_visibility(self.visible);
        page.prepare_background_scan(self.native_background_scan);
        page.set_navigation_timing(self.timing);
        page.set_embedded_video(self.media);
        page.set_location(self.location.as_ref());
        page.set_cookies(self.cookies);
        page.set_resource_base(self.base.as_ref());
        page.attach_session_history(history.clone(), self.document_epoch, self.base_is_document_url);
        page.set_stylesheet_sources(document, self.styles.as_ref());
        let fonts = self.fonts.open();
        page.set_page_fonts(fonts.page_fonts.clone());
        page.set_font_bases(self.style_bases.as_ref());
        page.begin_pictures(self.image_environment);
        page.set_initial_images(self.image_sources, self.present_images.as_ref(), self.images_pending, self.images_enabled);
        let geometry = Geometry::new(self.width, self.height, self.zoom, self.styles.as_ref(),
            self.natural_sizes, fonts.as_ref()).with_limits(self.geometry_limits);
        page.set_geometry(geometry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_page_startup_preserves_admitted_location_resources_and_cookie_session_after_capture() {
        fn require_send<T: Send>(value: T) -> T { value }
        let mut app = App::new();
        app.location = crate::navigation::address("https://example.test/page", &app.location).unwrap();
        app.styles.insert(7, "p { color: green }".into());
        app.images_enabled = false;
        let mut sources = HashMap::new();
        sources.insert(9, "fixture.png".into());
        let captured = require_send(app.page_startup(None, sources, true).into_owned());
        let location = app.location.clone();
        let url = location.url.clone().unwrap();
        app.cookies.set_document(&url, "kept=1").unwrap();
        app.styles.clear();
        drop(app);
        assert_eq!(captured.location.as_ref(), &location);
        assert_eq!(captured.cookies.read(&url), "kept=1");
        assert_eq!(captured.styles.get(&7).map(String::as_str), Some("p { color: green }"));
        assert_eq!(captured.image_sources.get(&9).map(String::as_str), Some("fixture.png"));
        assert!(!captured.images_enabled && !captured.images_pending);
    }
}
