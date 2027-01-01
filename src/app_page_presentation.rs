//! Document-owner rendering. The shell supplies its viewport and admitted paint
//! resources. The live document, forms and canvas pixels stay on their owning thread.
use super::document_paint::DocumentPainter;
pub(crate) use super::inline_svg::{drawn_source, file_insets};
use super::page_document::PageDocument;
use super::*;
use crate::javascript::ExecutionInterrupt;
use crate::paint::ClipRect;
use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Arc;

type Images = HashMap<usize, Arc<Bitmap>>;

#[path = "app_page_frame_bytes.rs"]
mod frame_bytes;
#[path = "app_page_frame_changes.rs"]
pub(super) mod frame_changes;
#[path = "shown_page.rs"]
pub(crate) mod shown_page;
#[path = "app_page_find.rs"]
pub(super) mod find;

pub(super) enum AlternatePage {
    Source(String),
    Resources {
        trust: String,
        failed: String,
        location: String,
        origin: String,
        events: String,
    },
}

impl AlternatePage {
    pub(super) fn markup(&self, scripting: &str) -> String {
        self.template(scripting, |parts| parts.iter().map(|text| escape(text).replace('\0', "\u{fffd}")).collect())
    }

    fn template<'a>(&'a self, scripting: &'a str, mut pre: impl FnMut(&[&'a str]) -> String) -> String {
        match self {
            Self::Source(raw) => format!("<title>Page source</title><style>body {{ margin: 24px; }} pre {{ font-size: 14px; white-space: pre-wrap; }}</style><body><h1>Page source</h1><p>Ctrl+U returns to the page. Ctrl+F searches this view.</p><pre>\n{}</pre></body>", pre(&[raw])),
            Self::Resources { trust, failed, location, origin, events } => format!(
                "<title>Resource activity</title><style>body {{ margin: 24px; }} pre {{ font-size: 14px; white-space: pre-wrap; }}</style><body><h1>Resource activity</h1><p>Ctrl+I returns to the page. The document list belongs to the page still displayed.</p><pre>\n{}</pre><h2>JavaScript</h2><pre>\n{}</pre><p>Ctrl+J toggles scripting and reloads the page. The first language and DOM subset is limited; unsupported syntax and APIs are reported above.</p></body>",
                pre(&["TRUST FILE: ", trust, "\n\nLAST FAILED NAVIGATION: ", failed,
                    "\n\nDOCUMENT: ", location, "\nCONTENT ROOT / ORIGIN: ", origin, "\n\n", events]),
                pre(&[scripting])),
        }
    }

    // Parse only the small trusted wrapper. Source and activity text never
    // enter the tokenizer. Preserve the original text nodes and HTML newline
    // normalization without building a second, entity-escaped copy.
    fn worker_document(&self, scripting: &str, check: impl Fn() -> Result<(), String>) -> Result<html::Document, String> {
        check()?;
        let mut blocks = Vec::new();
        let wrapper = self.template(scripting, |parts| {
            if parts.iter().all(|part| part.is_empty()) { return String::new(); }
            blocks.push(parts.to_vec());
            " ".into()
        });
        let mut document = html::parse(&wrapper);
        let slots = document.nodes.iter()
            .filter(|node| matches!(&node.kind, html::NodeKind::Element { tag, .. } if tag == "pre"))
            .filter_map(|node| node.children.first().copied()).collect::<Vec<_>>();
        if slots.len() != blocks.len() { return Err("Missing document text slot.".into()); }
        for (slot, parts) in slots.into_iter().zip(blocks) {
            let mut literal = String::new();
            let mut after_cr = false;
            for mut part in parts {
                check()?;
                literal.try_reserve(part.len()).map_err(|_| "Cannot reserve document text.")?;
                while !part.is_empty() {
                    check()?;
                    let (chunk, rest) = part.split_at(part.floor_char_boundary(16 * 1024));
                    part = rest;
                    let text = if after_cr { chunk.strip_prefix('\n').unwrap_or(chunk) } else { chunk };
                    after_cr = chunk.ends_with('\r');
                    if text.contains(['\r', '\0']) {
                        literal.push_str(&text.replace("\r\n", "\n").replace('\r', "\n").replace('\0', "\u{fffd}"));
                    } else {
                        literal.push_str(text);
                    }
                }
            }
            document.nodes.set_text(slot, literal.into()).ok_or("Missing document text slot.")?;
        }
        check()?;
        Ok(document)
    }
}

impl App {
    pub(super) fn alternate_input(&self, view: View) -> Option<AlternatePage> {
        match view {
            View::Page => None,
            View::Source => Some(AlternatePage::Source(self.raw.clone())),
            View::Resources => Some(AlternatePage::Resources {
                trust: self.trust.description().into(),
                failed: self
                    .last_failed_navigation
                    .clone()
                    .unwrap_or_else(|| "None".into()),
                location: self.location.display(),
                origin: self
                    .location
                    .root
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .or_else(|| {
                        self.location.url.as_ref().map(|url| url.origin().to_string())
                    })
                    .unwrap_or_else(|| "bundled".into()),
                events: format!(
                    "{}\n{}",
                    self.events.join("\n\n"),
                    self.opacity_paint_report()
                ),
            }),
        }
    }
}

#[derive(Clone)]
pub(super) struct RasterInputs<'a> {
    width: i32,
    height: i32,
    top: i32,
    bottom: i32,
    scroll: i32,
    scroll_x: i32,
    focus: Focus,
    view: View,
    selection: Option<Selection>,
    popup: Option<SelectPopup>,
    images: Cow<'a, Images>,
    backgrounds: Cow<'a, Images>,
    drawings: super::svg_animation::Films,
    dark: bool,
    retired: bool,
    film: Option<crate::media_tasks::Film>,
    bar: Option<media_ui::EmbeddedBar>,
}

impl<'a> RasterInputs<'a> {
    fn from_app(app: &'a App) -> Self {
        Self {
            width: app.width,
            height: app.height,
            top: app.content_top(),
            bottom: app.content_bottom(),
            scroll: app.scroll,
            scroll_x: app.scroll_x,
            focus: app.focus,
            view: app.view,
            selection: app.selection,
            popup: app.select_popup,
            images: Cow::Borrowed(&app.images),
            backgrounds: Cow::Borrowed(&app.backgrounds),
            drawings: app.films(),
            dark: app.profile.data().settings.dark_pages && !app.home_search_authorized(),
            retired: app.embedded_video_retired(),
            film: app.embedded_film(),
            bar: app.embedded_bar(),
        }
    }

    fn into_owned(self) -> RasterInputs<'static> {
        RasterInputs {
            width: self.width,
            height: self.height,
            top: self.top,
            bottom: self.bottom,
            scroll: self.scroll,
            scroll_x: self.scroll_x,
            focus: self.focus,
            view: self.view,
            selection: self.selection,
            popup: self.popup,
            images: Cow::Owned(self.images.into_owned()),
            backgrounds: Cow::Owned(self.backgrounds.into_owned()),
            drawings: self.drawings,
            dark: self.dark,
            retired: self.retired,
            film: self.film,
            bar: self.bar,
        }
    }

    /// The part of the page that the window shows.
    pub(super) fn window(&self, scroll: i32) -> ClipRect {
        ClipRect::new(0, scroll, self.width, self.bottom - self.top)
    }

    pub(super) fn on_canvas(&self, area: ClipRect, scroll: i32) -> ClipRect { area.translate_y(self.top - scroll) }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint(
        &self,
        document: &Document,
        forms: &Forms,
        scripting: Option<&crate::scripting::Page>,
        page: &layout::ViewportLayout,
        scroll: i32,
        links: &HashMap<usize, u32>,
        images: &Images,
        backgrounds: &Images,
        matches: &[Selection],
        match_index: usize,
        focus_ring: Option<usize>,
        prints: &super::document_paint::sharp::Prints,
        interrupt: Option<&ExecutionInterrupt>,
        area: Option<ClipRect>,
    ) -> Option<DocumentPaint> {
        let focus = if interrupt.is_some() && self.focus == Focus::Page {
            document
                .native_focus
                .get()
                .map_or(self.focus, Focus::Control)
        } else {
            self.focus
        };
        let retired = self.retired || self.film.is_some_and(|film| scripting.is_some_and(|page| page.film_ended(film)));
        let sharp = super::document_paint::sharp::Sharp::new(&self.drawings, prints, page.zoom, interrupt);
        let painter = DocumentPainter {
            document,
            forms,
            scripting,
            page,
            images,
            backgrounds,
            sharp: Some(&sharp),
            width: self.width,
            height: self.height,
            top: self.top,
            bottom: self.bottom,
            scroll,
            focus,
            view: self.view,
            selection: self.selection,
            matches,
            match_index,
            video_retired: retired,
            backdrop: appearance::background_color(self.dark, 0xffffff),
            background_color: &|color| appearance::background_color(self.dark, color),
            text_color: &|run| appearance::text_color(self.dark, links, run),
            area,
        };
        let mut paint = painter.paint(
            |canvas, node, rect| {
                if let Some(bar) = self.bar.as_ref().filter(|_| !retired) {
                    bar.draw(canvas, document, node, rect);
                }
            },
            interrupt,
        )?;
        sharp.finish();
        let canvas = &mut paint.canvas;
        if paint.refused {
            canvas.set_clip(Some(ClipRect::new(
                0,
                self.top,
                self.width,
                self.bottom - self.top,
            )));
            canvas.text(
                16,
                self.top + 16,
                "Page painting unavailable.",
                1,
                ui::ERROR,
            );
            canvas.text(
                16,
                self.top + 34,
                "Rendering work or memory limit. Ctrl+I shows details.",
                1,
                ui::INK,
            );
            canvas.set_clip(None);
        } else {
            if let Some(node) = focus_ring.filter(|_| self.view == View::Page) {
                let window = ClipRect::new(0, self.top, self.width, self.bottom - self.top);
                canvas.set_clip(Some(area.map_or(window, |area| window.intersect(area))));
                for part in page.focus_outline(document, node) {
                    paint_focus_outline(canvas, part.translate_y(self.top - scroll));
                }
                canvas.set_clip(area);
            }
            paint_scrollbar(canvas, self.width, self.top, self.bottom, page.height, scroll);
            PopupSurface {
                document,
                forms,
                page,
                top: self.top,
                bottom: self.bottom,
                width: self.width,
                scroll,
                focus,
                view: self.view,
                select_popup: self.popup,
            }
            .draw(canvas);
        }
        Some(paint)
    }
}

/// Two pixels in the color that focused controls have, just outside.
fn paint_focus_outline(canvas: &mut Canvas, part: ClipRect) {
    let (x, y, width, height) = (part.left - 2, part.top - 2, part.right - part.left + 4, part.bottom - part.top + 4);
    for (x, y, width, height) in [(x, y, width, 2), (x, y + height - 2, width, 2), (x, y + 2, 2, height - 4), (x + width - 2, y + 2, 2, height - 4)] {
        canvas.fill_rect(x, y, width, height, 0x178b78);
    }
}

fn paint_scrollbar(canvas: &mut Canvas, width: i32, top: i32, bottom: i32, page_height: i32, scroll: i32) {
    if page_height <= (bottom - top).max(1) { return; }
    let (y, thumb, track) = scrollbar(top, bottom, page_height, scroll);
    canvas.fill_rect(width - 12, top, 12, track, ui::SURFACE);
    ui::rounded_rect(canvas, (width - 9, y, 6, thumb), 3.0, ui::MUTED);
}

pub(super) fn scrollbar(top: i32, bottom: i32, page_height: i32, scroll: i32) -> (i32, i32, i32) {
    let track = (bottom - top).max(1);
    let thumb = ((i64::from(track) * i64::from(track) / i64::from(page_height.max(1))) as i32)
        .clamp(24.min(track), track);
    let y = top
        + (i64::from(track - thumb) * i64::from(scroll) / i64::from((page_height - track).max(1)))
            as i32;
    (y, thumb, track)
}

pub(super) struct PopupSurface<'a> {
    document: &'a Document,
    forms: &'a Forms,
    page: &'a layout::ViewportLayout,
    top: i32,
    bottom: i32,
    width: i32,
    scroll: i32,
    view: View,
    focus: Focus,
    select_popup: Option<SelectPopup>,
}

impl<'a> PopupSurface<'a> {
    pub(super) fn from_app(app: &'a App) -> Self {
        Self {
            document: &app.document,
            forms: &app.forms,
            page: &app.page,
            top: app.content_top(),
            bottom: app.content_bottom(),
            width: app.width,
            scroll: app.scroll,
            view: app.view,
            focus: app.focus,
            select_popup: app.select_popup,
        }
    }

    pub(super) fn bounds(&self) -> Option<SelectPopupBox> {
        let popup = self.select_popup?;
        if self.view != View::Page || self.focus != Focus::Control(popup.node) {
            return None;
        }
        let control = self.forms.controls.get(&popup.node)?;
        if control.disabled {
            return None;
        }
        let state = control.select.as_ref()?;
        if state.rows.is_empty() {
            return None;
        }
        let rect = self
            .page
            .controls
            .iter()
            .find(|rect| rect.node == popup.node)?;
        let row_height = rect
            .text_font
            .as_ref()
            .map_or((GLYPH_HEIGHT + 6) * rect.scale, |font| font.height() + 12);
        let top = self.top;
        let bottom = self.bottom;
        if bottom <= top {
            return None;
        }
        let raw_top = rect.y + top - self.scroll;
        let control_top = raw_top.clamp(top, bottom);
        let control_bottom = raw_top.saturating_add(rect.height).clamp(top, bottom);
        let above = (control_top - top)
            .max(0)
            .min((self.bottom - self.top).max(1));
        let below = (bottom - control_bottom)
            .max(0)
            .min((self.bottom - self.top).max(1));
        let wanted = (state.rows.len().min(12) as i32 * row_height) + 2;
        let upward = below < wanted && above > below;
        let space = if upward { above } else { below };
        let visible = ((space - 2).max(0) / row_height).min(12) as usize;
        let visible = visible.min(state.rows.len());
        if visible == 0 {
            return None;
        }
        let widest = state
            .rows
            .iter()
            .map(|row| match row {
                SelectRow::Group { label, .. } => label.chars().count(),
                SelectRow::Option(index) => {
                    state.options[*index].label.chars().count()
                        + usize::from(state.options[*index].group.is_some()) * 2
                }
            })
            .max()
            .unwrap_or(0)
            .min(256) as i32;
        let widest = rect
            .text_font
            .as_ref()
            .map_or(widest * GLYPH_ADVANCE * rect.scale, |font| {
                state
                    .rows
                    .iter()
                    .map(|row| match row {
                        SelectRow::Group { label, .. } => {
                            font.line(&label.chars().take(256).collect::<String>(), rect.rtl).width()
                        }
                        SelectRow::Option(index) => {
                            let option = &state.options[*index];
                            font.line(&option.label.chars().take(256).collect::<String>(), rect.rtl).width()
                                + if option.group.is_some() {
                                    font.measure("  ")
                                } else {
                                    0
                                }
                        }
                    })
                    .max()
                    .unwrap_or(0)
            });
        let width = (widest + 28).max(rect.width).min((self.width - 8).max(1));
        let height = visible as i32 * row_height + 2;
        let x = if rect.rtl == Some(true) { rect.x + rect.width - width } else { rect.x };
        let x = x.clamp(0, (self.width - width).max(0));
        let y = if upward {
            control_top - height
        } else {
            control_bottom
        };
        Some(SelectPopupBox {
            x,
            y,
            width,
            height,
            row_height,
            visible,
            scale: rect.scale,
        })
    }

    pub(super) fn draw(&self, canvas: &mut Canvas) {
        let (Some(popup), Some(bounds)) = (self.select_popup, self.bounds()) else {
            return;
        };
        let state = self.forms.controls[&popup.node].select.as_ref().unwrap();
        let control = self.page.controls.iter().find(|rect| rect.node == popup.node);
        let rtl = control.is_some_and(|rect| rect.rtl == Some(true));
        let font = control.and_then(|rect| rect.text_font.as_ref());
        canvas.set_clip(Some(crate::paint::ClipRect::new(
            0,
            self.top,
            self.width,
            (self.bottom - self.top).max(1),
        )));
        canvas.fill_rect(bounds.x, bounds.y, bounds.width, bounds.height, 0x526d80);
        canvas.fill_rect(
            bounds.x + 1,
            bounds.y + 1,
            bounds.width - 2,
            bounds.height - 2,
            0xffffff,
        );
        for (visible, row) in state
            .rows
            .iter()
            .enumerate()
            .skip(popup.first)
            .take(bounds.visible)
        {
            let y = bounds.y + 1 + (visible - popup.first) as i32 * bounds.row_height;
            let (label, disabled, grouped) = match row {
                SelectRow::Group { node, label } => {
                    canvas.fill_rect(
                        bounds.x + 1,
                        y,
                        bounds.width - 2,
                        bounds.row_height,
                        0xe7edf1,
                    );
                    (
                        label.as_str(),
                        self.document.attr(*node, "disabled").is_some(),
                        false,
                    )
                }
                SelectRow::Option(index) => {
                    let option = &state.options[*index];
                    if popup.highlighted == Some(visible) && !option.disabled {
                        canvas.fill_rect(
                            bounds.x + 1,
                            y,
                            bounds.width - 2,
                            bounds.row_height,
                            0xc4e2f5,
                        );
                    }
                    (
                        option.label.as_str(),
                        option.disabled,
                        option.group.is_some(),
                    )
                }
            };
            if let Some(font) = font {
                let indent = if grouped { font.measure("  ") } else { 0 };
                let label = font.fit(label, (bounds.width - 20 - indent).max(0));
                let shape = font.line(&label, Some(rtl));
                shape.draw(
                    canvas,
                    // The bar for the position is on the right side.
                    if rtl { bounds.x + bounds.width - 13 - indent - shape.width() } else { bounds.x + 7 + indent },
                    y + (bounds.row_height - shape.height()) / 2,
                    if disabled { 0x89929a } else { 0x26364a },
                );
                continue;
            }
            let indent = if grouped {
                2 * GLYPH_ADVANCE * bounds.scale
            } else {
                0
            };
            let cells =
                ((bounds.width - 20 - indent) / (GLYPH_ADVANCE * bounds.scale)).max(0) as usize;
            canvas.text(
                bounds.x + 7 + indent,
                y + (bounds.row_height - GLYPH_HEIGHT * bounds.scale) / 2,
                &fit_text(label, cells),
                bounds.scale,
                if disabled { 0x89929a } else { 0x26364a },
            );
        }
        if state.rows.len() > bounds.visible && bounds.width >= 12 {
            let track = bounds.height - 4;
            let thumb = (track * bounds.visible as i32 / state.rows.len() as i32).max(4);
            let offset = (track - thumb) * popup.first as i32
                / state.rows.len().saturating_sub(bounds.visible).max(1) as i32;
            canvas.fill_rect(
                bounds.x + bounds.width - 6,
                bounds.y + 2,
                4,
                track,
                0xe7edf1,
            );
            canvas.fill_rect(
                bounds.x + bounds.width - 6,
                bounds.y + 2 + offset,
                4,
                thumb,
                0x849aaa,
            );
        }
        canvas.set_clip(None);
    }
}

// The retained cascade is a separate style copy. Keep it bounded while
// admitting larger documents that would otherwise recompute CSS every frame.
const MAX_VIEWPORT_CASCADE_BYTES: usize = 16 * 1024 * 1024;

#[derive(PartialEq)]
struct CascadeDocumentKey {
    generation: u64,
    nodes: usize,
    kind: crate::html::DocumentKind,
    mode: crate::html::DocumentMode,
    script_enabled: bool,
    limits: crate::css::StylesheetLimits,
    focus: Option<usize>,
    hover: Option<usize>,
    action: crate::html::user_action::Followed,
    fragment: Option<usize>,
    checked: Vec<(usize, bool)>,
}

impl CascadeDocumentKey {
    fn read(page: &PageDocument) -> Option<Self> {
        let document = &page.document;
        // Pending native scroll declarations carry additional state. Their
        // existing live resolver remains responsible for every projection.
        if !document.pending_scroll_styles.is_empty() {
            return None;
        }
        let generation = page.scripting.as_ref()?.dom_commit_generation()?;
        let mut checked = Vec::new();
        for (&node, control) in &page.forms.controls {
            if matches!(control.kind, Kind::Checkbox | Kind::Radio) {
                checked.push((node, control.checked));
            }
        }
        checked.sort_unstable();
        Some(Self {
            generation,
            nodes: document.nodes.len(),
            kind: document.kind,
            mode: document.mode,
            script_enabled: document.scripting_enabled,
            limits: document.stylesheet_limits,
            focus: document.native_focus.get(),
            hover: document.native_hover.get(),
            action: document.user_action.followed(),
            fragment: document.fragment_target.get(),
            checked,
        })
    }
}

/// One completed cascade on the document's owning thread. The request token
/// identifies the captured stylesheet sources and media environment.
pub(super) struct CachedViewportCascade {
    request: u64,
    key: CascadeDocumentKey,
    style_policy: crate::csp::PolicySet,
    withheld_styles: HashSet<usize>,
    style_authorizations: HashSet<usize>,
    changed_style_attributes: HashSet<usize>,
    sheet_choice: crate::css::links::Choice,
    cascade: crate::css::CascadeOutput,
    /// The fonts that gave sizes to the styles.
    fonts: Option<crate::fonts::Book>,
    /// The print of the control states that the styles have asked for.
    states: Option<u64>,
}

impl CachedViewportCascade {
    fn copy_cascade(source: &crate::css::CascadeOutput) -> Option<crate::css::CascadeOutput> {
        let mut styles = Vec::new();
        styles.try_reserve_exact(source.styles.len()).ok()?;
        styles.extend(source.styles.iter().cloned());
        Some(crate::css::CascadeOutput {
            has_hover: source.has_hover,
            styles,
            computed_properties: source.computed_properties.clone(),
            stylesheet_cache: source.stylesheet_cache.clone(),
        })
    }

    fn capture(
        request: u64,
        key: CascadeDocumentKey,
        document: &Document,
        fonts: &crate::fonts::Book,
        source: &crate::css::CascadeOutput,
        states: Option<u64>,
    ) -> Option<Self> {
        if !source.computed_properties.is_complete() || source.stylesheet_cache.is_none() {
            return None;
        }
        let explicit_inputs = document.withheld_inline_styles.capacity()
            .saturating_add(document.cssom_style_authorized.capacity())
            .saturating_add(document.mutated_style_attributes.capacity())
            .saturating_add(document.sheet_choice.enabled.capacity())
            .saturating_mul(4 * std::mem::size_of::<usize>())
            .saturating_add(document.style_policy.clone_work_bytes())
            .saturating_add(document.sheet_choice.preferred.len())
            .saturating_add(key.checked.capacity().saturating_mul(std::mem::size_of::<(usize, bool)>()));
        // A style that several elements share is held once.
        let mut counted = HashSet::new();
        counted.try_reserve(source.styles.len()).ok()?;
        let bytes = source.styles.iter().fold(explicit_inputs, |total, style| {
            let total = total.saturating_add(std::mem::size_of::<Arc<crate::css::Style>>());
            if !counted.insert(Arc::as_ptr(style)) { return total; }
            let family_bytes = style.font_families.iter().fold(0usize, |total, family| {
                total.saturating_add(family.bytes())
            });
            total.saturating_add(std::mem::size_of::<crate::css::Style>())
                .saturating_add(family_bytes)
                .saturating_add(style.background_image.as_ref().map_or(0, |image| image.url.len()))
        });
        if bytes > MAX_VIEWPORT_CASCADE_BYTES {
            return None;
        }
        Some(Self {
            request,
            key,
            style_policy: document.style_policy.clone(),
            withheld_styles: document.withheld_inline_styles.clone(),
            style_authorizations: document.cssom_style_authorized.clone(),
            changed_style_attributes: document.mutated_style_attributes.clone(),
            sheet_choice: document.sheet_choice.clone(),
            cascade: Self::copy_cascade(source)?,
            fonts: source.computed_properties.sized_by_fonts().then(|| fonts.clone()),
            states,
        })
    }

    fn reuse(
        &self,
        request: u64,
        key: &CascadeDocumentKey,
        document: &Document,
        fonts: &crate::fonts::Book,
    ) -> Option<crate::css::CascadeOutput> {
        if self.request != request || &self.key != key
            || self.style_policy != document.style_policy
            || self.withheld_styles != document.withheld_inline_styles
            || self.style_authorizations != document.cssom_style_authorized
            || self.changed_style_attributes != document.mutated_style_attributes
            || self.sheet_choice != document.sheet_choice
            || self.fonts.as_ref().is_some_and(|known| !known.same_faces(fonts))
        {
            return None;
        }
        Self::copy_cascade(&self.cascade)
    }
}

/// The view and the document of a finished layout. Everything else that changes
/// a layout, such as a new font, invalidates the geometry of the scripts.
pub(super) struct LaidOut {
    /// The view as the window has asked for it: its request and its revision.
    view: (u64, u64),
    key: CascadeDocumentKey,
    /// What the window has got of it.
    shown: shown_page::ShownPage,
}

impl LaidOut {
    fn holds(&self, view: (u64, u64), page: &PageDocument, messages: &HashSet<usize>) -> bool {
        self.view == view
            && page.scripting.as_ref().is_some_and(crate::scripting::Page::shows_page)
            && CascadeDocumentKey::read(page).is_some_and(|key| key == self.key)
            && page.layout.as_ref().is_some_and(|layout| layout.control_states
                .is_none_or(|states| states == crate::css::control_states::print(&page.forms, messages)))
    }
}

fn next_cascade_request() -> u64 {
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    LAST.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

/// One shell presentation revision covers input, resource state and viewport changes.
pub(crate) struct ViewportRequest {
    /// No other request has this number.
    cascade_request: u64,
    password_location: Location,
    password_base: Location,
    password_verification: bool,
    /// The window has ended the load, so nothing that waits arrives any more.
    stopped: bool,
    resolved_scroll: std::cell::Cell<Option<i32>>,
    resolved_scroll_x: std::cell::Cell<Option<i32>>,
    document_scroll: std::cell::Cell<i32>,
    find: find::FindRequest,
    scroll_fragment: Option<(String, Option<IndicatedPart>)>,
    /// The fragment of the address, for a page that sees to `autofocus` now.
    fragment: Option<String>,
    media_node: Option<usize>,
    previous_svg: std::collections::HashSet<usize>,
    background_bindings: backgrounds::RasterBindings,
    alternate: Option<AlternatePage>,
    environment: crate::css::MediaEnvironment,
    script_notice: Option<String>,
    script_report_requested: bool,
    notes_requested: bool,
    input_notes_requested: bool,
    inspection: Option<inspector::InspectionRequest>,
    epoch: u64,
    revision: u64,
    /// The last frame of this document that the window has taken, or 0.
    seen_frame: u64,
    inspected_node: Option<usize>,
    raster: Arc<RasterInputs<'static>>,
    films: super::svg_animation::Films,
    svg_files: super::svg_sprites::Available,
    styles: HashMap<usize, String>,
    /// What the addresses in sheets from elsewhere, and in the page, are
    /// relative to.
    style_bases: HashMap<usize, Location>,
    base: Location,
    natural_sizes: HashMap<usize, (usize, usize)>,
    fonts: crate::fonts::SentBook,
    zoom: f32,
    link_preferences: Option<LinkPreferences>,
    /// The window that the pictures are to follow.
    pictures: Option<super::responsive_images::Environments>,
}

mod bytes {
    use super::*;
    use crate::wire::wire;
    wire!(struct ViewportRequest {
        cascade_request, password_location, password_base, password_verification, stopped, resolved_scroll, resolved_scroll_x, document_scroll,
        find, scroll_fragment, fragment, media_node, previous_svg, background_bindings, alternate, environment, script_notice,
        script_report_requested, notes_requested, input_notes_requested, inspection, epoch, revision, seen_frame, inspected_node, raster, films, svg_files, styles, style_bases, base,
        natural_sizes, fonts, zoom, link_preferences, pictures,
    });
    type Inputs = RasterInputs<'static>;
    wire!(struct Inputs {
        width, height, top, bottom, scroll, scroll_x, focus, view, selection, popup, images, backgrounds, drawings, dark, retired, film, bar,
    });
    wire!(struct Scroll { epoch, revision, seen_frame, place, popup, selection, focus, page_scroll, fragment, find, pictures });
    wire!(struct LinkPreferences { base, unvisited, visited, visited_urls });
    wire!(enum AlternatePage { Source(source), Resources { trust, failed, location, origin, events } });

    impl ViewportRequest {
        pub(in crate::app) fn inputs(&self) -> Arc<RasterInputs<'static>> { self.raster.clone() }
    }
    impl RasterInputs<'_> {
        pub(in crate::app) fn scroll_place(&self) -> (i32, i32) { (self.scroll_x, self.scroll) }
    }
}

/// All that scrolling changes about a view.
pub(super) struct Scroll {
    epoch: u64,
    revision: u64,
    seen_frame: u64,
    place: (i32, i32),
    popup: Option<SelectPopup>,
    selection: Option<Selection>,
    focus: Focus,
    page_scroll: i32,
    fragment: Option<(String, Option<IndicatedPart>)>,
    find: find::FindRequest,
    pictures: Option<super::responsive_images::Environments>,
}

/// Where and how large a view is. A scroll changes none of it.
#[derive(PartialEq)]
pub(super) struct ViewPlace { epoch: u64, view: View, area: [i32; 4], zoom: f32 }

struct LinkPreferences {
    base: Location,
    unvisited: Option<u32>,
    visited: Option<u32>,
    visited_urls: HashSet<String>,
}

pub(crate) struct NativePageFrame {
    /// Counts the frames of this document.
    pub(super) frame_number: u64,
    pub(super) alternate_document_scroll: Option<i32>,
    pub(super) fragment_scroll: Option<(String, Option<IndicatedPart>, layout::FragmentScroll)>,
    pub(super) find_matches: Vec<Selection>,
    pub(super) find_index: usize,
    pub(super) media_controls: Option<usize>,
    pub(super) media_work: bool,
    pub(super) inline_images: Images,
    pub(super) inline_notice: String,
    /// When a moving picture has its next frame.
    pub(super) motion_due: Option<std::time::Instant>,
    pub(super) background_pending: Option<bool>,
    /// The files that drawings of the page name, as written in it.
    pub(super) svg_files: Vec<super::svg_sprites::Wanted>,
    pub(super) pictures: super::responsive_images::Report,
    /// The font faces that the page has now, unless another view is shown, and
    /// whether the layout did not know all of them.
    pub(super) page_fonts: Option<(crate::fonts::PageFonts, bool)>,
    pub(super) stylesheet_labels: HashMap<usize, String>,
    pub(super) inspection: Option<inspector::InspectionFrame>,
    pub(crate) script_report: Option<Arc<str>>,
    /// For an activity report, when one was asked for.
    pub(super) notes: Option<super::page_report::PageNotes>,
    /// For an input script, when one runs.
    pub(super) input_notes: Option<super::page_report::InputNotes>,
    /// When the page goes on by itself.
    pub(super) next_turn: Option<std::time::Instant>,
    pub(crate) document_epoch: u64,
    pub(crate) revision: u64,
    pub(crate) dom_generation: Option<u64>,
    pub(super) input_focus: super::page_input::FocusOrder,
    pub(super) native_focus: Option<usize>,
    pub(super) input_control:Option<usize>,
    pub(super) hand_controls: HashSet<usize>,
    pub(super) picker: Option<super::page_input::Picker>,
    pub(super) visible_password_controls: std::sync::Arc<[usize]>,
    pub(in crate::app) password_fill_target: Option<std::sync::Arc<crate::password_forms::FillTarget>>,
    pub(crate) title: String,
    pub(crate) ready: Option<&'static str>,
    pub(crate) script_errors: usize,
    /// Why the scripts of the page could not start.
    pub(crate) start_failure: Option<String>,
    pub(crate) last_console: Option<String>,
    /// What is where, for the window.
    pub(crate) shown: shown_page::ShownPage,
    /// The layout itself stays with the page. Tests can look into it.
    #[cfg(test)]
    pub(crate) viewport: Arc<layout::ViewportLayout>,
    pub(crate) canvas: Canvas,
    /// The page waits for a style sheet of its head, so the frame is empty.
    pub(crate) held: bool,
    pub(crate) paint_refused: bool,
    pub(crate) scroll: i32,
    pub(crate) scroll_x: i32,
    pub(crate) inspected: Option<InspectedNode>,
}

/// Read-only structural data for the chosen node in precisely this frame.
pub(crate) struct InspectedNode {
    pub(crate) node: usize,
    pub(crate) namespace: html::Namespace,
    pub(crate) child_count: usize,
    pub(crate) border: Option<layout::BorderRect>,
}

impl App {
    /// Visible rows and their source offset in the retained frame. Zero
    /// offset means only the scrollbar moves until the new frame arrives.
    pub(super) fn native_scroll_preview(&self, frame: &NativePageFrame) -> Option<(i32, i32, i32)> {
        if self.scroll == frame.scroll || frame.paint_refused || frame.picker.is_some()
            || !self.native_scroll_waiting() || self.native_page_frame().is_none()
        {
            return None;
        }
        let top = self.content_top().clamp(0, frame.canvas.height as i32);
        let bottom = self.content_bottom().clamp(top, frame.canvas.height as i32);
        let delta = self.scroll.saturating_sub(frame.scroll);
        let shift = if delta.unsigned_abs() < (bottom - top) as u32 && !shown_page::ShownContent::has_fixed_paint(&frame.shown) {
            delta
        } else { 0 };
        Some((top, bottom, shift))
    }

    pub(super) fn raster_current_document(&self) -> DocumentPaint {
        if self.native_page_active() {
            if let Some(canvas) = self.kept_pixels() {
                return DocumentPaint { canvas: canvas.copy_surface(super::session::window_ui::STRIP_HEIGHT as usize), refused: false };
            }
            if let Some(frame) = self.native_paint_frame() {
                let mut canvas = frame.canvas.copy_surface(super::session::window_ui::STRIP_HEIGHT as usize);
                if let Some((top, bottom, delta)) = self.native_scroll_preview(frame) {
                    // Provide immediate visual feedback from already displayed
                    // pixels. Only the owner's exact frame can supply new
                    // content, activation targets or a script geometry snapshot.
                    if delta != 0 {
                        let width = canvas.width;
                        let first = top as usize * width;
                        let last = bottom as usize * width;
                        let offset = delta.unsigned_abs() as usize * width;
                        let exposed = if delta > 0 {
                            canvas.pixels.copy_within(first + offset..last, first);
                            last - offset..last
                        } else {
                            canvas.pixels.copy_within(first..last - offset, first + offset);
                            first..first + offset
                        };
                        canvas.pixels[exposed].fill(appearance::background_color(
                            self.profile.data().settings.dark_pages && !self.home_search_authorized(), 0xffffff,
                        ));
                    }
                    paint_scrollbar(&mut canvas, self.width, top, bottom, frame.shown.height, self.scroll);
                }
                return DocumentPaint {
                    canvas,
                    refused: frame.paint_refused,
                };
            }
            let mut canvas = Canvas::new(self.width as usize, self.height as usize);
            canvas.fill_rect(
                0,
                0,
                self.width,
                self.height,
                appearance::background_color(self.profile.data().settings.dark_pages, 0xffffff),
            );
            if self.view == View::Source
                && self.native_page_key().is_some_and(|owner| owner.document == self.script_epoch)
            {
                // Ctrl+U can show original text before the owner finishes
                // preparing the searchable view. Never parse page markup here.
                let top = self.content_top();
                let height = (self.content_bottom() - top).max(0);
                canvas.set_clip(Some(ClipRect::new(0, top, self.width, height)));
                let ink = if self.profile.data().settings.dark_pages { 0xe5e7eb } else { 0x24292f };
                canvas.text(12, top + 12, "Source preview  |  Preparing full view", 1, ink);
                let cols = ((self.width - 24) / 8).clamp(1, 240) as usize;
                let rows = ((height - 40) / 16).clamp(0, 100) as usize;
                let mut chars = self.raw.chars();
                for row in 0..rows {
                    let mut text = String::new();
                    for _ in 0..cols {
                        match chars.next() {
                            None | Some('\n') => break,
                            Some(c) => text.push(if c.is_control() { ' ' } else { c }),
                        }
                    }
                    canvas.text(12, top + 36 + row as i32 * 16, &text, 1, ink);
                    if chars.as_str().is_empty() { break; }
                }
                canvas.set_clip(None);
            }
            return DocumentPaint {
                canvas,
                refused: false,
            };
        }
        if self.view == View::Page && self.scripting.as_ref().is_some_and(|page| page.holds_drawing(&self.document)) {
            let mut canvas = Canvas::new(self.width as usize, self.height as usize);
            canvas.fill_rect(0, 0, self.width, self.height, appearance::background_color(self.profile.data().settings.dark_pages, 0xffffff));
            return DocumentPaint { canvas, refused: false };
        }
        RasterInputs::from_app(self)
            .paint(
                &self.document,
                &self.forms,
                self.scripting.as_ref(),
                &self.page,
                self.scroll,
                &self.link_paint,
                &self.images,
                &self.backgrounds,
                &self.matches,
                self.match_index,
                None,
                &self.svg_motions.prints,
                None,
                None,
            )
            .expect("uninterrupted document paint")
    }

    pub(crate) fn capture_viewport_request(
        &self,
        revision: u64,
        inspected_node: Option<usize>,
    ) -> Option<ViewportRequest> {
        let settings = &self.profile.data().settings;
        let link_preferences = (!self.home_search_authorized()
            && (settings.link_color.is_some() || settings.visited_color.is_some()))
            .then(|| {
                let mut visited_urls = self.visited.clone();
                if self.browsing_history.data().policy.enabled {
                    visited_urls.extend(
                        self.browsing_history
                            .data()
                            .entries
                            .iter()
                            .map(|entry| appearance::visit_key(&entry.url).to_owned()),
                    );
                }
                LinkPreferences {
                    base: self.base_location.clone(),
                    visited_urls,
                    unvisited: settings.link_color,
                    visited: settings.visited_color,
                }
            });
        Some(ViewportRequest {
            cascade_request: next_cascade_request(),
            password_location: self.location.clone(),
            password_base: self.base_location.clone(),
            password_verification: false,
            stopped: self.native_page_stopped(),
            resolved_scroll: std::cell::Cell::new(None),
            resolved_scroll_x: std::cell::Cell::new(None),
            document_scroll: std::cell::Cell::new(self.page_scroll),
            find: find::FindRequest::from_app(self),
            fragment: self.location.fragment.clone(),
            scroll_fragment: self.native_scroll_fragment().map(|(name, part)| (name.to_owned(), part)),
            media_node: self.media_owner_node(),
            previous_svg: self.native_page.background.inline_nodes.clone(),
            background_bindings: backgrounds::RasterBindings::capture(self),
            alternate: self.alternate_input(self.view),
            environment: self.css_media_environment(),
            script_notice: if !self.scripts_enabled {
                Some("JavaScript is disabled in Settings.".into())
            } else {
                self.scripting_blocked
                    .as_ref()
                    .map(|reason| format!("JavaScript is blocked: {reason}"))
            },
            script_report_requested: self.script_report_requested || self.view == View::Resources
                || self.inspector.inspection_request().is_some(),
            notes_requested: self.script_report_requested,
            input_notes_requested: self.input_notes_requested,
            inspection: self.inspector.inspection_request(),
            epoch: self.script_epoch,
            revision,
            seen_frame: self.seen_native_frame(),
            inspected_node,
            raster: Arc::new(RasterInputs::from_app(self).into_owned()),
            films: self.films(),
            svg_files: self.svg_sprites.available(),
            styles: self.styles.clone(),
            style_bases: self.style_bases.clone(),
            base: self.base_location.clone(),
            natural_sizes: inline_svg::page_sizes(
                &self.images,
                &self.image_densities,
                &self.inline_svg_sources,
                &self.animations,
            ),
            fonts: if self.view == View::Page {
                self.fonts.sent()
            } else {
                self.base_fonts.sent()
            },
            zoom: self.zoom,
            link_preferences,
            pictures: self.picture_environments(),
        })
    }
}

impl App {
    pub(super) fn view_place(&self) -> ViewPlace {
        ViewPlace {
            epoch: self.script_epoch, view: self.view, zoom: self.zoom,
            area: [self.width, self.height, self.content_top(), self.content_bottom()],
        }
    }

    pub(super) fn capture_scroll(&self, revision: u64) -> Scroll {
        Scroll {
            epoch: self.script_epoch,
            revision,
            seen_frame: self.seen_native_frame(),
            place: (self.scroll_x, self.scroll),
            popup: self.select_popup,
            selection: self.selection,
            focus: self.focus,
            page_scroll: self.page_scroll,
            fragment: self.native_scroll_fragment().map(|(name, part)| (name.to_owned(), part)),
            find: find::FindRequest::from_app(self),
            pictures: self.picture_environments(),
        }
    }
}

impl ViewportRequest {
    pub(super) fn number(&self) -> u64 { self.revision }

    pub(super) fn place(&self) -> ViewPlace {
        let raster = &self.raster;
        ViewPlace {
            epoch: self.epoch, view: raster.view, zoom: self.zoom,
            area: [raster.width, raster.height, raster.top, raster.bottom],
        }
    }

    /// Move this view. A scroll of another document or an older one is late.
    pub(super) fn scroll(&mut self, scroll: Scroll) {
        if self.epoch != scroll.epoch || self.revision >= scroll.revision { return; }
        self.revision = scroll.revision;
        self.seen_frame = scroll.seen_frame;
        let raster = Arc::make_mut(&mut self.raster);
        (raster.scroll_x, raster.scroll) = scroll.place;
        raster.popup = scroll.popup;
        raster.selection = scroll.selection;
        raster.focus = scroll.focus;
        self.document_scroll.set(scroll.page_scroll);
        self.resolved_scroll.set(None);
        self.resolved_scroll_x.set(None);
        self.scroll_fragment = scroll.fragment;
        self.find = scroll.find;
        self.pictures = scroll.pictures;
    }

    pub(in crate::app) fn verify_password_paint(&mut self, doc: &mut PageDocument,
        signal: &ExecutionInterrupt) -> Result<NativePageFrame,String> {
        self.password_verification = true;
        self.render(doc,signal)
    }

    pub(crate) fn render(
        &self,
        page: &mut PageDocument,
        interrupt: &ExecutionInterrupt,
    ) -> Result<NativePageFrame, String> {
        let check = || {
            if interrupt.is_cancelled() { Err(String::from("Document presentation cancelled.")) } else { Ok(()) }
        };
        check()?;
        let raster = &self.raster;
        let height = (raster.bottom - raster.top).max(1);
        let before = page.document.media_environment.replace(self.environment);
        if let Some(realm) = &mut page.scripting { realm.follow_window(before, self.environment); }
        let mut picture_report = super::responsive_images::follow(&page.document, page.scripting.as_mut(), &mut page.pictures, &self.base, self.pictures);
        let script_report = self.script_notice.as_deref().map(Arc::<str>::from).or_else(|| {
            if !self.script_report_requested && !self.password_verification { return None; }
            if let Some(reason) = &page.start_failure { return Some(Arc::from(reason.as_str())); }
            let realm = page.scripting.as_ref()?;
            // A fill can run author handlers between private paint checks.
            // Never carry an intermediate report into the published frame.
            if self.password_verification { return Some(Arc::from(realm.report())); }
            Some(page.script_report.get_or_insert_with(|| Arc::from(realm.report())).clone())
        });
        let alternate = self.alternate.as_ref().map(|input| {
            let mut document = input.worker_document(
                script_report.as_deref().unwrap_or("No active page runtime."), check,
            )?;
            document.media_environment = Some(self.environment);
            Ok::<_, String>(document)
        }).transpose()?;
        // An empty document stands for a page that cannot be shown yet. Its
        // scripts go on with the real one.
        let held = alternate.is_none() && !self.stopped && page.scripting.as_ref().is_some_and(|realm| realm.holds_drawing(&page.document));
        let alternate = alternate.or_else(|| held.then(|| {
            let mut document = html::parse("");
            document.media_environment = Some(self.environment);
            document
        }));
        check()?;
        let document = alternate.as_ref().unwrap_or(&page.document);
        let no_styles = HashMap::new();
        let no_sizes = HashMap::new();
        let cache_allowed = alternate.is_none() && !self.password_verification;
        let cascade_key = if cache_allowed && page.viewport_cascade.is_some() {
            CascadeDocumentKey::read(page)
        } else { None };
        // Styles can have sizes from the fonts.
        let mut fonts = match page.scripting.as_mut().filter(|_| alternate.is_none()) {
            Some(realm) => {
                realm.set_font_bases(&self.style_bases);
                let fonts = self.fonts.open(Some(&realm.page_fonts()));
                realm.update_fonts(&fonts)
            }
            None => self.fonts.open(Some(&page.fonts)),
        };
        let messages = page.scripting.as_ref().map_or_else(Default::default, |realm| realm.controls_with_messages());
        let changed = page.viewport_cascade.as_ref().and_then(|cached| cached.states)
            .is_some_and(|before| before != crate::css::control_states::print(&page.forms, &messages));
        let controls = crate::css::control_states::Live::new(&page.document, &page.forms, move || messages.clone());
        let reusable_cascade = cascade_key.as_ref().filter(|_| !changed).and_then(|key| {
            page.viewport_cascade.as_ref()?.reuse(self.cascade_request, key, document, &fonts)
        });
        let reused_cascade = reusable_cascade.is_some();
        if reused_cascade { controls.asked_before(page.viewport_cascade.as_ref().and_then(|cached| cached.states)); }
        page.svg.supply(&self.svg_files);
        let mut svg = if alternate.is_none() {
            page.svg.prepare(document, &controls, &self.styles, &mut page.stylesheet_cache, &fonts,
                &raster.images, &self.natural_sizes, &self.previous_svg, reusable_cascade, reused_cascade, interrupt)
        } else { None };
        let none = |_: usize| None::<bool>;
        let checked: &dyn crate::css::control_states::Controls = if alternate.is_some() { &none } else { &controls };
        let shared_cascade = svg.as_mut().and_then(|turn| turn.cascade.take());
        if cache_allowed && !reused_cascade {
            page.viewport_cascade = shared_cascade.as_ref().and_then(|cascade| {
                let mut key = cascade_key.or_else(|| CascadeDocumentKey::read(page))?;
                // These styles can be the first that ask.
                key.action = document.user_action.followed();
                CachedViewportCascade::capture(self.cascade_request, key, document, &fonts, cascade, crate::css::control_states::Controls::followed(&controls))
            });
        }
        let svg_files = page.svg.wanted_files();
        let mut scroll_request = None;
        let mut scroll_x_request = None;
        // The check before a password is filled in never trusts an old layout.
        let plain = alternate.is_none() && !self.password_verification && svg.is_none()
            && self.inspection.is_none() && self.scroll_fragment.is_none();
        // Most turns of a page that loads change nothing that can be seen.
        let view = (self.cascade_request, self.revision);
        let kept = page.laid_out.take().filter(|last| plain && last.holds(view, page, &page.scripting.as_ref()
            .map_or_else(Default::default, |realm| realm.controls_with_messages())));
        let again = page.layout.clone().filter(|_| kept.is_some());
        let (mut viewport, selected_style) = if let Some(layout) = again { (layout, None) } else {
        let (mut layout, mut selected_style) = layout::build_worker_viewport_with_style(
            document,
            raster.width - 12,
            height,
            self.zoom,
            if alternate.is_some() {
                &no_styles
            } else {
                &self.styles
            },
            if alternate.is_some() { &no_sizes } else { svg.as_ref().map_or(&self.natural_sizes, |turn| &turn.sizes) },
            checked,
            &fonts,
            interrupt,
            self.inspection
                .as_ref()
                .filter(|_| alternate.is_none())
                .and_then(|query| query.selected()),
            page.stylesheet_cache.as_ref().filter(|_| alternate.is_none()),
            shared_cascade,
        )?;
        if let Some(realm) = page.scripting.as_mut().filter(|_| alternate.is_none()) {
            // A new layout starts with every box at its beginning.
            for (node, offset) in realm.nested_scrolls() { let _ = layout.set_nested_scroll(document, node, offset); }
            for (node, offset) in realm.nested_scrolls_x() { let _ = layout.set_nested_scroll_x(document, node, offset); }
            realm.take_nested_scroll_requests();
            realm.take_nested_scroll_x_requests();
        } else if alternate.is_none() {
            page.boxes.restore(&mut layout, document);
        }
        let shown = |node: usize| layout.focus_areas.contains(&node) || layout.controls.iter().any(|rect| rect.node == node);
        if let Some(node) = document.native_focus.get().filter(|_| alternate.is_none() && !self.password_verification) {
            // An element that can no longer hold the focus loses it without
            // an event. The Tab key goes on from its place.
            if !(shown(node) || page.scripting.as_mut().is_some_and(|realm| realm.shows(document, &page.forms, node)))
                || !crate::focusable::holds(document, &page.forms, node) {
                document.native_focus.set(None);
                document.fragment_focus_start.set(Some(node));
                if let Some(realm) = page.scripting.as_mut() { realm.invalidate_geometry(); }
                return self.render(page, interrupt);
            }
        }
        if alternate.is_none() && std::mem::take(&mut page.autofocus) && document.native_focus.get().is_none()
            && !crate::focusable::has_target(document, self.fragment.as_deref()) {
            // The parser numbers the elements in the order of their insertion.
            let first = layout.controls.iter().map(|rect| rect.node).chain(layout.focus_areas.iter().copied())
                .filter(|&node| document.attr(node, "autofocus").is_some() && crate::focusable::holds(document, &page.forms, node)).min();
            // The styles of the page can depend on the focus.
            if first.is_some() { crate::focusable::place(document, &page.forms, first); return self.render(page, interrupt); }
        }
        if let Some(node) = self.inspection.as_ref().filter(|_| alternate.is_some()).and_then(|query| query.selected()) {
            // The alternate view has its own layout. The selected element still
            // belongs to the live document; compute its style on that same owner.
            let mut work = usize::MAX;
            let mut copies = usize::MAX;
            let mut budget = crate::css::CssBudget::new(&mut work, &mut copies).with_interrupt(Some(interrupt.clone()));
            selected_style = crate::css::compute_with_environment_and_properties_budgeted_cached(
                &page.document, &self.styles, Some(&controls), crate::css::glyph_units::Surroundings { window: Some(self.environment), fonts: Some(&fonts) }, &mut budget, page.stylesheet_cache.as_ref(),
            )?.styles.get(node).map(|style| crate::css::Style::clone(style));
        }
        if let Some(realm) = page.scripting.as_mut() {
            let sizes = svg.as_ref().map_or(&self.natural_sizes, |turn| &turn.sizes).clone();
            if alternate.is_none() {
                realm.sync_geometry(raster.width - 12, height, self.zoom, sizes, &layout);
                if !self.password_verification {
                    scroll_request = realm.take_viewport_scroll_request();
                    scroll_x_request = realm.take_viewport_scroll_x_request();
                }
            } else {
                // Author geometry continues to refer to the live page while
                // Source or Resources uses a separate native viewport.
                realm.update_geometry(raster.width - 12, height, self.zoom, sizes);
                // The first full frame follows a request of a page in waiting.
                if !held {
                    if let Some(target) = realm.take_viewport_scroll_request() { self.document_scroll.set(target); }
                }
            }
        }
        let (viewport, cache) = layout.into_parts();
        if alternate.is_none() { page.stylesheet_cache = cache; }
        (Arc::new(viewport), selected_style)
        };
        const FRESH: &str = "a new layout has one owner";
        let fragment_scroll = self.scroll_fragment.as_ref().filter(|_| alternate.is_none())
            .map(|(fragment, part)| {
                let indicated = part.map_or_else(|| crate::navigation::indicated_part(document, fragment, || {
                    if interrupt.is_cancelled() { Err("Document fragment selection cancelled.".into()) } else { Ok(()) }
                }), Ok)?;
                let result = super::fragment_place::show(Arc::get_mut(&mut viewport).expect(FRESH), document, indicated, height, self.zoom);
                let boxes = super::fragment_place::Boxes::of(&viewport);
                match page.scripting.as_mut() { Some(realm) => boxes.tell(realm, document), None => page.boxes = boxes }
                Ok::<_, String>((fragment.clone(), *part, result))
            }).transpose()?;
        let mut eligible_backgrounds = self.background_bindings.eligible(&viewport, &raster.backgrounds);
        let around = super::inline_svg::Surroundings {
            document, forms: &page.forms, scripting: page.scripting.as_ref(), backgrounds: &eligible_backgrounds, fonts: &fonts,
        };
        let inline_images = svg.as_mut().map(|turn| page.svg.finish(turn, Arc::get_mut(&mut viewport).expect(FRESH), around, interrupt)).unwrap_or_default();
        page.frames += 1;
        let frame_number = page.frames;
        let place = (raster.scroll_x, raster.scroll);
        let here = alternate.is_none() && !self.password_verification;
        if here && page.unseen_scroll.is_some_and(|unseen| unseen.frame <= self.seen_frame || unseen.from != place || self.scroll_fragment.is_some()) {
            // The window knows it, or has gone elsewhere since.
            page.unseen_scroll = None;
        }
        let unseen = page.unseen_scroll.filter(|_| here);
        let requested = scroll_request.or(self.resolved_scroll.get()).or(unseen.map(|unseen| unseen.to.1)).unwrap_or(raster.scroll);
        let (find_matches, find_index, scroll) = self.find.resolve(&viewport, height, requested, interrupt)?;
        self.resolved_scroll.set(Some(scroll));
        // A layout that is shown again stands at this place already.
        if let Some(layout) = Arc::get_mut(&mut viewport) { layout.set_scroll(scroll); }
        let scroll_x = if alternate.is_none() {
            scroll_x_request.or(self.resolved_scroll_x.get()).or(unseen.map(|unseen| unseen.to.0)).unwrap_or(raster.scroll_x)
        } else { 0 };
        let (least, most) = viewport.viewport_scroll_range(raster.width - 12);
        let scroll_x = scroll_x.clamp(least, most);
        let asked = scroll_request.is_some() || scroll_x_request.is_some();
        if here && (asked || unseen.is_some()) {
            let frame = unseen.filter(|_| !asked).map_or(frame_number, |unseen| unseen.frame);
            page.unseen_scroll = Some(super::page_document::UnseenScroll { frame, from: place, to: (scroll_x, scroll) });
        }
        self.resolved_scroll_x.set(Some(scroll_x));
        if let Some(layout) = Arc::get_mut(&mut viewport) { layout.set_root_scroll_x(scroll_x, raster.width - 12); }
        if let Some(realm) = page.scripting.as_mut().filter(|_| !held) {
            realm.set_geometry_scroll(if alternate.is_none() { scroll } else { self.document_scroll.get() });
            if alternate.is_none() { realm.set_geometry_scroll_x(scroll_x); }
            if here && !self.stopped { super::responsive_images::reach(document, realm, &mut picture_report); }
        }
        let window = raster.window(scroll);
        let mut pictures = svg.as_mut().map_or_else(|| raster.images.as_ref().clone(), |turn| std::mem::take(&mut turn.images));
        let (motion_due, motion_failure) = if self.password_verification || alternate.is_some() { (None, None) } else {
            page.motion.begin(&viewport, window, &self.films,
                super::svg_animation::Pictures { images: &mut pictures, backgrounds: &mut eligible_backgrounds })
        };
        let page_fonts = alternate.is_none().then(|| {
            let faces = crate::css::sheet_faces(&page.document, &self.styles, page.stylesheet_cache.as_ref());
            let rules = crate::fonts::rules(&faces, &self.style_bases, &self.base);
            // The next layout finds out which new faces the text needs.
            let new = match page.scripting.as_mut() {
                Some(realm) => { let new = realm.follow_font_rules(rules); fonts.page_fonts = realm.page_fonts(); new }
                None => fonts.replan(rules),
            };
            page.fonts = fonts.page_fonts;
            (page.fonts.apart(), new)
        });
        let scripting = page.scripting.as_ref();
        let links = self
            .link_preferences
            .as_ref()
            .filter(|_| alternate.is_none())
            .map(|prefs| {
                appearance::link_colors(
                    &viewport,
                    &prefs.base,
                    prefs.unvisited,
                    prefs.visited,
                    |key| prefs.visited_urls.contains(key),
                )
            })
            .unwrap_or_default();
        let focus_ring = document.native_focus.get()
            .filter(|node| document.user_action.focus_shown() && alternate.is_none() && !page.forms.controls.contains_key(node));
        let paint = raster
            .paint(
                document,
                &page.forms,
                page.scripting.as_ref(),
                &viewport,
                scroll,
                &links,
                &pictures,
                &eligible_backgrounds,
                &find_matches,
                find_index,
                focus_ring,
                &page.motion.motions.prints,
                Some(interrupt),
                None,
            )
            .ok_or("document paint cancelled")?;
        if interrupt.is_cancelled() {
            return Err("document paint cancelled".into());
        }
        let shown = kept.map_or_else(|| viewport.shown(window), |last| last.shown);
        page.laid_out = if plain { CascadeDocumentKey::read(page).map(|key| LaidOut { view, key, shown: shown.clone() }) } else { None };
        page.layout = Some(viewport.clone());
        if !self.password_verification {
            page.motion.stage = (!paint.refused && alternate.is_none()).then(|| super::page_motion::Stage {
                revision: self.revision, raster: raster.clone(), viewport: viewport.clone(), scroll, links,
                images: pictures,
                backgrounds: eligible_backgrounds, matches: find_matches.clone(), match_index: find_index, focus_ring,
            });
        }
        let inspected = self.inspected_node.and_then(|node| {
            page.document.nodes.get(node).map(|entry| InspectedNode {
                node,
                namespace: entry.namespace,
                child_count: entry.children.len(),
                border: viewport.border_rects.get(node).copied().flatten(),
            })
        });
        let inspection = self.inspection.as_ref().map(|query| {
            query.render(
                &page.document,
                &viewport,
                self.raster.view,
                selected_style,
                script_report.as_deref(),
            )
        });
        let (ready, last_console) = scripting
            .map(|realm| realm.presentation_status())
            .unwrap_or_default();
        let picker=page.document.native_focus.get().and_then(|node|{
            if alternate.is_some(){return None;}
            let state=page.forms.controls.get(&node).filter(|c|!c.disabled)?.select.as_ref()?;
            let popup=SelectPopup{node,highlighted:None,first:0,wheel_remainder:0};
            let bounds=PopupSurface{document:&page.document,forms:&page.forms,page:&viewport,top:raster.top,
                bottom:raster.bottom,width:raster.width,scroll,view:raster.view,focus:Focus::Control(node),select_popup:Some(popup)}.bounds()?;
            Some(super::page_input::Picker::capture(node,state,bounds,scripting.and_then(|p|p.dom_commit_generation())))
        });
        let visible_password_controls: std::sync::Arc<[usize]> = if alternate.is_none() && !paint.refused
            && page.forms.controls.values().any(|c| c.password) {
            App::visible_password_controls(&page.document,&viewport,raster.width,height,scroll).into()
        } else { std::sync::Arc::default() };
        let password_fill_target = if !self.password_verification && !visible_password_controls.is_empty() {
            crate::password_forms::displayed_fill_target(&page.document, &page.forms, &visible_password_controls,
                &self.password_location, &self.password_base).ok().map(std::sync::Arc::new)
        } else { None };
        Ok(NativePageFrame {
            frame_number,
            alternate_document_scroll: alternate.as_ref().filter(|_| !held).map(|_| self.document_scroll.get()),
            fragment_scroll,
            picker,
            find_matches,
            find_index,
            media_controls: self.media_node.filter(|&node| page.document.attr(node, "controls").is_some()),
            media_work: scripting.is_some_and(|page| page.has_ready_media_selection() || page.has_media_promise_effects()),
            inline_images,
            inline_notice: motion_failure.or(svg.map(|turn| turn.notice)).unwrap_or_default(),
            motion_due,
            svg_files,
            pictures: picture_report,
            page_fonts,
            background_pending: scripting.map(crate::scripting::Page::background_pending),
            stylesheet_labels: self.styles.keys().filter_map(|&node| page.document.attr(node, "href")
                .map(|href| (node, href.chars().take(160).collect()))).collect(),
            inspection,
            script_report,
            notes: self.notes_requested.then(|| super::page_report::PageNotes {
                sheets: crate::css::stylesheet_diagnostics(&page.document, &self.styles),
                opacity: super::page_report::OpacityNotes::of(&viewport, paint.refused),
                link_regions: viewport.viewport_link_regions(raster.width, scroll, height),
            }),
            input_notes: self.input_notes_requested.then(|| super::page_report::InputNotes::of(&viewport, &page.document, &page.forms)),
            next_turn: super::page_report::next_turn(scripting),
            document_epoch: self.epoch,
            revision: self.revision,
            input_focus: super::page_input::FocusOrder::capture(&page.forms,&viewport,Some(&page.document)),
            native_focus: page.document.native_focus.get(),
            input_control:page.document.native_focus.get().filter(|n|viewport.controls.iter().any(|r|r.node==*n)),
            hand_controls: viewport.controls.iter().filter_map(|rect| page.forms.controls.get(&rect.node)
                .filter(|control| super::native_hover::control_wants_hand(control)).map(|_| rect.node)).collect(),
            visible_password_controls,
            password_fill_target,
            shown,
            #[cfg(test)]
            viewport: viewport.clone(),
            // The window keeps its place until there is something to scroll.
            scroll: if held { raster.scroll } else { scroll },
            scroll_x: if held { raster.scroll_x } else { scroll_x },
            dom_generation: scripting.and_then(|realm| realm.dom_commit_generation()),
            title: page.document.title.clone(),
            ready,
            script_errors: scripting.map_or(0, |realm| realm.error_count()),
            start_failure: page.start_failure.clone(),
            last_console: last_console.map(str::to_owned),
            canvas: paint.canvas,
            held,
            paint_refused: paint.refused,
            inspected,
        })
    }
}

#[cfg(test)]
#[path = "app_page_layout_reuse_tests.rs"]
mod layout_reuse_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn large_cascade_fixture() -> (ViewportRequest, PageDocument, ExecutionInterrupt) {
        let mut source = String::from("<!doctype html><style>svg{display:inline}</style><body>");
        for _ in 0..5200 { source.push_str("<div></div>"); }
        source.push_str("<svg width='20' height='20'><rect width='20' height='20' fill='#1976b2'/></svg>");
        let mut app = App::new();
        app.resize(640, 480);
        let request = app.capture_viewport_request(1, None).unwrap();
        let mut page = PageDocument::new(html::parse(&source));
        page.document.scripting_enabled = true;
        let mut scripting = crate::scripting::Page::new();
        assert_eq!(scripting.start(&mut page.document, &mut page.forms, &[]).errors, 0);
        page.scripting = Some(scripting);
        (request, page, ExecutionInterrupt::new())
    }

    #[test]
    fn owner_large_bounded_cascade_reuses_svg_sources() {
        let (request, mut page, signal) = large_cascade_fixture();
        let first = request.render(&mut page, &signal).unwrap();
        assert!(page.viewport_cascade.is_some());
        assert!(!first.inline_images.is_empty());
        assert_eq!(page.svg.source_scans_for_test(), 1);
        let second = request.render(&mut page, &signal).unwrap();
        assert_eq!(page.svg.source_scans_for_test(), 1);
        assert_eq!(first.inline_images.len(), second.inline_images.len());
        assert_eq!(first.canvas.pixels, second.canvas.pixels);
    }

    #[test]
    fn owner_reuses_only_matching_stylesheets_and_svg_pixels_across_viewports() {
        let mut app = App::new();
        app.resize(450, 340);
        let markup = "<style>body{background:#a92f47}#shape{fill:#ac3198}</style><body><svg width='20' height='10'><rect id='shape' width='20' height='10'/></svg></body>";
        let mut page = PageDocument::new(html::parse(markup));
        let signal = ExecutionInterrupt::new();
        let first = app.capture_viewport_request(1, None).unwrap().render(&mut page, &signal).unwrap();
        let rules = page.stylesheet_cache.clone().expect("complete author stylesheet");
        let (id, image) = first.inline_images.iter().next().unwrap();
        let second = app.capture_viewport_request(2, None).unwrap().render(&mut page, &signal).unwrap();
        assert!(rules.shares_rules(page.stylesheet_cache.as_ref().unwrap()));
        assert!(std::sync::Arc::ptr_eq(image, &second.inline_images[id]));
        assert_eq!(first.canvas.pixels, second.canvas.pixels);

        // A changed sheet must still affect the next paint, even at the
        // same node, with the same byte count and no change of viewport.
        let mut edited = false;
        for node in &mut page.document.nodes {
            if let html::NodeKind::Text(text) = &mut node.kind {
                if text.contains("#a92f47") {
                    *text = text.replace("#a92f47", "#47a92f").replace("#ac3198", "#3198ac").into();
                    edited = true;
                }
            }
        }
        assert!(edited);
        let changed = app.capture_viewport_request(3, None).unwrap().render(&mut page, &signal).unwrap();
        assert!(!rules.shares_rules(page.stylesheet_cache.as_ref().unwrap()));
        assert!(!std::sync::Arc::ptr_eq(image, &changed.inline_images[id]));
        assert!(changed.canvas.pixels.iter().any(|value| value & 0x00ff_ffff == 0x3198ac));
        assert!(changed.canvas.pixels.iter().any(|value| value & 0x00ff_ffff == 0x47a92f));
        assert!(first.canvas.pixels != changed.canvas.pixels);

        let mut fresh = PageDocument::new(html::parse(markup));
        let other = app.capture_viewport_request(4, None).unwrap().render(&mut fresh, &signal).unwrap();
        assert!(!std::sync::Arc::ptr_eq(image, &other.inline_images[id]));
        assert_eq!(first.canvas.pixels, other.canvas.pixels);
    }

    #[test]
    fn a_scroll_of_a_script_outlives_frames_that_the_window_leaves_out() {
        let mut app = App::new();
        app.resize(450, 340);
        app.scripts_enabled = true;
        let signal = ExecutionInterrupt::new();
        let mut page = PageDocument::new(html::parse("<!doctype html><body style='margin:0'><div style='width:2000px;height:4000px'></div></body>"));
        page.document.scripting_enabled = true;
        let mut realm = page.start_scripting().unwrap();
        realm.set_geometry(crate::script_geometry::Geometry::new(app.width - 12, app.viewport_height(), 1.0, &HashMap::new(), HashMap::new(), &app.fonts));
        realm.start(&mut page.document, &mut page.forms, &[]);
        page.scripting = Some(realm);
        let mut revision = 0;
        let mut draw = |app: &App, page: &mut PageDocument, seen: u64| {
            revision += 1;
            let mut request = app.capture_viewport_request(revision, None).unwrap();
            assert_eq!(request.seen_frame, 0);
            request.seen_frame = seen;
            let frame = request.render(page, &signal).unwrap();
            ((frame.scroll_x, frame.scroll), frame.frame_number)
        };
        let scroll = |page: &mut PageDocument, call: &str| {
            let PageDocument { document, forms, scripting, .. } = page;
            let realm = scripting.as_mut().unwrap();
            assert_eq!(realm.console_eval(document, forms, call).errors, 0, "{}", realm.report());
        };
        let (place, first) = draw(&app, &mut page, 0);
        assert_eq!(place, (0, 0));
        scroll(&mut page, "scrollTo(70,300)");
        // The window leaves out the first frame with it, and takes the next.
        assert_eq!(draw(&app, &mut page, first).0, (70, 300));
        let (place, seen) = draw(&app, &mut page, first);
        assert_eq!(place, (70, 300));
        // From then on its own place counts.
        assert_eq!(draw(&app, &mut page, seen).0, (0, 0));
        // The user scrolls while a frame with the place of a script is lost.
        scroll(&mut page, "scrollTo(0,500)");
        let (place, _) = draw(&app, &mut page, seen);
        assert_eq!(place, (0, 500));
        app.scroll = 40;
        assert_eq!(draw(&app, &mut page, seen).0, (0, 40));
        app.scroll = 0;
        assert_eq!(draw(&app, &mut page, seen).0, (0, 0));
    }

    #[test]
    fn alternate_worker_text_matches_escaped_source_and_resource_trees() {
        let sample = "\n</pre><b>&quot; &amp; \"😀\"</b>\0\r\n\r";
        let resources = AlternatePage::Resources {
            trust: sample.into(), failed: "failed\r".into(), location: "about:home".into(),
            origin: "bundled".into(), events: sample.repeat(5),
        };
        let compare = |input: &AlternatePage, scripts: &str| {
            let old = html::parse(&input.markup(scripts));
            let new = input.worker_document(scripts, || Ok(())).unwrap();
            assert_eq!(old.title, new.title);
            assert_eq!(format!("{:?}", old.nodes), format!("{:?}", new.nodes));
        };
        compare(&resources, "");
        compare(&resources, sample);
        compare(&AlternatePage::Source(String::new()), "");
        compare(&AlternatePage::Source(format!("{}\r\n{sample}", "x".repeat(16 * 1024 - 1))), "");
        compare(&AlternatePage::Source(format!("{}😀{sample}", "x".repeat(16 * 1024 - 1))), "");
    }

    #[test]
    fn alternate_worker_stops_in_the_middle_of_large_literal_text() {
        let source = AlternatePage::Source("x".repeat(256 * 1024));
        let calls = std::cell::Cell::new(0);
        let result = source.worker_document("", || {
            calls.set(calls.get() + 1);
            if calls.get() == 6 { Err("superseded".into()) } else { Ok(()) }
        });
        assert_eq!(result.err().as_deref(), Some("superseded"));
        assert_eq!(calls.get(), 6);
    }

    #[test]
    fn owner_svg_uses_intrinsic_source_and_used_viewport_and_retires_removed_pixels() {
        let mut app = App::new();
        app.resize(450, 340);
        let request = app.capture_viewport_request(3, None).unwrap();
        let markup = "<body><svg width='10' height='5' viewBox='0 0 10 5' style='width:40px;height:20px'><rect width='10' height='5' fill='#ac3198'/></svg></body>";
        let mut page = PageDocument::new(html::parse(markup));
        let signal = ExecutionInterrupt::new();
        let frame = request.render(&mut page, &signal).unwrap();
        assert!(frame.inline_notice.is_empty(), "{}", frame.inline_notice);
        assert_eq!(frame.inline_images.len(), 1);
        let image = frame.inline_images.values().next().unwrap();
        assert_eq!((image.width, image.height), (40, 20));
        assert!(frame.canvas.pixels.iter().any(|value| value & 0x00ff_ffff == 0xac3198));
        let mut replacement = PageDocument::new(html::parse("<body><p>Text only</p></body>"));
        let next = request.render(&mut replacement, &signal).unwrap();
        assert!(next.inline_images.is_empty());
        assert!(!next.canvas.pixels.iter().any(|value| value & 0x00ff_ffff == 0xac3198));
    }

    #[test]
    fn repainted_area_matches_the_complete_paint() {
        let mut app = App::new();
        app.resize(640, 480);
        app.document = html::parse("<!DOCTYPE html><style>body{margin:8px;width:1400px;background:#eef}
            #fade{opacity:.5;background:#a02;width:500px;padding:10px}#fade div{opacity:.6;background:#0a2}
            #clip{overflow:hidden;width:300px;height:60px;border:3px solid #226;border-radius:12px}
            #over{position:absolute;left:120px;top:90px;width:260px;height:120px;background:rgba(0,0,200,.4);box-shadow:4px 4px 9px #000}
            #turn{transform:rotate(9deg);width:200px;height:60px;background:linear-gradient(90deg,red,blue)}</style>
            <body><p>Some <b>text</b> with a <a href=x>link</a> and more words after it.</p>
            <div id=fade>Outer<div>Inner text</div></div><div id=clip><p>Clipped text</p><p>More clipped text</p></div>
            <div id=over>Over</div><div id=turn>Turned</div><input value=field><button>Button</button><select><option>One</select>
            <svg width=200 height=80><circle cx=60 cy=40 r=35 fill=teal /><text x=20 y=45>Drawing</text></svg><div style='height:900px'></div>");
        app.forms = Forms::new(&app.document);
        app.reflow();
        let top = app.content_top();
        for (x, y) in [(0, 0), (0, 70), (150, 40)] {
            app.set_scroll(y);
            app.set_scroll_x(x);
            assert_eq!((app.scroll_x, app.scroll), (x, y));
            let raster = RasterInputs::from_app(&app);
            let paint = |area| {
                let paint = raster.paint(&app.document, &app.forms, None, &app.page, app.scroll, &app.link_paint,
                    &app.images, &app.backgrounds, &app.matches, app.match_index, None, &app.svg_motions.prints, None, area).unwrap();
                assert!(!paint.refused);
                paint.canvas
            };
            let whole = paint(None);
            for area in [ClipRect::new(0, top, 640, 100), ClipRect::new(40, top + 30, 90, 170), ClipRect::new(130, top + 95, 7, 5),
                ClipRect::new(333, top + 201, 200, 150), ClipRect::new(600, top, 40, 300), ClipRect::new(0, top, 640, 480 - top)] {
                let part = paint(Some(area));
                for row in area.top as usize..area.bottom as usize {
                    let line = row * whole.width + area.left as usize..row * whole.width + area.right as usize;
                    assert!(part.pixels[line.clone()] == whole.pixels[line], "{area:?} at {x},{y}, row {row}");
                }
            }
        }
    }

    #[test]
    fn owner_raster_root_horizontal_offset_matches_app_paint_and_hit() {
        const SOURCE: &str = "<style>body{margin:0;width:1600px;height:600px}#link{position:absolute;left:900px;top:200px;width:80px;height:40px;background:#228844}</style><body><a id=link href=#destination></a><div id=destination></div>";
        let mut app = App::new();
        app.resize(640, 480);
        app.document = html::parse(SOURCE);
        app.forms = Forms::new(&app.document);
        app.reflow();
        app.set_scroll_x(900);
        let link = (0..app.document.nodes.len())
            .find(|&node| app.document.attr(node, "id") == Some("link")).unwrap();
        assert_eq!(app.page.link_node_at(5, 205), Some(link));
        let expected = app.paint_document().canvas;
        let request = app.capture_viewport_request(7, None).unwrap();
        let mut page = PageDocument::new(html::parse(SOURCE));
        let frame = request.render(&mut page, &ExecutionInterrupt::new()).unwrap();
        assert_eq!(frame.scroll_x, 900);
        assert_eq!(frame.viewport.link_node_at(5, 205), Some(link));
        let pixel = (app.content_top() + 205) as usize * expected.width + 5;
        assert_eq!(expected.pixels[pixel], 0x228844);
        assert_eq!(frame.canvas.pixels[pixel], expected.pixels[pixel]);
    }


    #[test]
    fn owner_raster_reuses_only_the_complete_cascade_for_the_current_inputs() {
        let source = r#"
            <!doctype html><style id="sheet">
                #tile { width: 20px; height: 16px }
                #trigger:checked + #tile { width: 60px }
                #trigger:focus + #tile { width: 80px }
            </style><body><input id="trigger" type="checkbox"><div id="tile"></div>
            <svg id="icon" width="20" height="20" viewBox="0 0 20 20">
                <rect width="20" height="20" fill="green"/>
            </svg>"#;
        let mut app = App::new();
        app.resize(640, 480);
        let viewport = app.capture_viewport_request(1, None).unwrap();
        let mut page = PageDocument::new(html::parse(source));
        page.document.scripting_enabled = true;
        let mut scripting = crate::scripting::Page::new();
        assert_eq!(scripting.start(&mut page.document, &mut page.forms, &[]).errors, 0);
        page.scripting = Some(scripting);
        let node = |id| (0..page.document.nodes.len())
            .find(|&node| page.document.attr(node, "id") == Some(id)).unwrap();
        let (trigger, tile, sheet, icon) = (node("trigger"), node("tile"), node("sheet"), node("icon"));
        let signal = ExecutionInterrupt::new();
        let width = |frame: &NativePageFrame| frame.viewport.border_rects[tile].unwrap().width;

        let initial = viewport.render(&mut page, &signal).unwrap();
        assert_eq!(page.svg.source_scans_for_test(), 1);
        let original_styles = page.viewport_cascade.as_ref().unwrap().cascade.styles.as_ptr();
        assert_eq!(width(&initial), 20);
        let generation = initial.dom_generation;
        page.document.title = "New title at the same cascade generation".into();
        let repeated = viewport.render(&mut page, &signal).unwrap();
        assert_eq!(page.svg.source_scans_for_test(), 1);
        assert_eq!(page.viewport_cascade.as_ref().unwrap().cascade.styles.as_ptr(), original_styles);
        assert_eq!(repeated.dom_generation, generation);
        assert_eq!(repeated.title, page.document.title);
        assert_eq!(initial.inline_images[&icon].pixels, repeated.inline_images[&icon].pixels);
        assert_eq!(initial.canvas.pixels, repeated.canvas.pixels);

        page.forms.controls.get_mut(&trigger).unwrap().checked = true;
        let checked = viewport.render(&mut page, &signal).unwrap();
        assert_eq!(width(&checked), 60);
        assert_eq!(checked.dom_generation, generation);
        page.document.native_focus.set(Some(trigger));
        let focused = viewport.render(&mut page, &signal).unwrap();
        assert_eq!(width(&focused), 80);
        assert_eq!(focused.dom_generation, generation);

        page.document.withheld_inline_styles.insert(sheet);
        let withheld = viewport.render(&mut page, &signal).unwrap();
        assert_ne!(width(&withheld), 80);
        assert_eq!(withheld.dom_generation, generation);
        page.document.withheld_inline_styles.remove(&sheet);
        let edited = page.scripting.as_mut().unwrap().console_eval(&mut page.document, &mut page.forms,
            "document.getElementById('tile').style.width='42px'");
        assert_eq!(edited.errors, 0);
        let mutated = viewport.render(&mut page, &signal).unwrap();
        assert_eq!(width(&mutated), 42);
        assert_ne!(mutated.dom_generation, generation);

        app.resize(520, 480);
        let smaller = app.capture_viewport_request(1, None).unwrap();
        let resized = smaller.render(&mut page, &signal).unwrap();
        assert_eq!(resized.canvas.width, 520);
        assert_eq!(width(&resized), 42);
        assert_eq!(page.viewport_cascade.as_ref().unwrap().request, smaller.cascade_request);
        assert_ne!(viewport.cascade_request, smaller.cascade_request);
        let before_svg = resized.inline_images[&icon].pixels.clone();
        let scan_count = page.svg.source_scans_for_test();
        let changed_svg = page.scripting.as_mut().unwrap().console_eval(&mut page.document, &mut page.forms,
            "document.querySelector('svg rect').setAttribute('fill','#bc1234')");
        assert_eq!(changed_svg.errors, 0);
        let updated = smaller.render(&mut page, &signal).unwrap();
        assert_eq!(page.svg.source_scans_for_test(), scan_count + 1);
        assert_ne!(updated.inline_images[&icon].pixels, before_svg);
    }

    #[test]
    fn owner_raster_matches_native_pixels_and_selection_geometry() {
        const SOURCE: &str = "<title>Presented</title><style>body{background:#dae3ea}a{color:#7c1250}</style><body><a href='#item'>link</a><select id='item'><option>one</option><option>two</option></select><div style='height:1000px;background:#275273'>content</div>";
        let mut app = App::new();
        app.resize(412, 320);
        app.document = html::parse(SOURCE);
        app.forms = Forms::new(&app.document);
        app.reflow();
        app.set_scroll(4);
        let node = (0..app.document.nodes.len())
            .find(|&node| app.document.attr(node, "id") == Some("item"))
            .unwrap();
        app.focus = Focus::Control(node);
        app.select_popup = Some(SelectPopup {
            node,
            highlighted: Some(1),
            first: 0,
            wheel_remainder: 0,
        });
        assert!(app.select_popup_box().is_some());
        let paint = app.paint_document();
        assert!(!paint.refused);
        let request = app.capture_viewport_request(7, Some(node)).unwrap();
        let frame = std::thread::spawn(move || {
            let mut page = PageDocument::new(html::parse(SOURCE));
            request.render(&mut page, &ExecutionInterrupt::new())
        })
        .join()
        .unwrap()
        .unwrap();
        assert_eq!(frame.document_epoch, app.script_epoch);
        assert_eq!(frame.revision, 7);
        assert_eq!(frame.scroll, app.scroll);
        assert_eq!(frame.title, "Presented");
        assert!(frame.ready.is_none());
        assert!(!frame.paint_refused);
        assert_eq!(
            (frame.canvas.width, frame.canvas.height),
            (paint.canvas.width, paint.canvas.height)
        );
        assert_eq!(
            frame
                .canvas
                .pixels
                .iter()
                .zip(&paint.canvas.pixels)
                .position(|(a, b)| a != b),
            None
        );
        let inspected = frame.inspected.unwrap();
        assert_eq!(inspected.node, node);
        assert_eq!(inspected.namespace, html::Namespace::Html);
        assert_eq!(
            inspected.child_count,
            app.document.nodes[node].children.len()
        );
        assert!(inspected.border.is_some());
        let signal = ExecutionInterrupt::new();
        signal.cancel();
        let request = app.capture_viewport_request(8, None).unwrap();
        assert!(request
            .render(&mut PageDocument::new(html::parse(SOURCE)), &signal)
            .is_err());
    }
}
