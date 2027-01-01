//! User appearance preferences affect painting, not script-visible styles.
use super::*;
use std::collections::HashSet;

/// The colors that the user chose for links and for visited ones.
#[derive(Clone, PartialEq)]
pub(super) struct LinkMarks {
    /// What the addresses of the links are relative to.
    pub(super) base: Location,
    pub(super) unvisited: Option<u32>,
    pub(super) visited: Option<u32>,
    /// Only addresses that the last frame of the document has links to.
    pub(super) visited_urls: HashSet<String>,
}
crate::wire::wire!(struct LinkMarks { base, unvisited, visited, visited_urls });

impl App {
    pub(super) fn browser_palette(&self) -> ui::Palette {
        self.browser_theme().palette
    }

    pub(super) fn browser_theme(&self) -> &'static crate::themes::Theme {
        crate::themes::get(self.theme_preview_id().unwrap_or(self.profile.data().settings.theme_id))
    }

    pub(super) fn theme_decorations(&self) -> bool {
        self.theme_preview_decorations().unwrap_or(self.profile.data().settings.theme_decorations)
    }

    /// The dimmer level for the theme's string lights, in percent.
    pub(super) fn theme_light_level(&self) -> u8 {
        self.theme_preview_light_level().unwrap_or(self.profile.data().settings.theme_light_level)
    }

    pub fn title_bar_colors(&self) -> (u32, u32) {
        let colors = self.browser_palette();
        (colors.chrome, colors.chrome_text)
    }

    pub(super) fn remember_visit(&mut self) {
        if self.visited.len() >= 8192 {
            self.visited.clear();
        }
        self.visited
            .insert(visit_key(&self.location.display()).to_owned());
    }

    /// The user has set a color for links, and the page that is shown has any.
    fn colors_links(&self) -> bool {
        let settings = &self.profile.data().settings;
        self.view == View::Page && !self.home_search_authorized() && (settings.link_color.is_some() || settings.visited_color.is_some())
    }

    /// Whether the user has been at an address, without its fragment. Saved
    /// history counts only while it is recorded.
    fn visits(&self) -> impl Fn(&str) -> bool + '_ {
        let history: HashSet<&str> = Some(self.browsing_history.data()).filter(|data| data.policy.enabled).into_iter()
            .flat_map(|data| data.entries.iter().map(|entry| visit_key(&entry.url))).collect();
        move |key| self.visited.contains(key) || history.contains(key)
    }

    /// The visited ones among the links of the last frame of this document.
    /// Its page learns of no others, because its process may not be trusted.
    fn visited_links(&self) -> HashSet<String> {
        let Some(links) = self.links_of_the_page() else { return HashSet::new() };
        let visited = self.visits();
        links.iter().filter_map(|(_, href)| {
            let address = navigation::resolve(href, &self.base_location).ok()?.display();
            visited(visit_key(&address)).then(|| visit_key(&address).to_owned())
        }).collect()
    }

    pub(super) fn link_marks(&self) -> Option<LinkMarks> {
        let settings = &self.profile.data().settings;
        self.colors_links().then(|| LinkMarks {
            base: self.base_location.clone(), unvisited: settings.link_color, visited: settings.visited_color, visited_urls: self.visited_links(),
        })
    }

    pub(super) fn rebuild_link_colors(&mut self) {
        self.update_visited_links();
        self.link_paint.clear();
        // This cache is browser-owned and is never reflected into the document,
        // selectors, getComputedStyle, or element geometry.
        if self.colors_links() {
            let (unvisited, visited) = (self.profile.data().settings.link_color, self.profile.data().settings.visited_color);
            let paint = link_colors(&self.page, &self.base_location, unvisited, visited, self.visits());
            self.link_paint = paint;
        }
    }

    #[cfg(test)]
    pub(super) fn page_background_color(&self, color: u32) -> u32 {
        background_color(self.profile.data().settings.dark_pages, color)
    }

    #[cfg(test)]
    pub(super) fn page_text_color(&self, run: &layout::TextRun) -> u32 {
        text_color(self.profile.data().settings.dark_pages, &self.link_paint, run)
    }
}

pub(super) fn background_color(dark: bool, color: u32) -> u32 {
    if !dark {
        return color;
    }
    if luminance(color) > 150 {
        // Lower light surfaces while retaining a small amount of their
        // original hue. Images and media pixels never pass through here.
        let r = 12 + ((color >> 16) & 255) / 20;
        let g = 18 + ((color >> 8) & 255) / 20;
        let b = 29 + (color & 255) / 20;
        (r << 16) | (g << 8) | b
    } else {
        color
    }
}

pub(super) fn text_color(dark: bool, link_paint: &HashMap<usize, u32>, run: &layout::TextRun) -> u32 {
    if let Some(color) = run.link.and_then(|id| link_paint.get(&id)).copied() {
        return color;
    }
    let color = run.color;
    if !dark || luminance(color) >= 165 {
        return color;
    }
    let r = 174 + ((color >> 16) & 255) / 4;
    let g = 180 + ((color >> 8) & 255) / 4;
    let b = 190 + (color & 255) / 4;
    (r << 16) | (g << 8) | b
}

pub(super) fn link_colors(viewport: &layout::ViewportLayout, base: &Location,
    unvisited_color: Option<u32>, visited_color: Option<u32>, visited: impl Fn(&str) -> bool,
) -> HashMap<usize, u32> {
    viewport.link_targets().enumerate().filter_map(|(index, href)| {
        let seen = navigation::resolve(href, base).ok()
            .is_some_and(|location| visited(visit_key(&location.display())));
        (if seen { visited_color } else { unvisited_color }).map(|color| (index, color))
    }).collect()
}

pub(super) fn visit_key(address: &str) -> &str {
    address.split('#').next().unwrap_or(address)
}
fn luminance(color: u32) -> u32 {
    (((color >> 16) & 255) * 299 + ((color >> 8) & 255) * 587 + (color & 255) * 114) / 1000
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visited_and_unvisited_link_overrides_are_independent() {
        let mut app = App::new();
        app.raw = "<style>a{color:#225588}</style><body><a href='https://example.com/one'>One</a> <a href='https://example.com/two'>Two</a></body>".into();
        app.document = html::parse(&app.raw);
        app.forms = Forms::new(&app.document);
        app.visited.insert("https://example.com/one".into());
        for (unvisited, visited) in [
            (Some(0x00ddaa), None),
            (None, Some(0xbb88ff)),
            (Some(0x00ddaa), Some(0xbb88ff)),
            (None, None),
        ] {
            let mut data = app.profile.data().clone();
            data.settings.link_color = unvisited;
            data.settings.visited_color = visited;
            app.profile.save(data).unwrap();
            app.reflow();
            let one = app.page.runs.iter().find(|run| run.text == "One").unwrap();
            let two = app.page.runs.iter().find(|run| run.text == "Two").unwrap();
            assert_eq!(app.page_text_color(one), visited.unwrap_or(0x225588));
            assert_eq!(app.page_text_color(two), unvisited.unwrap_or(0x225588));
            assert_eq!(one.color, 0x225588);
            assert_eq!(two.color, 0x225588);
        }
    }

    #[test]
    fn link_preferences_change_paint_only_and_dark_surfaces_keep_image_pixels() {
        let mut app = App::new();
        app.raw = "<style>a{color:#225588}</style><body><a href='https://example.com/one'>One</a> <a href='https://example.com/two'>Two</a></body>".into();
        app.document = html::parse(&app.raw);
        app.forms = Forms::new(&app.document);
        let mut data = app.profile.data().clone();
        data.settings.link_color = Some(0x00ddaa);
        data.settings.visited_color = Some(0xbb88ff);
        data.settings.dark_mode = true;
        data.settings.dark_pages = true;
        app.profile.save(data).unwrap();
        app.visited.insert("https://example.com/one".into());
        app.reflow();
        let one = app.page.runs.iter().find(|run| run.text == "One").unwrap();
        let two = app.page.runs.iter().find(|run| run.text == "Two").unwrap();
        assert_eq!(one.color, 0x225588);
        assert_eq!(two.color, 0x225588);
        assert_eq!(app.page_text_color(one), 0xbb88ff);
        assert_eq!(app.page_text_color(two), 0x00ddaa);
        assert!(luminance(app.page_background_color(0xffffff)) < 50);
        assert_eq!(app.page_background_color(0x0b153c), 0x0b153c);
        app.visited.clear();
        app.rebuild_link_colors();
        assert!(app.link_paint.values().all(|color| *color == 0x00ddaa));
        assert!(!app.browsing_history.data().policy.enabled);
        assert!(app.browsing_history.data().entries.is_empty());
    }

    #[test]
    fn saved_history_colors_links_only_while_it_is_recorded_and_only_in_pages() {
        let mut app = App::new();
        app.raw = "<a href='https://example.com/read'>Read</a>".into();
        app.document = html::parse(&app.raw);
        app.forms = Forms::new(&app.document);
        let mut data = app.profile.data().clone();
        (data.settings.link_color, data.settings.visited_color) = (Some(0x123456), Some(0x789abc));
        app.profile.save(data).unwrap();
        let now = crate::history::now();
        for enabled in [true, false] {
            let policy = crate::history::Policy { enabled, retention_days: None, clear_on_exit: false };
            app.configure_browsing_history(&app.browsing_history.policy_token(), policy, now).unwrap();
            if enabled { app.browsing_history.record(now, "Read", "https://example.com/read#part").unwrap(); }
            app.reflow();
            assert_eq!(app.browsing_history.data().entries.len(), 1);
            assert_eq!(app.link_paint.get(&0), Some(if enabled { &0x789abc } else { &0x123456 }));
        }
        assert!(app.link_marks().is_some());
        app.view = View::Source;
        assert!(app.link_marks().is_none(), "the source of a page has no links");
        app.view = View::Page;
        app.location = navigation::Location::home();
        app.home_location = app.location.clone();
        app.raw = crate::app::START.into();
        assert!(app.home_search_authorized() && app.link_marks().is_none(), "the start page keeps its colors");
    }
}
