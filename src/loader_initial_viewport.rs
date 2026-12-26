use super::{check_cancel, Loaded};
use crate::{css, fonts, forms, html, javascript, layout};
use std::sync::{atomic::AtomicBool, Arc};

#[derive(Clone)]
pub(crate) struct ViewportRequest {
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) zoom: f32,
    pub(crate) base_fonts: fonts::Book,
    /// Whether the window lays the page out itself. Otherwise the thread of the
    /// page does, and a layout made here would be lost.
    pub(crate) inline: bool,
}

pub(crate) struct InitialViewport {
    forms: forms::Forms,
    layout: PreparedViewport,
}

pub(crate) struct PreparedViewport {
    request: ViewportRequest,
    environment: Option<css::MediaEnvironment>,
    scripting_enabled: bool,
    viewport: layout::ViewportLayout,
}

/// What the page side makes ready before the window gets the document.
#[derive(Clone)]
pub(crate) enum FirstView {
    Nothing,
    /// The rules of the style sheets.
    Styles,
    /// The whole layout, or the rules if a layout cannot be made early.
    Layout(ViewportRequest),
}

impl FirstView {
    /// The thread of a page lays the page out itself.
    pub(super) fn of(viewport: Option<&ViewportRequest>) -> Self {
        match viewport {
            None => Self::Styles,
            Some(viewport) if viewport.inline => Self::Layout(viewport.clone()),
            Some(_) => Self::Nothing,
        }
    }

    pub(super) fn prepare(&self, loaded: &mut Loaded, cancel: &Arc<AtomicBool>) -> Result<(), String> {
        match self {
            Self::Nothing => return Ok(()),
            Self::Styles => {}
            Self::Layout(viewport) => viewport.prepare(loaded, cancel)?,
        }
        if loaded.initial_viewport.is_none() {
            loaded.stylesheet_cache = css::PreparedStylesheetCache::for_loaded_document(&loaded.document, &loaded.styles);
        }
        Ok(())
    }
}

impl ViewportRequest {
    fn prepare(&self, loaded: &mut Loaded, cancel: &Arc<AtomicBool>) -> Result<(), String> {
        let doc = &loaded.document;
        if loaded.location.url.is_none() || !loaded.scripts.is_empty()
            || !loaded.images.is_empty() || loaded.media.is_some() || loaded.audio.is_some()
            || doc.native_focus.get().is_some() || doc.native_hover.get().is_some() {
            return Ok(());
        }
        for node in &doc.nodes {
            check_cancel(cancel)?;
            if let html::NodeKind::Element { tag, attrs, .. } = &node.kind {
                // Inline SVG depends on the App's used-size rasterization. A media
                // element can install a frame. Event handlers may run author code.
                if node.namespace == html::Namespace::Svg || matches!(tag.as_str(), "video" | "audio")
                    || doc.scripting_enabled && attrs.iter().any(|a| a.name.qualified.as_str().starts_with("on")) {
                    return Ok(());
                }
            }
        }
        let forms = forms::Forms::new(doc);
        let checked = |node| forms.controls.get(&node)
            .filter(|c| matches!(c.kind, forms::Kind::Checkbox | forms::Kind::Radio))
            .map(|c| c.checked);
        let mut fonts = self.base_fonts.clone();
        fonts.extend(&loaded.fonts);
        let interrupt = javascript::ExecutionInterrupt::from_flag(cancel.clone());
        let prepared = layout::build_worker_viewport(
            doc, self.width, self.height, self.zoom, &loaded.styles, &std::collections::HashMap::new(), &checked, &fonts, &interrupt,
        );
        check_cancel(cancel)?;
        // A worker-side preparation refusal leaves ordinary layout available.
        let Ok(prepared) = prepared else { return Ok(()) };
        let (viewport, cache) = prepared.into_parts();
        loaded.stylesheet_cache = cache.and_then(css::StylesheetCache::into_prepared);
        loaded.initial_viewport = Some(InitialViewport {
            forms, layout: PreparedViewport { request: self.clone(), environment: doc.media_environment,
                scripting_enabled: doc.scripting_enabled, viewport },
        });
        Ok(())
    }
}

impl InitialViewport {
    #[cfg(test)]
    pub(crate) fn computed_snapshot(&self) -> css::ComputedProperties {
        self.layout.viewport.computed_properties.clone()
    }

    pub(crate) fn into_parts(self, scripting_enabled: bool) -> Option<(forms::Forms, PreparedViewport)> {
        (self.layout.scripting_enabled == scripting_enabled).then_some((self.forms, self.layout))
    }
}

impl PreparedViewport {
    pub(crate) fn take_for(
        self, width: i32, height: i32, zoom: f32, base_fonts: &fonts::Book, doc: &html::Document,
    ) -> Option<layout::ViewportLayout> {
        // Both the DOM and author stylesheet/font sources arrive by ownership in
        // this same loader delivery. Native environment and zoom can change en route.
        (width == self.request.width && height == self.request.height && zoom == self.request.zoom
            && self.request.base_fonts.same_faces(base_fonts) && doc.media_environment == self.environment
            && doc.scripting_enabled == self.scripting_enabled
            && doc.native_focus.get().is_none() && doc.native_hover.get().is_none())
            .then_some(self.viewport)
    }
}
