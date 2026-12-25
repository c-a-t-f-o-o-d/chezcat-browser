//! Browser-owned theme selection. Preview never writes a profile or changes a
//! website; Apply uses the same captured revision as the native settings editor.
use super::*;

const CARD_HEIGHT: i32 = 224;
const CARD_GAP: i32 = 14;
/// The narrowest body in which the dimmer fits beside the two options.
const DIMMER_BESIDE: i32 = 2 * 198 + 176;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tone { All, Dark, Light }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Choose(u16),
    Favorite(u16),
    FamilyPrevious,
    FamilyNext,
    Tone(Tone),
    FavoritesOnly,
    Artwork,
    LightsDown,
    LightsUp,
    Preview,
    Revert,
    Apply,
}
impl Command {
    pub(super) fn in_body(self) -> bool {
        !matches!(self, Self::Preview | Self::Revert | Self::Apply)
    }
}

pub(super) struct Catalog {
    family: Option<&'static str>,
    tone: Tone,
    favorites_only: bool,
    query: String,
    full_preview: bool,
}
impl Catalog {
    fn new() -> Self {
        Self { family: None, tone: Tone::All, favorites_only: false,
            query: String::new(), full_preview: false }
    }
}

#[derive(Clone, Copy)]
struct Layout {
    family_y: i32,
    tone_y: i32,
    options_y: i32,
    hint_y: i32,
    dimmer_y: i32,
    grid_y: i32,
    columns: i32,
    card_width: i32,
    wide: bool,
}
impl Layout {
    /// `dimmer` is whether the previewed theme has lights to dim. The dimmer
    /// stands beside the two options when there is room and below them
    /// otherwise, which moves the grid down by one row.
    fn new(width: i32, dimmer: bool) -> Self {
        let wide = width >= 660;
        let columns = if width >= 930 { 3 } else if width >= 560 { 2 } else { 1 };
        let options_y = if wide { 126 } else { 172 };
        let below = if dimmer && width < DIMMER_BESIDE { 42 } else { 0 };
        Self { family_y: 82, tone_y: if wide { 82 } else { 128 }, options_y,
            hint_y: options_y + 48 + below, dimmer_y: options_y + below,
            grid_y: options_y + 86 + below, columns,
            card_width: ((width - (columns - 1) * CARD_GAP) / columns).max(1), wide }
    }
    fn card(self, body: Rect, scroll: i32, index: usize) -> Rect {
        let index = index as i32;
        Rect { x: body.x + index % self.columns * (self.card_width + CARD_GAP),
            y: body.y + self.grid_y + index / self.columns * (CARD_HEIGHT + CARD_GAP) - scroll,
            w: self.card_width, h: CARD_HEIGHT }
    }
}

/// The dimmer is offered only while the previewed theme has string lights
/// and its artwork is on.
fn has_dimmer(panel: &BrowserPanel) -> bool {
    panel.theme_decorations && !crate::themes::get(panel.theme_id).decoration.lights.colors().is_empty()
}

/// The two buttons of the dimmer. The level is shown between them.
fn dimmer_buttons(body: Rect, top: i32, layout: Layout) -> (Rect, Rect) {
    let option_width = ((body.w - 8) / 2).clamp(1, 190);
    let (x, width) = if layout.dimmer_y == layout.options_y {
        (body.x + (option_width + 8) * 2, (body.w - (option_width + 8) * 2).clamp(1, 280))
    } else { (body.x, body.w.clamp(1, 280)) };
    let button = (width / 3).clamp(1, 80);
    (Rect { x, y: top + layout.dimmer_y, w: button, h: 34 },
        Rect { x: x + width - button, y: top + layout.dimmer_y, w: button, h: 34 })
}

fn families() -> Vec<&'static str> {
    let mut result = Vec::new();
    for theme in crate::themes::ALL {
        if !result.contains(&theme.family) { result.push(theme.family); }
    }
    result.sort_unstable();
    result
}

fn matches(panel: &BrowserPanel) -> Vec<&'static crate::themes::Theme> {
    let Some(catalog) = &panel.themes else { return Vec::new(); };
    let query = panel.search.text().to_lowercase();
    let terms: Vec<&str> = query.split_whitespace().collect();
    crate::themes::ALL.iter().filter(|theme| {
        if catalog.family.is_some_and(|family| theme.family != family)
            || catalog.tone == Tone::Dark && !theme.dark
            || catalog.tone == Tone::Light && theme.dark
            || catalog.favorites_only && !panel.theme_favorites.contains(&theme.id) {
            return false;
        }
        let text = format!("{:02} {} {}", theme.id, theme.name, theme.family).to_lowercase();
        terms.iter().all(|term| text.contains(term))
    }).collect()
}

impl App {
    /// Opening the catalog grants no page access to preferences. The only save
    /// path is a native Apply action against the editor's original revision.
    pub fn show_theme_catalog(&mut self) {
        if self.theme_catalog_open() { return; }
        if let Err(error) = self.refresh_profile() { self.profile_error(error); return; }
        // Refresh adopts peer changes without replacing a suspended editor's
        // token. A nested catalog must never turn that stale draft into a new
        // owner of the current profile.
        if self.browser_panel.as_ref().is_some_and(|panel| matches!(panel.kind, PanelKind::Settings))
            && !self.guard_profile_panel() { return; }
        let previous = if self.browser_panel.as_ref().is_some_and(|panel| matches!(panel.kind, PanelKind::Settings)) {
            self.browser_panel.take()
        } else { None };
        let settings = &self.profile.data().settings;
        let mut panel = BrowserPanel::new(PanelKind::Themes, Action::SearchField);
        panel.theme_id = previous.as_ref().map_or(settings.theme_id, |draft| draft.theme_id);
        panel.dark_mode = crate::themes::get(panel.theme_id).dark;
        panel.theme_favorites = previous.as_ref().map_or_else(|| settings.theme_favorites.clone(), |draft| draft.theme_favorites.clone());
        panel.theme_decorations = previous.as_ref().map_or(settings.theme_decorations, |draft| draft.theme_decorations);
        panel.theme_light_level = settings.theme_light_level;
        panel.themes = Some(Catalog::new());
        panel.return_panel = previous.map(Box::new);
        if let Some(problem) = self.profile.problem() { panel.error = problem.to_owned(); }
        self.begin_browser_panel(panel);
    }

    pub(super) fn theme_catalog_open(&self) -> bool {
        self.browser_panel.as_ref().is_some_and(|panel| matches!(panel.kind, PanelKind::Themes))
    }

    pub(in crate::app) fn theme_preview_id(&self) -> Option<u16> {
        self.browser_panel.as_ref().filter(|panel| matches!(panel.kind, PanelKind::Themes))
            .map(|panel| panel.theme_id)
    }

    pub(in crate::app) fn theme_preview_light_level(&self) -> Option<u8> {
        self.browser_panel.as_ref().filter(|panel| matches!(panel.kind, PanelKind::Themes))
            .map(|panel| panel.theme_light_level)
    }

    pub(in crate::app) fn theme_preview_decorations(&self) -> Option<bool> {
        self.browser_panel.as_ref().filter(|panel| matches!(panel.kind, PanelKind::Themes))
            .map(|panel| panel.theme_decorations)
    }

    fn theme_footer_columns(&self) -> i32 {
        let margin = 20.min((self.width / 8).max(0));
        ((self.width - margin * 2 + 8) / 112).clamp(1, 4)
    }

    pub(super) fn theme_footer_height(&self) -> i32 {
        let columns = self.theme_footer_columns();
        ((4 + columns - 1) / columns) * 40 + 14
    }

    pub(super) fn theme_content_height(&self) -> i32 {
        let Some(panel) = &self.browser_panel else { return 0; };
        if panel.themes.as_ref().is_some_and(|catalog| catalog.full_preview) { return 0; }
        let layout = Layout::new(self.browser_body().w, has_dimmer(panel));
        let rows = (matches(panel).len() as i32 + layout.columns - 1) / layout.columns;
        layout.grid_y + rows.max(1) * (CARD_HEIGHT + CARD_GAP)
    }

    pub(super) fn theme_controls(&self, body: Rect, panel: &BrowserPanel) -> Vec<Control> {
        let Some(catalog) = &panel.themes else { return Vec::new(); };
        let mut controls = vec![Control { action: Action::Close,
            rect: Rect { x: (self.width - 52).max(0), y: self.chrome_bottom() + 12, w: 32, h: 32 },
            label: "Close", enabled: true }];
        let mut add = |action, rect, label| controls.push(Control { action, rect, label, enabled: true });
        if !catalog.full_preview {
            let layout = Layout::new(body.w, has_dimmer(panel));
            let top = body.y - panel.scroll;
            add(Action::SearchField, Rect { x: body.x, y: top + 24, w: body.w, h: 34 }, "Search themes");
            let family_width = if layout.wide { (body.w / 2 - 12).min(380) } else { body.w };
            add(Action::Theme(Command::FamilyPrevious), Rect { x: body.x, y: top + layout.family_y, w: 32.min(family_width), h: 32 }, "<");
            add(Action::Theme(Command::FamilyNext), Rect { x: body.x + 38, y: top + layout.family_y, w: (family_width - 38).max(1), h: 32 },
                catalog.family.unwrap_or("All families"));
            let tone_left = if layout.wide { body.x + body.w / 2 } else { body.x };
            let tone_width = if layout.wide { body.w - body.w / 2 } else { body.w };
            let cell = ((tone_width - 12) / 3).max(1);
            for (index, (tone, label)) in [(Tone::All, "All colors"), (Tone::Dark, "Dark"), (Tone::Light, "Light")].into_iter().enumerate() {
                add(Action::Theme(Command::Tone(tone)), Rect { x: tone_left + index as i32 * (cell + 6), y: top + layout.tone_y, w: cell, h: 32 }, label);
            }
            let option_width = ((body.w - 8) / 2).clamp(1, 190);
            add(Action::Theme(Command::FavoritesOnly), Rect { x: body.x, y: top + layout.options_y, w: option_width, h: 34 },
                if catalog.favorites_only { "Favorites only: on" } else { "Favorites only: off" });
            add(Action::Theme(Command::Artwork), Rect { x: body.x + option_width + 8, y: top + layout.options_y, w: option_width, h: 34 },
                if panel.theme_decorations { "Theme artwork: on" } else { "Theme artwork: off" });
            if has_dimmer(panel) {
                let (down, up) = dimmer_buttons(body, top, layout);
                add(Action::Theme(Command::LightsDown), down, "Dim");
                add(Action::Theme(Command::LightsUp), up, "Brighten");
            }
            for (index, theme) in matches(panel).into_iter().enumerate() {
                let rect = layout.card(body, panel.scroll, index);
                add(Action::Theme(Command::Choose(theme.id)), Rect { h: CARD_HEIGHT - 38, ..rect }, theme.name);
                add(Action::Theme(Command::Favorite(theme.id)), Rect { x: rect.x + 8, y: rect.y + CARD_HEIGHT - 32, w: (rect.w - 16).min(120).max(1), h: 26 },
                    if panel.theme_favorites.contains(&theme.id) { "Saved favorite" } else { "Add favorite" });
            }
        }
        let columns = self.theme_footer_columns();
        let width = ((body.w - (columns - 1) * 8) / columns).max(1);
        let top = self.content_bottom() - self.theme_footer_height() + 7;
        for (index, (action, label)) in [
            (Action::Theme(Command::Apply), "Apply theme"),
            (Action::Theme(Command::Preview), if catalog.full_preview { "Back to catalog" } else { "Full preview" }),
            (Action::Theme(Command::Revert), "Revert preview"),
            (Action::Cancel, "Cancel"),
        ].into_iter().enumerate() {
            let index = index as i32;
            add(action, Rect { x: body.x + index % columns * (width + 8), y: top + index / columns * 40, w: width, h: 34 }, label);
        }
        // A dimmer button that reached its end stays in place but is not offered.
        for control in &mut controls {
            match control.action {
                Action::Theme(Command::LightsDown) => control.enabled = panel.theme_light_level > 0,
                Action::Theme(Command::LightsUp) => control.enabled = panel.theme_light_level < crate::themes::LIGHT_LEVEL_MAX,
                _ => {}
            }
        }
        controls
    }

    pub(super) fn theme_focus_order(&self) -> Vec<Action> {
        self.browser_controls().into_iter().filter(|control| control.enabled && control.action != Action::Close)
            .map(|control| control.action).chain(std::iter::once(Action::Close)).collect()
    }

    pub(super) fn sync_theme_catalog(&mut self) {
        let Some(panel) = self.browser_panel.as_mut().filter(|panel| matches!(panel.kind, PanelKind::Themes)) else { return; };
        let query = panel.search.text();
        if let Some(catalog) = &mut panel.themes {
            if catalog.query != query {
                catalog.query = query;
                panel.scroll = 0;
                panel.pressed = None;
                panel.hover = None;
            }
        }
    }

    pub(super) fn activate_theme_control(&mut self, command: Command) {
        if !self.theme_catalog_open() { return; }
        if command == Command::Apply { self.apply_theme_catalog(); return; }
        if command == Command::Revert {
            let settings = &self.profile.data().settings;
            if let Some(panel) = &mut self.browser_panel {
                panel.theme_id = settings.theme_id;
                panel.theme_favorites = settings.theme_favorites.clone();
                panel.theme_decorations = settings.theme_decorations;
                panel.theme_light_level = settings.theme_light_level;
            }
            return;
        }
        let panel = self.browser_panel.as_mut().unwrap();
        let catalog = panel.themes.as_mut().unwrap();
        match command {
            Command::Choose(id) => {
                if crate::themes::find(id).is_some() { panel.theme_id = id; }
            }
            Command::Favorite(id) => {
                if crate::themes::find(id).is_some() {
                    if panel.theme_favorites.contains(&id) { panel.theme_favorites.retain(|favorite| *favorite != id); }
                    else { panel.theme_favorites.push(id); panel.theme_favorites.sort_unstable(); }
                    // Removing the focused item from the favorites-only view
                    // leaves focus on a visible filter instead of a dead row.
                    if catalog.favorites_only { panel.focus = Action::Theme(Command::FavoritesOnly); }
                }
            }
            Command::FamilyPrevious | Command::FamilyNext => {
                let families = families();
                let current = catalog.family.and_then(|family| families.iter().position(|value| *value == family)).map_or(0, |index| index + 1);
                let count = families.len() + 1;
                let next = if command == Command::FamilyPrevious { (current + count - 1) % count } else { (current + 1) % count };
                catalog.family = next.checked_sub(1).map(|index| families[index]);
                panel.scroll = 0;
            }
            Command::Tone(tone) => { catalog.tone = tone; panel.scroll = 0; }
            Command::FavoritesOnly => { catalog.favorites_only = !catalog.favorites_only; panel.scroll = 0; }
            Command::Artwork => panel.theme_decorations = !panel.theme_decorations,
            Command::LightsDown | Command::LightsUp => {
                let step = crate::themes::LIGHT_LEVEL_STEP;
                panel.theme_light_level = if command == Command::LightsDown { panel.theme_light_level.saturating_sub(step) }
                    else { panel.theme_light_level.saturating_add(step).min(crate::themes::LIGHT_LEVEL_MAX) };
                // A button that reached its end is no longer a control; focus
                // moves to the other one instead of being lost.
                if panel.theme_light_level == 0 { panel.focus = Action::Theme(Command::LightsUp); }
                if panel.theme_light_level == crate::themes::LIGHT_LEVEL_MAX { panel.focus = Action::Theme(Command::LightsDown); }
            }
            Command::Preview => {
                catalog.full_preview = !catalog.full_preview;
                panel.scroll = 0;
                panel.focus = Action::Theme(Command::Preview);
            }
            Command::Apply | Command::Revert => {},
        }
    }

    fn apply_theme_catalog(&mut self) {
        if !self.guard_profile_panel() { return; }
        let Some(panel) = self.browser_panel.as_ref().filter(|panel| matches!(panel.kind, PanelKind::Themes)) else { return; };
        let editor_revision = panel.profile_revision;
        let theme = crate::themes::get(panel.theme_id);
        let mut data = self.profile.data().clone();
        data.settings.theme_id = theme.id;
        data.settings.dark_mode = theme.dark;
        data.settings.theme_favorites = panel.theme_favorites.clone();
        data.settings.theme_decorations = panel.theme_decorations;
        data.settings.theme_light_level = panel.theme_light_level;
        if let Err(error) = self.save_profile_editor(data) { self.profile_error(error); return; }
        let settings = &self.profile.data().settings;
        let revision = self.profile.revision();
        if let Some(previous) = self.browser_panel.as_mut().and_then(|panel| panel.return_panel.as_deref_mut()) {
            // Our successful theme-only write advances the suspended Settings
            // editor without discarding or publishing its other staged values.
            if previous.profile_revision == editor_revision {
                previous.profile_revision = Some(revision);
            }
            previous.theme_id = settings.theme_id;
            previous.theme_favorites = settings.theme_favorites.clone();
            previous.theme_decorations = settings.theme_decorations;
            previous.dark_mode = settings.dark_mode;
        }
        self.leave_browser_panel();
        self.status = format!("Theme {:02}: {} applied.", theme.id, theme.name);
        self.failed = false;
        self.refresh_theme_home();
    }

    pub(super) fn theme_catalog_key(&mut self, key: u32, ctrl: bool, shift: bool, alt: bool) -> Option<PlatformAction> {
        let panel = self.browser_panel.as_ref().filter(|panel| matches!(panel.kind, PanelKind::Themes))?;
        if alt { return None; }
        if ctrl && key == 0x46 {
            let panel = self.browser_panel.as_mut().unwrap();
            panel.themes.as_mut().unwrap().full_preview = false;
            panel.focus = Action::SearchField;
            panel.search.select_all();
            panel.scroll = 0;
            self.sync_browser_panel();
            return Some(PlatformAction::None);
        }
        if ctrl && key == 0x0d { self.apply_theme_catalog(); return Some(PlatformAction::None); }
        if ctrl { return None; }
        if key == 0x1b && panel.themes.as_ref().unwrap().full_preview {
            self.activate_theme_control(Command::Preview);
            self.sync_browser_panel();
            return Some(PlatformAction::None);
        }
        if panel.focus == Action::SearchField && key == 0x0d {
            if let Some(theme) = matches(panel).first() {
                let id = theme.id;
                self.activate_theme_control(Command::Choose(id));
                self.browser_panel.as_mut().unwrap().focus = Action::Theme(Command::Choose(id));
                self.ensure_browser_focus_visible();
            }
            return Some(PlatformAction::None);
        }
        if matches!(panel.focus, Action::Theme(Command::FamilyPrevious | Command::FamilyNext)) && matches!(key, 0x25 | 0x27) {
            self.activate_theme_control(if key == 0x25 { Command::FamilyPrevious } else { Command::FamilyNext });
            self.sync_browser_panel();
            return Some(PlatformAction::None);
        }
        // On either dimmer button the arrow keys move the level like a slider.
        if matches!(panel.focus, Action::Theme(Command::LightsDown | Command::LightsUp)) && matches!(key, 0x25 | 0x27) {
            self.activate_theme_control(if key == 0x25 { Command::LightsDown } else { Command::LightsUp });
            self.sync_browser_panel();
            return Some(PlatformAction::None);
        }
        if let Action::Theme(Command::Choose(id) | Command::Favorite(id)) = panel.focus {
            let themes = matches(panel);
            let columns = Layout::new(self.browser_body().w, false).columns as usize;
            let index = themes.iter().position(|theme| theme.id == id).unwrap_or(0);
            let page = (self.browser_body().h / (CARD_HEIGHT + CARD_GAP)).max(1) as usize * columns;
            let next = match key {
                0x25 => Some(index.saturating_sub(1)),
                0x27 => Some(index + 1),
                0x26 => Some(index.saturating_sub(columns)),
                0x28 => Some(index + columns),
                0x24 => Some(0),
                0x23 => Some(themes.len().saturating_sub(1)),
                0x21 => Some(index.saturating_sub(page)),
                0x22 => Some(index + page),
                _ => None,
            };
            if let Some(next) = next.filter(|_| !themes.is_empty()) {
                let id = themes[next.min(themes.len() - 1)].id;
                self.activate_theme_control(Command::Choose(id));
                self.browser_panel.as_mut().unwrap().focus = Action::Theme(Command::Choose(id));
                self.ensure_browser_focus_visible();
                return Some(PlatformAction::None);
            }
            if key == 0x46 && !shift {
                self.activate_theme_control(Command::Favorite(id));
                self.sync_browser_panel();
                return Some(PlatformAction::None);
            }
        }
        if panel.platform_editor().is_none() && matches!(key, 0x21 | 0x22) {
            let body = self.browser_body();
            let max = (self.theme_content_height() - body.h).max(0);
            let panel = self.browser_panel.as_mut().unwrap();
            panel.scroll = (panel.scroll + if key == 0x21 { -body.h } else { body.h }).clamp(0, max);
            return Some(PlatformAction::None);
        }
        None
    }

    pub(super) fn draw_theme_catalog(&self, canvas: &mut Canvas) {
        let Some(panel) = &self.browser_panel else { return; };
        let Some(catalog) = &panel.themes else { return; };
        let theme = crate::themes::get(panel.theme_id);
        let palette = self.browser_palette();
        let body = self.browser_body();
        let panel_clip = crate::paint::ClipRect::new(0, self.chrome_bottom(), self.width, (self.content_bottom() - self.chrome_bottom()).max(0));
        let body_clip = crate::paint::ClipRect::new(body.x, body.y, body.w, body.h);
        canvas.set_clip(Some(panel_clip));
        canvas.fill_rect(0, self.chrome_bottom(), self.width, self.content_bottom() - self.chrome_bottom(), palette.background);
        canvas.fill_rect(0, self.chrome_bottom(), self.width, self.browser_header_height() - 4, palette.panel);
        canvas.fill_rect(0, self.content_bottom() - self.theme_footer_height(), self.width, self.theme_footer_height(), palette.panel);
        canvas.text(body.x, self.chrome_bottom() + 18,
            &canvas.fit_text(if catalog.full_preview { "Theme preview" } else { "Theme catalog" }, (self.width - body.x - 65).max(0), 2), 2, palette.foreground);
        let message = if !panel.error.is_empty() { panel.error.clone() }
            else { format!("Previewing {:02} {}. Apply saves; Cancel restores your saved theme.", theme.id, theme.name) };
        if self.browser_header_height() >= PANEL_HEADER {
            canvas.text(body.x, self.chrome_bottom() + 43, &canvas.fit_text(&message, body.w, 1), 1,
                if panel.error.is_empty() { palette.muted } else { palette.error });
        }
        canvas.set_clip(Some(body_clip));
        if catalog.full_preview {
            paint_home_preview(canvas, body, theme, panel.theme_decorations, true);
        } else {
            let layout = Layout::new(body.w, has_dimmer(panel));
            let top = body.y - panel.scroll;
            if has_dimmer(panel) {
                // The level stands between the two buttons, over a track whose
                // filled part is the level.
                let (down, up) = dimmer_buttons(body, top, layout);
                let (left, right) = (down.x + down.w + 8, up.x - 8);
                let label = format!("Lights {}%", panel.theme_light_level);
                canvas.text(left, down.y + 5, &canvas.fit_text(&label, (right - left).max(0), 1), 1, palette.foreground);
                let filled = (right - left).max(0) * i32::from(panel.theme_light_level) / i32::from(crate::themes::LIGHT_LEVEL_MAX);
                ui::rounded_rect(canvas, (left, down.y + 24, (right - left).max(0), 4), 2.0, palette.border);
                ui::rounded_rect(canvas, (left, down.y + 24, filled, 4), 2.0, palette.accent);
            }
            canvas.text(body.x, top + 7, "Search by name, family or number", 1, palette.muted);
            canvas.text(body.x, top + 67, "Theme family (use < or click to cycle)", 1, palette.muted);
            if !layout.wide { canvas.text(body.x, top + 115, "Color scheme", 1, palette.muted); }
            let matching = matches(panel);
            canvas.text(body.x, top + layout.hint_y,
                &canvas.fit_text(&format!("{} of {} themes  |  Arrow keys browse; F adds a favorite; Ctrl+F searches.", matching.len(), crate::themes::ALL.len()), body.w, 1), 1, palette.muted);
            if matching.is_empty() {
                canvas.text(body.x + 12, top + layout.grid_y + 28,
                    &canvas.fit_text("No matching themes. Clear the search or change the filters.", (body.w - 24).max(0), 1), 1, palette.foreground);
            }
            for (index, entry) in matching.into_iter().enumerate() {
                let rect = layout.card(body, panel.scroll, index);
                if rect.y + rect.h <= body.y || rect.y >= body.y + body.h { continue; }
                let selected = entry.id == panel.theme_id;
                let action = Action::Theme(Command::Choose(entry.id));
                ui::rounded_rect(canvas, rect.tuple(), 9.0, if selected { palette.selected } else { palette.panel });
                ui::rounded_border(canvas, rect.tuple(), 9.0, if selected || panel.focus == action { 2.0 } else { 1.0 },
                    if selected || panel.focus == action || panel.hover == Some(action) { palette.accent } else { palette.border });
                paint_window_preview(canvas, Rect { x: rect.x + 8, y: rect.y + 8, w: (rect.w - 16).max(1), h: 128 }, entry, panel.theme_decorations);
                canvas.text(rect.x + 10, rect.y + 150,
                    &canvas.fit_text(&format!("{:02}  {}", entry.id, entry.name), (rect.w - 20).max(0), 2), 2, palette.foreground);
                canvas.text(rect.x + 10, rect.y + 173,
                    &canvas.fit_text(&format!("{} / {}", entry.family, if entry.dark { "Dark" } else { "Light" }), (rect.w - 20).max(0), 1), 1, palette.muted);
                if selected {
                    canvas.text(rect.x + (rect.w - 82).max(8), rect.y + 201, "Previewing", 1, palette.foreground);
                }
            }
        }
        for control in self.theme_controls(body, panel) {
            if matches!(control.action, Action::Theme(Command::Choose(_))) { continue; }
            if self.browser_body_action(control.action) && (control.rect.y + control.rect.h <= body.y || control.rect.y >= body.y + body.h) { continue; }
            canvas.set_clip(Some(if self.browser_body_action(control.action) { body_clip } else { panel_clip }));
            let focused = panel.focus == control.action;
            let hovered = panel.hover == Some(control.action);
            if control.action == Action::SearchField {
                field_themed(canvas, &panel.search, control.rect.tuple(), focused, palette);
            } else {
                panel_button(canvas, &control, focused, hovered, panel.pressed == Some(control.action) && hovered, palette);
                let checked = match control.action {
                    Action::Theme(Command::Tone(tone)) => tone == catalog.tone,
                    Action::Theme(Command::FavoritesOnly) => catalog.favorites_only,
                    Action::Theme(Command::Artwork) => panel.theme_decorations,
                    Action::Theme(Command::Favorite(id)) => panel.theme_favorites.contains(&id),
                    _ => false,
                };
                if checked {
                    canvas.fill_rect(control.rect.x + 6, control.rect.y + control.rect.h - 4, (control.rect.w - 12).max(0), 2, palette.accent);
                }
            }
        }
        let height = self.theme_content_height();
        if height > body.h {
            canvas.set_clip(Some(panel_clip));
            let thumb = (body.h * body.h / height).max(12).min(body.h);
            let y = body.y + (body.h - thumb) * panel.scroll / (height - body.h);
            ui::rounded_rect(canvas, (body.x + body.w + 7, body.y, 4, body.h), 2.0, palette.border);
            ui::rounded_rect(canvas, (body.x + body.w + 7, y, 4, thumb), 2.0, palette.accent);
        }
        canvas.set_clip(None);
    }
}

fn logo(canvas: &mut Canvas, rect: Rect) {
    static LOGO: std::sync::OnceLock<Option<crate::image::Bitmap>> = std::sync::OnceLock::new();
    if let Some(bitmap) = LOGO.get_or_init(|| crate::image::decode(include_bytes!("../assets/chezcat-icon.png")).ok()) {
        canvas.image(rect.x, rect.y, rect.w, rect.h, bitmap);
    }
}

fn paint_home_preview(canvas: &mut Canvas, rect: Rect, theme: &crate::themes::Theme, artwork: bool, large: bool) {
    if rect.w <= 0 || rect.h <= 0 { return; }
    let previous = canvas.clip();
    canvas.set_clip(Some(previous.intersect(crate::paint::ClipRect::new(rect.x, rect.y, rect.w, rect.h))));
    crate::theme_art::paint_preview(canvas, rect.tuple(), theme, artwork);
    let center = rect.x + rect.w / 2;
    if large {
        let content_width = (rect.w - 24).clamp(1, 660);
        let content_height = 248.min(rect.h);
        let top = rect.y + ((rect.h - content_height) / 3).max(0);
        ui::rounded_rect(canvas, (center - content_width / 2, top, content_width, content_height), 14.0, theme.palette.background);
        logo(canvas, Rect { x: center - 34, y: top + 12, w: 68, h: 68 });
        let title = canvas.fit_text("Make yourself at home.", (content_width - 28).max(0), 3);
        canvas.text(center - canvas.text_width(&title, 3) / 2, top + 104, &title, 3, theme.page_text);
        let subtitle = canvas.fit_text("A little curiosity. A world to explore.", (content_width - 28).max(0), 1);
        canvas.text(center - canvas.text_width(&subtitle, 1) / 2, top + 143, &subtitle, 1, theme.page_text);
        let width = (content_width - 44).min(470).max(1);
        let input = (width - 60).max(1);
        ui::rounded_rect(canvas, (center - width / 2, top + 177, input, 36), 8.0, theme.palette.panel);
        ui::rounded_border(canvas, (center - width / 2, top + 177, input, 36), 8.0, 1.0, theme.palette.border);
        canvas.text(center - width / 2 + 10, top + 190, &canvas.fit_text("Search or enter an address", (input - 20).max(0), 1), 1, theme.field_text);
        ui::rounded_rect(canvas, (center - width / 2 + input + 8, top + 177, 52, 36), 8.0, theme.palette.accent);
        canvas.text(center - width / 2 + input + 24, top + 190, "Go", 1, theme.accent_text);
        let caption = canvas.fit_text(&format!("{:02}  {}  /  {}", theme.id, theme.name, theme.tab_style.as_str()), (rect.w - 24).max(0), 1);
        canvas.text(rect.x + 12, rect.y + rect.h - 20, &caption, 1, theme.page_text);
    } else {
        let top = rect.y + (rect.h - 46).max(0) / 3;
        logo(canvas, Rect { x: center - 10, y: top, w: 20, h: 20 });
        let label = canvas.fit_text("Make yourself at home.", (rect.w - 18).max(0), 1);
        canvas.text(center - canvas.text_width(&label, 1) / 2, top + 27, &label, 1, theme.page_text);
        ui::rounded_rect(canvas, (center - rect.w / 4, top + 43, rect.w / 2, 9), 3.0, theme.palette.panel);
    }
    canvas.set_clip(Some(previous));
}

fn paint_window_preview(canvas: &mut Canvas, rect: Rect, theme: &crate::themes::Theme, artwork: bool) {
    let previous = canvas.clip();
    canvas.set_clip(Some(previous.intersect(crate::paint::ClipRect::new(rect.x, rect.y, rect.w, rect.h))));
    let palette = theme.palette;
    ui::rounded_rect(canvas, rect.tuple(), 6.0, palette.chrome);
    let tab_width = (rect.w / 3).clamp(28, 120);
    let radius = (theme.tab_style.radius() * 0.5).min(8.0);
    if theme.tab_style == crate::themes::TabStyle::RoundedSmoked {
        ui::smoked_tab(canvas, (rect.x + 5, rect.y + 5, tab_width, 16), radius,
            palette.chrome_hover, palette.chrome_border, true);
    } else {
        ui::rounded_rect(canvas, (rect.x + 5, rect.y + 5, tab_width, 16), radius, palette.chrome_hover);
    }
    canvas.text(rect.x + 11, rect.y + 9, &canvas.fit_text("ChezCat", tab_width - 15, 1), 1, palette.chrome_text);
    ui::icon(canvas, Icon::Plus, rect.x + tab_width + 10, rect.y + 8, 10, palette.chrome_text, palette.chrome_accent);
    ui::icon(canvas, Icon::Back, rect.x + 7, rect.y + 27, 10, palette.chrome_text, palette.chrome_accent);
    ui::rounded_rect(canvas, (rect.x + 27, rect.y + 25, (rect.w - 54).max(1), 14), 5.0, palette.chrome_hover);
    canvas.text(rect.x + 33, rect.y + 29, &canvas.fit_text("about:home", (rect.w - 68).max(0), 1), 1, palette.chrome_text);
    ui::icon(canvas, Icon::Menu, rect.x + rect.w - 18, rect.y + 27, 10, palette.chrome_text, palette.chrome_accent);
    paint_home_preview(canvas, Rect { x: rect.x, y: rect.y + 43, w: rect.w, h: (rect.h - 43).max(1) }, theme, artwork, false);
    ui::rounded_border(canvas, rect.tuple(), 6.0, 1.0, palette.chrome_border);
    canvas.set_clip(Some(previous));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct ProfileFolder(PathBuf);
    impl ProfileFolder {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!("chezcat-theme-catalog-{}-{}",
                std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn profile(&self) -> PathBuf { self.0.join("profile.txt") }
    }
    impl Drop for ProfileFolder {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    fn click(app: &mut App, action: Action) {
        app.browser_panel.as_mut().unwrap().focus = action;
        app.ensure_browser_focus_visible();
        let control = app.browser_controls().into_iter().find(|control| control.action == action).unwrap();
        let (x, y) = (control.rect.x + control.rect.w / 2, control.rect.y + control.rect.h / 2);
        assert_eq!(app.browser_action_at(x, y), Some(action), "native hit for {action:?}");
        app.pointer_down(x, y, false);
        app.pointer_up(x, y);
    }

    fn command(app: &mut App, command: Command) { click(app, Action::Theme(command)); }

    fn query(app: &mut App, value: &str) {
        app.key(0x46, true, false, false);
        app.paste(value);
    }

    fn shot(app: &App, name: &str) {
        use std::io::Write;
        let Some(folder) = std::env::var_os("CHEZCAT_NATIVE_SHOTS") else { return; };
        let folder = PathBuf::from(folder);
        std::fs::create_dir_all(&folder).unwrap();
        let canvas = app.draw();
        let mut file = std::io::BufWriter::new(std::fs::File::create(folder.join(name)).unwrap());
        write!(file, "P6\n{} {}\n255\n", canvas.width, canvas.height).unwrap();
        for pixel in canvas.pixels {
            file.write_all(&[(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8]).unwrap();
        }
    }

    #[test]
    fn native_theme_preview_revert_and_cancel_do_not_write_or_navigate() {
        let mut app = App::new();
        app.resize(1000, 760);
        let saved = app.profile.data().clone();
        let page = (app.location.display(), app.raw.clone(), app.history.len(), app.script_epoch);
        app.show_theme_catalog();
        command(&mut app, Command::Choose(7));
        assert_eq!(app.theme_preview_id(), Some(7));
        assert_eq!(app.browser_palette().chrome, crate::themes::get(7).palette.chrome);
        command(&mut app, Command::Favorite(7));
        command(&mut app, Command::Artwork);
        assert_eq!(app.profile.data(), &saved);
        command(&mut app, Command::Revert);
        assert_eq!(app.theme_preview_id(), Some(saved.settings.theme_id));
        assert_eq!(app.browser_panel.as_ref().unwrap().theme_favorites, saved.settings.theme_favorites);
        assert_eq!(app.theme_preview_decorations(), Some(saved.settings.theme_decorations));
        command(&mut app, Command::Choose(38));
        command(&mut app, Command::Preview);
        assert!(app.browser_panel.as_ref().unwrap().themes.as_ref().unwrap().full_preview);
        shot(&app, "theme-38-full-preview.ppm");
        app.key(0x1b, false, false, false);
        assert!(app.theme_catalog_open());
        app.key(0x1b, false, false, false);
        assert!(!app.theme_catalog_open());
        assert_eq!(app.theme_preview_id(), None);
        assert_eq!(app.profile.data(), &saved);
        assert_eq!((app.location.display(), app.raw.clone(), app.history.len(), app.script_epoch), page);
    }

    fn dimmer(app: &App, command: Command) -> Option<Control> {
        app.browser_controls().into_iter().find(|control| control.action == Action::Theme(command))
    }

    #[test]
    fn native_theme_dimmer_is_offered_only_for_lights_previews_and_saves_on_apply() {
        use crate::themes::{LIGHT_LEVEL_DEFAULT, LIGHT_LEVEL_MAX, LIGHT_LEVEL_STEP};
        let mut app = App::new();
        app.resize(1000, 760);
        let saved = app.profile.data().clone();
        assert_eq!((saved.settings.theme_id, saved.settings.theme_light_level), (79, LIGHT_LEVEL_DEFAULT));
        app.show_theme_catalog();
        assert_eq!(app.theme_light_level(), LIGHT_LEVEL_DEFAULT);
        let (down, artwork) = (dimmer(&app, Command::LightsDown).unwrap(), dimmer(&app, Command::Artwork).unwrap());
        assert_eq!(down.rect.y, artwork.rect.y, "a wide catalog has the dimmer beside the options");
        assert!(down.rect.x >= artwork.rect.x + artwork.rect.w);
        // A preview changes the running strip and writes nothing.
        command(&mut app, Command::LightsDown);
        assert_eq!(app.theme_light_level(), LIGHT_LEVEL_DEFAULT - LIGHT_LEVEL_STEP);
        assert_eq!(app.profile.data(), &saved);
        while app.theme_light_level() > 0 { command(&mut app, Command::LightsDown); }
        assert!(!dimmer(&app, Command::LightsDown).unwrap().enabled, "the lights cannot go below off");
        assert_eq!(app.browser_panel.as_ref().unwrap().focus, Action::Theme(Command::LightsUp), "focus leaves a button that reached its end");
        // The arrow keys move the level from either button.
        for _ in 0..8 { app.key(0x27, false, false, false); }
        assert_eq!(app.theme_light_level(), LIGHT_LEVEL_MAX);
        assert!(!dimmer(&app, Command::LightsUp).unwrap().enabled);
        assert_eq!(app.browser_panel.as_ref().unwrap().focus, Action::Theme(Command::LightsDown));
        app.key(0x25, false, false, false);
        assert_eq!(app.theme_light_level(), LIGHT_LEVEL_MAX - LIGHT_LEVEL_STEP);
        shot(&app, "theme-79-dimmer.ppm");
        // No dimmer without lights to dim: artwork off, or a theme without lights.
        command(&mut app, Command::Artwork);
        assert!(dimmer(&app, Command::LightsDown).is_none() && dimmer(&app, Command::LightsUp).is_none());
        command(&mut app, Command::Artwork);
        assert!(dimmer(&app, Command::LightsDown).is_some());
        command(&mut app, Command::Choose(1));
        assert!(crate::themes::get(1).decoration.lights.colors().is_empty());
        assert!(dimmer(&app, Command::LightsDown).is_none() && dimmer(&app, Command::LightsUp).is_none());
        command(&mut app, Command::Revert);
        assert_eq!((app.theme_preview_id(), app.theme_light_level()), (Some(79), LIGHT_LEVEL_DEFAULT));
        assert_eq!(app.profile.data(), &saved);
        command(&mut app, Command::LightsUp);
        command(&mut app, Command::Apply);
        assert!(!app.theme_catalog_open());
        assert_eq!(app.profile.data().settings.theme_light_level, LIGHT_LEVEL_DEFAULT + LIGHT_LEVEL_STEP);
        assert_eq!(app.theme_light_level(), LIGHT_LEVEL_DEFAULT + LIGHT_LEVEL_STEP);
        let mut expected = saved.clone();
        expected.settings.theme_light_level = LIGHT_LEVEL_DEFAULT + LIGHT_LEVEL_STEP;
        assert_eq!(app.profile.data(), &expected, "only the light level changed");
    }

    #[test]
    fn native_theme_dimmer_stands_below_the_options_in_a_narrow_catalog() {
        let mut app = App::new();
        app.resize(390, 620);
        app.show_theme_catalog();
        let body = app.browser_body();
        assert!(body.w < DIMMER_BESIDE);
        let first = |app: &App| app.browser_controls().into_iter()
            .find(|control| matches!(control.action, Action::Theme(Command::Choose(_)))).unwrap().rect.y;
        let (down, up, artwork) = (dimmer(&app, Command::LightsDown).unwrap(), dimmer(&app, Command::LightsUp).unwrap(),
            dimmer(&app, Command::Artwork).unwrap());
        assert_eq!(down.rect.y, artwork.rect.y + 42);
        assert!(down.rect.x >= body.x && up.rect.x + up.rect.w <= body.x + body.w && down.rect.x + down.rect.w < up.rect.x);
        let with_dimmer = first(&app);
        assert!(with_dimmer >= down.rect.y + down.rect.h, "the grid begins below the dimmer");
        let height = app.theme_content_height();
        shot(&app, "theme-79-dimmer-narrow.ppm");
        command(&mut app, Command::Artwork);
        assert_eq!(first(&app), with_dimmer - 42, "the grid moves up when the dimmer leaves");
        assert_eq!(app.theme_content_height(), height - 42);
    }

    #[test]
    fn native_theme_search_filters_favorites_and_keyboard_reach_all_presets() {
        let mut app = App::new();
        app.resize(900, 740);
        app.show_theme_catalog();
        assert_eq!(matches(app.browser_panel.as_ref().unwrap()).len(), 100);
        query(&mut app, "midnight string");
        assert_eq!(matches(app.browser_panel.as_ref().unwrap()).iter().map(|theme| theme.id).collect::<Vec<_>>(), vec![79]);
        app.key(0x0d, false, false, false);
        assert_eq!(app.theme_preview_id(), Some(79));
        app.key(0x46, false, false, false);
        assert!(app.browser_panel.as_ref().unwrap().theme_favorites.contains(&79));
        query(&mut app, "");
        command(&mut app, Command::FavoritesOnly);
        assert_eq!(matches(app.browser_panel.as_ref().unwrap()).iter().map(|theme| theme.id).collect::<Vec<_>>(), vec![79]);
        command(&mut app, Command::FavoritesOnly);
        command(&mut app, Command::Tone(Tone::Light));
        assert!(matches(app.browser_panel.as_ref().unwrap()).iter().all(|theme| !theme.dark));
        command(&mut app, Command::Tone(Tone::All));
        command(&mut app, Command::FamilyNext);
        let family = app.browser_panel.as_ref().unwrap().themes.as_ref().unwrap().family.unwrap();
        assert!(matches(app.browser_panel.as_ref().unwrap()).iter().all(|theme| theme.family == family));
        command(&mut app, Command::FamilyPrevious);
        command(&mut app, Command::Choose(1));
        app.key(0x23, false, false, false);
        assert_eq!(app.theme_preview_id(), Some(100));
        assert!(app.browser_panel.as_ref().unwrap().scroll > 0);
        assert_eq!(app.browser_panel.as_ref().unwrap().focus, Action::Theme(Command::Choose(100)));
        let control = app.browser_controls().into_iter().find(|control| control.action == Action::Theme(Command::Choose(100))).unwrap();
        assert!(control.rect.y >= app.browser_body().y);
        assert!(control.rect.y + control.rect.h <= app.browser_body().y + app.browser_body().h);
        query(&mut app, "no such theme qzxj");
        assert!(matches(app.browser_panel.as_ref().unwrap()).is_empty());
        assert_eq!(app.browser_panel.as_ref().unwrap().scroll, 0);
    }

    #[test]
    fn native_theme_apply_persists_and_preserves_unsaved_parent_settings() {
        let folder = ProfileFolder::new();
        let mut app = App::new();
        app.attach_profile(Store::open(folder.profile()).unwrap());
        app.resize(1000, 760);
        app.show_settings();
        click(&mut app, Action::JavaScript);
        assert!(!app.browser_panel.as_ref().unwrap().javascript);
        click(&mut app, Action::ThemeCatalog);
        command(&mut app, Command::Choose(99));
        command(&mut app, Command::Favorite(99));
        command(&mut app, Command::Artwork);
        command(&mut app, Command::Apply);
        let parent = app.browser_panel.as_ref().unwrap();
        assert!(matches!(parent.kind, PanelKind::Settings));
        assert!(!parent.javascript);
        assert_eq!(parent.theme_id, 99);
        assert_eq!(parent.profile_revision, Some(app.profile.revision()));
        let stored = Store::open(folder.profile()).unwrap();
        assert_eq!(stored.data().settings.theme_id, 99);
        assert!(stored.data().settings.theme_favorites.contains(&99));
        assert!(!stored.data().settings.theme_decorations);
        assert!(stored.data().settings.javascript);
        click(&mut app, Action::Cancel);
        assert_eq!(app.profile.data().settings.theme_id, 99);
        assert!(app.profile.data().settings.javascript);
        app.show_theme_catalog();
        command(&mut app, Command::Choose(37));
        command(&mut app, Command::Apply);
        assert!(app.browser_panel.is_none());
        assert_eq!(Store::open(folder.profile()).unwrap().data().settings.theme_id, 37);
    }

    #[test]
    fn native_theme_stale_apply_preserves_catalog_and_peer_profile() {
        let shared = crate::profile::Shared::default();
        let mut first = App::new();
        let mut peer = App::new();
        first.attach_shared_profile(shared.clone()).unwrap();
        peer.attach_shared_profile(shared.clone()).unwrap();
        first.resize(1000, 760);
        first.show_theme_catalog();
        let revision = first.browser_panel.as_ref().unwrap().profile_revision;
        command(&mut first, Command::Choose(41));
        let mut peer_data = peer.profile.data().clone();
        peer_data.settings.theme_id = 7;
        peer_data.settings.dark_mode = false;
        peer_data.settings.javascript = false;
        peer.profile.save(peer_data.clone()).unwrap();
        assert!(first.refresh_profile().unwrap());
        command(&mut first, Command::Apply);
        let panel = first.browser_panel.as_ref().expect("A stale preview must remain available");
        assert_eq!(panel.theme_id, 41);
        assert_eq!(panel.profile_revision, revision);
        assert!(panel.error.contains("changed"));
        assert_eq!(shared.snapshot().unwrap().data(), &peer_data);
        command(&mut first, Command::Revert);
        assert_eq!(first.theme_preview_id(), Some(7));
        click(&mut first, Action::Cancel);
        assert_eq!(first.browser_palette().chrome, crate::themes::get(7).palette.chrome);
    }

    #[test]
    fn native_theme_nested_catalog_cannot_revive_stale_settings() {
        let shared = crate::profile::Shared::default();
        let mut first = App::new();
        let mut peer = App::new();
        first.attach_shared_profile(shared.clone()).unwrap();
        peer.attach_shared_profile(shared.clone()).unwrap();
        first.resize(1000, 760);
        first.show_settings();
        let revision = first.browser_panel.as_ref().unwrap().profile_revision;
        assert!(first.browser_panel.as_ref().unwrap().javascript);
        let mut peer_data = peer.profile.data().clone();
        peer_data.settings.javascript = false;
        peer.profile.save(peer_data.clone()).unwrap();
        click(&mut first, Action::ThemeCatalog);
        let parent = first.browser_panel.as_ref().unwrap();
        assert!(matches!(parent.kind, PanelKind::Settings));
        assert_eq!(parent.profile_revision, revision);
        assert!(parent.javascript);
        assert!(parent.error.contains("changed"));
        click(&mut first, Action::Apply);
        assert_eq!(shared.snapshot().unwrap().data(), &peer_data);
        assert_eq!(first.browser_panel.as_ref().unwrap().profile_revision, revision);
        click(&mut first, Action::Cancel);
        first.show_theme_catalog();
        command(&mut first, Command::Choose(41));
        command(&mut first, Command::Apply);
        assert_eq!(shared.snapshot().unwrap().data().settings.theme_id, 41);
        assert!(!shared.snapshot().unwrap().data().settings.javascript);
    }

    #[test]
    fn native_theme_quick_preset_uses_selected_theme_instead_of_legacy_dark_flag() {
        let mut app = App::new();
        app.resize(1000, 760);
        let mut legacy = app.profile.data().clone();
        legacy.settings.theme_id = 79;
        legacy.settings.dark_mode = false;
        app.profile.save(legacy).unwrap();
        app.show_appearance_settings();
        assert!(app.browser_panel.as_ref().unwrap().dark_mode);
        click(&mut app, Action::DarkMode);
        assert_eq!(app.browser_panel.as_ref().unwrap().theme_id, 7);
        assert!(!app.browser_panel.as_ref().unwrap().dark_mode);
        assert_eq!(app.profile.data().settings.theme_id, 79);
        click(&mut app, Action::Apply);
        assert_eq!(app.profile.data().settings.theme_id, 7);
        assert!(!app.profile.data().settings.dark_mode);
    }

    #[test]
    fn native_theme_catalog_narrow_layout_and_draw_use_visible_controls() {
        let mut app = App::new();
        app.resize(380, 640);
        app.show_theme_catalog();
        assert_eq!(Layout::new(app.browser_body().w, false).columns, 1);
        query(&mut app, "79");
        command(&mut app, Command::Choose(79));
        shot(&app, "theme-79-narrow-catalog.ppm");
        let draw = app.draw();
        assert_eq!((draw.width, draw.height), (380, 640));
        for control in app.browser_controls().into_iter().filter(|control| !app.browser_body_action(control.action)) {
            assert!(control.rect.x >= 0 && control.rect.x + control.rect.w <= app.width);
            assert!(control.rect.y >= app.chrome_bottom() && control.rect.y + control.rect.h <= app.content_bottom());
        }
        app.resize(1280, 900);
        query(&mut app, "");
        assert_eq!(Layout::new(app.browser_body().w, false).columns, 3);
        shot(&app, "theme-79-wide-catalog.ppm");
        command(&mut app, Command::Preview);
        shot(&app, "theme-79-full-preview.ppm");
        assert!(!app.browser_controls().iter().any(|control| control.action == Action::SearchField));
        app.key(0x46, true, false, false);
        assert_eq!(app.browser_panel.as_ref().unwrap().focus, Action::SearchField);
        assert!(!app.browser_panel.as_ref().unwrap().themes.as_ref().unwrap().full_preview);
    }
}
