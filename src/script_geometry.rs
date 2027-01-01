//! Read-only CSSOM client dimensions from the same layout used for painting.
//! Scripts may force synchronous layouts after mutations; repeated reads
//! reuse measurements. No guessed screen dimensions or external renderer.
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use crate::fonts::Book;
use crate::forms::Forms;
use crate::html::Document;
use crate::layout::{self, ClientBox, Layout, NodeGeometry};

#[path = "script_geometry_scroll_offsets.rs"]
mod scroll_offsets;
pub(crate) use scroll_offsets::{Axis, ScrollIntoViewBlock};

#[path = "script_geometry_offset_coordinates.rs"]
mod offset_coordinates;
#[path = "script_geometry_text.rs"]
mod text;
#[cfg(test)]
#[path="script_geometry_stylesheet_cache_tests.rs"]
mod stylesheet_cache_tests;
#[cfg(test)]
#[path = "script_geometry_reuse_tests.rs"]
mod reuse_tests;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Limits {pub layouts_per_job:usize}
crate::wire::wire!(struct Limits { layouts_per_job });
impl Default for Limits {fn default()->Self{Self {layouts_per_job:1024}}}

pub struct Geometry {
    execution_deadline: Option<Instant>,
    execution_interrupt: Option<crate::javascript::ExecutionInterrupt>,
    width: i32,
    height: i32,
    zoom: f32,
    styles: HashMap<usize, String>,
    styles_revision: u64,
    images: HashMap<usize, (usize, usize)>,
    fonts: Book,
    /// Geometry of the last layout, shared with the page that was laid out.
    nodes: Arc<NodeGeometry>,
    /// Whether `nodes` still describes the document as it is.
    measured: bool,
    /// Whether the last layout that the page has shown still describes the
    /// document. A layout that a script has caused is another one.
    shown: bool,
    /// The element under the pointer that the retained styles were computed
    /// for, if they depend on it.
    hover: Option<Option<usize>>,
    /// Whether the retained styles ask for states of controls.
    control_states: bool,
    /// Controls with a message of `setCustomValidity()`.
    messages: std::collections::HashSet<usize>,
    computed_properties: Option<crate::css::ComputedProperties>,
    /// The styles from before changes of text that left those of elements alone.
    kept_styles: Option<crate::css::ComputedProperties>,
    drawing: svg::Measured,
    /// The painted text, once a script has asked for the place of a character.
    texts: Option<text::TextPlaces>,
    wants_texts: bool,
    stylesheet_cache: Option<crate::css::StylesheetCache>,
    scene_items: usize,
    /// Elements with a tab index that can be seen.
    focus_areas: Vec<usize>,
    scroll: i32,
    scroll_x: i32,
    viewport_max_scroll: i32,
    /// The least and the greatest offset of the page sideways.
    viewport_scroll_range_x: (i32, i32),
    pending_scroll: Option<i32>,
    pending_scroll_x: Option<i32>,
    pending_instant_root_scroll: bool,
    smooth_root_target: Option<(i32, i32)>,
    smooth_root_active: bool,
    nested_scrolls: HashMap<usize, i32>,
    nested_scrolls_x: HashMap<usize, i32>,
    pending_nested_scrolls_x: Vec<(usize, i32)>,
    pending_nested_scrolls: Vec<(usize, i32)>,
    remaining: usize,
    limits:Limits,
}

#[path = "script_svg_geometry.rs"]
mod svg;

impl Geometry {
    // Screen queries use the document's existing viewport without forcing
    // layout or disclosing physical display configuration.
    pub(crate) fn viewport_css_size(&self) -> (f64, f64) {
        let css = |pixels| (f64::from(pixels) / f64::from(self.zoom)).round();
        (css(self.width), css(self.height))
    }

    /// What the choice between the files of an image depends on.
    pub(crate) fn image_environment(&self) -> crate::image_selection::Environment {
        crate::image_selection::Environment::of_window(self.width, self.height, self.zoom)
    }

    pub(super) fn stylesheet_sources(&self) -> &HashMap<usize, String> { &self.styles }

    /// A number that changes with the sheets from elsewhere.
    pub(super) fn stylesheet_revision(&self) -> u64 { self.styles_revision }

    /// The font rules of the sheets. A current layout has read them already.
    pub(super) fn sheet_faces(&self, doc: &Document) -> crate::css::SheetFaces {
        crate::css::sheet_faces(doc, &self.styles, self.stylesheet_cache.as_ref().filter(|_| self.measured))
    }

    /// Lay out the document, which finds out what fonts its text needs.
    pub(super) fn lay_out(&mut self, doc: &Document, forms: &Forms, work: &mut usize, copies: &mut usize) -> Result<(), String> {
        self.ensure_layout(doc, forms, work, copies)
    }

    pub fn new(
        width: i32,
        height: i32,
        zoom: f32,
        styles: &HashMap<usize, String>,
        images: HashMap<usize, (usize, usize)>,
        fonts: &Book,
    ) -> Self {
        Self {
            execution_deadline: None,
            execution_interrupt: None,
            width: width.clamp(1, 16_384),
            height: height.clamp(1, 16_384),
            zoom: valid_zoom(zoom),
            styles: styles.clone(),
            styles_revision: 0,
            images,
            fonts: fonts.clone(),
            nodes: Arc::default(),
            measured: false,
            shown: false,
            hover: None,
            control_states: false,
            messages: Default::default(),
            computed_properties: None,
            kept_styles: None,
            drawing: svg::Measured::default(),
            texts: None,
            wants_texts: false,
            stylesheet_cache: None,
            scene_items: 0,
            focus_areas: Vec::new(),
            scroll: 0,
            scroll_x: 0,
            viewport_max_scroll: 0,
            viewport_scroll_range_x: (0, 0),
            pending_scroll: None,
            pending_scroll_x: None,
            pending_instant_root_scroll: false,
            smooth_root_target: None,
            smooth_root_active: false,
            nested_scrolls: HashMap::new(),
            nested_scrolls_x: HashMap::new(),
            pending_nested_scrolls_x: Vec::new(),
            pending_nested_scrolls: Vec::new(),
            remaining: Limits::default().layouts_per_job,
            limits:Limits::default(),
        }
    }

    pub fn begin_job(&mut self) {
        self.remaining = self.limits.layouts_per_job;
    }

    pub(crate) fn set_execution_deadline(&mut self, deadline: Instant) {
        self.execution_deadline = Some(deadline);
    }
    pub(crate) fn set_execution_interrupt(&mut self, signal: Option<crate::javascript::ExecutionInterrupt>) {
        self.execution_interrupt = signal;
    }
    pub fn with_limits(mut self,limits:Limits)->Self{self.limits=limits;self.remaining=limits.layouts_per_job;self}

    pub fn set_scroll(&mut self, scroll: i32) { self.scroll = scroll.max(0); }
    pub fn set_scroll_x(&mut self, scroll: i32) { self.scroll_x = scroll; }

    pub(crate) fn take_scroll_request(&mut self) -> Option<i32> { self.pending_scroll.take() }
    pub(crate) fn take_scroll_x_request(&mut self) -> Option<i32> { self.pending_scroll_x.take() }
    pub(crate) fn take_instant_root_scroll(&mut self) -> bool { std::mem::take(&mut self.pending_instant_root_scroll) }
    pub(crate) fn take_smooth_root_target(&mut self) -> Option<(i32, i32)> { self.smooth_root_target.take() }

    pub(crate) fn take_nested_scroll_requests(&mut self) -> Vec<(usize, i32)> {
        std::mem::take(&mut self.pending_nested_scrolls)
    }

    pub(crate) fn nested_scrolls(&self) -> &HashMap<usize, i32> { &self.nested_scrolls }
    pub(crate) fn nested_scrolls_x(&self) -> &HashMap<usize, i32> { &self.nested_scrolls_x }
    pub(crate) fn take_nested_scroll_x_requests(&mut self) -> Vec<(usize, i32)> {
        std::mem::take(&mut self.pending_nested_scrolls_x)
    }

    /// App movement already updated the retained scene. Keep the script-facing
    /// visual rectangle and offset in step without rebuilding it.
    pub(crate) fn sync_nested_scroll(&mut self, doc: &Document, node: usize, offset: i32) {
        self.sync_nested_scroll_axis(doc, node, offset, false);
    }

    pub(crate) fn sync_nested_scroll_x(&mut self, doc: &Document, node: usize, offset: i32) {
        self.sync_nested_scroll_axis(doc, node, offset, true);
    }

    fn sync_nested_scroll_axis(&mut self, doc: &Document, node: usize, offset: i32, horizontal: bool) {
        if node >= doc.nodes.len() { return; }
        let offsets = if horizontal { &self.nested_scrolls_x } else { &self.nested_scrolls };
        let previous = offsets.get(&node).copied().unwrap_or(0);
        if previous == offset { return; }
        if self.measured {
            self.shift_nested_rects(doc, node, previous.saturating_sub(offset), horizontal);
        }
        self.shown = false;
        let offsets = if horizontal { &mut self.nested_scrolls_x } else { &mut self.nested_scrolls };
        if offset == 0 { offsets.remove(&node); }
        else { offsets.insert(node, offset); }
    }

    fn update_scroll_range(&mut self, layout_height: i32) {
        self.viewport_max_scroll = layout_height.saturating_sub(self.height).max(0);
        if self.scroll > self.viewport_max_scroll {
            self.scroll = self.viewport_max_scroll;
            self.pending_scroll = Some(self.scroll);
        }
    }

    fn update_scroll_range_x(&mut self) {
        let (least, most) = self.nodes.viewport_scroll_range(self.width);
        self.viewport_scroll_range_x = (least, most);
        if self.scroll_x < least || self.scroll_x > most {
            self.scroll_x = self.scroll_x.clamp(least, most);
            self.pending_scroll_x = Some(self.scroll_x);
        }
    }

    pub(crate) fn device_scroll_y(&self)->i32 {self.scroll}

    pub fn css_scroll_y(&self) -> f64 { f64::from(self.scroll)/f64::from(self.zoom) }
    pub fn css_scroll_x(&self) -> f64 { f64::from(self.scroll_x)/f64::from(self.zoom) }

    pub fn image_dimensions(&self, node: usize) -> Option<(usize, usize)> {
        self.images.get(&node).map(|&size| crate::image::natural_size::natural(size).0)
    }

    pub fn set_image(&mut self, node: usize, dimensions: Option<(usize, usize)>) {
        if let Some(dimensions) = dimensions { self.images.insert(node, dimensions); }
        else { self.images.remove(&node); }
        self.invalidate();
    }

    pub fn set_stylesheet(&mut self, node: usize, source: Option<&str>) {
        if let Some(source) = source {
            self.styles.insert(node, source.to_owned());
        } else {
            self.styles.remove(&node);
        }
        self.styles_revision += 1;
        self.invalidate();
    }

    pub(crate) fn set_fonts(&mut self, fonts: &Book) {
        let same = self.fonts.same_faces(fonts);
        self.fonts = fonts.clone();
        if !same { self.invalidate(); }
    }

    /// Take over the faces that the page has now.
    pub(super) fn follow_fonts(&mut self, plan: &crate::fonts::PageFonts) { if self.fonts.adopt(plan) { self.invalidate(); } }

    pub fn invalidate(&mut self) {
        self.measured = false;
        self.shown = false;
        self.drawing = svg::Measured::default();
        self.texts = None;
        self.computed_properties = None;
        self.kept_styles = None;
    }

    /// Forget the layout after a change of text. The styles of the elements
    /// hold on, for readers that take no measurements.
    pub(super) fn text_changed(&mut self) {
        let styles = self.computed_properties.take().filter(|styles| styles.has_presentation()).or_else(|| self.kept_styles.take());
        self.invalidate();
        self.kept_styles = styles;
    }

    /// The styles of the elements. Texts can be newer than these.
    pub(super) fn element_styles(&mut self, doc: &Document, forms: &Forms, work: &mut usize, copies: &mut usize) -> Result<crate::css::ComputedProperties, String> {
        self.follow_pointer(doc);
        if let Some(styles) = &self.kept_styles { return Ok(styles.clone()); }
        self.presentation_snapshot(doc, forms, work, copies).cloned()
    }

    /// The document keeps running while a resource/source report is visible.
    /// Update its own context without adopting the report page's measurements.
    pub fn update(
        &mut self,
        width: i32,
        height: i32,
        zoom: f32,
        images: HashMap<usize, (usize, usize)>,
    ) {
        let width = width.clamp(1, 16_384);
        let height = height.clamp(1, 16_384);
        let zoom = valid_zoom(zoom);
        if (self.width, self.height, self.zoom) != (width, height, zoom) || self.images != images {
            self.invalidate();
        }
        self.width = width;
        self.height = height;
        self.zoom = zoom;
        self.images = images;
    }

    /// App has just laid out this document. Reuse that work, including updated
    /// image sizes, window dimensions, form state, and browser zoom.
    pub fn sync(
        &mut self,
        width: i32,
        height: i32,
        zoom: f32,
        images: HashMap<usize, (usize, usize)>,
        layout: &Layout,
    ) {
        self.update(width, height, zoom, images);
        self.adopt(layout);
        self.shown = true;
    }

    /// Whether the page can show its last layout again: nothing has changed
    /// the document since then, and no script waits for a scroll.
    pub(super) fn shows_page(&self) -> bool {
        self.shown && self.pending_scroll.is_none() && self.pending_scroll_x.is_none()
            && self.pending_nested_scrolls.is_empty() && self.pending_nested_scrolls_x.is_empty()
    }

    /// Take over the geometry of a finished layout of this document.
    fn adopt(&mut self, layout: &Layout) {
        self.update_scroll_range(layout.height);
        self.nested_scrolls = layout.nested_scrolls().clone();
        self.nested_scrolls_x = layout.nested_scrolls_x().clone();
        self.nodes = layout.shared_geometry();
        self.measured = true;
        self.drawing = svg::Measured::default();
        self.texts = self.wants_texts.then(|| text::TextPlaces::of(layout));
        self.hover = layout.has_hover_styles.then_some(layout.hover_node);
        self.control_states = layout.control_states.is_some();
        self.computed_properties = Some(layout.computed_properties.clone());
        self.stylesheet_cache = layout.stylesheet_cache.clone();
        self.scene_items = layout.items.len();
        self.focus_areas.clone_from(&layout.focus_areas);
        self.update_scroll_range_x();
        // The scene on screen is already moved for paint and pointer hits.
        // Scripts read document-space boxes and apply the viewport offset once.
        if layout.root_scroll_x() != 0 {
            Arc::make_mut(&mut self.nodes).shift_visual_rects([f64::from(layout.root_scroll_x()), 0.0], |_| true);
        }
    }

    /// The padding box of a node, if there is a current layout and it has one.
    fn client(&self, node: usize) -> Option<ClientBox> {
        self.nodes.client_boxes.get(node).copied().flatten().filter(|_| self.measured)
    }

    /// A script gives a control a message or takes it away. Tells whether the
    /// styles can depend on that.
    pub(crate) fn set_message(&mut self, node: usize, present: bool) -> bool {
        if present { self.messages.insert(node) } else { self.messages.remove(&node) };
        self.control_states
    }

    /// The pointer moves without telling scripts. Discard what depends on it.
    fn follow_pointer(&mut self, doc: &Document) {
        if self.hover.is_some_and(|node| node != doc.native_hover.get()) { self.invalidate(); }
    }

    fn ensure_layout(&mut self, doc: &Document, forms: &Forms, host_work: &mut usize, copy_work: &mut usize) -> Result<(), String> {
        self.follow_pointer(doc);
        if !self.measured {
            if self.remaining == 0 {
                return Err(format!("DOM geometry layout limit reached ({} rebuilds per job).",self.limits.layouts_per_job));
            }
            if doc.nodes.len() > *host_work {
                *host_work = 0;
                return Err("DOM work limit reached during geometry layout.".into());
            }
            *host_work -= doc.nodes.len();
            let mut budget = crate::css::CssBudget::new(host_work, copy_work)
                .with_deadline(self.execution_deadline)
                .with_interrupt(self.execution_interrupt.clone());
            budget.work(layout::offset_parent_work(doc))?;
            budget.copies(layout::offset_parent_storage(doc.nodes.len()))?;
            let checked = crate::css::control_states::Live::new(doc, forms, || self.messages.clone());
            let layout = layout::build_viewport_with_fonts_budgeted_cached(
                doc,
                self.width,
                self.height,
                self.zoom,
                &self.styles,
                &self.images,
                Some(&checked),
                &self.fonts,
                &mut budget,
                self.stylesheet_cache.as_ref(),
            )?;
            let mut layout = layout;
            for (&node, &offset) in &self.nested_scrolls {
                if node < doc.nodes.len() { let _ = layout.set_nested_scroll(doc, node, offset); }
            }
            for (&node, &offset) in &self.nested_scrolls_x {
                if node < doc.nodes.len() { let _ = layout.set_nested_scroll_x(doc, node, offset); }
            }
            self.remaining -= 1;
            self.shown = false;
            self.adopt(&layout);
        }
        Ok(())
    }

    fn shift_nested_rects(&mut self, doc: &Document, node: usize, delta: i32, horizontal: bool) {
        let mut descendants = vec![false; doc.nodes.len()];
        let mut stack = doc.nodes[node].children.clone();
        while let Some(child) = stack.pop() {
            if child >= descendants.len() || descendants[child] { continue; }
            descendants[child] = true;
            stack.extend_from_slice(&doc.nodes[child].children);
        }
        let shift = if horizontal { [f64::from(delta), 0.0] } else { [0.0, f64::from(delta)] };
        let moves = |index: usize| descendants.get(index).copied().unwrap_or(false);
        Arc::make_mut(&mut self.nodes).shift_visual_rects(shift, moves);
        if let Some(texts) = &mut self.texts { texts.shift(shift, moves); }
    }

    pub(crate) fn computed_snapshot(
        &mut self,
        doc: &Document,
        forms: &Forms,
        host_work: &mut usize,
        copy_work: &mut usize,
    ) -> Result<&crate::css::ComputedProperties, String> {
        self.computed_snapshot_with_presentation(doc,forms,host_work,copy_work,false)
    }
    pub(crate) fn presentation_snapshot(&mut self,doc:&Document,forms:&Forms,host_work:&mut usize,copy_work:&mut usize)->Result<&crate::css::ComputedProperties,String>{self.computed_snapshot_with_presentation(doc,forms,host_work,copy_work,true)}
    fn computed_snapshot_with_presentation(&mut self,doc:&Document,forms:&Forms,host_work:&mut usize,copy_work:&mut usize,presentation:bool)->Result<&crate::css::ComputedProperties,String>{
        self.follow_pointer(doc);
        if self.computed_properties.as_ref().is_none_or(|snapshot|presentation&&!snapshot.has_presentation()) {
            if self.remaining == 0 {
                return Err(format!("DOM geometry layout limit reached ({} rebuilds per job).", self.limits.layouts_per_job));
            }
            self.remaining -= 1;
            let window = layout::viewport_style_environment(doc, self.width, self.height, self.zoom);
            let surroundings = crate::css::glyph_units::Surroundings { window: Some(window), fonts: Some(&self.fonts) };
            let checked = crate::css::control_states::Live::new(doc, forms, || self.messages.clone());
            let mut budget = crate::css::CssBudget::new(host_work, copy_work)
                .with_deadline(self.execution_deadline)
                .with_interrupt(self.execution_interrupt.clone());
            let cascade = crate::css::compute_with_environment_and_properties_budgeted_cached(
                doc, &self.styles, Some(&checked), surroundings, &mut budget, self.stylesheet_cache.as_ref(),
            )?;
            self.hover = cascade.has_hover.then(|| doc.native_hover.get());
            self.control_states = crate::css::control_states::Controls::followed(&checked).is_some();
            self.computed_properties = Some(cascade.computed_properties);
            self.stylesheet_cache = cascade.stylesheet_cache;
        }
        *host_work = host_work.checked_sub(1).ok_or("DOM work limit reached during computed style lookup.")?;
        Ok(self.computed_properties.as_ref().expect("computed cascade was installed"))
    }

    pub(crate) fn computed_custom_property(
        &mut self,
        doc: &Document,
        forms: &Forms,
        node: usize,
        name: &str,
        host_work: &mut usize,
        copy_work: &mut usize,
    ) -> Result<Option<String>, String> {
        let snapshot = self.computed_snapshot(doc, forms, host_work, copy_work)?;
        let Some(value) = snapshot.read(node, name)
            .map_err(|_| "Computed style unavailable within the CSS cascade limits.")?
        else {
            return Ok(None);
        };
        if value.len() > *copy_work {
            *copy_work = 0;
            return Err("DOM string work limit reached while copying a computed property.".into());
        }
        *copy_work -= value.len();
        Ok(Some(value.to_owned()))
    }

    pub(crate) fn offset_parent(&mut self, doc: &Document, forms: &Forms, node: usize, work: &mut usize, copies: &mut usize) -> Result<Option<usize>, String> {
        self.ensure_layout(doc, forms, work, copies)?;
        match self.nodes.offset_parents.get(node) {
            Some(layout::OffsetParent::Element(parent)) => Ok(Some(*parent)),
            Some(layout::OffsetParent::None) => Ok(None),
            _ => Err("offsetParent requires complete box and containing-block information.".into()),
        }
    }

    /// Whether an element that can hold the focus is shown. A control without
    /// a size has no box, but the keyboard reaches it if its parent has one.
    pub(crate) fn shown(&mut self, doc: &Document, forms: &Forms, node: usize, work: &mut usize, copies: &mut usize) -> Result<bool, String> {
        let styles = self.presentation_snapshot(doc, forms, work, copies)?;
        if !styles.read_presentation(node).ok().flatten().is_some_and(|style| style.visible && style.display != "none") { return Ok(false); }
        self.ensure_layout(doc, forms, work, copies)?;
        let boxed = |node: usize| self.nodes.border_rects.get(node).is_some_and(Option::is_some);
        Ok(boxed(node) || self.focus_areas.contains(&node) || forms.controls.contains_key(&node) && doc.nodes.parent(node)
            .is_some_and(|parent| boxed(parent) && (!doc.is_details(parent) || doc.attr(parent, "open").is_some())))
    }

    /// Coordinates of the document as CSS pixels of the window.
    fn in_window(&self, [x, y, width, height]: [f64; 4], fixed: bool) -> [f64; 4] {
        let zoom = f64::from(self.zoom);
        let (left, top) = if fixed { (0, 0) } else { (self.scroll_x, self.scroll) };
        [(x - f64::from(left)) / zoom, (y - f64::from(top)) / zoom, width / zoom, height / zoom]
    }

    /// The border boxes of an element in the order of its content. An element
    /// without a box has none.
    /// https://drafts.csswg.org/cssom-view/#dom-element-getclientrects
    pub(crate) fn client_rects(&mut self, doc: &Document, forms: &Forms, node: usize, host_work: &mut usize, copy_work: &mut usize) -> Result<Vec<[f64; 4]>, String> {
        if let Some(root) = doc.drawing_root(node).filter(|&root| root != node) {
            // These hold what other elements use. They show nothing themselves.
            let stored = |node: usize| matches!(&doc.nodes[node].kind, crate::html::NodeKind::Element { tag, .. } if matches!(tag.as_str(),
                "defs" | "clipPath" | "mask" | "marker" | "pattern" | "symbol" | "linearGradient" | "radialGradient" | "filter" | "metadata" | "title" | "desc"));
            if doc.nodes.ancestors(node).take_while(|&around| around != root).any(stored) { return Ok(Vec::new()); }
            let place = self.svg_place(doc, forms, node, host_work, copy_work)?;
            return Ok(place.and_then(|place| Some(surrounding(place.area?, place.far))).into_iter().collect());
        }
        let whole = self.bounding_rect(doc, forms, node, host_work, copy_work)?;
        if self.nodes.border_rects.get(node).is_none_or(Option::is_none) { return Ok(Vec::new()); }
        let Some(fragments) = self.nodes.inline_fragments.get(&node) else { return Ok(vec![whole]) };
        *host_work = host_work.checked_sub(fragments.len()).ok_or("DOM work limit reached while measuring an element.")?;
        let zoom = f64::from(self.zoom);
        Ok(fragments.iter().map(|part| {
            let [left, top, width, height] = part.map(|value| f64::from(value) / zoom);
            [whole[0] + left, whole[1] + top, width, height]
        }).collect())
    }

    /// Whether the box of an element touches the view, or comes within so many
    /// CSS pixels of it. This never lays out: without a measured page nothing
    /// is near.
    pub(crate) fn near_view(&self, doc: &Document, node: usize, margin: f64) -> bool {
        if !self.measured { return false; }
        if let Some(place) = self.seen_box(node) { return self.is_near(place, margin); }
        self.nodes.offset_unavailable.get(node).copied().unwrap_or(false) && self.near_unmeasured(doc, node, margin)
    }

    /// The width of the content box, in CSS pixels. Like above, this never
    /// lays out.
    pub(crate) fn content_width(&self, node: usize) -> Option<f64> {
        let client = self.client(node)?;
        Some(f64::from((client.width - client.padding[1] - client.padding[3]).max(0)) / f64::from(self.zoom))
    }

    fn is_near(&self, [x, y, width, height]: [f64; 4], margin: f64) -> bool {
        let (view_width, view_height) = self.viewport_css_size();
        x <= view_width + margin && x + width >= -margin && y <= view_height + margin && y + height >= -margin
    }

    /// The border box as it is seen, in CSS pixels of the window.
    fn seen_box(&self, node: usize) -> Option<[f64; 4]> {
        if self.nodes.visual_border_rects.is_empty() {
            let rect = self.nodes.border_rects.get(node).copied().flatten()?;
            return Some(self.in_window([rect.x, rect.y, rect.width, rect.height].map(f64::from), rect.fixed));
        }
        let rect = self.nodes.visual_border_rects.get(node).copied().flatten()?;
        Some(self.in_window([rect.x, rect.y, rect.width, rect.height], rect.fixed))
    }

    /// An image without a size leaves no box. In the flow it is between the
    /// element before it and the end of the box around it. What cannot be
    /// placed in this way counts as near.
    fn near_unmeasured(&self, doc: &Document, node: usize, margin: f64) -> bool {
        const NEIGHBOURS: usize = 64;
        let Some(styles) = &self.computed_properties else { return true };
        let flows = |node: usize| matches!(styles.read_position(node), Ok(None | Some(crate::css::Position::Static | crate::css::Position::Relative)));
        let mut at = node;
        loop {
            let (Some(parent), Some(position)) = (doc.nodes.parent(at), doc.nodes.position(at)) else { return true };
            if !flows(at) { return true; }
            let around = self.seen_box(parent);
            // The items of a grid or a flexible box can be in any order.
            let lines = styles.read_presentation(parent).ok().flatten()
                .is_some_and(|style| matches!(style.display, "block" | "inline" | "inline-block" | "list-item" | "flow-root" | "table-cell"));
            let before = doc.nodes[parent].children[..position].iter().rev().take(NEIGHBOURS).filter(|_| lines)
                .find_map(|&node| self.seen_box(node).filter(|_| flows(node)));
            if before.is_none() && lines && position > NEIGHBOURS { return true; }
            let place = match (before, around) {
                (None, None) => { at = parent; continue; }
                (None, Some(around)) => around,
                (Some([x, y, width, height]), None) => [x, y + height, width, 0.0],
                (Some([_, y, _, height]), Some([left, top, width, whole])) => {
                    let (start, end) = (y + height, top + whole);
                    [left, start.min(end), width, (end - start).abs()]
                }
            };
            return self.is_near(place, margin);
        }
    }

    pub fn bounding_rect(&mut self, doc: &Document, forms: &Forms, node: usize, host_work: &mut usize, copy_work: &mut usize) -> Result<[f64; 4], String> {
        if doc.drawing_root(node).is_some_and(|root| root != node) {
            return Ok(self.client_rects(doc, forms, node, host_work, copy_work)?.first().copied().unwrap_or_default());
        }
        self.ensure_layout(doc, forms, host_work, copy_work)?;
        if !self.nodes.visual_border_rects.is_empty() {
            if self.nodes.visual_unavailable.get(node).copied().unwrap_or(true) {
                return Err(format!("Visual bounding rectangle requires a measured transform and border box. Receiver node={node}."));
            }
            if let Some(rect) = self.nodes.visual_border_rects.get(node).copied().flatten() {
                let zoom = f64::from(self.zoom);
                let y = if rect.fixed { rect.y } else { rect.y - f64::from(self.scroll) };
                let x = if rect.fixed { rect.x } else { rect.x - f64::from(self.scroll_x) };
                return Ok([x / zoom, y / zoom, rect.width / zoom, rect.height / zoom]);
            }
            return Ok([0.0; 4]);
        } else if let Some(rect) = self.nodes.border_rects.get(node).copied().flatten() {
            let zoom = f64::from(self.zoom);
            let y = if rect.fixed { f64::from(rect.y) } else { f64::from(rect.y) - f64::from(self.scroll) };
            let x = if rect.fixed { f64::from(rect.x) } else { f64::from(rect.x) - f64::from(self.scroll_x) };
            return Ok([x / zoom, y / zoom, f64::from(rect.width) / zoom, f64::from(rect.height) / zoom]);
        }
        if self.nodes.offset_unavailable.get(node).copied().unwrap_or(true) {
            return Err(format!("Bounding rectangle requires unmeasured inline, replaced, table-row or unsupported layout fragments. Receiver node={node}."));
        }
        Ok([0.0; 4])
    }

    pub(crate) fn resolved_transform(
        &mut self, doc: &Document, forms: &Forms, node: usize,
        host_work: &mut usize, copy_work: &mut usize,
    ) -> Result<Option<[f64; 2]>, String> {
        self.follow_pointer(doc);
        if self.computed_properties.is_none() {
            self.ensure_layout(doc, forms, host_work, copy_work)?;
        }
        let snapshot = self.computed_properties.as_ref().ok_or("Missing computed style snapshot.")?;
        match snapshot.read_transform(node) {
            Ok(Some(crate::css::Transform::None)) => return Ok(None),
            Ok(Some(crate::css::Transform::Translate {
                x: crate::css::Length::Px(x), y: crate::css::Length::Px(y),
            })) => return Ok(Some([f64::from(x), f64::from(y)])),
            Ok(Some(crate::css::Transform::TranslateSum { pixels, percentages }))
                if percentages == [0.0; 2] => return Ok(Some(pixels)),
            Ok(Some(crate::css::Transform::Translate { .. }
                | crate::css::Transform::TranslateSum { .. })) => {}
            _ => return Err("Computed transform unavailable within the CSS cascade limits.".into()),
        }
        self.ensure_layout(doc, forms, host_work, copy_work)?;
        self.nodes.transform_translations.get(node).copied().flatten().map(Some)
            .ok_or_else(|| "Computed translation requires a measured reference box.".into())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn read(
        &mut self, doc: &Document, forms: &Forms, node: usize, is_root: bool,
        property: &str, host_work: &mut usize, copy_work: &mut usize,
    ) -> Result<f64, String> {
        self.ensure_layout(doc, forms, host_work, copy_work)?;
        if property=="scrollWidth" {
            // Use measured viewport extent for the root and the layout's
            // horizontal area for ordinary scrollable or visible boxes.
            if is_root {
                if self.nodes.viewport_scroll_unavailable {
                    return Err("Root scroll width requires unsupported viewport overflow propagation.".into());
                }
                return Ok((f64::from(self.width.max(self.nodes.viewport_scroll_width)) / f64::from(self.zoom)).round());
            }
            let overflow = self.computed_properties.as_ref()
                .ok_or("Scroll width requires current computed style.")?
                .read_overflow(node)
                .map_err(|_| "Scroll width requires complete computed overflow style.")?
                .ok_or("Scroll width requires a measured scroll container.")?;
            if !overflow.x.scrollable() && overflow.x != crate::css::OverflowValue::Visible {
                return Err("Scroll width for clipped non-scrolling boxes is unavailable.".into());
            }
            let width = if let Some(width) = self.nodes.scroll_widths.get(node).copied().flatten() {
                width
            } else if self.client(node).is_some() {
                return Err("Scroll width requires unsupported scrolling-area origin geometry.".into());
            } else if self.nodes.offset_unavailable.get(node).copied().unwrap_or(true) {
                return Err("Scroll width requires unmeasured layout fragments.".into());
            } else {
                0
            };
            return Ok((f64::from(width) / f64::from(self.zoom)).round());
        }
        if property=="scrollHeight" {
            if is_root &&self.nodes.viewport_scroll_unavailable{return Err("Root scroll height requires unsupported viewport overflow propagation.".into());}
            if self.nodes.scroll_heights.get(node).copied().flatten().is_none() && self.client(node).is_some() {return Err(format!("Scroll height requires unsupported scrolling-area origin geometry. Receiver node={node}."));}
            let pixels=if is_root {self.height.max(self.nodes.viewport_scroll_height)}
                else if let Some(height)=self.nodes.scroll_heights.get(node).copied().flatten(){height}
                else if self.nodes.offset_unavailable.get(node).copied().unwrap_or(true){return Err(format!("Scroll height requires unmeasured layout fragments. Receiver node={node}."));}
                else {0};
            return Ok((f64::from(pixels)/f64::from(self.zoom)).round());
        }

        if self.nodes.incomplete_grid_nodes.get(node) == Some(&true) {
            return Err(format!("Client and offset dimensions require completed grid tracks. Receiver node={node}."));
        }
        let client = self.client(node);
        let Some(client) = client else {
            if matches!(property,"offsetWidth"|"offsetHeight") && self.nodes.offset_unavailable.get(node).copied().unwrap_or(true) {
                return Err(format!("Offset dimension {property} requires unmeasured inline or unsupported layout fragments. Receiver node={node}."));
            }
            return Ok(0.0);
        };
        let pixels = match property {
            "clientWidth" if is_root => self.width,
            "clientHeight" if is_root => self.height,
            "clientWidth" => client.width,
            "clientHeight" => client.height,
            "clientLeft" => client.left,
            "clientTop" => client.top,
            "offsetWidth" => client.width+client.left+client.right,
            "offsetHeight" => client.height+client.top+client.bottom,
            _ => return Err("Unknown client geometry property.".into()),
        };
        // Layout stores integer surface pixels. Convert back to CSS pixels;
        // small lengths at fractional zoom retain the renderer's rounding.
        Ok((f64::from(pixels) / f64::from(self.zoom)).round())
    }
}

/// The upright rectangle around a transformed one.
fn surrounding([x, y, width, height]: [f64; 4], [a, b, c, d, e, f]: [f64; 6]) -> [f64; 4] {
    let corners = [(x, y), (x + width, y), (x + width, y + height), (x, y + height)].map(|(x, y)| (a * x + c * y + e, b * x + d * y + f));
    let (left, top) = corners.iter().fold((f64::INFINITY, f64::INFINITY), |(left, top), &(x, y)| (left.min(x), top.min(y)));
    let (right, bottom) = corners.iter().fold((f64::NEG_INFINITY, f64::NEG_INFINITY), |(right, bottom), &(x, y)| (right.max(x), bottom.max(y)));
    [left, top, right - left, bottom - top]
}

fn valid_zoom(zoom: f32) -> f32 {
    if zoom.is_finite() {
        zoom.clamp(0.25, 5.0)
    } else {
        1.0
    }
}

#[cfg(test)]
#[test]
fn offset_parent_budget_refusal_preserves_the_available_rebuild() {
    let doc = crate::html::parse("<html><body><div id=outer style='position:relative'><button id=b>B</button></div></body></html>");
    let forms = Forms::new(&doc);
    let id = |name| (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some(name)).unwrap();
    let fresh = || Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &Book::empty())
        .with_limits(Limits { layouts_per_job: 1 });
    let read = |geometry: &mut Geometry, work: &mut usize, copies: &mut usize| {
        geometry.offset_parent(&doc, &forms, id("b"), work, copies)
    };
    let (mut work, mut copies) = (1_000_000, 1_000_000);
    assert_eq!(read(&mut fresh(), &mut work, &mut copies).unwrap(), Some(id("outer")));
    let (work_required, bytes_required) = (1_000_000 - work, 1_000_000 - copies);
    // Styles are charged on top of the traversal for offset parents.
    assert!(work_required >= doc.nodes.len() + layout::offset_parent_work(&doc));
    assert!(bytes_required >= layout::offset_parent_storage(doc.nodes.len()));
    let mut geometry = fresh();
    for (mut work, mut copies) in [(work_required - 1, bytes_required), (work_required, bytes_required - 1)] {
        assert!(read(&mut geometry, &mut work, &mut copies).is_err());
        assert!(!geometry.measured);
        assert_eq!(geometry.remaining, 1);
    }
    let (mut work, mut copies) = (work_required, bytes_required);
    assert_eq!(read(&mut geometry, &mut work, &mut copies).unwrap(), Some(id("outer")));
    assert_eq!((work, copies), (0, 0));
    assert_eq!(read(&mut geometry, &mut work, &mut copies).unwrap(), Some(id("outer")));
    assert_eq!(geometry.remaining, 0);
}

#[cfg(test)]
#[test]
fn translated_geometry_budget_refusal_preserves_the_rebuild_and_scroll_state() {
    let doc = crate::html::parse("<html><body style='margin:0'><div id='box' style='width:80px;height:40px;transform:translate(25%,50%)'></div></body></html>");
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("box")).unwrap();
    let forms = Forms::new(&doc);
    let fresh = || Geometry::new(320, 200, 1.0, &HashMap::new(), HashMap::new(), &Book::empty())
        .with_limits(Limits { layouts_per_job: 1 });
    let read = |g: &mut Geometry, work: &mut usize, copies: &mut usize| {
        g.bounding_rect(&doc, &forms, node, work, copies)
    };
    let mut probe = fresh();
    let (mut work, mut copies) = (1_000_000, 1_000_000);
    assert_eq!(read(&mut probe, &mut work, &mut copies).unwrap(), [20.0, 20.0, 80.0, 40.0]);
    let (needed_work, needed_copies) = (1_000_000 - work, 1_000_000 - copies);
    for (mut work, mut copies) in [(needed_work - 1, needed_copies), (needed_work, needed_copies - 1)] {
        let mut geometry = fresh();
        geometry.set_scroll(17);
        assert!(read(&mut geometry, &mut work, &mut copies).is_err());
        assert!(!geometry.measured && geometry.computed_properties.is_none());
        assert!(geometry.nodes.visual_border_rects.is_empty() && geometry.nodes.transform_translations.is_empty());
        assert_eq!((geometry.remaining, geometry.scroll, geometry.pending_scroll), (1, 17, None));
        let (mut work, mut copies) = (needed_work, needed_copies);
        assert_eq!(read(&mut geometry, &mut work, &mut copies).unwrap(), [20.0, 20.0, 80.0, 40.0]);
        assert_eq!((work, copies, geometry.remaining, geometry.scroll), (0, 0, 0, 0));
        assert_eq!(geometry.take_scroll_request(), Some(0));
        assert_eq!(read(&mut geometry, &mut work, &mut copies).unwrap(), [20.0, 20.0, 80.0, 40.0]);
    }
}

#[cfg(test)]
#[test]
fn computed_style_geometry_shares_rebuilds_and_only_charges_the_returned_value_on_cache_hits() {
    let doc = crate::html::parse("<link id=sheet rel=stylesheet href=theme.css><div id=box></div>");
    let forms = Forms::new(&doc);
    let id = |name| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(name)).unwrap();
    let node = id("box");
    let sheet = id("sheet");
    let sheets = HashMap::from([(sheet, "#box{--token:ready;width:42px}".to_owned())]);
    let mut geometry = Geometry::new(640, 480, 1.0, &sheets, HashMap::new(), &Book::empty())
        .with_limits(Limits { layouts_per_job: 1 });
    let (mut work, mut copies) = (1_000_000, 1_000_000);
    let read = |geometry: &mut Geometry, work: &mut usize, copies: &mut usize| {
        geometry.computed_custom_property(&doc, &forms, node, "--token", work, copies)
    };
    assert_eq!(read(&mut geometry, &mut work, &mut copies).unwrap().as_deref(), Some("ready"));
    assert!(!geometry.measured);
    assert_eq!(geometry.remaining, 0);
    let (mut lookup, mut exact_copy) = (1, 5);
    assert_eq!(read(&mut geometry, &mut lookup, &mut exact_copy).unwrap().as_deref(), Some("ready"));
    assert_eq!((lookup, exact_copy), (0, 0));
    assert!(geometry.read(&doc, &forms, node, false, "clientWidth", &mut work, &mut copies).is_err());

    geometry.set_stylesheet(sheet, Some("#box{--token:changed;width:65px}"));
    assert!(read(&mut geometry, &mut work, &mut copies).is_err());
    assert!(geometry.computed_properties.is_none());
    geometry.begin_job();
    assert_eq!(geometry.read(&doc, &forms, node, false, "clientWidth", &mut work, &mut copies).unwrap(), 65.0);
    assert_eq!(geometry.remaining, 0);
    assert_eq!(read(&mut geometry, &mut work, &mut copies).unwrap().as_deref(), Some("changed"));
}
