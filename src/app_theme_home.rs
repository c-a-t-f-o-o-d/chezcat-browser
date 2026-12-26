//! Theme only the browser's exact, host-authorized start page.
//! Source bytes, DOM structure, and form node indices stay unchanged so the
//! existing native search identity checks remain authoritative.

use super::{home_search, App};
use crate::html::{Document, Namespace, NodeKind};
use crate::navigation::Location;
use crate::themes::Theme;

const STYLE: &str = "chezcat-home-theme";
const LABEL: &str = "chezcat-home-theme-label";

fn text_target(document: &Document, name: &str, tag: &str) -> Option<usize> {
    let mut matches = document.nodes.iter().enumerate()
        .filter_map(|(node, _)| (document.attr(node, "id") == Some(name)).then_some(node));
    let node = matches.next()?;
    if matches.next().is_some() { return None; }
    let element = &document.nodes[node];
    if element.namespace != Namespace::Html
        || !matches!(&element.kind, NodeKind::Element { tag: actual, .. } if actual == tag) {
        return None;
    }
    let [text] = element.children.as_slice() else { return None; };
    matches!(document.nodes.get(*text)?.kind, NodeKind::Text(_)).then_some(*text)
}

fn set_text(document: &mut Document, node: usize, text: &str) -> bool {
    let NodeKind::Text(value) = &document.nodes[node].kind else { return false; };
    if value.render_projection() == text { return false; }
    document.nodes.set_text(node, text.into());
    true
}

fn mix(a: u32, b: u32, percent: u32) -> u32 {
    let channel = |shift: u32| ((((a >> shift) & 255u32) * (100 - percent)
        + ((b >> shift) & 255u32) * percent + 50) / 100) << shift;
    channel(16) | channel(8) | channel(0)
}

fn stylesheet(theme: &Theme, decorations: bool) -> String {
    let p = theme.palette;
    let image = if decorations {
        format!("url(\"theme-assets/theme-{:03}.svg\")", theme.id)
    } else { "none".to_owned() };
    let scheme = if theme.dark { "dark" } else { "light" };
    let (image_size, image_position) = if theme.id == crate::themes::DEFAULT_ID {
        ("auto", "left bottom")
    } else { ("contain", "center top") };
    let hover = mix(p.panel, p.accent, 8);
    format!(r#"
html {{ background:#{background:06x}; color-scheme:{scheme}; }}
body {{ background-color:#{background:06x}; color:#{foreground:06x}; background-image:{image}; background-position:{image_position}; background-size:{image_size}; background-repeat:no-repeat; }}
h1 {{ color:#{foreground:06x}; }}
.welcome, h2, .shortcut-source, footer, .footer-brand, .theme-label {{ color:#{muted:06x}; }}
.home-search input {{ background:#{field:06x}; color:#{field_text:06x}; border-color:#{border:06x}; }}
.home-search input::placeholder {{ color:#{field_text:06x}; }}
.home-search button {{ background:#{accent:06x}; color:#{accent_text:06x}; border-color:#{accent:06x}; }}
.home-search button:hover {{ background:#{accent:06x}; color:#{accent_text:06x}; border-color:#{foreground:06x}; }}
.home-search input:focus, .home-search button:focus, a:focus {{ outline-color:#{accent:06x}; }}
a, .footer-links a {{ color:#{accent:06x}; }}
a:hover, .footer-links a:hover {{ color:#{foreground:06x}; }}
.shortcut-links a {{ background:#{field:06x}; color:#{field_text:06x}; border-color:#{border:06x}; }}
.shortcut-links a:hover {{ background:#{hover:06x}; color:#{field_text:06x}; border-color:#{accent:06x}; }}
footer {{ border-color:#{border:06x}; }}
@media (max-width:660px) {{ body {{ background-image:none; }} }}
@media (forced-colors:active) {{
html, body {{ background:Canvas; color:CanvasText; background-image:none; }}
h1, .welcome, h2, .shortcut-source, footer, .footer-brand, .theme-label {{ color:CanvasText; }}
.home-search input, .home-search button, .shortcut-links a {{ background:Canvas; color:CanvasText; border:1px solid CanvasText; }}
a, .footer-links a {{ color:LinkText; }}
}}
"#,
        background = p.background, foreground = theme.page_text, muted = p.muted,
        field = p.panel, field_text = theme.field_text, border = p.border,
        accent = p.accent, accent_text = theme.accent_text)
}

/// Return true only when trusted-home style or label text changed. Call this
/// before transferring a newly loaded document to its page worker and discard
/// any precomputed stylesheet or viewport snapshot if it returns true.
pub(super) fn populate(
    document: &mut Document,
    raw: &str,
    location: &Location,
    home: &Location,
    theme: &Theme,
    decorations: bool,
) -> bool {
    home_search::source_authorized(raw, location, home) && HomeLook::new(theme.id, decorations, location).fill(document)
}

/// The theme of the start page. The window decides whether a page is the start
/// page, and the page side fills it.
#[derive(Clone, Copy, Debug)]
pub(super) struct HomeLook { theme: u16, artwork: bool }

#[cfg(test)]
crate::wire::wire!(struct HomeLook { theme, artwork });

impl HomeLook {
    pub(super) fn new(theme: u16, decorations: bool, location: &Location) -> Self {
        // A packaged home establishes a local root for its bundled SVG assets.
        // The embedded about:home fallback has no file authority; retain its palette
        // without issuing a relative image request that cannot resolve.
        Self { theme, artwork: decorations && location.path.is_some() }
    }

    pub(super) fn fill(self, document: &mut Document) -> bool {
        let theme = crate::themes::get(self.theme);
        let Some(style) = text_target(document, STYLE, "style") else { return false; };
        let label = text_target(document, LABEL, "span");
        let mut changed = set_text(document, style, &stylesheet(theme, self.artwork));
        if let Some(label) = label { changed |= set_text(document, label, theme.name); }
        changed
    }
}

impl App {
    /// A native page worker owns its document. Reload that same trusted page
    /// instead of reaching into a moved/placeholder UI document or navigating
    /// to a user-configured home URL. Ordinary sites are never restyled here.
    pub(super) fn refresh_theme_home(&mut self) {
        if !self.home_search_authorized() { return; }
        if self.native_page_active() {
            self.reload();
            return;
        }
        let (id, decorations) = {
            let settings = &self.profile.data().settings;
            (settings.theme_id, settings.theme_decorations)
        };
        if populate(&mut self.document, &self.raw, &self.location, &self.home_location,
            crate::themes::get(id), decorations) {
            self.cancel_background_requests();
            self.backgrounds.clear();
            self.background_requests.clear();
            self.pending_backgrounds.clear();
            self.stylesheet_cache = None;
            self.reflow();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::Forms;

    fn id(document: &Document, wanted: &str) -> usize {
        document.nodes.iter().enumerate().find_map(|(node, _)|
            (document.attr(node, "id") == Some(wanted)).then_some(node)).unwrap()
    }

    fn style(document: &Document) -> &str {
        let node = text_target(document, STYLE, "style").unwrap();
        let NodeKind::Text(value) = &document.nodes[node].kind else { unreachable!() };
        value.render_projection()
    }

    fn packaged_home() -> Location {
        crate::navigation::explicit(&std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("pages/start.html")).unwrap()
    }

    fn background_image(document: &Document) -> Option<String> {
        let styles = crate::css::compute(document, &std::collections::HashMap::new());
        let body = document.nodes.iter().position(|node|
            matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "body")).unwrap();
        styles[body].background_image.as_ref().map(|image| image.url.clone())
    }

    #[test]
    fn every_preset_preserves_trusted_source_structure_and_native_search_controls() {
        let raw = super::super::START;
        let home = packaged_home();
        let mut document = crate::html::parse(raw);
        document.media_environment = Some(crate::css::MediaEnvironment::desktop_viewport(1280, 900, 1.0));
        let nodes = document.nodes.len();
        let controls = [id(&document, "chezcat-home-search"), id(&document, "chezcat-home-query"), id(&document, "chezcat-home-submit")];
        for theme in crate::themes::ALL {
            populate(&mut document, raw, &home, &home, theme, true);
            assert_eq!(document.nodes.len(), nodes);
            assert_eq!(controls, [id(&document, "chezcat-home-search"), id(&document, "chezcat-home-query"), id(&document, "chezcat-home-submit")]);
            assert!(style(&document).contains(&format!("#{:06x}", theme.palette.background)));
            assert_eq!(background_image(&document), Some(format!("theme-assets/theme-{:03}.svg", theme.id)),
                "theme {} background must survive the normal CSS declaration and URL budgets", theme.id);
            let forms = Forms::new(&document);
            assert_eq!(home_search::submitted_value(&document, &forms, controls[0], Some(controls[2])).unwrap(), Some(String::new()));
        }
        assert!(home_search::source_authorized(raw, &home, &home));
    }

    #[test]
    fn theme_adapter_rejects_remote_sources_and_modified_home_bytes() {
        let raw = super::super::START;
        let home = Location::home();
        let theme = crate::themes::get(79);
        let remote = crate::navigation::address("https://themes.invalid/start.html", &home).unwrap();
        for (source, location) in [(raw.to_owned(), remote), (format!("{raw}\n"), home.clone())] {
            let mut document = crate::html::parse(raw);
            let before = style(&document).to_owned();
            assert!(!populate(&mut document, &source, &location, &home, theme, true));
            assert_eq!(style(&document), before);
        }
    }

    #[test]
    fn artwork_toggle_removes_images_but_keeps_palette_and_real_build_label() {
        let raw = super::super::START;
        let home = packaged_home();
        let theme = crate::themes::get(79);
        let mut document = crate::html::parse(raw);
        document.media_environment = Some(crate::css::MediaEnvironment::desktop_viewport(1280, 900, 1.0));
        home_search::populate_build_version(&mut document);
        assert!(populate(&mut document, raw, &home, &home, theme, true));
        assert_eq!(background_image(&document).as_deref(), Some("theme-assets/theme-079.svg"));
        assert!(populate(&mut document, raw, &home, &home, theme, false));
        assert!(background_image(&document).is_none());
        assert!(style(&document).contains(&format!("background:#{:06x}", theme.palette.background)));
        let build = id(&document, "chezcat-home-build-version");
        let [text] = document.nodes[build].children.as_slice() else { panic!("build label text") };
        let NodeKind::Text(value) = &document.nodes[*text].kind else { panic!("build label text") };
        assert_eq!(value.render_projection(), crate::build_identity::current().display_version());
    }

    #[test]
    fn embedded_home_has_a_palette_without_unresolvable_art_requests() {
        let raw = super::super::START;
        let home = Location::home();
        let theme = crate::themes::get(79);
        let mut document = crate::html::parse(raw);
        document.media_environment = Some(crate::css::MediaEnvironment::desktop_viewport(1280, 900, 1.0));
        assert!(populate(&mut document, raw, &home, &home, theme, true));
        assert!(background_image(&document).is_none());
        assert!(style(&document).contains(&format!("background:#{:06x}", theme.palette.background)));
    }

    #[test]
    fn missing_or_duplicate_theme_slots_cannot_mutate_the_document() {
        let raw = super::super::START;
        let home = Location::home();
        let theme = crate::themes::get(79);
        for altered in [raw.replace("id=\"chezcat-home-theme\"", "id=\"other-style\""),
            raw.replace("</head>", "<style id=\"chezcat-home-theme\">duplicate</style></head>")] {
            let mut document = crate::html::parse(&altered);
            assert!(!populate(&mut document, raw, &home, &home, theme, true));
        }
    }
}
