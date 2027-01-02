use crate::editor::Editor;
use crate::forms::{Forms, Kind, SelectRow};
use crate::html::{self, Document};
use crate::image::Bitmap;
use crate::layout::{self, Layout, PaintItem};
use page_presentation::shown_page::{texts, PartKind, ShownContent};
#[path = "app_selection_place.rs"]
mod selection_place;
#[path = "app_selection_keys.rs"]
mod selection_keys;
#[path = "app_viewport_reflow.rs"]
mod viewport_reflow;
use crate::loader::{self, Loaded, WaitingDocument};
use crate::navigation::{self, IndicatedPart, Location};
use crate::paint::{Canvas, GLYPH_ADVANCE, GLYPH_HEIGHT};
use crate::ui;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[path = "app_animation.rs"]
mod animation;
#[path = "app_svg_animation.rs"]
mod svg_animation;
#[path = "app_media.rs"]
mod media_ui;
#[path = "app_audio.rs"]
mod audio_ui;
#[path = "app_browser_ui.rs"]
mod browser_ui;
use browser_ui::BrowserPanel;
#[path = "app_appearance.rs"]
mod appearance;
#[path = "app_bookmarks_bar.rs"]
mod bookmarks_bar;
#[path = "app_history.rs"]
mod browsing_history;
#[path = "app_chrome.rs"]
mod chrome;
#[path = "app_context_menu.rs"]
pub(crate) mod context_menu;
#[path = "app_downloads.rs"]
mod download_ui;
#[path = "app_inspector.rs"]
mod inspector;
#[path = "app_input_harness.rs"]
mod input_harness;
// The saved CLI report is a troubleshooting artifact. Untrusted event and
// error text can contain addresses beyond the current document, so redact
// complete URL tokens and Windows paths across the exported text.
fn redact_activity_export_text(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = String::with_capacity(value.len());
    let mut copied = 0;
    let mut at = 0;
    while at < bytes.len() {
        let rest = &bytes[at..];
        let starts_scheme = |prefix: &[u8]| rest.get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix));
        let scheme = if starts_scheme(b"https://") { Some("https") }
            else if starts_scheme(b"http://") { Some("http") }
            else { None };
        let opaque_boundary = at == 0 || !bytes[at - 1].is_ascii_alphanumeric();
        let local_url = starts_scheme(b"file://") || opaque_boundary
            && (starts_scheme(b"data:") || starts_scheme(b"blob:"));
        let private_uri = opaque_boundary && (starts_scheme(b"javascript:")
            || starts_scheme(b"mailto:") || starts_scheme(b"tel:"));
        let bracketed_ipv6 = rest.strip_prefix(b"//[")
            .and_then(|body| body.iter().position(|byte| *byte == b']').map(|end| &body[..end]))
            .is_some_and(|host| std::str::from_utf8(host).ok()
                .is_some_and(|text| text.parse::<std::net::Ipv6Addr>().is_ok()));
        let network_url = opaque_boundary && (starts_scheme(b"ws://")
            || starts_scheme(b"wss://") || starts_scheme(b"ftp://")
            || rest.starts_with(b"//")
                && (rest.get(2).is_some_and(u8::is_ascii_alphanumeric) || bracketed_ipv6)
                && rest[2..].iter().take_while(|byte| !byte.is_ascii_whitespace())
                    .any(|byte| matches!(byte, b'.' | b'/' | b'?' | b'#')));
        let drive_path = rest.len() >= 3 && bytes[at].is_ascii_alphabetic()
            && bytes[at + 1] == b':' && matches!(bytes[at + 2], b'\\' | b'/');
        let unc_path = opaque_boundary && rest.starts_with(b"\\\\")
            && rest.get(2).is_some_and(|next| !next.is_ascii_whitespace() && !matches!(next, b'\\' | b'/'));
        if scheme.is_none() && !local_url && !private_uri && !network_url && !drive_path && !unc_path {
            at += 1;
            continue;
        }
        out.push_str(&value[copied..at]);
        let end = if drive_path || unc_path || private_uri {
            value[at..].find(['\r', '\n']).map_or(value.len(), |offset| at + offset)
        } else {
            value[at..].find(char::is_whitespace)
                .map_or(value.len(), |offset| at + offset)
        };
        if let Some(scheme) = scheme {
            let token = &value[at..end];
            let authority = token[scheme.len() + 3..].split(['/', '?', '#']).next().unwrap_or("");
            let origin = crate::url::parse(&format!("{scheme}://{authority}/"))
                .ok().map(|(url, _)| format!("{scheme}://{}", url.host_header()));
            if let Some(origin) = origin {
                out.push_str(&origin);
                out.push_str("/[path omitted]");
                if token.contains('?') { out.push_str("?[query omitted]"); }
                if token.contains('#') { out.push_str("#[fragment omitted]"); }
            } else {
                out.push_str("[address omitted]");
            }
        } else if network_url {
            out.push_str("[network address omitted]");
        } else if drive_path || unc_path {
            out.push_str("[local path omitted]");
        } else {
            out.push_str("[local or opaque address omitted]");
        }
        at = end;
        copied = end;
    }
    out.push_str(&value[copied..]);
    out
}

#[path = "app_observations.rs"]
mod observations;
#[path = "app_page_report.rs"]
mod page_report;
#[path = "app_keyboard.rs"]
pub(crate) mod keyboard;
#[path="app_script_requests.rs"]
mod script_requests;
#[path = "app_scripts.rs"]
mod script_jobs;
#[path = "app_home_search.rs"]
mod home_search;
#[path = "app_theme_home.rs"]
mod theme_home;
#[cfg(test)]
#[path = "theme_tests.rs"]
mod theme_tests;
#[cfg(test)]
#[path = "app_connections_tests.rs"]
mod connections_tests;
#[cfg(test)]
#[path = "app_home_search_tests.rs"]
mod home_search_tests;
#[cfg(test)]
#[path = "app_search_tests.rs"]
mod search_tests;
#[path = "app_stylesheets.rs"]
mod style_jobs;
#[path = "app_session_history.rs"]
mod session_history;
#[path = "app_page_worker_history.rs"]
pub(crate) mod page_worker_history;
#[path = "app_page_resource_events.rs"]
pub(crate) mod page_resource_events;
#[path = "app_page_document.rs"]
pub(crate) mod page_document;
#[path = "app_fragment_place.rs"]
mod fragment_place;
#[path = "app_page_startup.rs"]
pub(crate) mod page_startup;
#[path = "app_page_worker.rs"]
pub(crate) mod page_worker;
#[path = "app_document_visibility.rs"]
mod document_visibility;
use document_visibility::DocumentVisibility;
#[path = "app_beforeunload.rs"]
mod beforeunload;
use beforeunload::{BeforeUnload, NavigationRequest};
#[path = "app_native_page.rs"]
mod native_page;
#[path = "app_desktop_startup.rs"]
mod desktop_startup;
#[path = "app_page_input.rs"]
pub(crate) mod page_input;
#[path = "app_session.rs"]
pub(crate) mod session;
#[path = "app_platform_continuation.rs"]
mod platform_continuation;
pub use platform_continuation::{PlatformCompletion, PlatformRequest};
#[path = "app_anchor.rs"]
pub(crate) mod anchor;
#[path = "app_svg_sprites.rs"]
mod svg_sprites;
#[path = "app_inline_svg.rs"]
mod inline_svg;
#[path = "app_late_fonts.rs"]
mod late_fonts;
#[path = "app_images.rs"]
mod image_jobs;
#[path = "app_responsive_images.rs"]
mod responsive_images;
#[path = "app_backgrounds.rs"]
mod backgrounds;
#[path = "app_textarea.rs"]
mod textarea;

pub const BAR_HEIGHT: i32 = 54;
pub const FOOT_HEIGHT: i32 = 32;
const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 3.0;
const ZOOM_STEP_PERCENT: i32 = 10;
// Keep at least 192 pixels for the address when inline zoom is visible.
const MIN_ZOOM_ADDRESS_WIDTH: i32 = 360;
const FIND_HEIGHT: i32 = 42;
const START: &str = include_str!("../pages/start.html");
const SCRIPTS_NOT_STARTED: &str = "Scripts could not start on this page. Ctrl+I shows details.";

pub enum PlatformAction {
    None,
    OpenFile,
    OpenFolder(PathBuf),
    Copy(String),
    /// Fixed safe build metadata from the native About panel only.
    CopyBuildInformation(String),
    Cut(String),
    Paste,
    /// A one-shot operation on a selected native vault entry. No secret is
    /// carried into the system dialog or granted to an unrelated continuation.
    AuthenticatePassword { id: u64, operation: PasswordOperation },
    /// Ephemeral clipboard result of one successful, still-current system
    /// authentication. Its owned buffer is wiped when the request is dropped.
    CopyPassword(browser_ui::password_ui::SecretText),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasswordOperation { Reveal, Copy, Edit, Fill, Delete }

struct PasswordOffer {
    candidate: crate::password_forms::Candidate,
    request: u64,
    expires: std::time::Instant,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    Page,
    Address,
    Find,
    Control(usize),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Page,
    Source,
    Resources,
}

#[derive(Clone, Copy)]
struct SmoothRootScroll {
    from_x: i32,
    from_y: i32,
    to_x: i32,
    to_y: i32,
    started: std::time::Instant,
    next_tick: std::time::Instant,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct TextPoint {
    run: usize,
    offset: usize,
}
#[derive(Clone, Copy)]
struct Selection {
    start: TextPoint,
    end: TextPoint,
}
impl Selection {
    fn ordered(self) -> (TextPoint, TextPoint) {
        (self.start.min(self.end), self.start.max(self.end))
    }
    fn slice(self, run: usize, length: usize) -> Option<(usize, usize)> {
        let (start, end) = self.ordered();
        if run < start.run || run > end.run {
            return None;
        }
        let a = if run == start.run {
            start.offset.min(length)
        } else {
            0
        };
        let b = if run == end.run {
            end.offset.min(length)
        } else {
            length
        };
        (a < b).then_some((a, b))
    }
}
enum Drag {
    None,
    Text {
        x: i32,
        y: i32,
        href: Option<String>,
        moved: bool,
    },
    Scrollbar {
        offset: i32,
    },
    Field,
    Label { node: usize, control: usize, epoch: u64 },
    Control {
        node: usize,
    },
    SelectOption {
        node: usize,
        index: usize,
    },
}
#[derive(Clone, Copy)]
struct SelectPopup {
    node: usize,
    highlighted: Option<usize>, // Row index; group headings cannot be chosen.
    first: usize,
    wheel_remainder: i32,
}
#[derive(Clone, Copy)]
struct SelectPopupBox {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    row_height: i32,
    visible: usize,
    scale: i32,
}
use crate::session_history::{Entry as HistoryEntry,Stack as SessionHistory};
#[derive(Clone, Copy)]
enum NavigationKind {
    New,
    ScriptNew,
    Reload { viewport: i32, mode: crate::session_history::ScrollRestoration },
    ScriptReplace(Option<i32>),
    History(usize, Option<i32>),
}

impl NavigationKind {
    fn restored_scroll(self) -> Option<i32> {
        match self {
            Self::Reload { viewport, mode } => mode.restore_viewport(viewport),
            Self::History(_, scroll) | Self::ScriptReplace(scroll) => scroll,
            Self::New | Self::ScriptNew => None,
        }
    }
}

#[derive(Clone)]
enum LoadingScroll {
    Offset(i32),
    Fragment,
    NamedFragment(String, Option<IndicatedPart>),
}
struct Pending {
    id: u64,
    location: Location,
    kind: NavigationKind,
    mode: crate::http::FetchMode,
    request: crate::http::Request,
    attachment_policy: Option<crate::csp::PolicySet>,
    committed: bool,
    scroll_target: Option<LoadingScroll>,
}
struct Resubmission {
    token: u64,
    history_revision: Option<u64>,
    restore_stop: bool,
    location: Location,
    request: crate::http::Request,
    kind: NavigationKind,
    mode: crate::http::FetchMode,
    attachment_policy: Option<crate::csp::PolicySet>,
    offered: bool,
}

pub struct App {
    native_page: native_page::NativePage,
    visibility: DocumentVisibility,
    native_input: page_input::Frontend,
    native_resources: page_resource_events::Broker,
    viewport_reflow: viewport_reflow::Scheduler,
    pub document: Document,
    pub page: Layout,
    pub width: i32,
    pub height: i32,
    pub scroll: i32,
    pub scroll_x: i32,
    smooth_root_scroll: Option<SmoothRootScroll>,
    pub source: Option<PathBuf>,
    pub status: String,
    validation_status:Option<(u64,String)>,
    pub failed: bool,
    location: Location,
    current_request: crate::http::Request,
    base_location: Location,
    base_is_document_url: bool,
    home_location: Location,
    raw: String,
    styles: HashMap<usize, String>,
    stylesheet_cache: Option<crate::css::StylesheetCache>,
    style_bases: HashMap<usize, Location>,
    backgrounds: HashMap<usize, std::sync::Arc<Bitmap>>,
    background_requests: HashMap<usize, backgrounds::Request>,
    pending_backgrounds: HashMap<usize, u64>,
    background_generation: u64,
    background_request_limit: u64,
    base_fonts: crate::fonts::Book,
    fonts: crate::fonts::Book,
    images: HashMap<usize, std::sync::Arc<Bitmap>>,
    inline_svg_sources: HashMap<usize, inline_svg::Source>,
    svg_sprites: svg_sprites::Sprites,
    image_densities: HashMap<usize, f64>,
    responsive_images: responsive_images::State,
    animations: HashMap<usize, animation::Playback>,
    /// Moving background pictures and when they began.
    background_animations: HashMap<usize, (std::sync::Arc<crate::image::Animation>, std::time::Instant)>,
    svg_motions: svg_animation::Motions,
    media: Option<media_ui::Player>,
    media_worker: Option<crate::media::Worker>,
    embedded_video: Option<media_ui::Embedded>,
    embedded_video_worker: Option<crate::embedded_video::Worker>,
    media_limits: crate::media::Limits,
    geometry_limits: crate::script_geometry::Limits,
    audio: Option<audio_ui::Player>,
    audio_worker: Option<crate::audio_output::Worker>,
    audio_limits: crate::audio::Limits,
    audio_notice: Option<String>,
    events: Vec<String>,
    last_failed_navigation: Option<String>,
    scripts_enabled: bool,
    script_report_requested: bool,
    /// An input script needs to know what it can aim at.
    input_notes_requested: bool,
    /// The timers of the page do not run now.
    timers_rest: bool,
    images_enabled: bool,
    bookmark_bar_visible: bool,
    profile: crate::profile::View,
    input_search_provider: Option<String>,
    stylesheet_limits: crate::css::StylesheetLimits,
    downloads: crate::downloads::View,
    // Legacy single-window ownership. Session-attached Apps retain only a Weak
    // View; their browser coordinator owns Shared past every App/View drop.
    owned_downloads: Option<crate::downloads::Shared>,
    downloads_ui: download_ui::DownloadsUi,
    bookmarks_bar: bookmarks_bar::BookmarkBar,
    visited: std::collections::HashSet<String>,
    link_paint: HashMap<usize, u32>,
    network: crate::network_trace::Trace,
    /// Committed page requests never inherit a provisional navigation's trace.
    resource_network: crate::network_trace::Trace,
    /// What the load of this document may still download.
    load_network: Option<loader::LoadNetwork>,
    /// Where the pages of this tab open, run and draw.
    page_side: loader::numbered::Side,
    /// Keeps the process of that side while the tab is open.
    #[allow(dead_code)]
    page_process: loader::page_process::Owner,
    last_network_revision: u64,
    browsing_history: crate::history::View,
    history_commands: crate::history::Commands,
    owned_history: Option<crate::history::Shared>,
    browsing_history_error: Option<String>,
    history_maintenance: Option<std::time::Instant>,
    history_closed: bool,
    browser_panel: Option<BrowserPanel>,
    password_store: Option<crate::password_store::Store>,
    password_offer: Option<PasswordOffer>,
    scripting: Option<crate::scripting::Page>,
    scripting_blocked: Option<String>,
    document_policy: crate::csp::PolicySet,
    document_address_space: Option<crate::http::AddressSpace>,
    local_network_access: std::sync::Arc<crate::http::LocalNetworkAccess>,
    cookies: std::sync::Arc<crate::cookies::Session>,
    cookie_same_site: bool,
    context_clear_seen: u64,
    context_clear_observed: u64,
    dynamic_scripts: Option<script_jobs::Worker>,
    script_requests:Option<crate::script_request_core::Worker>,
    dynamic_pending: usize,
    dynamic_stylesheets: Option<style_jobs::Worker>,
    pending_stylesheets: usize,
    dynamic_images: Option<image_jobs::Worker>,
    late_fonts: late_fonts::LateFonts,
    pending_images: HashMap<usize, u64>,
    script_epoch: u64,
    /// The document and the view that the page was laid out for.
    laid_out: Option<(u64, View)>,
    /// Where the end of the selection keeps to while it moves between lines.
    selection_aim: Option<(TextPoint, i32)>,
    script_navigation_count: usize,
    script_navigation_since: std::time::Instant,
    history: session_history::HistorySlot,
    history_index: usize,
    zoom: f32,
    focus: Focus,
    address: Editor,
    find: Editor,
    forms: Forms,
    find_open: bool,
    matches: Vec<Selection>,
    match_index: usize,
    selection: Option<Selection>,
    drag: Drag,
    select_popup: Option<SelectPopup>,
    hover: Option<String>,
    hover_point:Option<(i32,i32)>,
    hint: formula_action::PointerHint,
    hover_reflow_active:bool,
    menu: bool,
    chrome: chrome::Chrome,
    inspector: inspector::Inspector,
    view: View,
    alternate: Option<Document>,
    page_scroll: i32,
    wheel_remainder: i32,
    wheel_remainder_x: i32,
    pending_surrogate: Option<u16>,
    worker: Option<loader::Worker>,
    trust: std::sync::Arc<crate::trust::Store>,
    wake: loader::Wake,
    platform_request_scope: std::rc::Rc<()>,
    anchor_geometry_scope: std::rc::Rc<()>,
    pending: Option<Pending>,
    /// Where the page opens, until its load event or until someone scrolls,
    /// and the readiness at which the window went there or saw it wait.
    opening_scroll: Option<(LoadingScroll, Option<&'static str>)>,
    next_request: u64,
    committed_request: Option<u64>,
    observations: observations::Data,
    resubmission: Option<Resubmission>,
    beforeunload: Option<BeforeUnload>,
    next_confirmation: u64,
}

/// The state of the controls as selectors see it.
fn live_controls<'a>(document: &'a Document, forms: &'a Forms, scripting: Option<&'a crate::scripting::Page>) -> crate::css::control_states::Live<'a, impl Fn() -> std::collections::HashSet<usize> + 'a> {
    crate::css::control_states::Live::new(document, forms, move || scripting.map_or_else(Default::default, |page| page.controls_with_messages()))
}

impl App {
    pub fn new() -> Self {
        let location = Location::home();
        let mut document = html::parse(START);
        home_search::populate_build_version(&mut document);
        theme_home::populate(&mut document, START, &location, &location,
            crate::themes::get(crate::themes::DEFAULT_ID), true);
        document.media_environment=Some(crate::css::MediaEnvironment::desktop_viewport(1080,760-BAR_HEIGHT-bookmarks_bar::HEIGHT-FOOT_HEIGHT,1.0));
        let page = layout::build_viewport(
            &document,
            1068,
            760 - BAR_HEIGHT - bookmarks_bar::HEIGHT - FOOT_HEIGHT,
            1.0,
            &HashMap::new(),
            &HashMap::new(),
        );
        let page_document::PageDocument { document, forms, scripting, .. } =
            page_document::PageDocument::new(document);
        let mut address = Editor::default();
        address.set(&location.display());
        let owned_downloads = crate::downloads::Shared::new();
        // Fresh and not escaped: no borrow or worker can conflict with view().
        let downloads = owned_downloads.view().expect("A fresh download authority is available.");
        let page_side = loader::numbered::Side::new();
        let owned_history = crate::history::Shared::new(crate::history::Store::memory());
        let browsing_history = owned_history.view().expect("A fresh history authority is available.");
        let history_commands = owned_history.commands();
        Self {
            native_page: native_page::NativePage::default(),
            visibility: DocumentVisibility::default(),
            native_input: page_input::Frontend::default(),
            native_resources: page_resource_events::Broker::default(),
            document,
            page,
            width: 1080,
            height: 760,
            scroll: 0,
            scroll_x: 0,
            smooth_root_scroll: None,
            source: None,
            status: String::new(),
            validation_status:None,
            failed: false,
            location: location.clone(),
            current_request: crate::http::Request::Get,
            base_location: location.clone(),
            base_is_document_url: true,
            home_location: location.clone(),
            raw: START.to_owned(),
            styles: HashMap::new(),
            stylesheet_cache: None,
            style_bases: HashMap::new(),
            backgrounds: HashMap::new(),
            background_requests: HashMap::new(),
            pending_backgrounds: HashMap::new(),
            background_generation: 0,
            background_request_limit: 65_536,
            base_fonts: crate::fonts::Book::empty(),
            fonts: crate::fonts::Book::empty(),
            images: HashMap::new(),
            inline_svg_sources: HashMap::new(),
            svg_sprites: Default::default(),
            image_densities: HashMap::new(),
            responsive_images: responsive_images::State::default(),
            animations: HashMap::new(),
            background_animations: HashMap::new(),
            svg_motions: Default::default(),
            media: None,
            media_worker: None,
            embedded_video: None,
            embedded_video_worker: None,
            media_limits: crate::media::Limits::default(),
            geometry_limits: crate::script_geometry::Limits::default(),
            audio: None,
            audio_worker: None,
            audio_limits: crate::audio::Limits::default(),
            audio_notice: None,
            events: vec!["Loaded bundled start page (no external resources).".to_owned()],
            last_failed_navigation: None,
            scripts_enabled: true,
            script_report_requested: cfg!(test),
            input_notes_requested: false,
            timers_rest: false,
            images_enabled: true,
            bookmark_bar_visible: true,
            profile: crate::profile::View::default(),
            input_search_provider: None,
            stylesheet_limits: crate::css::StylesheetLimits::default(),
            downloads,
            owned_downloads: Some(owned_downloads),
            downloads_ui: download_ui::DownloadsUi::default(),
            bookmarks_bar: bookmarks_bar::BookmarkBar::default(),
            visited: std::collections::HashSet::new(),
            link_paint: HashMap::new(),
            network: crate::network_trace::Trace::default(),
            resource_network: crate::network_trace::Trace::default(),
            load_network: None,
            page_process: loader::page_process::Owner::new(page_side),
            page_side,
            last_network_revision: 0,
            browsing_history,
            history_commands,
            owned_history: Some(owned_history),
            browsing_history_error: None,
            history_maintenance: None,
            history_closed: false,
            browser_panel: None,
            password_store: None,
            password_offer: None,
            scripting,
            scripting_blocked: None,
            document_policy: crate::csp::PolicySet::default(),
            document_address_space: None,
            local_network_access: std::sync::Arc::new(crate::http::LocalNetworkAccess::default()),
            cookies: std::sync::Arc::new(crate::cookies::Session::default()),
            cookie_same_site: false,
            context_clear_seen: 0,
            context_clear_observed: 0,
            dynamic_scripts: None,
            script_requests:None,
            dynamic_pending: 0,
            dynamic_stylesheets: None,
            pending_stylesheets: 0,
            dynamic_images: None,
            late_fonts: Default::default(),
            pending_images: HashMap::new(),
            script_epoch: 0,
            laid_out: None,
            selection_aim: None,
            script_navigation_count: 0,
            script_navigation_since: std::time::Instant::now(),
            history: session_history::HistorySlot::Local(SessionHistory::shared(HistoryEntry {
                scroll_restoration: Default::default(),
                location,
                scroll: 0,
                request: crate::http::Request::Get,
                document: 0,
                data: Default::default(),
            }).expect("fixed initial session entry")),
            history_index: 0,
            zoom: 1.0,
            focus: Focus::Page,
            address,
            find: Editor::default(),
            forms,
            find_open: false,
            matches: Vec::new(),
            match_index: 0,
            selection: None,
            drag: Drag::None,
            select_popup: None,
            hover: None,
            hover_point:None,hover_reflow_active:false,
            hint: Default::default(),
            menu: false,
            chrome: chrome::Chrome::default(),
            inspector: inspector::Inspector::default(),
            view: View::Page,
            alternate: None,
            page_scroll: 0,
            wheel_remainder: 0,
            wheel_remainder_x: 0,
            pending_surrogate: None,
            worker: None,
            viewport_reflow: viewport_reflow::Scheduler::default(),
            trust: std::sync::Arc::new(crate::trust::Store::unconfigured()),
            wake: std::sync::Arc::new(|| {}),
            platform_request_scope: std::rc::Rc::new(()),
            anchor_geometry_scope: std::rc::Rc::new(()),
            pending: None,
            opening_scroll: None,
            next_request: 0,
            committed_request: None,
            observations: observations::Data::new(),
            resubmission: None,
            beforeunload: None,
            next_confirmation: 0,
        }
    }
    pub fn use_system_fonts(&mut self) {
        self.base_fonts = crate::fonts::Book::system();
        self.fonts = self.base_fonts.clone();
        self.reflow();
    }
    fn ui_font_spec(&self, scale: i32) -> Option<crate::text::FontSpec> {
        // Page-provided font faces never participate in trusted browser chrome.
        crate::ui_text::font(&self.base_fonts, self.profile.data().settings.ui_font, scale)
    }
    pub fn use_home_file(&mut self, path: PathBuf) {
        if !path.is_file() {
            return;
        }
        if let Ok(location) = navigation::explicit(&path) {
            if let Ok(loaded) = loader::open_local(&location, self.load_options()) {
                let initial = match self.reserve_initial_native_page() {
                    Ok(initial) => initial,
                    Err(error) => { self.error(error); return; }
                };
                self.home_location = location.clone();
                let entry = HistoryEntry {
                    scroll_restoration: Default::default(),
                    location: location.clone(),
                    scroll: 0,
                    request: crate::http::Request::Get,
                    document: self.script_epoch.wrapping_add(1),
                    data: Default::default(),
                };
                let history = match SessionHistory::shared(entry) {
                    Ok(history) => history,
                    Err(error) => {
                        self.error(error);
                        return;
                    }
                };
                self.history = session_history::HistorySlot::Local(history);
                self.history_index = 0;
                if self.commit_with_worker(location, loaded, false, initial) {
                    self.apply_history_replacement();
                }
            }
        }
    }
    fn error(&mut self, error: String) {
        self.validation_status=None;
        self.status = error;
        self.failed = true;
    }
    fn navigation_error(&mut self, attempted: &str, error: String) {
        self.last_failed_navigation = Some(format!(
            "{attempted}\n{error}\nThe previous page is still displayed."
        ));
        self.error(format!("{}: {error}", fit_text(attempted, 100)));
    }
    pub fn open(&mut self, path: &Path) {
        self.invalidate_platform_requests();
        match navigation::explicit(path) {
            Ok(location) => self.navigate(location),
            Err(e) => {
                self.cancel_provisional_navigation();
                self.navigation_error(&path.to_string_lossy(), e);
            }
        }
    }
    fn submit_address_bar(&mut self, input: &str) {
        if input.trim().eq_ignore_ascii_case("about:themes") {
            self.open_address("about:themes");
            return;
        }
        let engine=self.profile.data().settings.search_engine;
        if engine==crate::search::SearchEngine::None { self.open_address(input); return; }
        let query=match navigation::address_intent(input,&self.location) {
            Ok(navigation::AddressIntent::Navigate)=>{self.open_address(input);return;},
            Ok(navigation::AddressIntent::Search)=>engine.query_url(input.trim(),self.input_search_provider.as_deref()),
            Err(error)=>Err(error),
        };
        match query {Ok(address)=>self.open_address(&address),Err(error)=>{self.cancel_pending();self.navigation_error(input,error);}}
    }
    pub fn open_address(&mut self, address: &str) {
        self.invalidate_platform_requests();
        if address.trim().eq_ignore_ascii_case("about:themes") {
            let actual = self.pending.as_ref().map(|pending| pending.location.display())
                .unwrap_or_else(|| self.location.display());
            self.address.set(&actual);
            self.show_theme_catalog();
            self.sync_ui_editors();
            return;
        }
        match navigation::address(address, &self.location) {
            Ok(location) => self.navigate_location(location, address.contains('#')),
            Err(error) => {
                self.cancel_pending();
                self.navigation_error(address, error);
            }
        }
    }
    /// Command-line relative paths start in the process working directory,
    /// while address-bar paths start beside the current local document.
    pub fn open_argument(&mut self, address: &std::ffi::OsStr) {
        // Preserve literal '#'/'%' filename characters from the shell or a
        // file association. `explicit` rejects network/device paths before I/O.
        match navigation::explicit(Path::new(address)) {
            Ok(location) => self.navigate(location),
            Err(file_error) => {
                if let Some(text) = address.to_str() {
                    match navigation::address(text, &Location::home()) {
                        Ok(location) => self.navigate(location),
                        Err(error) => {
                            self.cancel_provisional_navigation();
                            self.navigation_error(text, error);
                        }
                    }
                } else {
                    self.cancel_provisional_navigation();
                    self.navigation_error(&address.to_string_lossy(), file_error);
                }
            }
        }
    }
    pub fn set_load_wake(&mut self, wake: loader::Wake) {
        self.local_network_access.set_wake(wake.clone());
        self.set_owned_download_wake(wake.clone());
        if let Some(worker)=&self.media_worker {worker.set_wake(wake.clone());}
        if let Some(worker)=&self.embedded_video_worker {worker.set_wake(wake.clone());}
        if let Some(worker)=&self.audio_worker {worker.set_wake(wake.clone());}
        if let Some(worker) = &self.worker {
            worker.set_wake(wake.clone());
        }
        if let Some(worker) = &self.dynamic_scripts {
            worker.set_wake(wake.clone());
        }
        if let Some(worker) = &self.dynamic_stylesheets {
            worker.set_wake(wake.clone());
        }
        if let Some(worker) = &self.dynamic_images { worker.set_wake(wake.clone()); }
        self.late_fonts.set_wake(&wake);
        if let Some(worker)=&self.script_requests{worker.set_wake(wake.clone());}
        self.wake = wake;
    }

    pub(crate) fn take_local_network_prompt(&self) -> Option<crate::http::LocalAccessPrompt> {
        self.local_network_access.take_prompt()
    }

    pub(crate) fn local_network_prompt_pending(&self) -> bool {
        self.local_network_access.prompt_pending()
    }

    pub(crate) fn confirm_local_network_prompt(&self, token: u64, allow: bool) {
        self.local_network_access.confirm(token, allow);
    }

    /// The origin of a page from the web. Local pages have none that a
    /// request could name.
    fn web_origin(&self) -> Option<crate::url::Origin> {
        self.document_policy.web_origin(&self.location)
    }
    // A failed or canceled provisional load keeps the old page visible. Give
    // its future resources a fresh trace after retiring the old generation;
    // already-started requests retain their canceled authority.
    fn restore_retained_document_access(&mut self) {
        if !self.document.scripting_enabled { return; }
        let (Some(origin), Some(space)) = (self.web_origin(), self.document_address_space) else { return; };
        let trace = crate::network_trace::Trace::default();
        if trace.set_local_network_owner(self.local_network_access.clone()).is_ok()
            && trace.bind_document_address(origin, space).is_ok() {
            self.resource_network = trace;
        }
    }
    /// Called at startup; trust is immutable for all requests in this worker.
    pub fn use_trust_store(&mut self, trust: std::sync::Arc<crate::trust::Store>) {
        self.cancel_pending();
        self.cancel_script_requests();
        self.dynamic_scripts = None;
        self.dynamic_stylesheets = None;
        self.dynamic_images = None;
        self.worker = None;
        self.trust = trust;
    }
    pub fn set_javascript_enabled(&mut self, enabled: bool) {
        if self.scripts_enabled != enabled {
            self.cancel_script_requests();
            self.scripts_enabled = enabled;
            self.scripting = None;
            if !enabled {
                self.document.scripting_enabled = false;
                self.retire_unsent_author_resources();
            }
            self.reload();
        }
    }
    pub fn set_script_report_requested(&mut self, requested: bool) {
        self.script_report_requested = requested;
    }
    pub fn set_images_enabled(&mut self, enabled: bool) {
        if self.images_enabled != enabled {
            self.images_enabled = enabled;
            if !enabled {
                self.images.retain(|node,_|self.media.as_ref().is_some_and(|player|player.node==*node));
                self.image_densities.clear();
                self.animations.clear();
                self.reflow();
            }
            self.reload();
        }
    }
    fn css_media_environment(&self)->crate::css::MediaEnvironment {
        crate::css::MediaEnvironment::desktop_viewport(self.width,self.viewport_height(),self.zoom)
    }
    fn load_options(&self) -> loader::LoadOptions {
        loader::LoadOptions {
            side: self.page_side,
            media_limits: self.media_limits,
            audio_limits: self.audio_limits,
            stylesheet_limits: self.stylesheet_limits,
            script_capacity: crate::javascript::limits::BROWSER_CAPACITIES,
            javascript: self.scripts_enabled,
            parser_async_scripts: true,
            images: self.images_enabled,
            blocking: std::sync::Arc::new(crate::blocking::Policy::new(
                &self.profile.data().settings.blocking,
            )),
            density_milli: (self.image_selection_environment().density * 1000.0).round() as u32,
            media_environment: Some(self.css_media_environment()),
            // The user asks for this load, also from a page in a sandbox. A
            // page that asks itself is told apart where the request starts.
            cookie_origin: self.location.url.as_ref().map(crate::url::HttpUrl::origin),
            cookie_same_site: None,
            navigation_initiator: crate::http::NavigationInitiator::Direct,
            script_origin: None,
            local_network_source: None,
            form_policy: None,
        }
    }
    fn toggle_javascript(&mut self) {
        let mut data = self.profile.data().clone();
        data.settings.javascript = !self.scripts_enabled;
        if let Err(error) = self.profile.save(data) {
            self.profile_error(error);
            return;
        }
        self.set_javascript_enabled(!self.scripts_enabled);
    }
    pub fn is_loading(&self) -> bool {
        self.native_page_busy() || self.pending.is_some() || self.beforeunload.is_some()
            || self.embedded_video_loading()
            || self.dynamic_pending != 0
            || self.pending_stylesheets != 0
            || !self.pending_images.is_empty()
            || self.responsive_images.pending()
            || self.page_images_pending()
            || self
                .scripting
                .as_ref()
                .is_some_and(|page| page.has_host_tasks())
    }
    /// Browser chrome follows document navigation, not every page-worker turn.
    /// Keep `is_loading` as the broader work predicate used by pumping and Stop.
    pub(super) fn is_navigation_loading(&self) -> bool {
        if self.pending.is_some() || self.beforeunload.is_some() || self.native_navigation_pending() {
            return true;
        }
        if self.native_page_active() {
            return self.native_page_navigation_loading();
        }
        self.is_loading() && self.scripting.as_ref().is_none_or(|page|
            page.presentation_status().0 != Some("complete"))
    }
    fn cancel_pending(&mut self) {
        self.cancel_beforeunload();
        self.retire_history_selection();
        self.retire_staged_navigation();
        self.password_offer = None;
        self.suspend_media();
        if let Some(worker) = &self.worker {
            worker.cancel();
        }
        self.pending = None;
        self.resubmission = None;
    }
    fn cancel_provisional_navigation(&mut self) {
        self.cancel_beforeunload();
        self.retire_history_selection();
        self.resubmission = None;
        self.retire_staged_navigation();
        if self.pending.as_ref().is_some_and(|pending| !pending.committed) {
            if let Some(worker) = &self.worker {
                worker.cancel();
            }
            self.pending = None;
            self.password_offer = None;
        }
    }
    pub fn stop_loading(&mut self) {
        let was_loading=self.is_loading();
        let retained_document = self.pending.as_ref().is_some_and(|pending| !pending.committed);
        self.retire_queued_fragment();
        let interrupted=self.stop_native_page();
        self.stop_media();
        if !was_loading && !interrupted {
            return;
        }
        let unseen = self.fonts.page_fonts.give_up();
        self.cancel_script_requests();
        self.cancel_pending();
        if unseen { self.show_unseen_text(); }
        if retained_document { self.restore_retained_document_access(); }
        self.stop_audio();
        self.address.set(&self.location.display());
        self.status = "Loading stopped.".to_owned();
        self.failed = false;
        if interrupted { self.show_stopped_page(); }
    }
    fn finish_ready_load_before_replacement(&mut self) -> bool {
        let Some(id) = self.pending.as_ref().filter(|pending|
            pending.committed && self.committed_request == Some(pending.id)).map(|pending| pending.id) else {
            return false;
        };
        let Some(poll) = self.worker.as_ref().and_then(|worker| worker.take_completed_document(id)) else {
            return false;
        };
        self.apply_loader_poll(poll)
    }

    fn start_network(
        &mut self,
        location: Location,
        kind: NavigationKind,
        mode: crate::http::FetchMode,
    ) {
        self.start_network_request(location, kind, mode, crate::http::Request::Get);
    }
    fn start_network_request(
        &mut self,
        location: Location,
        kind: NavigationKind,
        mode: crate::http::FetchMode,
        request: crate::http::Request,
    ) {
        self.start_network_request_with_policy(location, kind, mode, request, None);
    }
    fn start_network_request_with_policy(
        &mut self,
        location: Location,
        kind: NavigationKind,
        mode: crate::http::FetchMode,
        request: crate::http::Request,
        form_policy: Option<crate::csp::PolicySet>,
    ) {
        self.start_network_request_with_link_origin(location, kind, mode, request, form_policy, None, None);
    }
    fn start_native_form_request(
        &mut self,
        location: Location,
        request: crate::http::Request,
        policy: crate::csp::PolicySet,
    ) {
        self.start_checked_navigation(NavigationRequest {
            location, kind: NavigationKind::New, mode: crate::http::FetchMode::Normal,
            request, form_policy: Some(policy), link_origin: None, link_policy: None,
            native_form_origin: Some(self.location.url.clone()), local: false,
        }, false);
    }
    fn start_network_request_with_link_origin(
        &mut self,
        location: Location,
        kind: NavigationKind,
        mode: crate::http::FetchMode,
        request: crate::http::Request,
        form_policy: Option<crate::csp::PolicySet>,
        link_origin: Option<Option<crate::url::HttpUrl>>,
        link_policy: Option<crate::csp::PolicySet>,
    ) {
        self.start_checked_navigation(NavigationRequest {
            location, kind, mode, request, form_policy, link_origin, link_policy,
            native_form_origin: None, local: false,
        }, false);
    }

    fn start_local_navigation(&mut self, location: Location, kind: NavigationKind) {
        self.start_checked_navigation(NavigationRequest {
            location, kind, mode: crate::http::FetchMode::Normal, request: crate::http::Request::Get,
            form_policy: None, link_origin: None, link_policy: None,
            native_form_origin: None, local: true,
        }, false);
    }

    fn start_checked_request(&mut self, navigation: NavigationRequest) {
        let NavigationRequest { location, kind, mode, mut request, form_policy, link_origin, link_policy, native_form_origin, local } = navigation;
        // A new page has the fonts that are installed now.
        self.base_fonts.follow_system();
        if local {
            if !matches!(kind, NavigationKind::Reload { .. }) {
                self.cancel_pending();
            }
            match loader::open_local(&location, self.load_options()) {
                Ok(loaded) => { self.finish_navigation(kind, loaded, false); }
                Err(error) if matches!(kind, NavigationKind::Reload { .. } | NavigationKind::History(..)) => self.error(error),
                Err(error) => self.navigation_error(&location.display(), error),
            }
            return;
        }
        // An enforced sandbox without allow-same-origin has an opaque document
        // initiator for forms and links. The URL still selects the destination,
        // but cannot grant SameSite authority or a non-null POST Origin header.
        let opaque_source = match form_policy.as_ref().or(link_policy.as_ref())
            .map(crate::csp::PolicySet::form_post_opaque_origin).transpose() {
            Ok(value) => value.unwrap_or(false),
            Err(error) => { self.error(error); return; }
        };
        if opaque_source {
            if let crate::http::Request::FormPost { origin, .. } = &mut request {
                *origin = None;
            }
        }
        // Complete only an already-finished owned document before replacement
        if matches!(kind, NavigationKind::New | NavigationKind::History(..) | NavigationKind::Reload { .. }) {
            self.preempt_native_navigation();
        }
        // clears its worker slot and retires the old script/resource queues.
        self.finish_ready_load_before_replacement();
        self.invalidate_platform_requests();
        self.hide_passwords();
        self.password_offer = None;
        self.suspend_media();
        self.cancel_provisional_script_requests();
        self.select_popup = None;
        self.resubmission = None;
        if self.worker.is_none() {
            match loader::Worker::with_cookie_session(
                self.wake.clone(),
                self.trust.clone(),
                self.cookies.clone(),
            ) {
                Ok(worker) => {
                    worker.set_local_network_owner(self.local_network_access.clone());
                    self.worker = Some(worker);
                },
                Err(error) => {
                    self.error(error);
                    return;
                }
            }
        }
        self.next_request = self.next_request.wrapping_add(1);
        let id = self.next_request;
        self.address.set(&location.display());
        self.focus = Focus::Page;
        self.status = format!(
            "{} {} | Esc stops",
            if mode == crate::http::FetchMode::FullReload {
                "Full reload:"
            } else {
                "Loading"
            },
            location.display()
        );
        self.failed = false;
        self.menu = false;
        self.pending = Some(Pending {
            id,
            location: location.clone(),
            kind,
            mode,
            request: request.clone(),
            attachment_policy: form_policy.clone().or(link_policy),
            committed: false,
            scroll_target: None,
        });
        let mut options = self.load_options();
        options.navigation_initiator = if let Some(origin) = &native_form_origin {
            crate::http::NavigationInitiator::ActivatedForm(
                origin.as_ref().filter(|_| !opaque_source).map(crate::url::HttpUrl::origin),
            )
        } else if let Some(origin) = &link_origin {
            crate::http::NavigationInitiator::ActivatedLink(
                origin.as_ref().filter(|_| !opaque_source).map(crate::url::HttpUrl::origin),
            )
        } else if opaque_source {
            crate::http::NavigationInitiator::Opaque
        } else if form_policy.is_some()
            || matches!(kind, NavigationKind::ScriptNew | NavigationKind::ScriptReplace(_))
        {
            self.web_origin()
                .map(crate::http::NavigationInitiator::Origin)
                .unwrap_or(crate::http::NavigationInitiator::Opaque)
        } else {
            crate::http::NavigationInitiator::Direct
        };
        // A resolved user link carries its source top URL only for this new
        // chain. It never copies a reload SameSite bit or script/form authority.
        if let Some(origin) = link_origin { options.cookie_origin = origin.as_ref().map(crate::url::HttpUrl::origin); }
        options.form_policy = form_policy.map(std::sync::Arc::new);
        if matches!(kind, NavigationKind::Reload { .. }) {
            // A UI reload preserves how the committed document was reached;
            // it cannot upgrade a cross-site POST into a same-site request.
            options.cookie_same_site = Some(self.cookie_same_site);
        }
        if opaque_source {
            options.cookie_origin = None;
            options.cookie_same_site = Some(false);
        }
        if matches!(
            kind,
            NavigationKind::ScriptNew | NavigationKind::ScriptReplace(_)
        ) {
            options.script_origin = self.web_origin();
        }
        let page_initiated = !matches!(&options.navigation_initiator, crate::http::NavigationInitiator::Direct)
            || matches!(kind, NavigationKind::Reload { .. } | NavigationKind::History(..));
        if page_initiated {
            if let (Some(own), Some(space)) = (self.web_origin(), self.document_address_space) {
                let source = if opaque_source { crate::url::Origin::sandboxed(&self.location) } else { own };
                options.local_network_source = Some((source, space));
            }
        }
        self.local_network_access.retire_document();
        self.worker
            .as_ref()
            .unwrap()
            .submit_viewport_request(id, location, mode, options, request, Some(loader::ViewportRequest {
                width: self.width - 12, height: self.viewport_height(), zoom: self.zoom,
                base_fonts: self.base_fonts.clone(), inline: !self.native_page.enabled(),
            }));
        if let Some((_, trace)) = self.worker.as_ref().and_then(loader::Worker::network_trace) {
            self.network = trace;
        }
    }
    pub fn network_needs_tick(&self) -> bool {
        (self.pending.is_some() || self.dynamic_pending != 0 || self.pending_stylesheets != 0 || !self.pending_images.is_empty() || self.responsive_images.pending() || self.page_images_pending())
            && self.inspector.network_visible()
    }
    pub fn poll_load(&mut self) -> bool {
        let context_changed = self.poll_context_clear();
        let changed = context_changed | self.poll_inline_visibility() | self.poll_native_page() | self.poll_load_once();
        let passwords_changed = self.poll_passwords();
        let scrolled = self.apply_script_scroll();
        if scrolled { self.opening_scroll = None; }
        self.follow_opening_scroll() || scrolled || changed || passwords_changed
    }

    /// The readiness of the document, or None if the window has not heard of
    /// the document yet. Without scripts there is none.
    fn document_readiness(&self) -> Option<Option<&'static str>> {
        if self.native_page_active() { return self.native_page_ready(); }
        Some(self.scripting.as_ref().and_then(|page| page.presentation_status().0))
    }

    /// The parser can reach the place at which the page opens after the load
    /// has ended, and a late style sheet can move it. Go there once more when
    /// everything is parsed, and at the load event.
    fn follow_opening_scroll(&mut self) -> bool {
        let loading = self.pending.as_ref().filter(|pending| pending.committed).and_then(|pending| pending.scroll_target.clone());
        if self.opening_scroll.is_none() && loading.is_none() { return false; }
        let Some(ready) = self.document_readiness() else { return false };
        if ready == Some("loading") {
            self.opening_scroll = loading.or_else(|| self.opening_scroll.take().map(|(target, _)| target)).map(|target| (target, ready));
            return false;
        }
        if self.native_readiness_is_early() { return false; }
        let Some((target, before)) = self.opening_scroll.take() else { return false };
        if ready == Some("interactive") {
            self.opening_scroll = Some((target.clone(), ready));
            if before != Some("loading") { return false; }
        }
        if self.view != View::Page { return false; }
        self.apply_loading_scroll(Some(target));
        true
    }
    pub(crate) fn context_clear_pending(&self) -> bool {
        self.cookies.context_clear_sequence()
            .is_ok_and(|sequence| sequence > self.context_clear_observed)
    }

    fn poll_context_clear(&mut self) -> bool {
        let Some(url) = self.location.url.as_ref() else {
            self.context_clear_observed = self.cookies.context_clear_sequence().unwrap_or(0);
            return false;
        };
        let Ok((sequence, generation)) = self.cookies.context_state(url) else { return false };
        if sequence <= self.context_clear_observed { return false; }
        self.context_clear_observed = sequence;
        if generation <= self.context_clear_seen { return false; }
        self.context_clear_seen = generation;
        // Do not dispatch beforeunload or any terminal author callback from a
        // server-revoked context. Stop its native worker and resource queues.
        self.cancel_beforeunload();
        self.stop_native_page();
        self.cancel_script_requests();
        self.scripting = None;
        self.document.scripting_enabled = false;
        if self.pending.as_ref().is_some_and(|pending| !pending.committed) {
            // An in-flight successor will commit with fresh authority. If it
            // fails, the old context stays inert until the user navigates.
            return true;
        }
        // A completed old load must not commit its stale script after revocation.
        self.cancel_pending();
        let location = self.location.clone();
        let kind = NavigationKind::Reload {
            viewport: self.scroll,
            mode: self.history_controls().scroll_restoration(),
        };
        self.start_checked_request(NavigationRequest {
            location, kind, mode: crate::http::FetchMode::Normal,
            request: crate::http::Request::Get, form_policy: None,
            link_origin: None, link_policy: None, native_form_origin: None,
            local: false,
        });
        true
    }

    fn poll_load_once(&mut self) -> bool {
        let pause_changed=if self.scripting.as_ref().is_some_and(|p|p.has_media_tasks()) {self.flush_embedded_video()} else {false};
        self.inspector.page_activity();
        let responsive_changed = self.process_responsive_images() | self.poll_responsive_image_events();
        let script_changed = self.poll_native_script_requests() | self.process_native_script_requests() | self.poll_dynamic_scripts()
            | self.process_script_requests()
            | self.poll_dynamic_stylesheets()
            | self.process_stylesheet_requests()
            | self.poll_dynamic_images()
            | self.poll_late_fonts()
            | self.process_image_requests();
        let script_changed = script_changed | self.resume_background_loading();
        let revision = self.network.revision();
        let mut changed = pause_changed | script_changed | responsive_changed | self.process_media_selection() | self.poll_embedded_video() | self.poll_media() | self.poll_audio() | self.poll_media_sync() | self.poll_downloads()
            || revision != self.last_network_revision
            || self.network_needs_tick();
        changed |= self.flush_embedded_video();
        self.last_network_revision = revision;
        if self.holding_close_preflight() || self.native_navigation_pending() || self.native_resources_block_loader() || self.waiting_for_native_history() { return changed; }
        if let Some(tail) = self.take_native_loader_tail() { return self.apply_loader_poll(tail) || changed; }
        let Some(worker) = &self.worker else {
            return changed;
        };
        let poll = worker.poll();
        changed |= self.apply_loader_poll(poll);
        if changed && self.view == View::Resources {
            self.refresh_resource_view();
        }
        changed | self.process_responsive_images()
    }

    // Shared delivery path: handoff completion retains the ordinary resource,
    // source-ID and load-event ordering without polling unrelated script work.
    fn apply_loader_poll(&mut self, mut poll: loader::Poll) -> bool {
        let mut changed = false;
        if let Some((id, text)) = poll.progress.take() {
            if self
                .pending
                .as_ref()
                .is_some_and(|pending| pending.id == id)
            {
                self.status = format!("{} | Esc stops", text);
                changed = true;
            }
        }
        if let Some((id, response)) = poll.download.take() {
            if self
                .pending
                .as_ref()
                .is_some_and(|pending| pending.id == id)
            {
                let blocked = self.pending.as_ref().and_then(|pending|
                    pending.attachment_policy.as_ref())
                    .and_then(|policy| policy.allows_link_download().err());
                if let Some(error) = blocked {
                    self.status = format!("Download: {error}");
                    self.failed = false;
                } else {
                    self.download_received(response);
                }
                self.address.set(&self.location.display());
                changed = true;
            }
        }
        if let Some((id, loaded)) = poll.document.take() {
            if self
                .pending
                .as_ref()
                .is_some_and(|pending| pending.id == id && !pending.committed)
            {
                let initial = match self.reserve_initial_native_page() {
                    Ok(initial) => initial,
                    Err(error) => {
                        self.error(error);
                        self.reject_loaded_navigation(&loaded.location.display(), true);
                        return true;
                    }
                };
                let pending = self.pending.as_mut().unwrap();
                pending.committed = true;
                pending.location = loaded.location.clone();
                pending.request = loaded.request.clone();
                let kind = pending.kind;
                pending.scroll_target = match kind {
                    NavigationKind::New
                    | NavigationKind::ScriptNew
                    | NavigationKind::ScriptReplace(None)
                        if loaded.location.fragment.is_some() =>
                    {
                        Some(LoadingScroll::Fragment)
                    }
                    _ => kind.restored_scroll().map(LoadingScroll::Offset),
                };
                let destination = pending.location.display();
                let images_pending = !loaded.assembled_local;
                let previous_epoch = self.script_epoch;
                if self.finish_reserved_navigation(kind, loaded, images_pending, initial) {
                    if self.native_navigation_pending() {
                        self.pending.as_mut().unwrap().committed = false;
                        self.hold_native_loader_tail(poll);
                        return true;
                    }
                    self.committed_request = Some(id);
                    self.status.push_str(" | Loading images; Esc stops");
                } else {
                    self.reject_loaded_navigation(&destination, self.script_epoch == previous_epoch);
                }
                changed = true;
            }
        }
        if self.native_page_active() {
            if let Some((id, update)) = poll.images.take() {
                if self.pending.as_ref().is_some_and(|p| p.id == id && p.committed) {
                    self.enqueue_native_resource(page_resource_events::Delivery::Initial(update));
                    self.hold_native_loader_tail(poll);
                    return true;
                }
            }
        }
        if let Some((id, mut update)) = poll.images {
            if self
                .pending
                .as_ref()
                .is_some_and(|pending| pending.id == id && pending.committed)
            {
                self.keep_available(&update);
                update.images.retain(|node, _| self.scripting.as_ref().is_none_or(|page| page.initial_image_current(*node)));
                update.animations.retain(|node, _| update.images.contains_key(node));
                update.outcomes.retain(|(node, _)| self.scripting.as_ref().is_none_or(|page| page.initial_image_current(*node)));
                // Dynamic and parser assets share the retained document bound.
                let nodes: Vec<_> = update.outcomes.iter().map(|(node, _)| *node).filter(|node| update.images.contains_key(node)).collect();
                for node in nodes {
                    let mut asset = crate::image::DecodedImage { bitmap: update.images.remove(&node).unwrap(), animation: update.animations.remove(&node), notice: None };
                    let result = self.fit_document_image(node, &mut asset);
                    if let Err(error) = result {
                        if let Some((_, success)) = update.outcomes.iter_mut().find(|(candidate, _)| *candidate == node) { *success = false; }
                        update.events.push(format!("IMAGE node {node}: {error}"));
                    } else {
                        self.animations.remove(&node);
                        if let Some(notice) = asset.notice { update.events.push(format!("IMAGE node {node}: {notice}")); }
                        self.images.insert(node, asset.bitmap);
                        if let Some(animation) = asset.animation { self.install_animations(HashMap::from([(node, animation)])); }
                    }
                }
                let has_images = update.outcomes.iter().any(|(_, success)| *success);
                self.events.extend(update.events);
                if let Some(page) = &mut self.scripting {
                    for &(node, success) in &update.outcomes { page.settle_initial_image(node, success); }
                }
                if has_images {
                    self.update_script_geometry();
                }
                if has_images && self.view == View::Page {
                    // Node IDs and the document realm remain stable. Reflow
                    // never rebuilds Forms or executes startup scripts again.
                    self.reflow();
                    self.restore_loading_scroll();
                    self.sync_editors();
                }
                for (node, success) in update.outcomes {
                    if let Some(page) = &mut self.scripting {
                        if page.initial_image_current(node) {
                            let outcome = page.finish_initial_image_event(&mut self.document, &mut self.forms, node, success);
                            if outcome.layout_changed { self.reflow(); }
                            self.resume_background_loading();
                        }
                    }
                }
                self.show_script_errors();
                changed = true;
            }
        }
        if let Some(completion) = poll.completed {
            if self
                .pending
                .as_ref()
                .is_some_and(|pending| pending.id == completion.id)
            {
                let pending = self.pending.take().unwrap();
                let retained_document = !pending.committed;
                changed = true;
                match completion.result {
                    Ok(end) if end.download => {
                        self.address.set(&self.location.display());
                        // A download has told its own news.
                        if !end.notice.is_empty() {
                            self.events.extend(end.events);
                            self.status = end.notice;
                            self.failed = false;
                        }
                    }
                    Ok(end) if pending.committed => {
                        self.events.extend(end.events);
                        self.opening_scroll = self.opening_scroll.take().or_else(|| match self.document_readiness() {
                            Some(None | Some("complete")) => None,
                            ready => pending.scroll_target.clone().map(|target| (target, ready.flatten())),
                        });
                        self.set_load_status(&end.notice, end.skipped);
                        self.show_start_failure();
                        let outcome = if self.native_page_active() { self.finish_native_page(); None }
                            else { self.page_document_turn().finish_loading() };
                        if outcome.is_some_and(|outcome| outcome.layout_changed) {
                            self.reflow();
                            if self.view == View::Page {
                                self.apply_loading_scroll(pending.scroll_target.clone());
                            }
                        }
                        self.validate_control_focus();
                        self.sync_editors();
                        self.show_script_errors();
                        self.failed = false;
                    }
                    Ok(_) => self.error("The loader finished without a document.".into()),
                    Err(error) => {
                        self.address.set(&self.location.display());
                        self.last_failed_navigation = Some(format!(
                            "{}\n{}\n{}",
                            pending.location.display(),
                            error,
                            if pending.committed {
                                "The new document is displayed; its remaining resources did not finish."
                            } else {
                                "The previous page is still displayed."
                            }
                        ));
                        self.error(format!(
                            "{}: {}",
                            fit_text(&pending.location.display(), 100),
                            error
                        ));
                    }
                }
                if retained_document { self.restore_retained_document_access(); }
            }
        }
        changed
    }

    fn restore_loading_scroll(&mut self) {
        let target = self
            .pending
            .as_ref()
            .and_then(|pending| pending.scroll_target.clone());
        self.apply_loading_scroll(target);
    }

    fn apply_loading_scroll(&mut self, target: Option<LoadingScroll>) {
        if target.as_ref().is_some_and(|target| self.defer_native_scroll(target)) { return; }
        match target {
            Some(LoadingScroll::Offset(scroll)) => {
                self.set_scroll(scroll.clamp(0, self.max_scroll()));
            }
            Some(LoadingScroll::Fragment) => self.jump_fragment(false),
            Some(LoadingScroll::NamedFragment(fragment, part)) => self.jump_to_fragment(&fragment, part, false),
            None => {}
        }
    }

    fn user_changed_loading_position(&mut self) {
        self.discard_deferred_native_scroll();
        self.opening_scroll = None;
        if let Some(pending) = &mut self.pending {
            pending.scroll_target = None;
        }
    }

    fn refresh_resource_view(&mut self) {
        let scroll = self.scroll;
        let focus = self.focus;
        let menu = self.menu;
        self.view = View::Source;
        self.toggle_view(View::Resources);
        self.set_scroll(scroll.clamp(0, self.max_scroll()));
        self.focus = focus;
        self.menu = menu;
    }
    pub fn wait_for_load(&mut self) {
        let started = std::time::Instant::now();
        while self.is_loading() {
            self.poll_load();
            // While already waiting for image I/O, service the displayed
            // document's queued tasks as the window event loop does. This
            // adds no post-load waiting; --wait-ms controls that separately.
            if self.is_loading() {
                self.poll_page_timer();
            }
            if started.elapsed() > std::time::Duration::from_secs(90) {
                self.stop_loading();
                self.error("Page loading exceeded the headless 90-second limit.".to_owned());
                break;
            }
            if self.is_loading() {
                // A page in its process answers many times while it opens.
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
    }

    pub fn next_script_timer(&self) -> Option<std::time::Instant> {
        if self.native_page_active() {
            self.settle_page_leave();
            return None;
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| !pending.committed)
            || self.resubmission.is_some()
            || !self.scripts_enabled
            || !self.document.scripting_enabled
        {
            return None;
        }
        self.scripting.as_ref()?.next_timer_deadline()
    }

    pub fn poll_script_timer(&mut self) -> bool {
        self.inspector.page_activity();
        if self.process_script_requests() {
            return true;
        }
        if self.next_script_timer().is_none() {
            return false;
        }
        let Some(outcome) = self.page_document_turn().poll_timer() else {
            return false;
        };
        if outcome.layout_changed {
            self.reflow();
        }
        self.validate_control_focus();
        self.sync_editors();
        if outcome.errors > 0 {
            self.status = format!(
                "JavaScript timer: {} error(s). Ctrl+I shows details.",
                outcome.errors
            );
            self.failed = false;
        }
        if self.view == View::Resources {
            // Refresh a diagnostic snapshot after asynchronous work, retaining
            // the reader's scroll position and the underlying page position.
            self.refresh_resource_view();
        }
        self.process_script_requests();
        true
    }

    fn validate_control_focus(&mut self) {
        if let Focus::Control(node) = self.focus {
            if self
                .forms
                .controls
                .get(&node)
                .is_none_or(|control| !control.focusable())
                || !self
                    .page
                    .controls
                    .iter()
                    .any(|control| control.node == node)
            {
                self.focus = Focus::Page;
            }
        }
        if self.select_popup.is_some_and(|popup| {
            if self.native_page_active() {
                return self.native_page_frame().is_some_and(|f| f.picker.as_ref().is_none_or(|p|p.node!=popup.node));
            }
            self.focus != Focus::Control(popup.node)
                || self
                    .forms
                    .controls
                    .get(&popup.node)
                    .is_none_or(|control| control.disabled || control.kind != Kind::Select)
        }) {
            self.select_popup = None;
            self.drag = Drag::None;
        }
    }

    pub fn script_timer_unavailable(&mut self) {
        self.suspend_media();
        if let Some(page) = &mut self.scripting {
            page.stop_timers("The operating system could not schedule the timer wake-up.");
        }
        self.animations.clear();
        self.svg_motions.stop();
        self.events.push(
            "Page timer could not be scheduled; image animations stopped at their current frame."
                .into(),
        );
        self.status = "Page timer could not be scheduled. Ctrl+I shows details.".into();
    }

    /// Optional headless settling time. It returns early when the queue empties;
    /// pending timers never extend the caller's fixed deadline.
    pub fn wait_for_script_timers(&mut self, duration: std::time::Duration) {
        let deadline = std::time::Instant::now() + duration;
        while std::time::Instant::now() < deadline {
            if self.poll_load() | self.poll_page_timer() {
                continue;
            }
            let due = match self.next_page_timer() {
                Some(due) => due,
                None if self.is_loading() || self.scripting.as_ref().is_some_and(|page|page.has_native_script_requests()) => {
                    std::time::Instant::now() + std::time::Duration::from_millis(10)
                }
                None => match self.ask_for_next_turn(deadline) {
                    Some(due) => due,
                    None => break,
                },
            };
            let wait = due
                .min(deadline)
                .saturating_duration_since(std::time::Instant::now());
            if !wait.is_zero() {
                std::thread::sleep(wait.min(std::time::Duration::from_millis(10)));
            }
        }
    }
    fn reject_loaded_navigation(&mut self, destination: &str, retained: bool) {
        if let Some(pending) = &mut self.pending { pending.committed = false; }
        self.cancel_pending();
        if retained { self.restore_retained_document_access(); }
        self.address.set(&self.location.display());
        let display = if retained { "The previous page is still displayed." }
                      else { "The document could not start." };
        self.last_failed_navigation = Some(format!("{destination}\n{}\n{display}", self.status));
    }

    fn finish_navigation(
        &mut self,
        kind: NavigationKind,
        loaded: impl loader::Waits,
        images_pending: bool,
    ) -> bool {
        let initial = match self.reserve_initial_native_page() {
            Ok(initial) => initial,
            Err(error) => { self.error(error); return false; }
        };
        self.finish_reserved_navigation(kind, loaded.waits(self.page_side), images_pending, initial)
    }

    fn finish_reserved_navigation(&mut self, mut kind: NavigationKind, mut loaded: Loaded<WaitingDocument>, images_pending: bool,
        initial: Option<native_page::InitialPageWorker>) -> bool {
        if let Some(timing) = loaded.document_timing.as_mut() {
            use crate::network_trace::NavigationType;
            timing.kind = match kind {
                NavigationKind::Reload { .. } => NavigationType::Reload,
                NavigationKind::History(..) => NavigationType::BackForward,
                _ => NavigationType::Navigate,
            };
        }
        if self.native_page_active() { return self.stage_native_navigation(kind, loaded, images_pending); }
        self.apply_history_replacement();
        self.save_scroll();
        let location = loaded.location.clone();
        let same = self.location == location && self.current_request == loaded.request;
        let Some(local) = self.history.local() else {
            self.error("The loaded document requires its page worker navigation commit.".into());
            return false;
        };
        let (mode, prepared) = {
            let stack = local.borrow();
            let mode = stack.current().filter(|entry| entry.document == self.script_epoch)
                .map(|entry| entry.scroll_restoration);
            let prepared = page_worker_history::prepare_document(
                &stack, kind, &location, &loaded.request, loaded.document_redirected,
                self.script_epoch.wrapping_add(1), same, None,
            );
            (mode, prepared)
        };
        let prepared = match prepared {
            Ok(prepared) => prepared,
            Err(error) => { self.error(error); return false; }
        };
        let mode = mode.map(|mode| {
            self.scripting.as_mut().map_or(mode, |page| {
                page.begin_document_retirement(&mut self.document, &mut self.forms, mode)
            })
        });
        let result = prepared.commit(&mut local.borrow_mut(), mode);
        let committed = match result {
            Ok(committed) => committed,
            Err(error) => { self.error(error); return false; }
        };
        if let (NavigationKind::Reload { mode, .. }, Some(terminal_mode)) = (&mut kind, committed.reload_mode) {
            *mode = terminal_mode;
            if let Some(pending) = self.pending.as_mut().filter(|pending| pending.committed) {
                pending.kind = kind;
                pending.scroll_target = kind.restored_scroll().map(LoadingScroll::Offset);
            }
        }
        self.history_index = local.borrow().index();
        if !self.commit_with_worker(location, loaded, images_pending, initial) { return false; }
        if let Some(local) = self.history.local() { self.history_index = local.borrow().index(); }
        self.apply_loading_scroll(kind.restored_scroll().map(LoadingScroll::Offset));
        if let (Some(previous), Some(local)) = (committed.previous_document, self.history.local()) {
            let result = local.borrow_mut().retag_document(
                previous,
                self.script_epoch,
                &self.location,
            );
            if let Err(error) = result {
                self.error(error);
                return true;
            }
        }
        self.save_scroll();
        self.apply_history_replacement();
        self.record_browsing_visit();
        true
    }
    pub fn home(&mut self) {
        self.close_browser_panel();
        if let Some(home) = self.profile.data().settings.home.clone() {
            match navigation::address(&home, &Location::home()) {
                Ok(location) => self.navigate(location),
                Err(error) => self.error(error),
            }
        } else {
            self.navigate(self.home_location.clone());
        }
    }
    pub fn reload(&mut self) {
        self.reload_with_mode(crate::http::FetchMode::Normal);
    }
    fn reload_with_mode(&mut self, mode: crate::http::FetchMode) {
        // Only browser-initiated reloads preempt the running turn. A page's
        // own queued reload must not interrupt a later author operation.
        let request = self.pending.as_ref().filter(|p| !p.committed)
            .map_or(&self.current_request, |p| &p.request);
        if !request.is_post() && !self.native_navigation_pending() {
            self.preempt_native_navigation();
        }
        self.reload_request(mode);
    }
    fn reload_request(&mut self, mode: crate::http::FetchMode) {
        self.apply_history_replacement();
        if let Some(pending) = self.pending.as_ref().filter(|pending| !pending.committed) {
            let (location, kind) = (pending.location.clone(), pending.kind);
            let request = pending.request.clone();
            let attachment_policy = pending.attachment_policy.clone();
            let mode = if pending.mode == crate::http::FetchMode::FullReload {
                pending.mode
            } else {
                mode
            };
            if request.is_post() {
                self.ask_resubmission_with_policy(location, request, kind, mode, attachment_policy);
            } else {
                self.start_network_request_with_link_origin(
                    location, kind, mode, crate::http::Request::Get,
                    None, None, attachment_policy,
                );
            }
            return;
        }
        let old = if self.view == View::Page {
            self.scroll
        } else {
            self.page_scroll
        };
        let kind = NavigationKind::Reload { viewport: old, mode: self.history_controls().scroll_restoration() };
        if self.native_page.enabled() || self.location.url.is_some() || crate::media::is_local_media(&self.location) {
            if self.current_request.is_post() {
                self.ask_resubmission(
                    self.location.clone(),
                    self.current_request.clone(),
                    kind,
                    mode,
                );
            } else {
                self.start_network(self.location.clone(), kind, mode);
            }
            return;
        }
        self.start_local_navigation(self.location.clone(), kind);
    }
    fn save_scroll(&mut self) {
        let scroll = if self.view == View::Page {
            self.scroll
        } else {
            self.page_scroll
        };
        let Some(local) = self.history.local() else { return; };
        let result = local.borrow_mut().set_scroll(scroll);
        if let Err(error) = result {
            self.error(error);
        }
    }
    fn ask_resubmission(
        &mut self,
        location: Location,
        request: crate::http::Request,
        kind: NavigationKind,
        mode: crate::http::FetchMode,
    ) {
        self.ask_resubmission_with_policy(location, request, kind, mode, None);
    }
    fn ask_resubmission_with_policy(
        &mut self,
        location: Location,
        request: crate::http::Request,
        kind: NavigationKind,
        mode: crate::http::FetchMode,
        attachment_policy: Option<crate::csp::PolicySet>,
    ) {
        let restore_stop = self.navigation_restores_stop() || self.history_traversal_restores_stop(kind);
        self.cancel_provisional_navigation();
        self.address.set(&self.location.display());
        let Some(token) = self.next_confirmation.checked_add(1) else {
            self.error("Navigation confirmation identity exhausted.".into());
            return;
        };
        self.next_confirmation = token;
        self.resubmission = Some(Resubmission {
            token,
            history_revision: self.inline_traversal_revision(kind),
            restore_stop,
            location,
            request,
            kind,
            mode,
            attachment_policy,
            offered: false,
        });
        self.status =
            "This page needs the previous POST form data. Confirm resending to continue.".into();
        self.failed = false;
        self.menu = false;
    }
    /// The platform owns the native dialog; no App reference crosses its modal
    /// message loop. Navigation invalidates the token before a delayed answer.
    pub fn take_resubmission_prompt(&mut self) -> Option<(u64, String)> {
        let question = self.resubmission.as_mut()?;
        if question.offered {
            return None;
        }
        question.offered = true;
        Some((question.token, question.location.display()))
    }
    pub fn confirm_resubmission(&mut self, token: u64, accepted: bool) {
        if !self
            .resubmission
            .as_ref()
            .is_some_and(|question| question.token == token && question.offered)
        {
            return;
        }
        let question = self.resubmission.take().unwrap();
        if accepted {
            if question.history_revision != self.inline_traversal_revision(question.kind) {
                self.apply_history_replacement();
                self.address.set(&self.location.display());
                self.status.clear();
                return;
            }
            self.start_checked_navigation(NavigationRequest {
                location: question.location, kind: question.kind, mode: question.mode, request: question.request,
                form_policy: question.attachment_policy,
                link_origin: None, link_policy: None, native_form_origin: None, local: false,
            }, question.restore_stop);
        } else {
            if question.restore_stop {
                self.stop_native_page();
            }
            self.status = "Form data was not resent.".into();
            self.failed = false;
        }
    }
    fn navigate(&mut self, location: Location) {
        self.navigate_location(location, false);
    }
    fn navigate_location(&mut self, location: Location, fragment_navigation: bool) {
        self.navigate_location_mode(location, fragment_navigation, false);
    }
    fn navigate_location_mode(
        &mut self,
        location: Location,
        fragment_navigation: bool,
        replace: bool,
    ) {
        self.navigate_location_mode_with_link_origin(location, fragment_navigation, replace, None, None);
    }
    fn navigate_location_mode_with_link_origin(
        &mut self,
        location: Location,
        fragment_navigation: bool,
        replace: bool,
        link_origin: Option<Option<crate::url::HttpUrl>>,
        link_policy: Option<crate::csp::PolicySet>,
    ) {
        self.invalidate_platform_requests();
        self.apply_history_replacement();
        let location = if location.url.is_none()
            && location.path.is_none()
            && self.home_location.path.is_some()
        {
            Location {
                fragment: location.fragment,
                ..self.home_location.clone()
            }
        } else {
            location
        };
        let same_document = location.url == self.location.url
            && location.path == self.location.path
            && location.root == self.location.root
            && (!self.current_request.is_post() || fragment_navigation)
            && !self.page_has_gone();
        if !same_document && (self.native_page.enabled() || location.url.is_some() || crate::media::is_local_media(&location)) {
            self.start_network_request_with_link_origin(
                location,
                if replace {
                    NavigationKind::ScriptReplace(None)
                } else {
                    NavigationKind::New
                },
                crate::http::FetchMode::Normal,
                crate::http::Request::Get,
                None,
                link_origin,
                link_policy,
            );
            return;
        }
        if !same_document {
            let kind = if replace { NavigationKind::ScriptReplace(None) } else { NavigationKind::New };
            self.start_local_navigation(location, kind);
            return;
        }
        self.cancel_provisional_navigation();
        if let Some(pending) = &mut self.pending {
            pending.location = location.clone();
            pending.scroll_target = location.fragment.as_ref().map(|_| LoadingScroll::Fragment);
        }
        self.last_failed_navigation = None;
        if self.route_native_fragment(&location, replace) { return; }
        self.save_scroll();
        if self.page_moves(Some((&location, replace))) { return; }
        let same = self.location == location;
        if !same {
            let Some(local) = self.history.local() else { return; };
            let mut history = local.borrow_mut();
            let entry = HistoryEntry {
                scroll_restoration: history.current().map(|entry| entry.scroll_restoration).unwrap_or_default(),
                location: location.clone(),
                scroll: self.scroll,
                request: self.current_request.clone(),
                document: self.script_epoch,
                data: Default::default(),
            };
            let result = history.update(entry, replace);
            if let Err(error) = result {
                drop(history);
                self.error(error);
                return;
            }
            self.history_index = history.index();
        }
        self.display_fragment(location);
    }
    fn display_fragment(&mut self, location: Location) {
        self.location = location;
        let outcome = self.scripting.as_mut().map(|page| {
            let changed = !page.same_committed_location(&self.location);
            page.commit_same_document_location(&mut self.document, &mut self.forms, &self.location, changed)
        });
        if self.base_is_document_url {
            self.base_location = self.location.clone();
        }
        self.show_fragment(self.location.fragment.clone(), outcome.is_some_and(|outcome| outcome.layout_changed), Ok(None));
        self.apply_history_replacement();
    }

    /// The user has gone somewhere in this document, so the window shows it.
    fn show_moved_page(&mut self, layout_changed: bool, to_page: bool) {
        self.address.set(&self.location.display());
        if self.view != View::Page {
            self.view = View::Page;
            self.alternate = None;
            self.reflow();
        }
        if layout_changed { self.reflow(); }
        if to_page || !matches!(self.focus, Focus::Control(_)) {
            self.focus = Focus::Page;
        }
        self.selection = None;
        self.drag = Drag::None;
        self.hover = None;
        self.menu = false;
        self.status.clear();
        self.failed = false;
    }

    fn show_fragment(&mut self, fragment: Option<String>, layout_changed: bool, part: Result<Option<IndicatedPart>, String>) {
        self.show_moved_page(layout_changed, self.native_page_active() || fragment.is_none());
        if fragment.as_deref() == Some("") { self.set_scroll(0); }
        let Some(fragment) = fragment else {
            self.document.fragment_focus_start.set(None);
            if !self.native_page_active() && self.page_document_turn().set_fragment_target(None) {
                self.reflow();
            }
            return;
        };
        match part {
            Ok(part) if !self.native_page_active() => self.jump_to_fragment(&fragment, part, true),
            Ok(part) => self.apply_loading_scroll(Some(LoadingScroll::NamedFragment(fragment, part))),
            Err(error) => {
                self.reflow();
                self.error(error);
            }
        }
    }

    fn history_move(&mut self, delta: isize) {
        if let Some(selection) = self.history_controls().select(delta) {
            self.apply_history_traversal(selection);
        } else {
            self.invalidate_platform_requests();
            self.apply_history_replacement();
        }
    }

    fn apply_history_traversal(&mut self, selection: crate::session_history::Traversal) {
        if self.route_worker_history_selection(selection) { return; }
        let view = self.history_controls();
        let Some(local) = self.history.local() else { return; };
        let Some(target) = local.borrow().traversal_target(selection, view).transpose() else {
            return;
        };
        self.invalidate_platform_requests();
        self.apply_history_replacement();
        let target = match target {
            Ok(target) => target,
            Err(error) => {
                self.error(error);
                return;
            }
        };
        let same_document = target.is_same_document(self.script_epoch, &self.location) && !self.page_has_gone();
        let index = target.index;
        if same_document {
            self.cancel_provisional_navigation();
            if let Some(pending) = &mut self.pending {
                pending.location.clone_from(&target.location);
            }
        }
        if same_document {
            self.save_scroll();
            let Some(local) = self.history.local() else { return; };
            let changed = local.borrow().index() != index;
            let result = local.borrow_mut().traverse(index);
            if let Err(error) = result {
                self.error(error);
                return;
            }
            self.location.clone_from(&target.location);
            let outcome = self.scripting.as_mut().map(|page| {
                page.commit_same_document_location(
                    &mut self.document, &mut self.forms, &self.location, changed,
                )
            });
            let restored_scroll = self.history.local().unwrap().borrow().scroll_after_popstate(&target);
            if let Some(pending) = &mut self.pending {
                pending.scroll_target = restored_scroll.map(LoadingScroll::Offset);
            }
            if self.base_is_document_url {
                self.base_location = self.location.clone();
            }
            self.address.set(&self.location.display());
            if self.view != View::Page {
                self.view = View::Page;
                self.alternate = None;
                self.reflow();
            }
            self.history_index = index;
            if changed { self.document.fragment_focus_start.set(None); }
            let target_changed = changed && self.page_document_turn()
                .select_fragment_target(target.location.fragment.as_deref(), || Ok(()))
                .is_ok_and(|(_, changed)| changed);
            if target_changed || outcome.is_some_and(|outcome| outcome.layout_changed) { self.reflow(); }
            self.apply_loading_scroll(restored_scroll.map(LoadingScroll::Offset));
            self.selection = None;
            self.focus = Focus::Page;
            self.status.clear();
            self.failed = false;
            self.apply_history_replacement();
            return;
        }
        self.open_history_destination(index, target.location, target.request, target.restored_scroll);
    }

    fn open_history_destination(&mut self, index: usize, location: Location, request: crate::http::Request, scroll: Option<i32>) {
        if self.native_page.enabled() || location.url.is_some() || crate::media::is_local_media(&location) {
            if request.is_post() {
                self.ask_resubmission(
                    location,
                    request,
                    NavigationKind::History(index, scroll),
                    crate::http::FetchMode::Normal,
                );
            } else {
                self.start_network(
                    location,
                    NavigationKind::History(index, scroll),
                    crate::http::FetchMode::Normal,
                );
            }
            return;
        }
        self.start_local_navigation(location, NavigationKind::History(index, scroll));
    }
    fn follow(&mut self, href: &str) {
        if href == "about:themes" && self.home_search_authorized() {
            self.show_theme_catalog();
            return;
        }
        self.apply_history_replacement();
        match navigation::resolve(href, &self.base_location) {
            Ok(location) => self.navigate_location_mode_with_link_origin(
                location, href.contains('#'), false,
                Some(self.location.url.clone()), Some(self.document_policy.clone()),
            ),
            Err(e) => self.error(e),
        }
    }
    // Later worker-owned history admission already reserved the document owner.
    fn commit(&mut self, location: Location, loaded: Loaded<WaitingDocument>, images_pending: bool) -> bool {
        self.commit_with_worker(location, loaded, images_pending, None)
    }

    fn commit_with_worker(&mut self, location: Location, loaded: Loaded<WaitingDocument>, images_pending: bool,
        reserved: Option<native_page::InitialPageWorker>) -> bool {
        if loaded.document_address_space.is_none() { self.local_network_access.retire_document(); }
        self.invalidate_platform_requests();
        self.hide_passwords();
        self.cancel_embedded_video();
        self.embedded_video=None;
        self.cancel_script_requests();
        self.script_epoch = self.script_epoch.wrapping_add(1);
        self.scroll_x = 0;
        self.visibility.clear();
        self.committed_request = None;
        self.opening_scroll = None;
        self.network = loaded.network.clone().unwrap_or_default();
        self.resource_network = self.network.clone();
        self.load_network = loaded.allowance;
        self.cookie_same_site = loaded.cookie_same_site;
        self.current_request = loaded.request;
        self.resubmission = None;
        let scripts = loaded.scripts;
        self.inspector.navigation(&scripts);
        self.scripting_blocked = loaded.scripting_blocked;
        self.document_policy = loaded.csp.clone();
        self.document_address_space = loaded.document_address_space;
        self.base_location = loaded.base;
        self.base_is_document_url = loaded.base_is_document_url;
        self.inline_svg_sources.clear();
        self.stylesheet_cache = loaded.stylesheet_cache.map(|prepared| prepared.into_cache());
        // The viewport may have changed since loading began. Startup scripts
        // can synchronously request styles before the first reflow.
        let mut waiting = loaded.document;
        let video = waiting.video.take();
        let trusted_home = home_search::source_authorized(&loaded.raw, &location, &self.home_location);
        if trusted_home { self.stylesheet_cache = None; }
        let settings = &self.profile.data().settings;
        let start = page_startup::DocumentStart {
            number: waiting.number(),
            scripting: self.scripts_enabled && self.scripting_blocked.is_none(),
            environment: Some(self.css_media_environment()),
            home: trusted_home.then(|| theme_home::HomeLook::new(settings.theme_id, settings.theme_decorations, &location)),
        };
        let native_owner = self.native_page.enabled();
        let (installed, mut initial) = if native_owner {
            // Until the first frame the window has the title and the type of
            // the document. No page command runs on this record.
            let mut display = crate::html::parse("");
            display.title.clone_from(&waiting.title);
            display.content_type.clone_from(&waiting.content_type);
            display.media_environment = start.environment;
            display.scripting_enabled = start.scripting;
            (page_document::PageDocument::with_forms(display, Forms::default()), None)
        } else {
            let document = match start.open(self.page_side) {
                Ok(document) => *document,
                Err(error) => { self.error(error); return false; }
            };
            match loaded.initial_viewport.filter(|_| !trusted_home).and_then(|ready| ready.into_parts(start.scripting)) {
                Some((forms, viewport)) => (page_document::PageDocument::with_forms(document, forms), Some(viewport)),
                None => (page_document::PageDocument::new(document), None),
            }
        };
        self.page_document_turn().install(installed);
        self.raw = loaded.raw;
        self.styles = loaded.styles;
        self.style_bases = loaded.style_bases;
        self.backgrounds.clear();
        self.background_animations.clear();
        self.background_requests.clear();
        self.pending_backgrounds.clear();
        self.svg_sprites = Default::default();
        self.late_fonts = Default::default();
        self.background_generation = 0;
        self.fonts = self.base_fonts.clone();
        self.fonts.extend(&loaded.fonts);
        self.images = loaded.images;
        self.image_densities = loaded.image_densities;
        self.responsive_images = responsive_images::State::new(loaded.image_environment);
        self.animations.clear();
        self.install_animations(loaded.animations);
        self.events = loaded.events;
        self.install_media(loaded.media,loaded.media_node,false);
        self.install_audio(loaded.audio);
        self.install_media_sync();
        self.last_failed_navigation = None;
        self.source = location.path.clone();
        self.location = location;
        let (sequence, origin_generation) = self.location.url.as_ref()
            .and_then(|url| self.cookies.context_state(url).ok())
            .unwrap_or((0, 0));
        self.context_clear_seen = origin_generation;
        self.context_clear_observed = sequence;
        self.prepare_embedded_video(video);
        if !native_owner { self.remember_visit(); }
        self.close_bookmark_popup();
        self.view = View::Page;
        self.alternate = None;
        self.smooth_root_scroll = None;
        self.set_scroll(0);
        self.wheel_remainder = 0;
        self.wheel_remainder_x = 0;
        self.pending_surrogate = None;
        self.selection = None;
        self.drag = Drag::None;
        self.hover = None;
        self.menu = false;
        self.focus = Focus::Page;
        self.address.set(&self.location.display());
        self.set_load_status(&loaded.notice, loaded.skipped);
        self.failed = false;
        if native_owner {
            let context = self.page_startup(loaded.document_timing, loaded.image_sources, images_pending).into_owned();
            if let Err(error) = self.install_native_page(waiting, start, context, scripts, loaded.csp, images_pending, reserved) {
                // Keep even an unexpected startup-channel failure from exposing
                // the incoming document to standalone synchronous reflow.
                self.fail_native_install(error);
                return false;
            }
            self.remember_visit();
            if self.location.fragment.is_some() { self.jump_fragment(true); }
            return true;
        }
        let start = if self.document.scripting_enabled { Some(page_document::start_scripting(&self.document)) } else { None };
        let not_started = matches!(start, Some(Err(_)));
        if let Some(Err(reason)) = start {
            self.scripting_blocked = Some(reason);
        } else if let Some(Ok(mut page)) = start {
            let Some(local) = self.history.local() else {
                self.error("Page startup requires the active document owner.".into());
                return false;
            };
            self.page_startup(loaded.document_timing, loaded.image_sources, images_pending)
                .bind(&mut page, &self.document, local);
            // Startup scripts and DOMContentLoaded can select CSS images too.
            // Commit their real resource plan before the window-load checkpoint.
            let outcome = self.page_document_turn().start_before_load(page, &scripts, &loaded.csp);
            if outcome.layout_changed { initial = None; }
        }
        self.reflow_with_initial(initial);
        if !images_pending {
            let outcome = self.page_document_turn().finish_loading();
            if outcome.is_some_and(|outcome| outcome.layout_changed) { self.reflow(); }
        }
        self.jump_fragment(true);
        self.show_script_errors();
        if not_started { self.status = SCRIPTS_NOT_STARTED.into(); }
        self.flush_embedded_video();
        true
    }
    fn set_load_status(&mut self, notice: &str, skipped: usize) {
        self.status = if skipped == 0 {
            notice.to_owned()
        } else {
            format!(
                "{}{}{} resource(s) skipped. Ctrl+I shows details.",
                notice,
                if notice.is_empty() { "" } else { " | " },
                skipped
            )
        };
    }
    fn show_script_errors(&mut self) {
        self.apply_script_scroll();
        // Committed media effects survive a producer error. Apply their issue
        // time before selection or a fresh snapshot can replace the projection.
        self.apply_media_pause();
        self.process_media_selection();
        self.apply_history_replacement();
        let script_errors = self.scripting.as_ref().map_or(0, |page| page.error_count());
        self.count_script_errors(script_errors);
    }
    fn count_script_errors(&mut self, script_errors: usize) {
        if script_errors != 0 {
            self.status = format!("JavaScript subset: {script_errors} script error(s). Ctrl+I shows details; Ctrl+J toggles scripting.");
        }
    }
    fn jump_fragment(&mut self, focus: bool) {
        let Some(fragment) = self.location.fragment.clone() else { return; };
        if self.defer_native_scroll(&LoadingScroll::Fragment) || self.page_moves(None) { return; }
        self.jump_to_fragment(&fragment, None, focus);
    }

    fn show_indicated_part(&mut self, part: IndicatedPart) -> layout::FragmentScroll {
        let height = self.viewport_height();
        self.anchor_geometry_scope = std::rc::Rc::new(());
        self.hover = None;
        fragment_place::show(&mut self.page, &self.document, part, height, self.zoom)
    }

    fn jump_to_fragment(&mut self, fragment: &str, part: Option<IndicatedPart>, focus: bool) {
        if let Some(part) = part {
            let result = self.show_indicated_part(part);
            self.apply_fragment_scroll(fragment, result);
            if focus { self.focus_standalone_fragment(part); }
        } else if !self.native_page_active() {
            match self.page_document_turn().reveal_fragment(Some(fragment), || Ok(())) {
                Ok((part, changed)) => {
                    if changed { self.reflow(); }
                    let result = self.show_indicated_part(part);
                    self.apply_fragment_scroll(fragment, result);
                    if focus { self.focus_standalone_fragment(part); }
                }
                Err(error) => {
                    self.reflow();
                    self.error(error);
                }
            }
        }
    }

    fn focus_standalone_fragment(&mut self, part: IndicatedPart) {
        let IndicatedPart::Element(node) = part else {
            self.focus = Focus::Page;
            return;
        };
        if !self.document.connected_fragment_element(node, || Ok(())).unwrap_or(false) { return; }
        let previous = self.document.native_focus.get();
        self.focus = Focus::Page;
        self.focus_control_with_scroll(node, false);
        self.script_begin_job();
        self.script_focus_transition(previous, Some(node));
        self.document.fragment_focus_start.set(Some(node));
    }

    fn apply_fragment_scroll(&mut self, fragment: &str, target: layout::FragmentScroll) {
        match target {
            layout::FragmentScroll::Top => self.set_scroll(0),
            layout::FragmentScroll::Position(y) => self.set_scroll(y),
            layout::FragmentScroll::Stay => {}
            layout::FragmentScroll::Missing => self.status = format!("No anchor named {}", fragment),
        }
    }
    fn reflow(&mut self) {
        self.reflow_with_initial(None);
    }
    fn reflow_with_initial(&mut self, initial: Option<loader::PreparedViewport>) {
        if self.native_page_active() {
            self.request_visual_update();
            return;
        }
        self.viewport_reflow.retire();
        let selected = self.places_to_keep();
        self.sync_native_focus_css();
        let svg_started=std::time::Instant::now();
        let environment=Some(self.css_media_environment());
        self.show_window_size();
        let previous_svg_error=self.status.starts_with("Inline SVG");
        let svg_complete=self.sync_inline_svg(svg_started);
        self.anchor_geometry_scope = std::rc::Rc::new(());
        if let Some(report)=&mut self.alternate {report.media_environment=environment;}
        self.inspector.invalidate();
        self.select_popup = None;
        let prepared = initial
            .filter(|_| svg_complete && self.inline_svg_sources.is_empty() && self.images.is_empty())
            .and_then(|ready| ready.take_for(self.width - 12, self.viewport_height(), self.zoom, &self.base_fonts, &self.document));
        let retained_nested_scrolls = self.page.nested_scrolls().clone();
        let retained_nested_scrolls_x = self.page.nested_scrolls_x().clone();
        self.page = if let Some(doc) = &self.alternate {
            layout::build_viewport_with_fonts(
                doc,
                self.width - 12,
                self.viewport_height(),
                self.zoom,
                &HashMap::new(),
                &HashMap::new(),
                None,
                &self.base_fonts,
            )
        } else if let Some(viewport) = prepared {
            layout::Layout::from_parts(viewport, self.stylesheet_cache.clone())
        } else {
            let sizes = self.picture_sizes(&self.inline_svg_sources);
            let checked = self.live_controls();
            layout::build_viewport_with_fonts_cached(
                &self.document,
                self.width - 12,
                self.viewport_height(),
                self.zoom,
                &self.styles,
                &sizes,
                Some(&checked),
                &self.fonts,
                self.stylesheet_cache.as_ref(),
            )
        };
        if self.alternate.is_none() {
            for (node, offset) in retained_nested_scrolls {
                let _ = self.page.set_nested_scroll(&self.document, node, offset);
            }
            for (node, offset) in retained_nested_scrolls_x {
                let _ = self.page.set_nested_scroll_x(&self.document, node, offset);
            }
            if let Some(scripting) = &self.scripting {
                for (node, offset) in scripting.nested_scrolls() {
                    let _ = self.page.set_nested_scroll(&self.document, node, offset);
                }
                for (node, offset) in scripting.nested_scrolls_x() {
                    let _ = self.page.set_nested_scroll_x(&self.document, node, offset);
                }
            }
            self.page.set_root_scroll_x(self.scroll_x, self.width - 12);
        }
        self.finish_viewport_reflow(svg_started, svg_complete, previous_svg_error, selected);
    }

    fn finish_viewport_reflow(&mut self, svg_started: std::time::Instant, svg_complete: bool, previous_svg_error: bool, selected: Option<selection_place::Places>) {
        if self.alternate.is_none() {
            self.stylesheet_cache = self.page.stylesheet_cache.clone();
            let viewports_complete=self.sync_inline_svg_viewports(svg_started);
            if previous_svg_error && svg_complete && viewports_complete && self.status.starts_with("Inline SVG") {self.status="Ready".into();}
        }
        self.sync_svg_motions();
        self.sync_background_images();
        self.sync_media_controls();
        self.observe_layout();
        self.rebuild_link_colors();
        if self.alternate.is_none() {
            let viewport_height = self.viewport_height();
            let sizes = self.scripting.as_ref().map(|_| self.picture_sizes(&self.inline_svg_sources));
            if let (Some(scripting), Some(sizes)) = (&mut self.scripting, sizes) {
                scripting.sync_geometry(
                    self.width - 12,
                    viewport_height,
                    self.zoom,
                    sizes,
                    &self.page,
                );
            }
        } else {
            self.update_script_geometry();
        }
        self.selection = selected.and_then(|places| places.find(&*self.page));
        self.laid_out = Some((self.script_epoch, self.view));
        self.drag = Drag::None;
        if !self.apply_script_scroll() {
            self.set_scroll(self.scroll.clamp(0, self.max_scroll()));
        }
        self.update_find(false);
        self.validate_control_focus();
        if self.sync_native_focus_css(){self.reflow();}
        self.refresh_native_hover();
    }
    pub fn resize(&mut self, width: i32, height: i32) {
        let width = width.clamp(1, 8192);
        let height = height.clamp(1, 8192);
        let changed = self.width != width || self.height != height;
        self.width = width;
        self.height = height;
        self.keep_menu_selection_visible();
        let mut deferred = false;
        if changed {
            self.chrome.hover = None;
            self.chrome.pressed = None;
            if self.chrome.focus.is_some_and(|action| self.chrome_rect(action).is_none()) {
                self.focus_chrome(chrome::ChromeAction::Menu);
            }
            if self.native_page_active() && self.view == View::Page {
                self.request_visual_update();
                deferred = true;
            } else {
                deferred = self.schedule_viewport_reflow();
                if !deferred { self.reflow(); }
                self.process_responsive_images();
            }
        }
        if !deferred { self.set_scroll(self.scroll.clamp(0, self.max_scroll())); }
        self.sync_editors();
    }
    pub fn set_zoom(&mut self, zoom: f32) {
        self.smooth_root_scroll = None;
        if !zoom.is_finite() {
            return;
        }
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        if zoom == self.zoom { return; }
        let fraction = self.scroll as f32 / self.page.height.max(1) as f32;
        self.zoom = zoom;
        self.reflow();
        self.process_responsive_images();
        self.set_scroll(((fraction * self.page.height as f32) as i32).clamp(0, self.max_scroll()));
        self.sync_editors();
    }
    fn step_zoom(&mut self, percentage_points: i32) {
        let percent = (self.zoom * 100.0).round() as i32;
        self.set_zoom(percent.saturating_add(percentage_points) as f32 / 100.0);
    }
    pub fn content_top(&self) -> i32 {
        self.chrome_bottom() + if self.find_open { FIND_HEIGHT } else { 0 }
    }
    pub fn viewport_height(&self) -> i32 {
        (self.content_bottom() - self.content_top()).max(1)
    }
    pub fn max_scroll(&self) -> i32 {
        if self.native_page_active() {
            return self.native_page_frame().map_or(self.scroll.max(0), |frame|
                (frame.shown.height - self.viewport_height()).max(0));
        }
        (self.page.height - self.viewport_height()).max(0)
    }
    fn apply_script_scroll(&mut self) -> bool {
        let Some(page) = self.scripting.as_mut() else { return false; };
        let nested = page.take_nested_scroll_requests();
        let nested_x = page.take_nested_scroll_x_requests();
        let root = page.take_viewport_scroll_request();
        let root_x = page.take_viewport_scroll_x_request();
        let instant_root = page.take_instant_root_scroll();
        let smooth_root = page.take_smooth_root_scroll_target();
        let mut changed = false;
        if instant_root && self.smooth_root_scroll.take().is_some() { changed = true; }
        if self.alternate.is_none() {
            for (node, target) in nested {
                if self.page.set_nested_scroll(&self.document, node, target).unwrap_or(false) {
                    changed = true;
                }
            }
            for (node, target) in nested_x {
                if self.page.set_nested_scroll_x(&self.document, node, target).unwrap_or(false) {
                    changed = true;
                }
            }
        }
        if changed {
            self.anchor_geometry_scope = std::rc::Rc::new(());
            self.select_popup = None;
            self.hover = None;
        }
        if let Some(target) = root {
            self.smooth_root_scroll = None;
            if self.view == View::Page {
                self.set_scroll(target);
            } else {
                // Source and Resources have their own viewport. Update the saved
                // page position for restoration when the document is shown again.
                self.page_scroll = target;
            }
            changed = true;
        }
        if let Some(target) = root_x {
            self.smooth_root_scroll = None;
            self.set_scroll_x(target);
            changed = true;
        }
        if let Some((x, y)) = smooth_root {
            self.smooth_root_scroll = None;
            if self.view == View::Page && self.alternate.is_none()
                && !self.native_page_active() && (x != self.scroll_x || y != self.scroll) {
                let now = std::time::Instant::now();
                self.smooth_root_scroll = Some(SmoothRootScroll {
                    from_x: self.scroll_x, from_y: self.scroll, to_x: x, to_y: y,
                    started: now, next_tick: now + std::time::Duration::from_millis(16),
                });
                changed = true;
            }
        }
        changed
    }
    fn set_scroll_x(&mut self, scroll: i32) {
        if self.view != View::Page {
            if scroll != self.scroll_x { self.smooth_root_scroll = None; }
            self.scroll_x = scroll.max(0);
            if let Some(page) = &mut self.scripting { page.set_geometry_scroll_x(self.scroll_x); }
            return;
        }
        let (least, most) = self.input_viewport().map_or((0, 0), |viewport|
            crate::layout::NodeGeometry::sideways_range(viewport.scroll_width(), self.width - 12, viewport.from_right()));
        let scroll = scroll.clamp(least, most);
        let moved = scroll != self.scroll_x;
        if moved {
            self.smooth_root_scroll = None;
            self.anchor_geometry_scope = std::rc::Rc::new(());
            self.select_popup = None;
            self.hover = None;
        }
        self.scroll_x = scroll;
        if !self.native_page_active() { self.page.set_root_scroll_x(scroll, self.width - 12); }
        if let Some(page) = &mut self.scripting { page.set_geometry_scroll_x(scroll); }
        if moved { self.refresh_native_hover(); }
        if moved && self.native_page_active() { self.request_visual_update(); }
    }
    fn set_scroll(&mut self, scroll: i32) {
        let scroll = scroll.clamp(0, self.max_scroll());
        let moved=scroll!=self.scroll;
        if moved {
            self.smooth_root_scroll = None;
            self.anchor_geometry_scope = std::rc::Rc::new(());
            self.select_popup = None;
            self.hover = None;
        }
        self.scroll = scroll;
        self.page.set_scroll(self.scroll);
        if let Some(page) = &mut self.scripting {
            page.set_geometry_scroll(if self.view == View::Page { self.scroll } else { self.page_scroll });
            page.set_geometry_scroll_x(self.scroll_x);
        }
        if moved{self.refresh_native_hover();}
        if moved && self.native_page_active() { self.request_native_scroll(); }
    }
    fn scroll_for_user(&mut self, position: i32) {
        self.smooth_root_scroll = None;
        self.user_changed_loading_position();
        self.set_scroll(position);
    }
    /// Whether the page keeps the user from scrolling it sideways, and up and
    /// down. https://www.w3.org/TR/css-overflow-3/#valdef-overflow-hidden
    fn page_held(&self) -> [bool; 2] {
        if self.view != View::Page { return [false; 2]; }
        self.input_viewport().map_or([false; 2], |viewport| viewport.held())
    }
    /// Whether there is a bar at the side of the page.
    pub(super) fn has_scrollbar(&self) -> bool { self.max_scroll() > 0 && !self.page_held()[1] }
    /// Scrolls for a wheel, a key or the bar.
    pub(super) fn scroll_to(&mut self, position: i32) {
        if !self.page_held()[1] { self.scroll_for_user(position); }
    }
    pub fn scroll_by(&mut self, delta: i32) {
        self.scroll_to(self.scroll.saturating_add(delta));
    }
    pub fn wheel(&mut self, delta: i32, ctrl: bool) {
        self.wheel_with_target(delta, ctrl, None, false);
    }

    pub(crate) fn wheel_with_target(&mut self, delta: i32, ctrl: bool, target: Option<(i32, i32)>, horizontal: bool) {
        if self.downloads_wheel(delta) || self.bookmark_bar_wheel(delta) {
            return;
        }
        if self.menu {
            self.chrome_wheel(delta);
            return;
        }
        if self.browser_panel.is_some() {
            self.browser_wheel(delta);
            return;
        }
        self.user_changed_loading_position();
        self.smooth_root_scroll = None;
        if ctrl {
            self.set_zoom(self.zoom + delta as f32 / 1200.0);
            return;
        }
        if let (Some(popup), Some(bounds)) = (self.select_popup, self.select_popup_box()) {
            let rows = self.select_row_count(popup.node);
            let popup = self.select_popup.as_mut().unwrap();
            popup.wheel_remainder = popup.wheel_remainder.saturating_add(delta);
            let steps = popup.wheel_remainder / 120;
            popup.wheel_remainder %= 120;
            popup.first = (popup.first as i32)
                .saturating_sub(steps.saturating_mul(3))
                .clamp(0, rows.saturating_sub(bounds.visible) as i32)
                as usize;
            if self.native_page_active() { self.request_native_presentation(); }
            return;
        }
        let remainder = if horizontal { &mut self.wheel_remainder_x } else { &mut self.wheel_remainder };
        *remainder = remainder.saturating_add(delta.saturating_mul(72));
        let pixels = *remainder / 120;
        *remainder %= 120;
        let movement = -pixels;
        let mut remaining = movement;
        let mut nested_changed = false;
        if let Some((x, y)) = target.filter(|&(x, y)|
            self.view == View::Page && self.alternate.is_none() && !self.native_page_active()
                && x >= 0 && x < self.width - 12
                && y >= self.content_top() && y < self.content_bottom()) {
            let page_y = y - self.content_top() + self.scroll;
            for panel in self.page.nested_scrollports_at(&self.document, x, page_y, horizontal) {
                if remaining == 0 { break; }
                let previous = (if horizontal { self.page.nested_scrolls_x() } else { self.page.nested_scrolls() })
                    .get(&panel).copied().unwrap_or(0);
                let (least, most) = self.page.scroll_range(panel, horizontal).unwrap_or((0, 0));
                let next = previous.saturating_add(remaining).clamp(least, most);
                let changed = if horizontal {
                    self.page.set_nested_scroll_x(&self.document, panel, next)
                } else {
                    self.page.set_nested_scroll(&self.document, panel, next)
                }.unwrap_or(false);
                if next != previous && changed {
                    let actual = (if horizontal { self.page.nested_scrolls_x() } else { self.page.nested_scrolls() })
                        .get(&panel).copied().unwrap_or(0);
                    if let Some(scripting) = &mut self.scripting {
                        if horizontal { scripting.sync_nested_scroll_x(&self.document, panel, actual); }
                        else { scripting.sync_nested_scroll(&self.document, panel, actual); }
                    }
                    remaining = remaining.saturating_sub(actual.saturating_sub(previous));
                    nested_changed = true;
                }
            }
        }
        if nested_changed {
            self.anchor_geometry_scope = std::rc::Rc::new(());
            self.hover = None;
            self.refresh_native_hover();
        }
        if horizontal && (remaining != 0 || !nested_changed) && self.view == View::Page && !self.page_held()[0] {
            self.set_scroll_x(self.scroll_x.saturating_add(remaining));
        }
        if !horizontal && (remaining != 0 || !nested_changed) { self.scroll_by(remaining); }
    }
    pub fn title(&self) -> String {
        let title = if self.document.title.is_empty() {
            "Untitled"
        } else {
            &self.document.title
        };
        let view = match self.view {
            View::Page => "",
            View::Source => "Source: ",
            View::Resources => "Resources: ",
        };
        format!(
            "{}{} - ChezCat",
            view,
            title.chars().take(160).collect::<String>()
        )
    }
    pub fn show_source(&mut self) {
        self.toggle_view(View::Source);
    }
    pub fn show_resources(&mut self) {
        self.toggle_view(View::Resources);
    }
    fn script_activity(&self) -> String {
        if !self.scripts_enabled {
            "JavaScript is OFF. Ctrl+J enables it and reloads the page.".to_owned()
        } else if let Some(reason) = &self.scripting_blocked {
            format!("JavaScript blocked on this page: {reason}")
        } else if self.native_page_active() {
            self.native_page_frame().and_then(|frame| frame.script_report.as_deref().map(str::to_owned))
                .unwrap_or_else(|| "Awaiting a completed document activity snapshot.".into())
        } else {
            self.scripting
                .as_ref()
                .map(|page| page.report())
                .unwrap_or_else(|| "No active page runtime.".into())
        }
    }
    /// Original decoded source of the displayed document, before DOM mutations.
    pub fn document_source(&self) -> &str {
        &self.raw
    }
    /// Export the current activity without changing the view or executing code.
    pub fn activity_report(&self) -> String {
        let mut report = format!(
            "{} activity report\nStatus: {}\nPage title: {}\nJavaScript enabled: {}\nImages enabled: {}\n\nTRUST FILE: {}\n\nLAST FAILED NAVIGATION: {}\n\nDOCUMENT: {}\nCONTENT ROOT / ORIGIN: {}\n\n{}\n\nJavaScript\n{}\n",
            crate::http::USER_AGENT,
            self.status,
            self.document.title,
            self.scripts_enabled,
            self.images_enabled,
            self.trust.description(),
            self.last_failed_navigation.as_deref().unwrap_or("None"),
            self.location.display(),
            self.location.root.as_ref().map(|p| p.display().to_string())
                .or_else(|| self.location.url.as_ref().map(|url| url.origin().to_string()))
                .unwrap_or_else(|| "bundled".to_owned()),
            self.events.join("\n\n"),
            self.script_activity(),
        );
        let sheets = self.page_notes().map_or_else(|| crate::css::stylesheet_diagnostics(&self.document, &self.styles), |notes| notes.sheets.clone());
        for error in sheets { report.push_str(&format!("CSS: {error}\n")); }
        if let Some(notice) = self.page_limit_notice() { report.push_str(&format!("LAYOUT: {notice}\n")); }
        report.push_str(&self.opacity_paint_report());
        report.push_str(&self.stage_report());
        report.push_str(&self.media_report());
        report.push_str(&self.audio_report());
        report
    }
    /// Saved reports can leave the machine. Keep the interactive Resources view exact.
    pub fn activity_report_export(&self) -> String {
        let report = self.activity_report();
        let trust = self.trust.description();
        let report = if trust.is_empty() { report } else {
            report.replace(trust, self.trust.report_description())
        };
        redact_activity_export_text(&report)
    }
    fn toggle_view(&mut self, requested: View) {
        self.apply_script_scroll();
        self.invalidate_platform_requests();
        let view = if self.view == requested {
            View::Page
        } else {
            requested
        };
        if self.view == View::Page {
            self.page_scroll = self.scroll;
        }
        self.view = view;
        self.set_scroll(0);
        self.focus = Focus::Page;
        self.menu = false;
        if self.native_page_active() {
            self.alternate = None;
            self.scroll = if view == View::Page { self.page_scroll } else { 0 };
            self.request_visual_update();
            return;
        }
        self.alternate = self.alternate_input(view).map(|input| {
            let scripting = if view == View::Resources { self.script_activity() } else { String::new() };
            html::parse(&input.markup(&scripting))
        });
        self.reflow();
        if view == View::Page {
            self.set_scroll(self.page_scroll.clamp(0, self.max_scroll()));
        }
    }
}

impl App {
    fn address_rect(&self) -> (i32, i32) {
        let (left, _, width, _) = self.address_shell_rect();
        let tools = if width >= MIN_ZOOM_ADDRESS_WIDTH { 168 } else if width >= 80 { 48 } else { 0 };
        (left, (width - tools).max(0))
    }
    fn sync_native_focus_css(&mut self)->bool{
        self.follow_page_focus();
        let held=self.document.native_focus.get();
        let next=if self.view==View::Page && self.alternate.is_none(){
            if let Focus::Control(node)=self.focus{self.forms.controls.get(&node).filter(|c|c.focusable()).and_then(|_|self.page.controls.iter().any(|c|c.node==node).then_some(node))}
            else{held.filter(|node|self.focus==Focus::Page && self.page.focus_areas.contains(node) && !self.forms.controls.contains_key(node))}
        }else{None};
        if held==next{return false;}
        if self.scripting.is_none(){crate::focusable::move_to(&self.document,&mut self.forms,next);}
        else{crate::focusable::place(&self.document,&self.forms,next);}
        self.invalidate_script_geometry();true
    }
    fn apply_native_focus_css(&mut self){
        if !self.sync_native_focus_css(){return;}
        self.reflow_preserving_drag();
    }
    pub(super) fn reflow_preserving_drag(&mut self){
        // CSS state changes must not discard the caret/drag committed by the
        // native press. A vanished control still cancels its old drag owner.
        let drag=std::mem::replace(&mut self.drag,Drag::None);
        self.reflow();
        let keep=match &drag{Drag::Control{node}|Drag::SelectOption{node,..}=>self.page.controls.iter().any(|c|c.node==*node),Drag::Field=>self.focus!=Focus::Page,_=>true};
        if keep{self.drag=drag;}
    }
    fn sync_ui_editors(&mut self) {
        self.sync_browser_panel();
        let font = self.ui_font_spec(2);
        let address_width = self.address_rect().1 - 16;
        crate::ui_text::ensure_visible(&mut self.address, address_width, font.as_ref());
        crate::ui_text::ensure_visible(&mut self.find, self.width - 320, font.as_ref());
        self.inspector_sync_editor();
    }
    fn sync_editors(&mut self) {
        self.apply_native_focus_css();
        self.sync_ui_editors();
        if let Focus::Control(node) = self.focus {
            if let Some(rect) = self.page.controls.iter().find(|c| c.node == node) {
                if let Some(control) = self.forms.controls.get_mut(&node) { show_caret(rect, control); }
            }
        }
    }
    /// An arrow key as the level text of the field with the focus sees it.
    fn field_key(&self, key: u32) -> u32 {
        let Focus::Control(node) = self.focus else { return key };
        if !self.forms.controls.get(&node).is_some_and(|control| matches!(control.kind, Kind::Text | Kind::TextArea)) { return key; }
        self.page.controls.iter().find(|control| control.node == node).map_or(key, |control| control.arrow(key))
    }
    fn focused_password(&self) -> bool {
        matches!(self.focus, Focus::Control(node) if self.forms.controls.get(&node).is_some_and(|control| control.password))
    }
    fn editor_direction(&self) -> Option<bool> {
        match self.focus {
            Focus::Control(node) => self.page.controls.iter().find(|control| control.node == node).map_or(Some(false), |control| control.rtl),
            _ => Some(false),
        }
    }
    fn has_editor(&self) -> bool {
        match self.focus {
            Focus::Address | Focus::Find => true,
            Focus::Control(node) => self
                .forms
                .controls
                .get(&node)
                .is_some_and(|c| matches!(c.kind, Kind::Text | Kind::TextArea) && !c.disabled),
            Focus::Page => false,
        }
    }
    fn editor_editable(&self) -> bool {
        match self.focus {
            Focus::Control(node) => self.forms.controls.get(&node).is_some_and(|c| c.editable()),
            _ => self.has_editor(),
        }
    }
    fn editor(&mut self) -> &mut Editor {
        match self.focus {
            Focus::Find => &mut self.find,
            Focus::Control(node) => {
                &mut self
                    .forms
                    .controls
                    .get_mut(&node)
                    .expect("focused control exists")
                    .value
            }
            _ => &mut self.address,
        }
    }
    fn focus_control(&mut self, node: usize) {
        self.focus_control_with_scroll(node, true);
    }
    fn focus_control_with_scroll(&mut self, node: usize, scroll_into_view: bool) {
        if self.view != View::Page
            || !self
                .forms
                .controls
                .get(&node)
                .is_some_and(|c| c.focusable())
            || !self.page.controls.iter().any(|rect| rect.node == node)
        {
            return;
        }
        self.invalidate_platform_requests();
        self.select_popup = None;
        self.chrome.focus = None;
        self.follow_page_focus();
        let previous=if let Focus::Control(previous)=self.focus {Some(previous)}else{self.document.native_focus.get()};
        self.focus = Focus::Control(node);
        self.document.fragment_focus_start.set(None);
        self.selection = None;
        self.pending_surrogate = None;
        self.menu = false;
        if scroll_into_view && !self.page.control_is_fixed(node) {
            let changed = self.page.reveal_control_in_nested_scrollports(&self.document, node);
            if !changed.is_empty() {
                if let Some(scripting) = &mut self.scripting {
                    for (panel, offset, horizontal) in changed {
                        if horizontal { scripting.sync_nested_scroll_x(&self.document, panel, offset); }
                        else { scripting.sync_nested_scroll(&self.document, panel, offset); }
                    }
                }
                self.anchor_geometry_scope = std::rc::Rc::new(());
                self.hover = None;
                self.refresh_native_hover();
            }
            if let Some(rect) = self.page.controls.iter().find(|r| r.node == node) {
                let (top, height) = (rect.y, rect.height);
                if top < self.scroll {
                    self.scroll_for_user(top);
                } else if top + height > self.scroll + self.viewport_height() {
                    self.scroll_for_user(top + height - self.viewport_height());
                }
            }
        }
        // Pointer activation still needs the horizontal offset that was on
        // screen when the click occurred. Its caret is assigned before syncing.
        if scroll_into_view {
            self.sync_editors();
        }
        if scroll_into_view {self.script_focus_transition(previous,Some(node));}
    }
    fn script_focus_transition(&mut self,previous:Option<usize>,_next:Option<usize>) {
        self.apply_native_focus_css();
        let next=if let Focus::Control(node)=self.focus{Some(node)}else{None};
        if previous==next || self.script_jobs_paused() {return;}
        if let Some(page)=&mut self.scripting {
            let outcome=page.focus_transition(&mut self.document,&mut self.forms,previous,next);
            if outcome.layout_changed {self.reflow_preserving_drag();}
            self.apply_history_replacement();
            self.apply_script_scroll();
            self.validate_control_focus();
            self.sync_editors();
            if outcome.errors>0 {self.show_script_errors();}
        }
    }
    fn tab_focus(&mut self, previous: bool) {
        let current = match self.focus { Focus::Control(node) => Some(node), _ => None };
        let next = (self.view == View::Page).then(|| {
            page_input::FocusOrder::capture(&self.forms, &self.page, None).next_node_for_document(&self.document, current, previous)
        }).flatten();
        if let Some(node) = next {
            self.focus_control(node);
        } else {
            self.focus_address();
        }
    }
    fn submit_form(&mut self, owner: usize, submitter: Option<usize>) {
        self.script_begin_job();
        self.submit_form_in_job(owner, submitter);
    }
    fn submit_form_in_job(&mut self, owner: usize, submitter: Option<usize>) {
        let epoch=self.script_epoch;
        let previous=self.scripting.as_mut().map(|page|page.set_native_submission(Some(owner)));
        self.submit_form_in_job_guarded(owner,submitter);
        if self.script_epoch==epoch{if let(Some(page),Some(previous))=(&mut self.scripting,previous){page.set_native_submission(previous);}}
    }
    fn submit_form_in_job_guarded(&mut self, owner: usize, submitter: Option<usize>) {
        let home_epoch = self.home_search_authorized().then_some(self.script_epoch);
        if self.forms.show_validity_of_form(owner) { self.invalidate_script_geometry(); }
        let validation=if let Some(page)=&mut self.scripting{
            page.validate_native_submission(&mut self.document,&mut self.forms,owner,submitter)
        }else{
            self.forms.validation_snapshot(&self.document,owner,submitter,usize::MAX)
                .map(|snapshot|(crate::scripting::Outcome::default(),!snapshot.nodes.is_empty(),snapshot.nodes.first().copied()))
        };
        let(outcome,invalid,unhandled)=match validation{Ok(value)=>value,Err(error)=>{self.apply_native_event_outcome(crate::scripting::Outcome{layout_changed:true,..Default::default()});self.error(error);return;}};
        self.apply_native_event_outcome(outcome);
        if invalid{
            if let Some(node)=unhandled{
                self.focus_control(node);
                self.apply_validation_report(Some(node));
            }
            return;
        }
        // A repaired form clears only its still-owned validation report, even
        // when a valid submit handler keeps the user on the current page.
        self.apply_validation_report(None);
        if self.script_event_with_submitter(owner, "submit", true, submitter) {
            return;
        }
        if let Some(epoch) = home_epoch {
            if self.script_epoch != epoch || self.submit_home_search(owner, submitter) {
                return;
            }
        }
        let epoch = self.script_epoch;
        let submission = if let Some(page) = &mut self.scripting {
            let (outcome, submission) = page.prepare_user_form_submission(
                &mut self.document, &mut self.forms, owner, submitter, &self.location, &self.base_location,
            );
            self.apply_native_event_outcome(outcome);
            if self.script_epoch != epoch {
                return;
            }
            submission
        } else {
            self.forms.validated_submit_request_with_policy(
                &self.document, owner, submitter, &self.location, &self.base_location,
                &self.document_policy,
            ).map(Some)
        };
        match submission {
            Ok(Some(submission)) => {
                if let Err(error) = self
                    .document_policy
                    .allows_form_action(&submission.location)
                {
                    self.error(error);
                    return;
                }
                self.drag = Drag::None;
                let password_candidate = self.capture_password_submission(owner, submitter, &submission);
                self.start_native_form_request(
                    submission.location,
                    submission.request,
                    self.document_policy.clone(),
                );
                self.queue_password_offer(password_candidate);
            }
            Ok(None) => {}
            Err(error) => self.error(error),
        }
    }
    fn activate_control(&mut self, node: usize) {
        self.activate_control_at(node, None);
    }
    fn activate_control_at(&mut self, node: usize, image_point: Option<(i32, i32)>) {
        let Some(control) = self.forms.controls.get(&node) else {
            return;
        };
        if control.disabled {
            return;
        }
        let owner = control.owner;
        let kind = control.kind;
        let old_checked = control.checked;
        let old_indeterminate = control.indeterminate;
        let previous_radio = if kind == Kind::Radio {
            self.forms
                .controls
                .iter()
                .find(|(id, c)| {
                    c.kind == Kind::Radio
                        && c.checked
                        && c.owner == owner
                        && c.group_root == control.group_root
                        && c.name == control.name
                        && (!control.name.is_empty() || **id == node)
                })
                .map(|(&id, _)| id)
        } else {
            None
        };
        self.script_begin_job();
        if matches!(kind, Kind::Checkbox | Kind::Radio) {
            self.forms.toggle(node);
            self.invalidate_script_geometry();
        }
        let changed = self.forms.controls[&node].checked != old_checked;
        if self.script_event(node, "click", true) {
            match kind {
                Kind::Checkbox => {
                    let control = self.forms.controls.get_mut(&node).unwrap();
                    control.checked = old_checked;
                    control.indeterminate = old_indeterminate;
                },
                Kind::Radio => {
                    if let Some(previous) = previous_radio.filter(|&previous|self.forms.same_radio_group(previous,node)) {
                        // Restore this group's former selection. Script changes
                        // to unrelated controls are not part of default rollback.
                        self.forms.check_radio(previous);
                    } else {
                        self.forms.controls.get_mut(&node).unwrap().checked = false;
                    }
                }
                _ => {}
            }
            if matches!(kind, Kind::Checkbox | Kind::Radio) {
                self.reflow();
            }
            return;
        }
        if self.forms.controls.get(&node).is_none_or(|c| c.disabled) {
            return;
        }
        match kind {
            Kind::Checkbox | Kind::Radio => {
                if changed {
                    self.script_event(node, "input", false);
                    self.script_event(node, "change", false);
                }
                self.reflow();
            }
            Kind::Submit | Kind::Image => {
                if let Some(owner) = owner {
                    if kind == Kind::Image {
                        if let Some((x, y)) = image_point {
                            if let Err(error) = self.forms.select_image_point(node, x, y) {
                                self.error(error);
                                return;
                            }
                        }
                    }
                    self.submit_form_in_job(owner, Some(node));
                }
                // A submit/image control without a form has no submission
                // default action. Its click listeners have already run.
            }
            Kind::Reset => {
                if let Some(owner) = owner {
                    if self.script_event(owner, "reset", true) {
                        return;
                    }
                    let outcome=match crate::scripting::reset_form(&mut self.document,&mut self.forms,self.scripting.as_mut(),owner){Ok(outcome)=>outcome,Err(error)=>{self.error(error);return;}};
                    self.apply_history_replacement();
                    self.apply_script_scroll();
                    self.apply_script_focus();
                    self.validate_control_focus();
                    self.invalidate_script_geometry();
                    self.reflow();
                    self.sync_editors();
                    self.status = if outcome.errors>0{format!("JavaScript subset: {} error(s). Ctrl+I shows details.",outcome.errors)}else{"Form reset.".into()};
                    self.failed = false;
                }
            }
            Kind::Button => {}
            Kind::Select => self.open_select(node),
            Kind::Unsupported => self.error(format!(
                "{} in this build.",
                self.forms.controls[&node].caption
            )),
            _ => {}
        }
    }
    fn image_point_at(&self, node: usize, x: i32, y: i32) -> Option<(i32, i32)> {
        if self.forms.controls.get(&node)?.kind != Kind::Image || !self.images.contains_key(&node) {
            return None;
        }
        let rect = self.page.controls.iter().find(|rect| rect.node == node)?;
        let image = rect.image.as_ref()?;
        let document_y = y
            .saturating_sub(self.content_top())
            .saturating_add(self.scroll);
        // A label can activate this control from outside its own border box.
        // Only a direct click on the rendered image selects a new coordinate.
        if !crate::paint::ClipRect::new(rect.x, rect.y, rect.width, rect.height)
            .contains(x, document_y)
        {
            return None;
        }
        // The coordinate origin is the rendered image's content edge, not its
        // intrinsic pixel grid. Keep signed padding/border coordinates and undo
        // browser zoom, truncating fractional CSS pixels toward zero.
        let css_x = (f64::from(x) - f64::from(rect.x) - f64::from(image.x)) / f64::from(self.zoom);
        let css_y =
            (f64::from(document_y) - f64::from(rect.y) - f64::from(image.y)) / f64::from(self.zoom);
        Some((css_x as i32, css_y as i32))
    }
    fn select_popup_box(&self) -> Option<SelectPopupBox> {
        if self.native_page_active(){return self.native_picker(self.select_popup?.node).map(|p|p.bounds);}
        page_presentation::PopupSurface::from_app(self).bounds()
    }

    fn select_row_count(&self,node:usize)->usize {
        if self.native_page_active(){return self.native_picker(node).map_or(0,|p|p.rows.len());}
        self.forms.controls.get(&node).and_then(|c|c.select.as_ref()).map_or(0,|s|s.rows.len())
    }
    fn select_row_option(&self, node: usize, row: usize) -> Option<usize> {
        if self.native_page_active(){return self.native_picker(node)?.rows.get(row)?.map(|(index,_)|index);}
        let state = self.forms.controls.get(&node)?.select.as_ref()?;
        let SelectRow::Option(index) = *state.rows.get(row)? else {
            return None;
        };
        (!state.options[index].disabled).then_some(index)
    }

    fn select_row_at(&self, x: i32, y: i32) -> Option<usize> {
        let popup = self.select_popup?;
        let bounds = self.select_popup_box()?;
        if x <= bounds.x
            || x >= bounds.x + bounds.width - 1
            || y <= bounds.y
            || y >= bounds.y + bounds.height - 1
        {
            return None;
        }
        Some(popup.first + ((y - bounds.y - 1) / bounds.row_height) as usize)
    }

    fn open_select(&mut self, node: usize) {
        self.focus_control(node);
        let Some(state) = self
            .forms
            .controls
            .get(&node)
            .and_then(|control| control.select.as_ref())
        else {
            return;
        };
        let highlighted = state.selected.and_then(|selected| state.rows.iter()
            .position(|row| matches!(row, SelectRow::Option(index) if *index == selected && !state.options[*index].disabled)))
            .or_else(|| state.rows.iter().position(|row| matches!(row, SelectRow::Option(index) if !state.options[*index].disabled)));
        self.select_popup = Some(SelectPopup {
            node,
            highlighted,
            first: 0,
            wheel_remainder: 0,
        });
        self.drag = Drag::None;
        if self.select_popup_box().is_none() {
            self.select_popup = None;
        } else {
            self.keep_select_highlight_visible();
        }
    }

    fn keep_select_highlight_visible(&mut self) {
        let Some(bounds) = self.select_popup_box() else {
            return;
        };
        let count=self.select_popup.map_or(0,|p|self.select_row_count(p.node));
        let Some(popup) = &mut self.select_popup else {
            return;
        };
        if let Some(row) = popup.highlighted {
            if row < popup.first {
                popup.first = row;
            }
            if row >= popup.first + bounds.visible {
                popup.first = row + 1 - bounds.visible;
            }
        }
        popup.first = popup.first.min(count.saturating_sub(bounds.visible));
    }

    fn move_select_highlight(&mut self, forward: bool, edge: bool) {
        let Some(popup) = self.select_popup else {
            return;
        };
        let rows = self.select_row_count(popup.node);
        let candidate = if forward {
            let start = if edge {
                0
            } else {
                popup.highlighted.map_or(0, |row| row + 1)
            };
            (start..rows).find(|&row| self.select_row_option(popup.node, row).is_some())
        } else {
            let end = if edge {
                rows
            } else {
                popup.highlighted.unwrap_or(rows)
            };
            (0..end)
                .rev()
                .find(|&row| self.select_row_option(popup.node, row).is_some())
        };
        if let Some(row) = candidate {
            self.select_popup.as_mut().unwrap().highlighted = Some(row);
            self.keep_select_highlight_visible();
        }
    }

    fn choose_select(&mut self, node: usize, index: usize) {
        if self.native_choose_option(node,index){
            self.select_popup=None;
            self.drag=Drag::None;
            self.request_native_presentation();
            return;
        }
        self.select_popup = None;
        self.drag = Drag::None;
        if self.forms.select_option(node, index).unwrap_or(false) {
            self.forms.show_validity(node);
            self.script_begin_job();
            self.invalidate_script_geometry();
            self.script_event(node, "input", false);
            self.script_event(node, "change", false);
            self.follow_control_states();
            self.sync_editors();
        }
    }

    fn step_select(&mut self, node: usize, forward: bool, edge: bool) {
        let Some(state) = self
            .forms
            .controls
            .get(&node)
            .and_then(|control| control.select.as_ref())
        else {
            return;
        };
        let candidate = if forward {
            let start = if edge {
                0
            } else {
                state.selected.map_or(0, |index| index + 1)
            };
            (start..state.options.len()).find(|&index| !state.options[index].disabled)
        } else {
            let end = if edge {
                state.options.len()
            } else {
                state.selected.unwrap_or(state.options.len())
            };
            (0..end).rev().find(|&index| !state.options[index].disabled)
        };
        if let Some(index) = candidate {
            self.choose_select(node, index);
        }
    }

    fn script_begin_job(&mut self) {
        self.inspector.invalidate();
        if let Some(page) = &mut self.scripting {
            page.begin_job();
        }
    }
    fn update_script_geometry(&mut self) {
        let height = self.viewport_height();
        let sizes = self.scripting.as_ref().map(|_| self.picture_sizes(&self.inline_svg_sources));
        if let (Some(page), Some(sizes)) = (&mut self.scripting, sizes) {
            page.update_geometry(
                self.width - 12,
                height,
                self.zoom,
                sizes,
            );
        }
    }
    pub(super) fn live_controls(&self) -> crate::css::control_states::Live<'_, impl Fn() -> std::collections::HashSet<usize> + '_> {
        live_controls(&self.document, &self.forms, self.scripting.as_ref())
    }
    /// Lays the page out again when its styles have asked for a state of a
    /// control that is different now.
    pub(super) fn follow_control_states(&mut self) {
        if self.alternate.is_some() || self.native_page_active() { return; }
        let Some(before) = self.page.control_states else { return };
        let messages = self.scripting.as_ref().map_or_else(Default::default, |page| page.controls_with_messages());
        if crate::css::control_states::print(&self.forms, &messages) != before { self.reflow_preserving_drag(); }
    }
    fn invalidate_script_geometry(&mut self) {
        if let Some(page) = &mut self.scripting {
            page.invalidate_geometry();
        }
    }
    fn script_event(&mut self, target: usize, event: &str, cancelable: bool) -> bool {
        self.script_event_with_submitter(target,event,cancelable,None)
    }
    fn script_event_with_submitter(&mut self, target: usize, event: &str, cancelable: bool, submitter:Option<usize>) -> bool {
        self.inspector.invalidate();
        let Some(page) = &mut self.scripting else {
            return false;
        };
        let outcome = if event=="submit"{
            page.dispatch_submit(&mut self.document,&mut self.forms,target,submitter)
        }else{page.dispatch(&mut self.document,&mut self.forms,target,event,cancelable)};
        let prevented=outcome.prevented;
        self.apply_native_event_outcome(outcome);
        prevented
    }
    fn apply_native_event_outcome(&mut self,outcome:crate::scripting::Outcome){
        self.inspector.invalidate();
        self.apply_history_replacement();
        if outcome.layout_changed{self.reflow();}
        self.apply_script_scroll();self.apply_script_focus();self.validate_control_focus();self.sync_editors();
        if outcome.errors>0{self.status=format!("JavaScript subset: {} error(s). Ctrl+I shows details.",outcome.errors);self.failed=false;}
    }
    fn edited_control(&mut self, previous: Option<(usize, String)>) {
        if let Some((node, previous)) = previous {
            if self
                .forms
                .controls
                .get(&node)
                .is_some_and(|c| c.value.text() != previous)
            {
                let mut by_user = false;
                if let Some(control) = self.forms.controls.get_mut(&node) {
                    by_user = control.last_value_change_user;
                    control.mark_user_value_change();
                }
                self.forms.note_edit(node, previous, by_user);
                self.script_begin_job();
                self.invalidate_script_geometry();
                self.script_event(node, "input", false);
                self.follow_control_states();
            }
        }
    }
    fn current_control_value(&self) -> Option<(usize, String)> {
        if let Focus::Control(node) = self.focus {
            self.forms
                .controls
                .get(&node)
                .filter(|c| c.editable())
                .map(|c| (node, c.value.text()))
        } else {
            None
        }
    }
    #[cfg(all(test, windows))]
    pub(crate) fn native_test_address_focused(&self) -> bool {
        self.focus == Focus::Address
    }
    fn focus_address(&mut self) {
        self.invalidate_platform_requests();
        self.reset_chrome();
        self.select_popup = None;
        self.focus = Focus::Address;
        self.address.set(
            &self
                .pending
                .as_ref()
                .map(|pending| pending.location.display())
                .unwrap_or_else(|| self.location.display()),
        );
        self.address.select_all();
        self.menu = false;
        self.pending_surrogate = None;
        self.sync_editors();
    }
    fn open_find(&mut self) {
        self.invalidate_platform_requests();
        self.reset_chrome();
        self.select_popup = None;
        let changed = !self.find_open;
        self.find_open = true;
        if changed {
            self.reflow();
        }
        self.focus = Focus::Find;
        self.find.select_all();
        self.menu = false;
        self.set_scroll(self.scroll.clamp(0, self.max_scroll()));
        self.update_find(false);
        self.sync_editors();
    }
    pub fn search(&mut self, query: &str) {
        self.user_changed_loading_position();
        self.open_find();
        self.find.set(query);
        self.update_find(true);
        self.sync_editors();
    }
    fn key_default(&mut self, key: u32, ctrl: bool, shift: bool, alt: bool) -> PlatformAction {
        self.invalidate_platform_requests();
        // AltGr belongs to text input. Page dispatch has already observed the
        // key; it must not dismiss a browser menu or steal an inspector editor.
        if ctrl && alt {
            return PlatformAction::None;
        }
        if let Some(action) = self.downloads_key(key, ctrl, shift, alt) {
            return action;
        }
        if self.bookmark_bar_key(key, ctrl, shift, alt) {
            return PlatformAction::None;
        }
        if !alt && (key == 0x7b || ctrl && shift && key == 0x49) {
            self.toggle_inspector();
            return PlatformAction::None;
        }
        if self.inspector.focused && self.inspector.mode != inspector::Mode::Closed {
            if alt
                || ctrl
                    && matches!(
                        key,
                        0x4c | 0x52 | 0x74 | 0x4f | 0xbc | 0x48 | 0x44 | 0x4a | 0x42 | 0x53
                    )
            {
                self.inspector.focused = false;
            } else {
                return self.inspector_key(key, ctrl, shift, alt);
            }
        }
        if let Some(action) = self.chrome_key(key, ctrl, shift, alt) {
            return action;
        }
        if self.browser_panel.is_some() {
            return self.browser_key(key, ctrl, shift, alt);
        }
        self.user_changed_loading_position();
        if let Some(popup) = self.select_popup {
            if !ctrl && !alt {
                match key {
                    0x1b => {
                        self.select_popup = None;
                        self.drag = Drag::None;
                        return PlatformAction::None;
                    }
                    0x26 | 0x28 | 0x24 | 0x23 => {
                        self.move_select_highlight(
                            matches!(key, 0x28 | 0x24),
                            matches!(key, 0x24 | 0x23),
                        );
                        return PlatformAction::None;
                    }
                    0x0d | 0x20 => {
                        if let Some(index) = popup
                            .highlighted
                            .and_then(|row| self.select_row_option(popup.node, row))
                        {
                            self.choose_select(popup.node, index);
                        } else {
                            self.select_popup = None;
                        }
                        return PlatformAction::None;
                    }
                    _ => {}
                }
            }
            self.select_popup = None;
            self.drag = Drag::None;
        }
        if !ctrl && !alt && self.media_key(key) {return PlatformAction::None;}
        let key = if alt { key } else { self.field_key(key) };
        if alt {
            match key {
                0x25 => self.history_move(-1),
                0x27 => self.history_move(1),
                0x24 => self.home(),
                0x44 => self.focus_address(),
                _ => {}
            }
            return PlatformAction::None;
        }
        if self.selection_key(key, ctrl, shift) { return PlatformAction::None; }
        if ctrl {
            match key {
                0x44 => self.add_current_bookmark(),
                0x42 => self.show_bookmarks(),
                0x48 => self.show_history(),
                0xbc => self.show_settings(),
                0x4c => self.focus_address(),
                0x4f => return PlatformAction::OpenFile,
                0x53 => self.download_current(),
                0x52 if !shift => self.reload(),
                0x52 | 0x74 => self.reload_with_mode(crate::http::FetchMode::FullReload),
                0x46 => self.open_find(),
                0x55 => self.show_source(),
                0x49 => self.show_resources(),
                0x4a => self.toggle_javascript(),
                0xbb | 0x6b => self.step_zoom(ZOOM_STEP_PERCENT),
                0xbd | 0x6d => self.step_zoom(-ZOOM_STEP_PERCENT),
                0x30 | 0x60 => {
                    self.set_zoom(self.profile.data().settings.default_zoom as f32 / 100.0)
                }
                0x41 => {
                    if self.has_editor() {
                        self.editor().select_all();
                    }
                }
                0x43 | 0x58 => {
                    if self.focused_password() { return PlatformAction::None; }
                    let text = if self.has_editor() {
                        self.editor().selected()
                    } else {
                        self.selected_text()
                    };
                    self.sync_editors();
                    return if text.is_empty() {
                        PlatformAction::None
                    } else if key == 0x58 && self.editor_editable() {
                        PlatformAction::Cut(text)
                    } else {
                        PlatformAction::Copy(text)
                    };
                }
                0x56 if self.editor_editable() => return PlatformAction::Paste,
                0x24 => {
                    if !self.has_editor() {
                        self.scroll_to(0);
                    } else {
                        self.editor().move_to(0, shift);
                    }
                }
                0x23 => {
                    if !self.has_editor() {
                        self.scroll_to(self.max_scroll());
                    } else {
                        let n = self.editor().chars.len();
                        self.editor().move_to(n, shift);
                    }
                }
                0x25 | 0x27 if self.has_editor() => {
                    let (rtl, hidden) = (self.editor_direction(), self.focused_password());
                    crate::text_line::word_key(self.editor(), rtl, key, shift, hidden);
                }
                0x08 | 0x2e if self.has_editor() && self.editor_editable() => {
                    let (previous, hidden) = (self.current_control_value(), self.focused_password());
                    self.editor().delete_word(key == 0x2e, hidden);
                    self.edited_control(previous);
                    if self.focus == Focus::Find { self.update_find(true); }
                }
                _ => {}
            }
            self.sync_editors();
            return PlatformAction::None;
        }
        match key {
            0x74 => {
                self.reload();
                return PlatformAction::None;
            }
            0x75 => {
                self.focus_address();
                return PlatformAction::None;
            }
            0x72 => {
                if !self.find_open {
                    self.open_find();
                }
                self.find_next(shift);
                return PlatformAction::None;
            }
            0x1b => {
                if self.is_loading() {
                    self.stop_loading();
                    if self.native_page_active() && self.focus == Focus::Address {
                        self.focus = Focus::Page;
                        self.address.set(&self.location.display());
                        self.sync_ui_editors();
                    }
                    return PlatformAction::None;
                }
                if self.menu {
                    self.menu = false;
                } else if self.focus == Focus::Address {
                    self.focus = Focus::Page;
                    self.address.set(&self.location.display());
                } else if matches!(self.focus, Focus::Control(_)) {
                    self.focus = Focus::Page;
                } else if self.find_open {
                    self.find_open = false;
                    self.reflow();
                    self.focus = Focus::Page;
                    self.matches.clear();
                } else if self.view != View::Page {
                    self.toggle_view(self.view);
                }
                self.set_scroll(self.scroll.clamp(0, self.max_scroll()));
                return PlatformAction::None;
            }
            _ => {}
        }
        if key == 0x09 {
            self.tab_focus(shift);
            return PlatformAction::None;
        }
        if let Focus::Control(node) = self.focus {
            let kind = self.forms.controls[&node].kind;
            if kind == Kind::Select && matches!(key, 0x26 | 0x28 | 0x24 | 0x23) {
                self.step_select(node, matches!(key, 0x28 | 0x24), matches!(key, 0x24 | 0x23));
                return PlatformAction::None;
            }
            if key == 0x0d && kind == Kind::Text {
                match self.forms.implicit_submitter(node) {
                    Ok((_, Some(submitter))) => self.activate_control(submitter),
                    Ok((owner, None)) => self.submit_form(owner, None),
                    Err(error) => self.error(error),
                }
                return PlatformAction::None;
            }
            if kind == Kind::TextArea && self.textarea_key(node, key, shift) {
                return PlatformAction::None;
            }
            if !matches!(kind, Kind::Text | Kind::TextArea) {
                if matches!(key, 0x0d | 0x20) {
                    self.activate_control(node);
                }
                return PlatformAction::None;
            }
        }
        if self.has_editor() {
            let previous = self.current_control_value();
            match key {
                0x0d => {
                    if self.focus == Focus::Find {
                        self.find_next(shift);
                    } else {
                        let address = self.address.text();
                        self.submit_address_bar(&address);
                    }
                }
                0x08 if self.editor_editable() => self.editor().backspace(),
                0x2e if self.editor_editable() => self.editor().delete(),
                0x25 | 0x27 => {
                    let rtl = self.editor_direction();
                    crate::text_line::arrow(self.editor(), rtl, key == 0x27, shift);
                }
                0x24 => self.editor().move_to(0, shift),
                0x23 => {
                    let n = self.editor().chars.len();
                    self.editor().move_to(n, shift);
                }
                _ => {}
            }
            self.edited_control(previous);
            if self.focus == Focus::Find && matches!(key, 0x08 | 0x2e) {
                self.update_find(true);
            }
        } else {
            match key {
                0x26 => self.scroll_by(-24),
                0x28 => self.scroll_by(24),
                0x21 => self.scroll_by(-self.viewport_height() + 24),
                0x22 => self.scroll_by(self.viewport_height() - 24),
                0x20 => self.scroll_by((self.viewport_height() - 24) * if shift { -1 } else { 1 }),
                0x24 => self.scroll_to(0),
                0x23 => self.scroll_to(self.max_scroll()),
                _ => {}
            }
        }
        self.sync_editors();
        PlatformAction::None
    }
    pub fn text_input(&mut self, ch: char) {
        self.invalidate_platform_requests();
        if self.submit_native_character(None,ch) { return; }
        if self.downloads_open() || self.bookmark_popup_open() {
            return;
        }
        if self.inspector.focused && self.inspector.mode != inspector::Mode::Closed {
            if !ch.is_control() {
                let mut buffer = [0u8; 4];
                self.inspector_paste(ch.encode_utf8(&mut buffer));
            }
            return;
        }
        if self.menu || self.chrome.focus.is_some() {
            return;
        }
        if self.browser_panel.is_some() {
            if !ch.is_control() {
                let mut buffer = [0u8; 4];
                self.browser_paste(ch.encode_utf8(&mut buffer));
            }
            return;
        }
        if !self.editor_editable() || ch.is_control() {
            return;
        }
        let mut buffer = [0u8; 4];
        self.paste(ch.encode_utf8(&mut buffer));
    }
    pub fn utf16_input(&mut self, unit: u16) {
        self.invalidate_platform_requests();
        if self.native_input_focused() { self.pending_surrogate = None; return; }
        if (0xd800..=0xdbff).contains(&unit) {
            self.pending_surrogate = Some(unit);
            return;
        }
        let code = if (0xdc00..=0xdfff).contains(&unit) {
            match self.pending_surrogate.take() {
                Some(high) => 0x10000 + (((high as u32 - 0xd800) << 10) | (unit as u32 - 0xdc00)),
                None => 0xfffd,
            }
        } else {
            self.pending_surrogate = None;
            unit as u32
        };
        if let Some(ch) = char::from_u32(code) {
            self.text_input(ch);
        }
    }
    pub fn paste(&mut self, text: &str) {
        self.invalidate_platform_requests();
        if self.downloads_open() || self.bookmark_popup_open() {
            return;
        }
        if self.inspector.focused && self.inspector.mode != inspector::Mode::Closed {
            self.inspector_paste(text);
            return;
        }
        if self.menu || self.chrome.focus.is_some() {
            return;
        }
        if self.browser_panel.is_some() {
            self.browser_paste(text);
            return;
        }
        if !self.editor_editable() {
            return;
        }
        if let Focus::Control(node) = self.focus {
            let previous = self.current_control_value();
            self.forms.controls.get_mut(&node).unwrap().insert(text);
            self.edited_control(previous);
            self.sync_editors();
            return;
        }
        let limit = if self.focus == Focus::Find {
            256
        } else {
            32_768
        };
        self.editor().insert(text, limit);
        if self.focus == Focus::Find {
            self.update_find(true);
        }
        self.sync_editors();
    }
    pub fn cut_copied(&mut self, text: &str) {
        self.invalidate_platform_requests();
        if self.inspector.focused && self.inspector.mode != inspector::Mode::Closed {
            self.inspector_cut_copied(text);
            return;
        }
        if self.browser_panel.is_some() {
            self.browser_cut_copied(text);
            return;
        }
        // The platform acknowledges only a successful clipboard write. If a
        // reentrant native message changed the selection, leave the editor alone.
        if !self.focused_password() && self.editor_editable() && self.editor().selected() == text {
            let previous = self.current_control_value();
            self.editor().delete_selection();
            self.edited_control(previous);
            if self.focus == Focus::Find {
                self.update_find(true);
            }
            self.sync_editors();
        }
    }
    fn update_find(&mut self, reveal: bool) {
        if self.native_page_active() { self.native_find_update(reveal, true); return; }
        self.matches.clear();
        self.match_index = 0;
        let needle = self.find.text().to_ascii_lowercase();
        if !self.find_open || needle.is_empty() {
            return;
        }
        self.matches = page_presentation::find::matches(&self.page.runs, &needle, None)
            .expect("uninterrupted document Find");
        if reveal {
            self.reveal_match();
        }
    }
    fn reveal_match(&mut self) {
        if self.native_page_active() { self.native_find_update(true, false); return; }
        if let Some(found) = self.matches.get(self.match_index) {
            if self.page.run_is_fixed(found.start.run) {
                return;
            }
            let run = &self.page.runs[found.start.run];
            self.set_scroll((run.y - self.viewport_height() / 3).clamp(0, self.max_scroll()));
        }
    }
    fn find_next(&mut self, previous: bool) {
        if self.matches.is_empty() {
            self.update_find(true);
            return;
        }
        self.match_index = if previous {
            (self.match_index + self.matches.len() - 1) % self.matches.len()
        } else {
            (self.match_index + 1) % self.matches.len()
        };
        self.reveal_match();
    }
    fn input_viewport(&self) -> Option<&dyn ShownContent> {
        if self.native_page_active() {
            self.native_page_frame().map(|frame| &frame.shown as &dyn ShownContent)
        } else {
            Some(&*self.page)
        }
    }

    fn selected_text(&self) -> String {
        let Some(selection) = self.selection else {
            return String::new();
        };
        let Some(page) = self.input_viewport() else { return String::new(); };
        let mut out = String::new();
        let mut previous: Option<usize> = None;
        for (i, run) in texts(page) {
            if let Some((a, b)) = selection.slice(i, run.text().chars().count()) {
                if previous.is_some() {
                    out.push_str(run.separator());
                }
                out.extend(run.text().chars().skip(a).take(b - a));
                previous = Some(i);
            }
        }
        // An end right behind the space before a text has that space too.
        let (_, end) = selection.ordered();
        if end.offset == 0 && previous.is_some_and(|last| last < end.run) { out.push_str(page.text(end.run).map_or("", |run| run.separator())); }
        out
    }
    fn point_at(&self, x: i32, y: i32) -> Option<TextPoint> {
        let (page, scroll) = self.displayed_pointer_layout(y)?;
        // A shifted paint preview cannot authorize a selection in the old layout.
        if self.native_page_frame().is_some_and(|frame| frame.scroll != scroll) { return None; }
        let y = y - self.content_top() + scroll;
        // Runs remain in source order for copy/find. Pick overlapping text in
        // paint order, so an overlay cannot select the hidden text below it.
        let mut exact = None;
        for part in page.parts().rev() {
            if !part.area.contains(x, y) || part.clip.is_some_and(|clip| !clip.contains(x, y)) { continue; }
            match part.kind {
                PartKind::Text(index) => { exact = Some(index); break; }
                PartKind::Color(positioned) => if positioned { return None; } else { break; },
                PartKind::Image(_) | PartKind::Control(..) => return None,
                PartKind::Background(_) => {}
            }
        }
        let nearest = || page_presentation::shown_page::nearest(texts(page).filter(|(index, run)| {
            page.text_clip(*index).is_none_or(|clip| {
                let area = crate::paint::ClipRect::new(run.x(), run.y(), run.width(), run.height()).intersect(clip);
                area.left < area.right && area.top < area.bottom
            })
        }), x, y);
        let (i, run) = exact.and_then(|index| Some((index, page.text(index)?))).or_else(nearest)?;
        let offset = run.character_at(run.place(x, y).0);
        Some(TextPoint {
            run: i,
            offset: offset.min(run.text().chars().count()),
        })
    }
    fn scrollbar(&self) -> (i32, i32, i32) {
        page_presentation::scrollbar(self.content_top(), self.content_bottom(), self.input_viewport().map_or(self.viewport_height(), |page| page.height()), self.scroll)
    }
    fn pointer_down_impl(&mut self, x: i32, y: i32, shift: bool) -> PlatformAction {
        self.invalidate_platform_requests();
        if self.downloads_pointer_down(x, y) {
            return PlatformAction::None;
        }
        if !self.menu && self.bookmark_bar_pointer_down(x, y) {
            return PlatformAction::None;
        }
        if !self.menu && self.inspector_main_pointer_down(x, y) {
            return PlatformAction::None;
        }
        if self.browser_panel.is_some() && self.browser_pointer_down(x, y, shift) {
            return PlatformAction::None;
        }
        self.user_changed_loading_position();
        self.pending_surrogate = None;
        if let Some(popup) = self.select_popup {
            if let Some(row) = self.select_row_at(x, y) {
                if let Some(index) = self.select_row_option(popup.node, row) {
                    self.select_popup.as_mut().unwrap().highlighted = Some(row);
                    self.drag = Drag::SelectOption {
                        node: popup.node,
                        index,
                    };
                } else {
                    self.drag = Drag::None;
                }
            } else {
                self.select_popup = None;
                self.drag = Drag::None;
                self.request_native_presentation();
            }
            return PlatformAction::None;
        }
        if self.chrome_pointer_down(x, y, shift) {
            return PlatformAction::None;
        }
        if self.media_pointer_down(x,y) {return PlatformAction::None;}
        if y < self.content_top() || y >= self.content_bottom() {
            return PlatformAction::None;
        }
        if x >= self.width - 12 && self.has_scrollbar() {
            self.focus = Focus::Page;
            let (top, thumb, _) = self.scrollbar();
            if y < top {
                self.scroll_by(-self.viewport_height());
            } else if y >= top + thumb {
                self.scroll_by(self.viewport_height());
            } else {
                self.drag = Drag::Scrollbar { offset: y - top };
            }
            return PlatformAction::None;
        }
        if self.native_content_press(x,y,shift) { return PlatformAction::None; }
        if self.view == View::Page {
            if let Some(page) = self.scripting.as_mut() {
                page.notify_user_activation();
            }
            if let Some(node) = self
                .page
                .control_at(x, y - self.content_top() + self.scroll)
            {
                self.selection = None;
                if let Some(hit) = self.page.element_node_at(x, y - self.content_top() + self.scroll)
                    .filter(|&hit| page_input::label_source(&self.document, hit, node).is_some()) {
                    self.drag = Drag::Label { node: hit, control: node, epoch: self.script_epoch };
                    return PlatformAction::None;
                }
                if !self.page.controls.iter().any(|rect| rect.node == node) {
                    // Only a painted label supplied this hit. Match release as
                    // usual, without focusing a zero-sized submit button.
                    self.drag = if self.forms.controls.get(&node)
                        .is_some_and(|control| control.kind == Kind::Submit && !control.disabled)
                    {
                        Drag::Control { node }
                    } else {
                        Drag::None
                    };
                    return PlatformAction::None;
                }
                if let Some(control) = self.forms.controls.get(&node) {
                    if control.disabled {
                        self.drag = Drag::None;
                        return PlatformAction::None;
                    }
                    let kind = control.kind;
                    // Pointer focus must not move the target between press and
                    // release. Keyboard focus still brings controls into view.
                    let previous=if let Focus::Control(previous)=self.focus {Some(previous)}else{None};
                    self.focus_control_with_scroll(node, false);
                    if matches!(kind, Kind::Text | Kind::TextArea) {
                        self.count_press(x, y, 0);
                        let clicks = self.choosing(shift);
                        if let Some(rect) = self.page.controls.iter().find(|c| c.node == node) {
                            let pos = field_place(rect, &self.forms.controls[&node], x, y - self.content_top() + self.scroll);
                            self.forms
                                .controls
                                .get_mut(&node)
                                .unwrap()
                                .value
                                .move_to(pos, shift);
                            if let Some(clicks) = clicks {
                                let place = field_character(rect, &self.forms.controls[&node], x, y - self.content_top() + self.scroll);
                                let control = self.forms.controls.get_mut(&node).unwrap();
                                control.value.choose(place, clicks, control.password);
                            }
                        }
                        self.drag = Drag::Field;
                        self.sync_editors();
                    } else {
                        self.drag = Drag::Control { node };
                    }
                    self.script_begin_job();
                    self.update_script_geometry();
                    self.script_focus_transition(previous,Some(node));
                }
                return PlatformAction::None;
            }
        }
        self.focus = Focus::Page;
        if let Some(point) = self.point_at(x, y) {
            let start = if shift {
                self.selection.map(|s| s.start).unwrap_or(point)
            } else {
                point
            };
            self.selection = Some(Selection { start, end: point });
        }
        self.count_press(x, y, 0);
        if let Some(chosen) = self.choosing(shift).and_then(|clicks| self.chosen_text(x, y, clicks)) {
            self.selection = Some(chosen);
        }
        let href = self
            .page
            .link_at(x, y - self.content_top() + self.scroll)
            .map(str::to_owned);
        if !shift {
            if let Some(href) = &href {
                self.arm_page_bookmark_drag(href, x, y);
            }
        }
        self.drag = Drag::Text {
            x,
            y,
            href,
            moved: shift,
        };
        PlatformAction::None
    }
    fn pointer_move_impl(&mut self, x: i32, y: i32, dragging: bool) -> bool {
        if dragging { self.invalidate_platform_requests(); }
        if self.downloads_open() {
            return self.downloads_pointer_move(x, y);
        }
        let bookmark_changed = self.bookmark_bar_pointer_move(x, y, dragging);
        if self.bookmark_drag_active()
            || self.bookmark_popup_open()
            || (BAR_HEIGHT..self.chrome_bottom()).contains(&y)
        {
            return bookmark_changed;
        }
        if self.inspector.mode == inspector::Mode::Docked
            && self.inspector.focused
            && self.inspector_pointer_move(x, y, dragging)
        {
            return true;
        }
        let hover = self.chrome_hit(x, y);
        let chrome_changed = self.chrome.hover != hover;
        self.chrome.hover = hover;
        if self.menu || self.chrome.pressed.is_some() {
            self.hover = None;
            if let Some(chrome::ChromeAction::MenuItem(index)) = hover {
                self.chrome.menu_selected = Some(index);
            }
            return chrome_changed;
        }
        if self.browser_panel.is_some() {
            return self.browser_pointer_move(x, y, dragging) || chrome_changed;
        }
        if let Some(popup) = self.select_popup {
            if let Some(row) = self.select_row_at(x, y) {
                if self.select_row_option(popup.node, row).is_some()
                    && popup.highlighted != Some(row)
                {
                    self.select_popup.as_mut().unwrap().highlighted = Some(row);
                    return true;
                }
            }
            return chrome_changed;
        }
        let hover = self.content_hover_link(x, y).map(str::to_owned);
        let changed = self.hover != hover || chrome_changed;
        self.hover = hover;
        if !dragging {
            return changed;
        }
        if self.native_content_move(x, y) { return true; }
        let kept = self.keeps_choice(x, y);
        match &mut self.drag {
            Drag::Text {
                x: start_x,
                y: start_y,
                moved,
                ..
            } => {
                *moved |= (x - *start_x).abs() > 4 || (y - *start_y).abs() > 4;
                if !*moved {
                    return changed;
                }
                if y < self.content_top() {
                    self.scroll_by(-24);
                } else if y > self.content_bottom() {
                    self.scroll_by(24);
                }
                if let Some(point) = self.point_at(x, y) {
                    if let Some(selection) = &mut self.selection {
                        if selection.end != point {
                            selection.end = point;
                            self.request_native_presentation();
                        }
                    }
                }
            }
            Drag::Scrollbar { offset } => {
                let offset = *offset;
                let (_, thumb, track) = self.scrollbar();
                let position = (y - offset - self.content_top()).clamp(0, (track - thumb).max(0));
                self.scroll_to(
                    ((i64::from(position) * i64::from(self.max_scroll()))
                        / i64::from((track - thumb).max(1))) as i32,
                );
            }
            Drag::Field if kept => return changed,
            Drag::Field => {
                if let Focus::Control(node) = self.focus {
                    if let Some(rect) = self.page.controls.iter().find(|rect| rect.node == node) {
                        let control = &self.forms.controls[&node];
                        let pos = field_place(rect, control, x, y - self.content_top() + self.scroll);
                        self.editor().move_to(pos, true);
                        self.sync_editors();
                        return true;
                    }
                }
                let font = self.ui_font_spec(2);
                let (left, padding, advance) = match self.focus {
                    Focus::Find => (72, 8, 12),
                    Focus::Control(node) => self
                        .page
                        .controls
                        .iter()
                        .find(|c| c.node == node)
                        .map(|c| (c.x, 6, GLYPH_ADVANCE * c.scale))
                        .unwrap_or((0, 6, 12)),
                    _ => (self.address_rect().0, 8, 12),
                };
                let browser_field = matches!(self.focus, Focus::Address | Focus::Find);
                let editor = self.editor();
                let pos = if browser_field {
                    crate::ui_text::hit(editor, editor.offset, x - left - padding, font.as_ref())
                } else {
                    editor.offset + ((x - left - padding).max(0) / advance) as usize
                };
                self.editor().move_to(pos, true);
                self.sync_editors();
            }
            Drag::None | Drag::Label { .. } | Drag::Control { .. } | Drag::SelectOption { .. } => {}
        }
        changed || !matches!(self.drag, Drag::None)
    }
    fn pointer_up_impl(&mut self, x: i32, y: i32) -> PlatformAction {
        let mouse = crate::scripting::AnchorMouseInput {
            screen_x: f64::from(x), screen_y: f64::from(y), ..Default::default()
        };
        self.pointer_up_mode(x, y, true, Some(mouse), false)
    }
    /// Native link activation owns its guarded author/default path separately.
    /// Keep every other existing release behavior, without a hidden link fallback.
    #[cfg(test)]
    pub(crate) fn pointer_up_without_link_default(&mut self, x: i32, y: i32) -> PlatformAction {
        self.pointer_up_mode(x, y, false, None, false)
    }
    fn pointer_up_mode(
        &mut self, x: i32, y: i32, allow_link_default: bool,
        mouse: Option<crate::scripting::AnchorMouseInput>, moved: bool,
    ) -> PlatformAction {
        let action = self.pointer_up_part(x, y, allow_link_default, mouse, moved);
        self.end_unreleased_press();
        action
    }
    fn pointer_up_part(
        &mut self, x: i32, y: i32, allow_link_default: bool,
        mouse: Option<crate::scripting::AnchorMouseInput>, moved: bool,
    ) -> PlatformAction {
        self.invalidate_platform_requests();
        if let Some(action) = self.downloads_pointer_up(x, y) {
            return action;
        }
        if self.bookmark_bar_pointer_up(x, y) {
            return PlatformAction::None;
        }
        if self.inspector.mode == inspector::Mode::Docked && self.inspector.focused && !self.menu {
            return self.inspector_pointer_up(x, y);
        }
        if let Some(action) = self.chrome_pointer_up(x, y) {
            return action;
        }
        if self.browser_panel.is_some() {
            return self.browser_pointer_up(x, y);
        }
        if self.media_pointer_up(x,y) {return PlatformAction::None;}
        if self.native_content_release(x,y,mouse,moved) { return PlatformAction::None; }
        let drag = std::mem::replace(&mut self.drag, Drag::None);
        if let Drag::SelectOption { node, index } = drag {
            if self.select_popup.is_some_and(|popup| popup.node == node)
                && self
                    .select_row_at(x, y)
                    .and_then(|row| self.select_row_option(node, row))
                    == Some(index)
            {
                self.choose_select(node, index);
            }
            return PlatformAction::None;
        }
        if let Drag::Field = drag {
            if let Focus::Control(node) = self.focus {
                if self.view == View::Page
                    && y >= self.content_top()
                    && y < self.content_bottom()
                    && self
                        .page
                        .control_at(x, y - self.content_top() + self.scroll)
                        == Some(node)
                {
                    self.activate_control(node);
                }
            }
            return PlatformAction::None;
        }
        if let Drag::Label { node, control, epoch } = drag {
            let page_y = y - self.content_top() + self.scroll;
            if self.view == View::Page && y >= self.content_top() && y < self.content_bottom()
                && self.script_epoch == epoch && self.page.control_at(x, page_y) == Some(control)
                && self.page.element_node_at(x, page_y) == Some(node) {
                if let Some(label) = page_input::label_source(&self.document, node, control) {
                    self.script_begin_job();
                    let outcome = self.scripting.as_mut().map_or_else(crate::scripting::Outcome::default, |page|
                        page.dispatch_label_click(&mut self.document, &mut self.forms, node, control, mouse.map(|input|
                            crate::scripting::NativeMouseEvent { input, detail: 1 })));
                    let prevented = outcome.prevented;
                    self.apply_native_event_outcome(outcome);
                    if !prevented && self.script_epoch == epoch
                        && !self.scripting.as_ref().is_some_and(|page| page.has_navigation_request())
                        && page_input::label_source(&self.document, node, control) == Some(label)
                        && self.forms.controls.get(&control).is_some_and(|c| c.focusable()) {
                        let previous = if let Focus::Control(n) = self.focus { Some(n) } else { None };
                        if self.page.controls.iter().any(|r| r.node == control) {
                            self.focus_control_with_scroll(control, false);
                            self.script_focus_transition(previous, Some(control));
                        }
                        if self.script_epoch == epoch
                            && !self.scripting.as_ref().is_some_and(|page| page.has_navigation_request())
                            && page_input::label_source(&self.document, node, control) == Some(label) {
                            self.activate_control(control);
                        }
                    }
                }
            }
            return PlatformAction::None;
        }
        if let Drag::Control { node } = drag {
            if self.view == View::Page
                && y >= self.content_top()
                && y < self.content_bottom()
                && self
                    .page
                    .control_at(x, y - self.content_top() + self.scroll)
                    == Some(node)
            {
                let point = self.image_point_at(node, x, y);
                self.activate_control_at(node, point);
            }
            return PlatformAction::None;
        }
        if allow_link_default {
        if let Drag::Text {
            href: Some(href),
            moved: false,
            x: start_x,
            y: start_y,
        } = drag
        {
            if (x - start_x).abs() <= 4
                && (y - start_y).abs() <= 4
                && y >= self.content_top()
                && y < self.content_bottom()
            {
                let page_y = y - self.content_top() + self.scroll;
                let matched = self.page.link_at(x, page_y) == Some(href.as_str());
                let node = self.page.link_node_at(x, page_y);
                self.observe_link_hit(x, y, page_y, node, matched);
                if !matched { return PlatformAction::None; }
                let download = self
                    .page
                    .link_node_at(x, y - self.content_top() + self.scroll)
                    .and_then(|node| self.document.attr(node, "download"))
                    .map(str::to_owned);
                if let Some(name) = download {
                    self.download_link(&href, (!name.is_empty()).then_some(name));
                } else {
                    self.follow(&href);
                }
            }
        }
        }
        PlatformAction::None
    }
    pub fn pointer_cancel(&mut self) {
        self.clear_native_press();
        self.clear_native_hover();
        self.media_pointer_cancel();
        self.downloads_pointer_cancel();
        self.cancel_bookmark_pointer();
        self.inspector.cancel_pointer();
        self.drag = Drag::None;
        self.chrome.hover = None;
        self.chrome.pressed = None;
        self.hover = None;
        if let Some(panel) = &mut self.browser_panel {
            panel.cancel_pointer();
        }
    }
    pub fn wants_hand(&self, x: i32, y: i32) -> bool {
        if self.downloads_open() {
            return self.downloads_wants_hand(x, y);
        }
        if self.bookmark_bar_wants_hand(x, y) {
            return true;
        }
        if let Some(action) = self.chrome_hit(x, y) {
            return self.chrome_enabled(action);
        }
        if self.menu || y < self.content_top() {
            return false;
        }
        if self.inspector.mode == inspector::Mode::Docked && y >= self.content_bottom() {
            return self.inspector_wants_hand(x, y);
        }
        if self.browser_panel.is_some() {
            return self.browser_wants_hand(x, y);
        }
        if let Some(popup) = self.select_popup {
            return self
                .select_row_at(x, y)
                .and_then(|row| self.select_row_option(popup.node, row))
                .is_some();
        }
        if self.media_hit(x,y).is_some(){return true;}
        self.content_wants_hand(x, y)
    }
}

#[path = "app_opacity.rs"]
mod opacity_paint;
#[path = "app_document_paint.rs"]
mod document_paint;
#[path = "app_page_motion.rs"]
pub(crate) mod page_motion;
#[path = "app_page_presentation.rs"]
pub(crate) mod page_presentation;

/// An owned content raster, before any browser controls or inspector have been painted.
struct DocumentPaint {
    canvas: Canvas,
    refused: bool,
}

impl App {
    pub fn draw(&self) -> Canvas {
        self.compose_browser_frame(self.paint_document())
    }

    fn paint_document(&self) -> DocumentPaint {
        self.raster_current_document()
    }

    fn compose_browser_frame(&self, page: DocumentPaint) -> Canvas {
        let DocumentPaint { mut canvas, refused: paint_refused } = page;
        canvas.set_ui_font(self.ui_font_spec(2));
        if self.inspector.mode == inspector::Mode::Docked {
            self.draw_inspector(&mut canvas);
        }
        let bottom = self.height - FOOT_HEIGHT;
        // Chrome is painted last so document content cannot cover the controls.
        self.draw_toolbar(&mut canvas);
        self.draw_bookmarks_bar(&mut canvas);
        self.draw_find_bar(&mut canvas);
        let profile_warning = self.profile.problem().is_some() && !self.failed;
        let history_warning = self.browsing_history_error.is_some() && !self.failed;
        canvas.fill_rect(
            0,
            bottom,
            self.width,
            FOOT_HEIGHT,
            if self.failed || paint_refused {
                ui::ERROR
            } else if profile_warning || history_warning {
                ui::CREAM
            } else {
                ui::NAVY
            },
        );
        let limit_notice = self.page_limit_notice();
        let hint = self.pointer_hint();
        let status = if paint_refused {
            "Page painting unavailable. Ctrl+I shows limits."
        } else if profile_warning {
            "Preferences unavailable; Ctrl+, for details."
        } else if history_warning {
            "History needs attention; Ctrl+H for details."
        } else if !self.status.is_empty() {
            self.status.as_str()
        } else if let Some(href) = &self.hover {
            href.as_str()
        } else if let Some(text) = &hint.status {
            text.as_str()
        } else if let Some(notice) = &limit_notice {
            notice.as_str()
        } else {
            match self.view {
                View::Page if self.location.url.as_ref().is_some_and(|url| url.secure) => {
                    "HTTPS / CERTIFICATE VERIFIED  |  Ctrl+I resources"
                }
                View::Page if self.location.url.is_some() => {
                    "HTTP / UNENCRYPTED  |  Ctrl+L address  |  Ctrl+I resources"
                }
                View::Page => "LOCAL FILES  |  Ctrl+O open  |  Ctrl+F find  |  Ctrl+I resources",
                View::Source => "PAGE SOURCE  |  Ctrl+U returns to page",
                View::Resources => "RESOURCE ACTIVITY  |  Ctrl+I returns to page",
            }
        };
        canvas.text(
            12,
            bottom + 12,
            &canvas.fit_text(status, self.width - 108, 1),
            1,
            if profile_warning || history_warning {
                ui::INK
            } else {
                ui::CREAM
            },
        );
        ui::rounded_rect(
            &mut canvas,
            (self.width - 76, bottom + 6, 64, 20),
            5.0,
            if self.failed {
                ui::ERROR
            } else if profile_warning || history_warning {
                ui::CREAM
            } else {
                ui::NAVY_LIGHT
            },
        );
        canvas.text(
            self.width - 64,
            bottom + 12,
            &format!("{:.0}%", self.zoom * 100.0),
            1,
            if self.failed {
                ui::CREAM
            } else if profile_warning || history_warning {
                ui::TEAL_DARK
            } else {
                ui::TEAL
            },
        );
        self.draw_media_controls(&mut canvas);
        self.draw_browser_panel(&mut canvas);
        self.draw_bookmark_popup(&mut canvas);
        self.draw_downloads(&mut canvas);
        self.draw_menu(&mut canvas);
        self.draw_formula_tip(&mut canvas);
        self.draw_chrome_tooltip(&mut canvas);
        self.observe_canvas(&canvas);
        canvas
    }
}

fn highlight_text(
    canvas: &mut Canvas,
    run: &crate::layout::TextRun,
    y: i32,
    start: usize,
    end: usize,
) {
    const COLOR: u32 = 0x182b3b;
    let (left, width) = run.part(start, end);
    let left = left.saturating_sub(run.x);
    let lines = |canvas: &mut Canvas, above: bool| crate::text::decoration::draw(run.lines.as_deref().unwrap_or_default(), run.shaped.as_ref(), canvas,
        [run.x, y], above, Some([left, left.saturating_add(width)]), |line| line.color & 0xff00_0000 | COLOR);
    lines(canvas, false);
    if run.text == "\t" {
        // It has no letter.
    } else if let Some(shape) = &run.shaped {
        shape.draw_range(canvas, run.x, y, COLOR, start, end);
    } else {
        let text: String = run
            .text
            .chars()
            .skip(start)
            .take(end - start)
            .map(|c| if c == '\u{a0}' { ' ' } else { c })
            .collect();
        let x = run.x + start as i32 * GLYPH_ADVANCE * run.scale;
        canvas.styled_text(x, y, &text, run.scale, COLOR, run.italic);
        if run.bold {
            canvas.styled_text(x + 1, y, &text, run.scale, COLOR, run.italic);
        }
    }
    lines(canvas, true);
}

/// Scroll the text of a field so far that its caret is inside.
fn show_caret(rect: &layout::ControlBox, control: &mut crate::forms::Control) {
    let rect = &*rect.level();
    if control.kind == Kind::TextArea {
        textarea::sync(rect, &mut control.value);
    } else if let Some(font) = &rect.text_font {
        let line = font.line(&control.display_text(), rect.rtl);
        let value = &mut control.value;
        value.offset = line.scrolled(value.offset, value.cursor, (rect.width - 14).max(0));
    } else {
        control.value.ensure_visible(((rect.width - 12) / (GLYPH_ADVANCE * rect.scale)).max(1) as usize);
    }
}

/// The place in the text of a field that is nearest to one in the page.
fn field_place(rect: &layout::ControlBox, control: &crate::forms::Control, x: i32, document_y: i32) -> usize {
    let (x, y) = rect.inside(x, document_y);
    let rect = &*rect.level();
    if control.kind == Kind::TextArea { textarea::character_at(rect, &control.value, x, y) } else { control_character_at(rect, control, x) }
}

/// The character of a field that is drawn at a place in the page.
fn field_character(rect: &layout::ControlBox, control: &crate::forms::Control, x: i32, document_y: i32) -> usize {
    let (x, y) = rect.inside(x, document_y);
    control_character_under(&rect.level(), control, x, y)
}

fn control_character_at(rect: &layout::ControlBox, control: &crate::forms::Control, x: i32) -> usize {
    let value = &control.value;
    if let Some(font) = &rect.text_font {
        let line = font.line(&control.display_text(), rect.rtl);
        line.hit(x - rect.x - 6 - line.origin((rect.width - 12).max(0), value.offset))
    } else {
        value.offset + crate::text_graphemes::nearest(value.chars.get(value.offset..).unwrap_or_default(), GLYPH_ADVANCE * rect.scale, x - rect.x - 6)
    }
}

/// The character that is drawn at a place of a field.
fn control_character_under(rect: &layout::ControlBox, control: &crate::forms::Control, x: i32, document_y: i32) -> usize {
    if control.kind == Kind::TextArea { return textarea::character_under(rect, &control.value, x, document_y); }
    let Some(font) = &rect.text_font else {
        let value = &control.value;
        let place = value.offset + ((x - rect.x - 6).max(0) / (GLYPH_ADVANCE * rect.scale)) as usize;
        return crate::text_graphemes::floor(&value.chars, place);
    };
    let line = font.line(&control.display_text(), rect.rtl);
    line.under(x - rect.x - 6 - line.origin((rect.width - 12).max(0), control.value.offset))
}

fn draw_control_text(
    canvas: &mut Canvas,
    rect: &layout::ControlBox,
    y: i32,
    control: &crate::forms::Control,
    placeholder: &str,
    focused: bool,
    color: u32,
) {
    let font = rect.text_font.as_ref().unwrap();
    let padding = rect.padding;
    let (x,y,width,height) = (
        rect.x.saturating_add(padding[3]),y.saturating_add(padding[0]),
        (rect.width-padding[1]-padding[3]).max(0),
        (rect.height-padding[0]-padding[2]).max(0),
    );
    let clip = canvas.clip();
    canvas.set_clip(Some(clip.intersect(crate::paint::ClipRect::new(
        x + 2,
        y + 2,
        (width - 4).max(0),
        (height - 4).max(0),
    ))));
    if control.kind == Kind::Text {
        let value = &control.value;
        let shape = font.line(&control.display_text(), rect.rtl);
        let origin = x + 6 + shape.origin((width - 12).max(0), value.offset);
        let text_y = y + (height - shape.height()) / 2;
        if value.chars.is_empty() && !focused {
            let hint_text=textarea::single_line_hint(placeholder);
            let hint = font.line(&font.fit(&hint_text, (width - 12).max(0)), rect.rtl);
            hint.draw(canvas, x + 6 + hint.origin((width - 12).max(0), 0), y + (height - hint.height()) / 2, 0x75818b);
        }
        let selected = value.range();
        if focused && !selected.is_empty() {
            for (left, width) in shape.ranges(selected.clone()) {
                canvas.fill_rect(origin + left, y + 2, width, height - 4, 0xb4d8fa);
            }
        }
        shape.draw(canvas, origin, text_y, color);
        if focused && !selected.is_empty() {
            shape.draw_range(
                canvas,
                origin,
                text_y,
                0x203847,
                selected,
            );
        }
        if focused {
            canvas.fill_rect(origin + shape.x(value.cursor), y + 3, 1, height - 6, color);
        }
    } else {
        let select = control.kind == Kind::Select;
        let caption = font.fit(
            &control.caption,
            (width - if select { 32 } else { 12 }).max(0),
        );
        let shape = font.line(&caption, rect.rtl);
        let text_x = if select {
            x + 6 + shape.origin((width - 12).max(0), 0)
        } else {
            x + (width - shape.width()) / 2
        };
        shape.draw(canvas, text_x, y + (height - shape.height()) / 2, color);
        if select && width >= 18 {
            for row in 0..4 {
                canvas.fill_rect(
                    if shape.rtl { x + 9 + row } else { x + width - 16 + row },
                    y + height / 2 - 2 + row,
                    7 - 2 * row,
                    1,
                    color,
                );
            }
        }
    }
    canvas.set_clip(Some(clip));
}

/// The layout engine uses integer CSS pixels. Correct responsive image density
/// before page zoom, preserving the bitmap's aspect when layout bounds apply.
fn natural_image_sizes(
    images: &HashMap<usize, std::sync::Arc<Bitmap>>,
    densities: &HashMap<usize, f64>,
) -> HashMap<usize, (usize, usize)> {
    images
        .iter()
        .map(|(&node, bitmap)| {
            let density = densities.get(&node).copied().unwrap_or(1.0);
            let size = if density == f64::INFINITY {
                (0, 0)
            } else {
                let largest = bitmap.width.max(bitmap.height).max(1) as f64;
                // Explicit 0x is valid HTML. Its unbounded intrinsic dimensions are
                // capped here, before integer conversion or layout multiplication.
                let density = if density.is_finite() && density >= 0.0 {
                    density
                } else {
                    1.0
                };
                let scale = if density == 0.0 {
                    32_768.0 / largest
                } else {
                    (1.0 / density).min(32_768.0 / largest)
                };
                (
                    (bitmap.width as f64 * scale).round().clamp(0.0, 32_768.0) as usize,
                    (bitmap.height as f64 * scale).round().clamp(0.0, 32_768.0) as usize,
                )
            };
            (node, size)
        })
        .collect()
}

fn draw_control(
    canvas: &mut Canvas,
    rect: &layout::ControlBox,
    y: i32,
    control: &crate::forms::Control,
    placeholder: &str,
    focused: bool,
    bitmap: Option<&Bitmap>,
    background_bitmap: Option<&Bitmap>,
) {
    if matches!(control.kind, Kind::Button | Kind::Submit | Kind::Reset) {
        crate::paint::draw_native_button(canvas, rect, y, control, focused, background_bitmap);
        return;
    }
    if rect.quarters != 0 {
        canvas.turned(rect.turned_at(y), |canvas| draw_control(canvas, &rect.level(), y, control, placeholder, focused, bitmap, background_bitmap));
        return;
    }
    let (x, width, height, scale) = (rect.x, rect.width, rect.height, rect.scale);
    if control.kind == Kind::Image {
        if let (Some(image), Some(bitmap)) = (&rect.image, bitmap) {
            if let Some(background) = rect.background {
                canvas.fill_rect(x, y, width, height, background);
            }
            canvas.fitted_image(
                crate::paint::ClipRect::new(
                    x.saturating_add(image.x),
                    y.saturating_add(image.y),
                    image.width,
                    image.height,
                ),
                bitmap,
                image.presentation,
            );
            for (side,(x,y,width,height)) in crate::paint::border_segments(x,y,width,height,image.border,image.border_alpha).into_iter().enumerate() {
                canvas.fill_rect_alpha(x,y,width,height,image.border_color[side],image.border_alpha[side]);
            }
            if focused {
                let color = 0x178b78;
                canvas.fill_rect(x, y, width, 1, color);
                canvas.fill_rect(x, y, 1, height, color);
                canvas.fill_rect(
                    x,
                    y.saturating_add(height).saturating_sub(1),
                    width,
                    1,
                    color,
                );
                canvas.fill_rect(
                    x.saturating_add(width).saturating_sub(1),
                    y,
                    1,
                    height,
                    color,
                );
            }
            return;
        }
    }
    let inactive = control.disabled || control.kind == Kind::Unsupported;
    let color = if inactive { 0x78858e } else { rect.color };
    let background = if inactive {
        0xe8edf0
    } else {
        rect.background.unwrap_or(
            if matches!(
                control.kind,
                Kind::Submit | Kind::Image | Kind::Reset | Kind::Button
            ) {
                0xe3edf2
            } else {
                0xffffff
            },
        )
    };
    let border = if focused { 0x178b78 } else { 0x7c8b96 };
    canvas.fill_rect(x, y, width, height, border);
    canvas.fill_rect(
        x + 1,
        y + 1,
        (width - 2).max(0),
        (height - 2).max(0),
        background,
    );
    if focused {
        canvas.fill_rect(x, y + height - 2.min(height), width, 2.min(height), border);
    }
    if matches!(control.kind, Kind::Checkbox | Kind::Radio) {
        let size = (GLYPH_HEIGHT * scale).min(width - 4).min(height - 4).max(0);
        let sx = x + (width - size) / 2;
        let sy = y + (height - size) / 2;
        if control.kind == Kind::Radio {
            let inset = (size / 4).max(1);
            canvas.fill_rect(sx + inset, sy, size - 2 * inset, size, border);
            canvas.fill_rect(sx, sy + inset, size, size - 2 * inset, border);
            canvas.fill_rect(
                sx + inset,
                sy + inset,
                (size - 2 * inset).max(0),
                (size - 2 * inset).max(0),
                if control.checked { color } else { background },
            );
        } else if control.checked && size >= 5 {
            for row in 0..size {
                let dx = row.min(size - row - 1);
                canvas.fill_rect(sx + dx, sy + row, scale.min(size), scale.min(size), color);
                canvas.fill_rect(
                    sx + size - dx - scale.min(size),
                    sy + row,
                    scale.min(size),
                    scale.min(size),
                    color,
                );
            }
        }
        return;
    }
    if control.kind == Kind::TextArea {
        textarea::draw(canvas, rect, y, control, placeholder, focused, color);
        return;
    }
    if rect.text_font.is_some() {
        draw_control_text(canvas, rect, y, control, placeholder, focused, color);
        return;
    }
    let padding = rect.padding;
    let (x,y,width,height) = (
        x.saturating_add(padding[3]),y.saturating_add(padding[0]),
        (width-padding[1]-padding[3]).max(0),
        (height-padding[0]-padding[2]).max(0),
    );
    if height < GLYPH_HEIGHT * scale + 2 {
        return;
    }
    let clip = canvas.clip();
    if padding != [0;4] {
        canvas.set_clip(Some(clip.intersect(crate::paint::ClipRect::new(
            x+2,y+2,(width-4).max(0),(height-4).max(0),
        ))));
    }
    let advance = GLYPH_ADVANCE * scale;
    let cells = ((width - 12) / advance).max(0) as usize;
    let text_y = y + (height - GLYPH_HEIGHT * scale) / 2;
    if control.kind == Kind::Text {
        let value = &control.value;
        if value.chars.is_empty() && !focused {
            canvas.text(
                x + 6,
                text_y,
                &fit_text(&textarea::single_line_hint(placeholder), cells),
                scale,
                0x75818b,
            );
        }
        let selected = value.range();
        for (i, &ch) in value
            .chars
            .iter()
            .enumerate()
            .skip(value.offset)
            .take(cells)
        {
            let px = x + 6 + (i - value.offset) as i32 * advance;
            if focused && selected.contains(&i) {
                canvas.fill_rect(px, y + 2, advance, height - 4, 0xb4d8fa);
            }
            let ch = if control.password { '*' } else { ch };
            let mut bytes = [0u8; 4];
            canvas.text(
                px,
                text_y,
                ch.encode_utf8(&mut bytes),
                scale,
                if focused && selected.contains(&i) {
                    0x203847
                } else {
                    color
                },
            );
        }
        if focused && value.cursor >= value.offset && value.cursor - value.offset <= cells {
            canvas.fill_rect(
                x + 5 + (value.cursor - value.offset) as i32 * advance,
                y + 3,
                1,
                height - 6,
                color,
            );
        }
    } else if control.kind == Kind::Select {
        let cells = ((width - 32) / advance).max(0) as usize;
        canvas.text(
            x + 6,
            text_y,
            &fit_text(&control.caption, cells),
            scale,
            color,
        );
        if width >= 18 {
            let arrow_x = x + width - 16;
            let arrow_y = y + height / 2 - 2;
            for row in 0..4 {
                canvas.fill_rect(arrow_x + row, arrow_y + row, 7 - 2 * row, 1, color);
            }
        }
    } else {
        let caption = fit_text(&control.caption, cells);
        let text_x = x + (width - caption.chars().count() as i32 * advance) / 2;
        canvas.text(text_x, text_y, &caption, scale, color);
    }
    canvas.set_clip(Some(clip));
}
fn field_themed(
    canvas: &mut Canvas,
    editor: &Editor,
    rect: (i32, i32, i32, i32),
    focused: bool,
    palette: ui::Palette,
) {
    field_at_offset_themed(canvas, editor, rect, focused, editor.offset, palette);
}
// The idle address field starts at the origin; focused editing still follows
// the caret. Other native fields keep their existing editing offset.
fn field_at_offset_themed(
    canvas: &mut Canvas,
    editor: &Editor,
    rect: (i32, i32, i32, i32),
    focused: bool,
    offset: usize,
    palette: ui::Palette,
) {
    ui::rounded_rect(
        canvas,
        rect,
        7.0,
        if focused {
            palette.panel
        } else {
            palette.panel_alt
        },
    );
    ui::rounded_border(
        canvas,
        rect,
        7.0,
        if focused { 2.0 } else { 1.0 },
        if focused {
            palette.accent
        } else {
            palette.border
        },
    );
    field_text_at_offset_themed(canvas, editor, rect, focused, offset, palette);
}

fn field_text_at_offset_themed(
    canvas: &mut Canvas,
    editor: &Editor,
    rect: (i32, i32, i32, i32),
    focused: bool,
    offset: usize,
    palette: ui::Palette,
) {
    let (x, y, w, h) = rect;
    if w < 16 || h <= 12 { return; }
    if let Some(font) = canvas.ui_font_spec(2) {
        let offset = offset.min(editor.chars.len());
        let text: String = editor.chars.iter().skip(offset).collect();
        let shape = font.line(&text, Some(false));
        let clip = canvas.clip();
        let available = w - 16;
        canvas.set_clip(Some(crate::paint::ClipRect::new(x + 8, y + 2, available, h - 4).intersect(clip)));
        let range = editor.range();
        let start = range.start.saturating_sub(offset).min(shape.len());
        let end = range.end.saturating_sub(offset).min(shape.len());
        if focused && start < end {
            for (left, width) in shape.ranges(start..end) {
                canvas.fill_rect(x + 8 + left, y + 5, width, h - 10, palette.selected);
            }
        }
        shape.draw(canvas, x + 8, y + (h - shape.height()) / 2, palette.foreground);
        if focused && editor.cursor >= offset {
            let caret = shape.x(editor.cursor - offset);
            if caret <= available {
                canvas.fill_rect(x + 8 + caret.min(available - 1), y + 6, 1, h - 12, palette.foreground);
            }
        }
        canvas.set_clip(Some(clip));
        return;
    }
    let cells = ((w - 16) / 12).max(0) as usize;
    let range = editor.range();
    for (i, ch) in editor.chars.iter().enumerate().skip(offset).take(cells) {
        let px = x + 8 + (i - offset) as i32 * 12;
        if focused && range.contains(&i) {
            canvas.fill_rect(px, y + 5, 12, h - 10, palette.selected);
        }
        let mut bytes = [0u8; 4];
        canvas.text(
            px,
            y + (h - 14) / 2,
            ch.encode_utf8(&mut bytes),
            2,
            palette.foreground,
        );
    }
    if focused && editor.cursor >= offset && editor.cursor - offset <= cells {
        canvas.fill_rect(
            x + 7 + (editor.cursor - offset) as i32 * 12,
            y + 6,
            1,
            h - 12,
            palette.foreground,
        );
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
fn fit_text(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let mut result: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() && max_chars >= 3 {
        result = result.chars().take(max_chars - 3).collect();
        result.push_str("...");
    }
    result
}

#[cfg(test)]
#[path = "app_chrome_tests.rs"]
mod chrome_tests;

#[cfg(test)]
#[path = "app_text_decoration_tests.rs"]
mod text_decoration_tests;
#[cfg(test)]
#[path = "app_font_tests.rs"]
mod font_tests;

#[cfg(test)]
#[path = "app_ui_font_tests.rs"]
mod ui_font_tests;

#[cfg(test)]
#[path = "app_geometry_tests.rs"]
mod geometry_tests;

#[cfg(test)]
#[path = "app_history_tests.rs"]
mod saved_history_tests;

#[cfg(test)]
#[path = "app_post_tests.rs"]
mod post_tests;

#[cfg(test)]
#[path = "app_script_tests.rs"]
mod script_tests;
#[cfg(test)]
#[path = "app_script_start_tests.rs"]
mod script_start_tests;

#[cfg(test)]
#[path = "app_loading_tests.rs"]
mod loading_tests;

#[cfg(test)]
#[path = "app_script_navigation_tests.rs"]
mod script_navigation_tests;

#[cfg(test)]
#[path = "app_select_tests.rs"]
mod select_tests;

#[cfg(test)]
mod tests {
    mod autonomous_element_identity;
    mod inline_easing;
    mod attribute_substrings;
    mod canvas_2d;
    mod canvas_colors;
    mod canvas_readback;
    mod inline_style_keys;

    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    mod responsive_picture;
    mod staged_initial_viewport;
    static SERIAL: AtomicUsize = AtomicUsize::new(0);

    #[test]
    fn calculated_box_gutters_match_literal_geometry_paint_and_link_hits() {
        let files = Fixture::new();
        let path = files.write("gutters.html", r##"<!doctype html><html><head><style>
            html,body{margin:0;padding:0;background:white}
            .row{width:200px;display:flex;--gutter:1.5rem}
            .column{width:100px;box-sizing:border-box}
            .literal .column{padding-left:12px;padding-right:12px}
            .calculated .column{padding-left:calc(var(--gutter) * .5);padding-right:calc(.5 * var(--gutter))}
            a{display:block;height:20px;background:#336699}
            </style></head><body>
            <div class="literal row"><div class=column><a id=a href="#a"></a></div><div class=column><a id=b href="#b"></a></div></div>
            <div class="calculated row"><div class=column><a id=c href="#c"></a></div><div class=column><a id=d href="#d"></a></div></div>
            </body></html>"##);
        let mut app = App::new();
        app.resize(640, 480);
        app.open(&path);
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        let canvas = app.draw();
        for (ids, top) in [(["a", "b"], 0), (["c", "d"], 20)] {
            let nodes = ids.map(|id| (0..app.document.nodes.len())
                .find(|&n| app.document.attr(n, "id") == Some(id)).unwrap());
            for (&node, x) in nodes.iter().zip([12, 112]) {
                let r = app.page.border_rects[node].unwrap();
                assert_eq!((r.x, r.y, r.width, r.height), (x, top, 76, 20));
            }
            let y = top + 10;
            for x in 0..200 {
                let expected_link = match x {
                    12..=87 => Some(nodes[0]),
                    112..=187 => Some(nodes[1]),
                    _ => None,
                };
                let pixel = canvas.pixels[(app.content_top() + y) as usize * canvas.width + x as usize];
                assert_eq!(pixel, if expected_link.is_some() { 0x336699 } else { 0xffffff }, "x={x}, y={y}");
                assert_eq!(app.page.link_node_at(x, y), expected_link, "x={x}, y={y}");
            }
        }
    }

    #[test]
    fn bitmap_background_origin_app_pixels_resize_scroll_cssom_links_and_measurement() {
        let files=Fixture::new();
        std::fs::write(files.0.join("origin.ppm"),b"P6\n2 1\n255\n\x22\x88\x44\x33\x66\xcc").unwrap();
        let path=files.write("origin-cards.html","<!doctype html><title>Positioned decorative cards</title><style>html,body{margin:0;background:white}a{display:block;width:50%;height:80px;padding:12px;border:4px solid transparent;background-image:url(origin.ppm);background-size:100% 100%;background-repeat:no-repeat;image-rendering:pixelated}#border{background-origin:border-box}#content{background-origin:content-box}</style><a id=padding href='next.html'></a><a id=border href='next.html'></a><a id=content href='next.html'></a><div style='height:300px'></div>");
        let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);
        let nodes=["padding","border","content"].map(|id|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap());
        assert!(nodes.iter().all(|n|app.backgrounds.contains_key(n)));
        let first=app.draw();let pixel=|x,y|first.pixels[(app.content_top()+y) as usize*first.width+x];
        assert_eq!(pixel(2,40),0xffffff,"default padding origin excludes border");
        assert_eq!(pixel(8,40),0x228844,"default padding origin positive image control");
        println!("bitmap origin observations: border_edge={:#x} content_padding={:#x}",pixel(2,152),pixel(8,264));
        let mut samples=Vec::new();
        for _ in 0..7{let start=std::time::Instant::now();for _ in 0..10{let frame=std::hint::black_box(app.draw());assert_eq!(frame.pixels,first.pixels);}samples.push(start.elapsed().as_micros());}
        samples.sort_unstable();println!("bitmap origin cards: median_us_per_10_draws={} samples={samples:?}",samples[3]);
        for width in [640,480]{app.resize(width,480);
            for scroll in [0,75]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);let frame=app.draw();
                for(index,&node)in nodes.iter().enumerate(){let rect=app.page.border_rects[node].unwrap();assert_eq!((rect.x,rect.y,rect.width,rect.height),(0,index as i32*112,(width-12)/2+32,112));
                    let local_y=if index==0&&scroll==75{90}else{40};let page_y=rect.y+local_y;
                    for(x,color)in [(2,if index==1{0x228844}else{0xffffff}),(8,if index==2{0xffffff}else{0x228844}),(40,0x228844),(rect.width-40,0x3366cc),(rect.width-8,if index==2{0xffffff}else{0x3366cc}),(rect.width-2,if index==1{0x3366cc}else{0xffffff})]{
                        assert_eq!(frame.pixels[(app.content_top()+page_y-scroll) as usize*frame.width+x as usize],color,"{width}/{scroll}/{index}/{x}");assert_eq!(app.page.link_node_at(x,page_y),Some(node));
                    }
                    assert_eq!(app.page.link_node_at(rect.width+1,page_y),None);
                }
            }
        }
        for(origin,edge,padding)in [("border-box",0x228844,0x228844),("padding-box",0xffffff,0x228844),("content-box",0xffffff,0xffffff)]{
            let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,&format!("var s=document.getElementById('content').style;s.setProperty('background-origin','{origin}','important');if(s.backgroundOrigin!=='{origin}'||s.getPropertyPriority('background-origin')!=='important')throw 'origin admission';var saved=s.cssText;s.backgroundOrigin='invalid-box';if(s.cssText!==saved)throw 'invalid origin mutation';"));
            assert_eq!(result.errors,0,"{}",app.scripting.as_ref().unwrap().report());app.reflow();let frame=app.draw();let y=264-app.scroll;
            for(x,color)in [(2,edge),(8,padding),(40,0x228844)]{assert_eq!(frame.pixels[(app.content_top()+y) as usize*frame.width+x],color,"CSSOM {origin}/{x}");}assert_eq!(app.page.link_node_at(8,264),Some(nodes[2]));
        }
        let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"s.backgroundOrigin='border-box';s.backgroundClip='content-box';");assert_eq!(result.errors,0);app.reflow();let frame=app.draw();let y=264-app.scroll;
        for(x,color)in [(2,0xffffff),(8,0xffffff),(40,0x228844)]{assert_eq!(frame.pixels[(app.content_top()+y) as usize*frame.width+x],color,"independent clip/{x}");}
    }

    #[test]
    fn bitmap_background_clip_app_pixels_resize_scroll_cssom_links_and_measurement() {
        let files = Fixture::new();
        std::fs::write(files.0.join("clip.ppm"),b"P6\n1 1\n255\n\x22\x88\x44").unwrap();
        let path = files.write("clip-cards.html","<!doctype html><title>Clipped decorative cards</title><style>html,body{margin:0;background:white}a{display:block;width:50%;height:80px;padding:12px;border:4px solid transparent;background-color:#112233;background-image:url(clip.ppm);background-size:100% 100%;image-rendering:pixelated}#border{background-clip:border-box}#padding{background-clip:padding-box}#content{background-clip:content-box}</style><a id=border href='next.html'></a><a id=padding href='next.html'></a><a id=content href='next.html'></a><div style='height:300px'></div>");
        let mut app = App::new(); app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline = std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading()&&std::time::Instant::now()<deadline {app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);
        let nodes=["border","padding","content"].map(|id|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap());
        assert!(nodes.iter().all(|n|app.backgrounds.contains_key(n)));
        let first=app.draw();let pixel=|x,y|first.pixels[(app.content_top()+y) as usize*first.width+x];
        assert_eq!(pixel(2,40),0x228844,"border-box bitmap positive control");
        assert_eq!(pixel(40,40),0x228844,"positive control content");
        println!("bitmap clip observations: padding_border={:#x} content_padding={:#x}",pixel(2,152),pixel(8,264));
        let mut samples=Vec::new();
        for _ in 0..7 {let start=std::time::Instant::now();for _ in 0..10 {let frame=std::hint::black_box(app.draw());assert_eq!(frame.pixels,first.pixels);}samples.push(start.elapsed().as_micros());}
        samples.sort_unstable();println!("bitmap clipping cards: median_us_per_10_draws={} samples={samples:?}",samples[3]);
        for width in [640,480] {
            app.resize(width,480);
            for scroll in [0,75] {
                app.set_scroll(scroll);assert_eq!(app.scroll,scroll);let frame=app.draw();
                for (index,&node) in nodes.iter().enumerate() {
                    let rect=app.page.border_rects[node].unwrap();assert_eq!((rect.x,rect.y,rect.width,rect.height),(0,index as i32*112,(width-12)/2+32,112));
                    let local_y=if index==0&&scroll==75 {90} else {40};let page_y=rect.y+local_y;
                    for (x,color) in [(2,if index==0 {0x228844}else{0xffffff}),(8,if index<2 {0x228844}else{0xffffff}),(40,0x228844),(rect.width-8,if index<2 {0x228844}else{0xffffff}),(rect.width-2,if index==0 {0x228844}else{0xffffff})] {
                        assert_eq!(frame.pixels[(app.content_top()+page_y-scroll) as usize*frame.width+x as usize],color,"{width}/{scroll}/{index}/{x}");
                        assert_eq!(app.page.link_node_at(x,page_y),Some(node));
                    }
                    assert_eq!(app.page.link_node_at(rect.width+1,page_y),None);
                }
            }
        }
        for (clip,edge,padding) in [("border-box",0x228844,0x228844),("padding-box",0xffffff,0x228844),("content-box",0xffffff,0xffffff)] {
            let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,&format!("var s=document.getElementById('content').style;s.setProperty('background-clip','{clip}','important');if(s.backgroundClip!=='{clip}'||s.getPropertyPriority('background-clip')!=='important')throw 'clip admission';var saved=s.cssText;s.backgroundClip='invalid-box';if(s.cssText!==saved)throw 'invalid clip mutation';"));
            assert_eq!(result.errors,0,"{}",app.scripting.as_ref().unwrap().report());app.reflow();let frame=app.draw();let y=264-app.scroll;
            for (x,color) in [(2,edge),(8,padding),(40,0x228844)] {assert_eq!(frame.pixels[(app.content_top()+y) as usize*frame.width+x],color,"CSSOM {clip}/{x}");}
            assert_eq!(app.page.link_node_at(8,264),Some(nodes[2]));
        }
    }

    #[test]
    fn scaled_background_app_repaint_resize_scroll_links_and_measurement() {
        let files = Fixture::new();
        std::fs::write(files.0.join("sample.ppm"), b"P6\n2 1\n255\n\x22\x88\x44\x44\x66\x99").unwrap();
        let path = files.write("scaled-cards.html", "<!doctype html><title>Scaled decorative cards</title><style>html,body{margin:0;background:white}a{display:block;width:50%;height:300px;background-image:url(sample.ppm);background-size:100% 100%;background-repeat:no-repeat}#pixel{image-rendering:pixelated}#crisp{image-rendering:crisp-edges}</style><a id=pixel href='next.html'></a><a id=crisp href='next.html'></a>");
        let mut app = App::new(); app.resize(640,480); app.set_javascript_enabled(true); app.open(&path);
        let deadline = std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading() && std::time::Instant::now()<deadline { app.poll_load(); std::thread::sleep(std::time::Duration::from_millis(1)); }
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        let nodes = ["pixel","crisp"].map(|id| (0..app.document.nodes.len()).find(|&n| app.document.attr(n,"id")==Some(id)).unwrap());
        assert!(nodes.iter().all(|node| app.backgrounds.contains_key(node)));
        let first = app.draw();
        let mut samples = Vec::new();
        for _ in 0..7 {
            let start = std::time::Instant::now();
            for _ in 0..10 { let frame = std::hint::black_box(app.draw()); assert_eq!(frame.pixels,first.pixels); }
            samples.push(start.elapsed().as_micros());
        }
        samples.sort_unstable();
        println!("scaled background cards: median_us_per_10_draws={} samples={samples:?}",samples[3]);
        for width in [640,480] {
            app.resize(width,480);
            for scroll in [0,75] {
                app.set_scroll(scroll); assert_eq!(app.scroll,scroll);
                let frame = app.draw();
                // Fingerprint the complete document viewport. Native chrome
                // includes a process-specific temporary file address, whereas
                // the rendered page and scrollbar are stable across runs.
                let viewport = &frame.pixels[app.content_top() as usize*frame.width..(app.height-FOOT_HEIGHT) as usize*frame.width];
                let fingerprint = viewport.iter().fold(0xcbf29ce484222325u64, |hash,pixel| (hash ^ u64::from(*pixel)).wrapping_mul(0x100000001b3));
                println!("scaled background frame: width={width} scroll={scroll} fingerprint={fingerprint:016x}");
                for (index,&node) in nodes.iter().enumerate() {
                    let rect = app.page.border_rects[node].unwrap();
                    assert_eq!((rect.x,rect.y,rect.width,rect.height),(0,index as i32*300,(width-12)/2,300));
                    let y = if index==0 { 100-scroll } else { 330-scroll };
                    for (x,color) in [(10,0x228844),(rect.width-10,0x446699)] {
                        assert_eq!(frame.pixels[(app.content_top()+y) as usize*frame.width+x as usize],color,"{width}/{scroll}/{index}/{x}");
                        assert_eq!(app.page.link_node_at(x,y+scroll),Some(node));
                    }
                    assert_eq!(frame.pixels[(app.content_top()+y) as usize*frame.width+(rect.width+1) as usize],0xffffff);
                    assert_eq!(app.page.link_node_at(rect.width+1,y+scroll),None);
                }
            }
        }
    }

    #[test]
    fn background_repeat_axes_app_pixels_resize_cssom_links_and_measurement() {
        let files=Fixture::new();
        std::fs::write(files.0.join("TileCase.ppm"),b"P6\n1 1\n255\n\x22\x88\x44").unwrap();
        let path=files.write("repeat-cards.html", "<!doctype html><title>Decorative strips</title><style>html,body{margin:0;background:white}a{display:block;width:50%;height:80px;image-rendering:pixelated}#control,#long{background-image:url(TileCase.ppm);background-size:30px 20px}#control{background-repeat:repeat-x}#long{background-repeat:repeat no-repeat}#short{background:url(TileCase.ppm) left top / 30px 20px repeat no-repeat}</style><a id=control href='next.html'></a><a id=long href='next.html'></a><a id=short href='next.html'></a>");
        let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading()&&std::time::Instant::now()<deadline {app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);
        let node=|name| (0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(name)).unwrap();
        let (control,long,short)=(node("control"),node("long"),node("short"));
        assert!(app.backgrounds.contains_key(&control));
        let first=app.draw();
        let pixel=|y| first.pixels[(app.content_top()+y) as usize*first.width+10];
        assert_eq!(pixel(10),0x228844,"repeat-x control painted");assert_eq!(pixel(40),0xffffff,"repeat-x control stops vertically");
        println!("repeat axes observations: long_below_tile={:#x} short_inside_tile={:#x}",pixel(120),pixel(170));
        let mut samples=Vec::new();
        for _ in 0..7 {
            let start=std::time::Instant::now();
            for _ in 0..10 {let frame=std::hint::black_box(app.draw());assert_eq!(frame.pixels,first.pixels);}
            samples.push(start.elapsed().as_micros());
        }
        samples.sort_unstable();println!("background repeat axes cards: median_us_per_10_draws={} samples={samples:?}",samples[3]);
        for width in [640,480] {
            app.resize(width,480);let frame=app.draw();
            for (node,y) in [(control,0),(long,80),(short,160)] {
                let rect=app.page.border_rects[node].unwrap();assert_eq!((rect.x,rect.y,rect.width,rect.height),(0,y,(width-12)/2,80));
                for x in [10,45,rect.width-10] {
                    for (dy,color) in [(10,0x228844),(40,0xffffff)] {
                        assert_eq!(frame.pixels[(app.content_top()+y+dy) as usize*frame.width+x as usize],color,"node={node} width={width} x={x} dy={dy}");
                        assert_eq!(app.page.link_node_at(x,y+dy),Some(node));
                    }
                }
                assert_eq!(app.page.link_node_at(rect.width+1,y+40),None);
            }
        }
        for (repeat,horizontal,vertical) in [("no-repeat repeat",0xffffff,0x228844),("repeat no-repeat",0x228844,0xffffff),("no-repeat no-repeat",0xffffff,0xffffff),("repeat repeat",0x228844,0x228844)] {
            let script=format!("var s=document.getElementById('long').style;s.setProperty('background-repeat','{repeat}','important');if(s.backgroundRepeat!=='{repeat}'||s.getPropertyPriority('background-repeat')!=='important')throw 'repeat admission';var before=s.cssText;s.backgroundRepeat='repeat-x no-repeat';if(s.cssText!==before)throw 'invalid repeat mutation';");
            let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,&script);
            assert_eq!(result.errors,0,"{}",app.scripting.as_ref().unwrap().report());app.reflow();
            let frame=app.draw();
            assert_eq!(frame.pixels[(app.content_top()+90) as usize*frame.width+45],horizontal,"{repeat} horizontal");
            assert_eq!(frame.pixels[(app.content_top()+120) as usize*frame.width+10],vertical,"{repeat} vertical");
            assert_eq!(app.page.link_node_at(45,120),Some(long));
        }
    }

    #[test]
    fn rounded_colored_bitmap_app_pixels_gaps_missing_resize_scroll_and_measurement() {
        let files=Fixture::new();std::fs::write(files.0.join("green.ppm"),b"P6\n1 1\n255\n\x22\x88\x44").unwrap();
        let path=files.write("colored-cards.html","<!doctype html><title>Rounded colored bitmap cards</title><style>html,body{margin:0;background:white}a{display:block;width:50%;height:48px;padding:8px;border:4px solid transparent;border-radius:24px;image-rendering:pixelated;background-origin:border-box;background-size:100% 100%;background-repeat:no-repeat}#plain,#full,#partial{background-image:url(green.ppm)}#full,#partial,#missing,#color{background-color:#3366cc}#partial{background-size:50% 100%}#missing{background-image:url(absent.ppm)}.zero{border-radius:0!important}</style><a id=plain href='next.html'></a><a id=full href='next.html'></a><a id=partial href='next.html'></a><a id=missing href='next.html'></a><a id=color href='next.html'></a><div style='height:300px'></div>");
        let mut app=App::new();app.resize(640,520);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);
        let nodes=["plain","full","partial","missing","color"].map(|id|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap());
        assert_eq!(nodes.map(|n|app.backgrounds.contains_key(&n)),[true,true,true,false,false],"native loaded/missing resource controls");
        let first=app.draw();let pixel=|x:usize,y:i32|first.pixels[(app.content_top()+y)as usize*first.width+x];
        assert_eq!(pixel(0,0),0xffffff,"existing rounded bitmap positive control");assert_eq!(pixel(30,36),0x228844);
        assert_eq!(pixel(0,288),0xffffff,"existing rounded color positive control");assert_eq!(pixel(30,324),0x3366cc);
        println!("colored bitmap observations: plain={:#x} full={:#x} partial={:#x} missing={:#x} color={:#x}",pixel(0,0),pixel(0,72),pixel(0,144),pixel(0,216),pixel(0,288));
        let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..10{let frame=std::hint::black_box(app.draw());assert_eq!(frame.pixels,first.pixels);}samples.push(start.elapsed().as_micros());}samples.sort_unstable();println!("colored bitmap cards: median_us_per_10_draws={} samples={samples:?}",samples[3]);
        assert_eq!(pixel(0,72),0xffffff,"colored bitmap must exclude the square outer corner");
        for width in [640,480]{app.resize(width,520);for scroll in [0,60]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);let frame=app.draw();
            for(index,&node)in nodes.iter().enumerate(){let r=app.page.border_rects[node].unwrap();assert_eq!((r.x,r.y,r.width,r.height),(0,index as i32*72,(width-12)/2+24,72));
                if r.y>=scroll{for x in [0,r.width-1]{assert_eq!(frame.pixels[(app.content_top()+r.y-scroll)as usize*frame.width+x as usize],0xffffff,"corner/{width}/{scroll}/{index}/{x}");}}
                let page_y=r.y+36;if page_y>=scroll{for(x,color)in [(r.width/4,if index<=2{0x228844}else{0x3366cc}),(r.width*3/4,if index<=1{0x228844}else{0x3366cc})]{assert_eq!(frame.pixels[(app.content_top()+page_y-scroll)as usize*frame.width+x as usize],color,"materials/{width}/{scroll}/{index}/{x}");assert_eq!(app.page.link_node_at(x,page_y),Some(node));}assert_eq!(app.page.link_node_at(r.width+1,page_y),None);}
            }
            for(a,b)in [(0,1),(3,4)]{let ar=app.page.border_rects[nodes[a]].unwrap();let br=app.page.border_rects[nodes[b]].unwrap();for y in 0..72{if ar.y+y<scroll{continue;}for x in 0..ar.width{assert_eq!(frame.pixels[(app.content_top()+ar.y+y-scroll)as usize*frame.width+x as usize],frame.pixels[(app.content_top()+br.y+y-scroll)as usize*frame.width+x as usize],"single edge composite/{width}/{scroll}/{a}/{b}/{x}/{y}");}}}
        }}
        let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.getElementById('full').className='zero';");assert_eq!(result.errors,0);app.reflow();let r=app.page.border_rects[nodes[1]].unwrap();let frame=app.draw();assert_eq!(frame.pixels[(app.content_top()+r.y-app.scroll)as usize*frame.width],0x228844,"square class mutation");
        let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.getElementById('full').className='';");assert_eq!(result.errors,0);app.reflow();let frame=app.draw();assert_eq!(frame.pixels[(app.content_top()+r.y-app.scroll)as usize*frame.width],0xffffff,"restored curved edge");assert_eq!(app.page.link_node_at(30,r.y+36),Some(nodes[1]));
    }

    #[test]
    fn rounded_bitmap_background_app_pixels_resize_scroll_cssom_and_measurement() {
        let files=Fixture::new();
        std::fs::write(files.0.join("round.ppm"),b"P6\n1 1\n255\n\x22\x88\x44").unwrap();
        let path=files.write("rounded-cards.html","<!doctype html><title>Rounded decorative cards</title><style>html,body{margin:0;background:white}a{display:block;width:50%;height:48px;padding:8px;border:4px solid transparent;image-rendering:pixelated;background-origin:border-box;background-size:100% 100%;background-repeat:no-repeat}#square,#image,#padding,#content{background-image:url(round.ppm)}#color{background-color:#228844}#color,#image,#padding,#content{border-radius:24px}#padding{background-clip:padding-box}#content{background-clip:content-box}.zero{border-radius:0!important}</style><a id=square href='next.html'></a><a id=color href='next.html'></a><a id=image href='next.html'></a><a id=padding href='next.html'></a><a id=content href='next.html'></a><div style='height:300px'></div>");
        let mut app=App::new();app.resize(640,520);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);
        let nodes=["square","color","image","padding","content"].map(|id|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap());
        assert!([0,2,3,4].iter().all(|&i|app.backgrounds.contains_key(&nodes[i])),"All bitmap resources loaded before drawing");
        let first=app.draw();let pixel=|x:usize,y:i32|first.pixels[(app.content_top()+y) as usize*first.width+x];
        assert_eq!(pixel(0,0),0x228844,"square bitmap positive control");
        assert_eq!(pixel(0,72),0xffffff,"rounded color positive control");
        assert_eq!(pixel(30,108),0x228844,"rounded color interior positive control");
        println!("rounded bitmap observations: color={:#x} image={:#x} padding={:#x} content={:#x}",pixel(0,72),pixel(0,144),pixel(4,220),pixel(12,300));
        let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..10{let frame=std::hint::black_box(app.draw());assert_eq!(frame.pixels,first.pixels);}samples.push(start.elapsed().as_micros());}
        samples.sort_unstable();println!("rounded bitmap cards: median_us_per_10_draws={} samples={samples:?}",samples[3]);
        assert_eq!(pixel(0,144),0xffffff,"rounded bitmap must exclude the square outer corner");
        for width in [640,480]{app.resize(width,520);for scroll in [0,60]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);let frame=app.draw();
            for(index,&node)in nodes.iter().enumerate(){let r=app.page.border_rects[node].unwrap();assert_eq!((r.x,r.y,r.width,r.height),(0,index as i32*72,(width-12)/2+24,72));
                let inset=if index==3{4}else if index==4{12}else{0};
                if r.y+inset>=scroll{for x in [inset,r.width-inset-1]{let value=frame.pixels[(app.content_top()+r.y+inset-scroll) as usize*frame.width+x as usize];assert_eq!(value,if index==0{0x228844}else{0xffffff},"corner width{width}/scroll{scroll}/card{index}/x{x}");}}
                let page_y=r.y+36;if page_y>=scroll{assert_eq!(frame.pixels[(app.content_top()+page_y-scroll) as usize*frame.width+30],0x228844,"interior/{index}");assert_eq!(app.page.link_node_at(30,page_y),Some(node));assert_eq!(app.page.link_node_at(r.width+1,page_y),None);}
            }
            let color=app.page.border_rects[nodes[1]].unwrap();let image=app.page.border_rects[nodes[2]].unwrap();
            for y in 0..72{if color.y+y<scroll{continue;}for x in 0..color.width{assert_eq!(frame.pixels[(app.content_top()+color.y+y-scroll) as usize*frame.width+x as usize],frame.pixels[(app.content_top()+image.y+y-scroll) as usize*frame.width+x as usize],"image/color coverage/{width}/{scroll}/{x}/{y}");}}
        }}
        let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.getElementById('image').className='zero';");assert_eq!(result.errors,0);app.reflow();let r=app.page.border_rects[nodes[2]].unwrap();let frame=app.draw();assert_eq!(frame.pixels[(app.content_top()+r.y-app.scroll) as usize*frame.width],0x228844,"supported class mutation restores square corner");
        let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.getElementById('image').className='';");assert_eq!(result.errors,0);app.reflow();let frame=app.draw();assert_eq!(frame.pixels[(app.content_top()+r.y-app.scroll) as usize*frame.width],0xffffff,"restored radius clips image again");
        assert_eq!(app.page.link_node_at(30,r.y+36),Some(nodes[2]));
    }

    #[test]
    fn background_visual_boxes_app_pixels_resize_scroll_cssom_and_measurement() {
        let files=Fixture::new();
        std::fs::write(files.0.join("Boxes.PPM"),b"P6\n2 1\n255\n\x22\x88\x44\x33\x66\xcc").unwrap();
        let path=files.write("box-cards.html","<!doctype html><title>Decorative shorthand cards</title><style>html,body{margin:0;background:white}a{display:block;width:50%;height:80px;padding:12px;border:4px solid transparent;image-rendering:pixelated}#reference{background-image:url(Boxes.PPM);background-size:50% 100%;background-repeat:no-repeat;background-origin:content-box;background-clip:content-box}#single{background:url(Boxes.PPM) left top / 50% 100% no-repeat content-box}#split{background:border-box url(Boxes.PPM) left top / 50% 100% no-repeat content-box}</style><a id=reference href='next.html'></a><a id=single href='next.html'></a><a id=split href='next.html'></a><div style='height:300px'></div>");
        let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);
        let nodes=["reference","single","split"].map(|id|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap());
        assert!(app.backgrounds.contains_key(&nodes[0]),"native longhand bitmap positive control");
        let first=app.draw();let pixel=|x,y|first.pixels[(app.content_top()+y) as usize*first.width+x];
        assert_eq!(pixel(20,40),0x228844,"longhand positive image control");assert_eq!(pixel(8,40),0xffffff,"longhand content clip positive control");
        println!("visual box observations: single={:#x} split={:#x} loaded={:?}",pixel(20,152),pixel(20,264),nodes.map(|n|app.backgrounds.contains_key(&n)));
        let mut samples=Vec::new();
        for _ in 0..7{let start=std::time::Instant::now();for _ in 0..10{let frame=std::hint::black_box(app.draw());assert_eq!(frame.pixels,first.pixels);}samples.push(start.elapsed().as_micros());}
        samples.sort_unstable();println!("visual box cards: median_us_per_10_draws={} samples={samples:?}",samples[3]);
        assert_eq!(pixel(20,152),0x228844,"one visual-box shorthand retains its bitmap");assert_eq!(pixel(20,264),0x228844,"two interspersed visual-box values retain bitmap");
        assert!(nodes.iter().all(|n|app.backgrounds.contains_key(n)));
        for width in [640,480]{app.resize(width,480);
            for scroll in [0,75]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);let frame=app.draw();
                for(index,&node)in nodes.iter().enumerate(){let rect=app.page.border_rects[node].unwrap();assert_eq!((rect.x,rect.y,rect.width,rect.height),(0,index as i32*112,(width-12)/2+32,112));
                    let local_y=if index==0&&scroll==75{90}else{40};let page_y=rect.y+local_y;
                    for(x,color)in [(2,0xffffff),(8,0xffffff),(20,0x228844),(rect.width/4+4,if index==2{0x3366cc}else{0x228844}),(rect.width/2+8,0xffffff),(rect.width-2,0xffffff)]{
                        assert_eq!(frame.pixels[(app.content_top()+page_y-scroll) as usize*frame.width+x as usize],color,"{width}/{scroll}/{index}/{x}");assert_eq!(app.page.link_node_at(x,page_y),Some(node));
                    }
                    assert_eq!(app.page.link_node_at(rect.width+1,page_y),None);
                }
            }
        }
        let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"var s=document.getElementById('single').style;s.backgroundOrigin='border-box';");
        assert_eq!(result.errors,0,"{}",app.scripting.as_ref().unwrap().report());app.reflow();let rect=app.page.border_rects[nodes[1]].unwrap();let frame=app.draw();let y=152-app.scroll;
        for(x,color)in [(8,0xffffff),(20,0x228844),(rect.width/4+4,0x3366cc)]{assert_eq!(frame.pixels[(app.content_top()+y) as usize*frame.width+x as usize],color,"CSSOM longhand on shorthand image/{x}");assert_eq!(app.page.link_node_at(x,152),Some(nodes[1]));}
        let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"s.backgroundOrigin='not-a-box';");assert_eq!(result.errors,0);app.reflow();let frame=app.draw();assert_eq!(frame.pixels[(app.content_top()+y) as usize*frame.width+(rect.width/4+4) as usize],0x3366cc,"invalid longhand preserves shorthand image positioning");
        let before=app.document.attr(nodes[1],"style").unwrap().to_owned();
        let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"s.cssText='background:border-box url(Boxes.PPM) left top / 50% 100% no-repeat content-box';");
        assert_eq!(result.errors,0,"a block keeps the whole shorthand");assert_ne!(before,"");assert_eq!(app.document.attr(nodes[1],"style"),Some("background: border-box url(Boxes.PPM) left top / 50% 100% no-repeat content-box;"));app.reflow();let frame=app.draw();assert_eq!(frame.pixels[(app.content_top()+y) as usize*frame.width+(rect.width/4+4) as usize],0x3366cc,"the equal shorthand paints the same pixels");
    }

    #[test]
    fn background_image_shorthand_app_matches_longhands_resize_links_and_measurement() {
        let files=Fixture::new();
        std::fs::write(files.0.join("CardCase.ppm"),b"P6\n2 1\n255\n\x22\x88\x44\x44\x66\x99").unwrap();
        let path=files.write("shorthand-card.html", "<!doctype html><title>Decorative cards</title><style>html,body{margin:0;background:white}a{display:block;width:50%;height:80px;image-rendering:pixelated}#short{background:#112233 url('CardCase.ppm') left top / 100% 100% no-repeat}#long{background-color:#112233;background-image:url('CardCase.ppm');background-position:left top;background-size:100% 100%;background-repeat:no-repeat}</style><a id=short href='next.html'></a><a id=long href='next.html'></a>");
        let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading()&&std::time::Instant::now()<deadline {app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);
        let node=|name| (0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(name)).unwrap();
        let (short,long)=(node("short"),node("long"));assert!(app.backgrounds.contains_key(&long));
        let first=app.draw();assert_eq!(first.pixels[(app.content_top()+120) as usize*first.width+10],0x228844,"longhand control");
        let mut samples=Vec::new();
        for _ in 0..7 {
            let start=std::time::Instant::now();
            for _ in 0..10 {let frame=std::hint::black_box(app.draw());assert_eq!(frame.pixels,first.pixels);}
            samples.push(start.elapsed().as_micros());
        }
        samples.sort_unstable();println!("background shorthand cards: median_us_per_10_draws={} samples={samples:?}",samples[3]);
        for width in [640,480] {
            app.resize(width,480);let frame=app.draw();
            for (node,y) in [(long,80),(short,0)] {
                let rect=app.page.border_rects[node].unwrap();assert_eq!((rect.x,rect.y,rect.width,rect.height),(0,y,(width-12)/2,80));
                for (x,color) in [(10,0x228844),(rect.width-10,0x446699)] {
                    assert_eq!(frame.pixels[(app.content_top()+y+40) as usize*frame.width+x as usize],color,"node={node} width={width} x={x}");
                    assert_eq!(app.page.link_node_at(x,y+40),Some(node));
                }
                assert_eq!(app.page.link_node_at(rect.width+1,y+40),None);
            }
        }
    }

    #[test]
    fn explicit_background_size_app_coverage_resize_and_measurement() {
        let files = Fixture::new();
        std::fs::write(files.0.join("card.ppm"), b"P6\n2 1\n255\n\x22\x88\x44\x44\x66\x99").unwrap();
        let path = files.write("card.html", "<!doctype html><title>Decorative card</title><body style='margin:0;background:#fff'><a id=card href='next.html' style='display:block;width:50%;height:200px;background-image:url(card.ppm);background-repeat:no-repeat;background-size:100% 100%;image-rendering:pixelated'></a></body>");
        let mut app = App::new();
        app.resize(640, 480);
        app.set_javascript_enabled(true);
        app.open(&path);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.is_loading() && std::time::Instant::now() < deadline {
            app.poll_load();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert!(!app.backgrounds.is_empty());
        let first = app.draw();
        let mut samples = Vec::new();
        for _ in 0..7 {
            let start = std::time::Instant::now();
            for _ in 0..10 {
                let frame = std::hint::black_box(app.draw());
                assert_eq!(frame.pixels, first.pixels);
            }
            samples.push(start.elapsed().as_micros());
        }
        samples.sort_unstable();
        println!("explicit background card: median_us_per_10_draws={} samples={samples:?}", samples[3]);
        let card = (0..app.document.nodes.len()).find(|&n| app.document.attr(n, "id") == Some("card")).unwrap();
        for width in [640, 480] {
            app.resize(width, 480);
            let frame = app.draw();
            let rect = app.page.border_rects[card].unwrap();
            assert_eq!((rect.x, rect.y, rect.width, rect.height), (0, 0, (width - 12) / 2, 200));
            for (x, color) in [(10, 0x228844), (rect.width - 10, 0x446699)] {
                assert_eq!(frame.pixels[(app.content_top() + 100) as usize * frame.width + x as usize], color, "card width={width} x={x}");
                assert_eq!(app.page.link_node_at(x, 100), Some(card));
            }
            assert_eq!(frame.pixels[(app.content_top() + 200) as usize * frame.width + 10], 0xffffff);
            assert_eq!(app.page.link_node_at(rect.width + 1, 100), None);
        }
    }

    #[test]
    fn explicit_background_size_cssom_mutation_reaches_painted_card() {
        let files=Fixture::new();
        std::fs::write(files.0.join("solid.ppm"), b"P6\n1 1\n255\n\x22\x88\x44").unwrap();
        let path=files.write("size-mutation.html", "<!doctype html><body style='margin:0;background:white'><a id=target href='next.html' style='display:block;width:100px;height:80px;background-image:url(solid.ppm);background-repeat:no-repeat'></a></body>");
        let mut app=App::new();app.resize(320,300);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading()&&std::time::Instant::now()<deadline {app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}
        assert!(!app.failed&&!app.is_loading());
        for (size,expected) in [("100% 100%",0x228844),("0 100%",0xffffff),("auto 40px",0xffffff)] {
            let script=format!("var s=document.getElementById('target').style;s.setProperty('background-size','{size}','important');if(s.backgroundSize!=='{size}'||s.getPropertyPriority('background-size')!=='important')throw 'size admission';var before=s.cssText;s.backgroundSize='-1px 20px';if(s.cssText!==before)throw 'invalid mutation';");
            let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,&script);
            assert_eq!(result.errors,0,"{}",app.scripting.as_ref().unwrap().report());app.reflow();
            let frame=app.draw();assert_eq!(frame.pixels[(app.content_top()+60) as usize*frame.width+60],expected,"{size}");
            assert!(app.page.link_node_at(60,60).is_some());
        }
    }

    #[test]
    fn native_background_app_repaint_and_scroll_measurement() {
        let files = Fixture::new();
        let mut bytes = b"P6\n32 32\n255\n".to_vec();
        for y in 0..32 {
            for x in 0..32 {
                bytes.extend_from_slice(if (x / 16 + y / 16) % 2 == 0 {
                    &[34, 136, 68]
                } else {
                    &[68, 102, 153]
                });
            }
        }
        std::fs::write(files.0.join("tile.ppm"), bytes).unwrap();
        let path = files.write("wallpaper.html", "<!doctype html><title>Textured gallery</title><body style='margin:0;background:#ffffff'><div style='width:512px;height:1200px;background-image:url(tile.ppm);background-repeat:repeat;background-position:-5px -7px'><a href='next.html'>Open gallery</a></div></body>");
        let mut app = App::new();
        app.resize(640, 720);
        app.set_javascript_enabled(true);
        app.open(&path);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.is_loading() && std::time::Instant::now() < deadline {
            app.poll_load();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert!(!app.backgrounds.is_empty());
        assert!(app.page.link_node_at(10, 8).is_some());
        let check = |app: &App, frame: &Canvas| {
            for (x, y) in [(100, 100), (119, 113), (511, 511)] {
                let color = if ((x + 5) / 16 + (y + app.scroll + 7) / 16) % 2 == 0 {
                    0x228844
                } else {
                    0x446699
                };
                assert_eq!(frame.pixels[(app.content_top() + y) as usize * frame.width + x as usize], color);
            }
        };
        check(&app, &app.draw());
        app.scroll_by(120);
        assert_eq!(app.scroll, 120);
        let first = app.draw();
        check(&app, &first);
        let mut samples = Vec::new();
        for _ in 0..7 {
            let start = std::time::Instant::now();
            for _ in 0..10 {
                let frame = std::hint::black_box(app.draw());
                assert_eq!(frame.pixels, first.pixels);
            }
            samples.push(start.elapsed().as_micros());
        }
        samples.sort_unstable();
        println!("native CSS background: median_us_per_10_draws={} samples={samples:?}", samples[3]);
        app.scroll_by(-120);
        assert_eq!(app.scroll, 0);
        check(&app, &app.draw());
        assert!(app.page.link_node_at(10, 8).is_some());
    }

    #[test]
    fn native_size_image_gallery_app_paint_measurement() {
        let files = Fixture::new();
        let image = files.0.join("gallery.ppm");
        let mut bytes = b"P6\n512 256\n255\n".to_vec();
        bytes.extend(std::iter::repeat_n([34, 136, 68], 512 * 256).flatten());
        std::fs::write(&image, bytes).unwrap();
        let path = files.write("gallery.html", "<!doctype html><title>Image gallery</title><body style='margin:0;background:#ffffff'><a href='next.html'><img src='gallery.ppm' style='display:block;width:512px;height:256px'></a><img src='gallery.ppm' style='display:block;width:512px;height:256px'></body>");
        let mut app = App::new();
        app.resize(640, 720);
        app.open(&path);
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        let first = app.draw();
        for (x, y) in [(0, 0), (511, 255), (0, 256), (511, 511)] {
            assert_eq!(first.pixels[(app.content_top() + y) as usize * first.width + x], 0x228844);
        }
        assert!(app.page.link_node_at(20, 20).is_some());
        let mut samples = Vec::new();
        for _ in 0..7 {
            let start = std::time::Instant::now();
            for _ in 0..10 {
                let frame = std::hint::black_box(app.draw());
                assert_eq!(frame.pixels, first.pixels);
            }
            samples.push(start.elapsed().as_micros());
        }
        samples.sort_unstable();
        println!("native image gallery: median_us_per_10_draws={} samples={samples:?}", samples[3]);
    }

    #[test]
    fn constrained_images_app_layout_pixels_links_resize_scroll_and_measurement() {
        let files = Fixture::new();
        let mut ppm = b"P6\n80 40\n255\n".to_vec();
        for _ in 0..80*40 { ppm.extend_from_slice(&[0x22,0x88,0x44]); }
        std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let path=files.write("bounded-images.html","<!doctype html><title>Constrained photographs</title><style>html,body{margin:0;background:white}a{display:block;width:180px;height:90px}img{display:block;image-rendering:pixelated}#reference{width:40px;height:20px}#bounded{max-height:20px}#minimum{min-width:100px;max-height:20px}#responsive{max-width:50%;max-height:30px}.changed{max-height:10px!important}</style><a id=first href='next.html'><img id=reference src=Original.ppm alt='Reference photograph'></a><a id=second href='next.html'><img id=bounded src=Original.ppm alt='Bounded photograph'></a><a id=third href='next.html'><img id=minimum src=Original.ppm alt='Minimum photograph'></a><div style='width:100px'><img id=responsive src=Original.ppm alt='Responsive photograph'></div><div style='height:600px'></div>");
        let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);
        let find=|id|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();
        let nodes=["reference","bounded","minimum","responsive"].map(find);
        let links=["first","second","third"].map(find);
        assert!(nodes.iter().all(|n|app.images.contains_key(n)),"all original images decoded");
        let dimensions=nodes.map(|n|{let r=app.page.border_rects[n].unwrap();(r.width,r.height)});
        println!("image constraint App observed dimensions={dimensions:?}");
        let first=app.draw();let r=app.page.border_rects[nodes[0]].unwrap();
        assert_eq!((r.width,r.height),(40,20),"explicit-size positive control");
        assert_eq!(first.pixels[(app.content_top()+r.y+10) as usize*first.width+20],0x228844);
        let mut samples=Vec::new();
        for _ in 0..7{let start=std::time::Instant::now();for _ in 0..10{let frame=std::hint::black_box(app.draw());assert_eq!(frame.pixels,first.pixels);}samples.push(start.elapsed().as_micros());}
        samples.sort_unstable();println!("constrained image App: median_us_per_10_draws={} samples={samples:?}",samples[3]);
        assert_eq!(dimensions[1],(40,20),"max-height bounds both-auto intrinsic photograph");
        assert_eq!(dimensions[2],(100,20),"opposing min-width and max-height both apply");
        for width in [640,480]{app.resize(width,480);for scroll in [0,60]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);let frame=app.draw();
            for (i,&node) in nodes[..3].iter().enumerate(){let r=app.page.border_rects[node].unwrap();let expected=if i==2{(100,20)}else{(40,20)};assert_eq!((r.width,r.height),expected);
                let y=r.y+10;if y<scroll{continue;}assert_eq!(frame.pixels[(app.content_top()+y-scroll) as usize*frame.width+20],0x228844);
                assert_eq!(frame.pixels[(app.content_top()+y-scroll) as usize*frame.width+expected.0 as usize],0xffffff,"exclusive image edge");
                assert_eq!(app.page.link_node_at(20,y),Some(links[i]));
            }
            let r=app.page.border_rects[nodes[3]].unwrap();assert_eq!((r.width,r.height),(50,25),"percentage bound resolves against its containing block");
        }}
        let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.getElementById('bounded').className='changed';");assert_eq!(result.errors,0);app.reflow();let r=app.page.border_rects[nodes[1]].unwrap();assert_eq!((r.width,r.height),(20,10),"class mutation changes constrained size");
        let frame=app.draw();assert_eq!(frame.pixels[(app.content_top()+r.y+5-app.scroll) as usize*frame.width+19],0x228844);assert_eq!(frame.pixels[(app.content_top()+r.y+5-app.scroll) as usize*frame.width+20],0xffffff);
    }

    #[test]
    fn constrained_image_buttons_app_pixels_hit_click_resize_scroll_and_measurement() {
        let files=Fixture::new();let mut ppm=b"P6\n80 40\n255\n".to_vec();
        for _ in 0..80*40 {ppm.extend_from_slice(&[0x22,0x88,0x44]);}
        std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let path=files.write("image-buttons.html",r#"<!doctype html><title>Constrained image buttons</title><style>html,body{margin:0;background:white}div{height:90px}input{display:block;padding:0;border:0;margin:0;image-rendering:pixelated}#reference{width:40px;height:20px}#bounded{max-height:20px}#minimum{min-width:100px;max-height:20px}#boxed{box-sizing:border-box;max-height:32px;padding:4px;border:2px solid red}.changed{max-height:10px!important}</style><div><input type=image id=reference src=Original.ppm alt='Reference action' onclick="document.title='Reference activated'"></div><div><input type=image id=bounded src=Original.ppm alt='Continue action' onclick="document.title='Bounded activated'"></div><div><input type=image id=minimum src=Original.ppm alt='Minimum action'></div><div><input type=image id=boxed src=Original.ppm alt='Boxed action'></div><div style='height:600px'></div>"#);
        let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);
        let nodes=["reference","bounded","minimum","boxed"].map(|id|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap());
        assert!(nodes.iter().all(|n|app.images.contains_key(n)),"all four authored images decoded");
        let dimensions:Vec<_>=nodes.iter().map(|n|{let c=app.page.controls.iter().find(|c|c.node==*n).unwrap();let i=c.image.as_ref().unwrap();(i.width,i.height,c.width,c.height)}).collect();
        println!("image button App observed content/outer dimensions={dimensions:?}");
        assert_eq!(dimensions[0],(40,20,40,20),"explicit-size positive control");
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);
        assert_eq!(app.document.title,"Reference activated","positive original click lifecycle");
        let first=app.draw();assert_eq!(first.pixels[(app.content_top()+5) as usize*first.width+10],0x228844);
        let mut samples=Vec::new();
        for _ in 0..7{let start=std::time::Instant::now();for _ in 0..10{let frame=std::hint::black_box(app.draw());assert_eq!(frame.pixels,first.pixels);}samples.push(start.elapsed().as_micros());}
        samples.sort_unstable();println!("image button App: median_us_per_10_draws={} samples={samples:?}",samples[3]);
        assert_eq!(dimensions[1],(40,20,40,20),"max-height constrains intrinsic button");
        assert_eq!(dimensions[2],(100,20,100,20),"opposing button bounds apply");
        assert_eq!(dimensions[3],(40,20,52,32),"border-box bound includes edges");
        for width in [640,480]{app.resize(width,480);for scroll in [0,60]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);let frame=app.draw();
            for (i,&node) in nodes.iter().enumerate(){let c=app.page.controls.iter().find(|c|c.node==node).unwrap();let image=c.image.as_ref().unwrap();let y=c.y+image.y+5;
                if y<scroll{continue;}
                assert_eq!(frame.pixels[(app.content_top()+y-scroll) as usize*frame.width+(c.x+image.x+10) as usize],0x228844);
                assert_eq!(frame.pixels[(app.content_top()+y-scroll) as usize*frame.width+(c.x+image.x+image.width) as usize],0xffffff,"exclusive content edge/{i}");
                assert_eq!(app.page.control_at(c.x+10,c.y+5),Some(node));
                assert_eq!(app.image_point_at(node,c.x+image.x+10,app.content_top()+y-scroll),Some((10,5)));
            }
        }}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.getElementById('bounded').className='changed';");assert_eq!(outcome.errors,0);app.reflow();
        let c=app.page.controls.iter().find(|c|c.node==nodes[1]).unwrap();let i=c.image.as_ref().unwrap();assert_eq!((i.width,i.height),(20,10));let y=app.content_top()+c.y+5-app.scroll;
        app.pointer_down(10,y,false);app.pointer_up(10,y);assert_eq!(app.document.title,"Bounded activated","actual resized/scrolled image control click");
    }

    #[test]
    fn percentage_replaced_app_pixels_hit_click_resize_scroll_and_measurement() {
        let files=Fixture::new();let mut ppm=b"P6\n80 40\n255\n".to_vec();
        for _ in 0..80*40 {ppm.extend_from_slice(&[0x22,0x88,0x44]);}
        std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let path=files.write("percentage-images.html",r#"<!doctype html><title>Percentage images</title><style>html,body{margin:0;background:white}div{height:100px}img,input{display:block;padding:0;border:0;margin:0;image-rendering:pixelated}#reference{width:40px;height:20px}#fraction,#action{height:50%}#bounded{max-height:20%}.changed{height:25%!important}</style><div><input type=image id=reference src=Original.ppm alt='Reference action' onclick="document.title='Reference activated'"></div><div><img id=fraction src=Original.ppm alt='Photograph'></div><div><img id=bounded src=Original.ppm alt='Bounded photograph'></div><div><input type=image id=action src=Original.ppm alt='Continue action' onclick="document.title='Percentage activated'"></div><div style='height:600px'></div>"#);
        let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);
        let nodes=["reference","fraction","bounded","action"].map(|id|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap());
        assert!(nodes.iter().all(|n|app.images.contains_key(n)),"all four authored images decoded");
        let dimensions:Vec<_>=nodes.iter().map(|&n|{let r=app.page.border_rects[n].unwrap();(r.width,r.height)}).collect();
        println!("percentage replaced App observed dimensions={dimensions:?}");
        assert_eq!(dimensions[0],(40,20),"explicit-size positive control");
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);
        assert_eq!(app.document.title,"Reference activated","positive original click lifecycle");
        let first=app.draw();assert_eq!(first.pixels[(app.content_top()+5) as usize*first.width+10],0x228844);
        let mut samples=Vec::new();
        for _ in 0..7{let start=std::time::Instant::now();for _ in 0..10{let frame=std::hint::black_box(app.draw());assert_eq!(frame.pixels,first.pixels);}samples.push(start.elapsed().as_micros());}
        samples.sort_unstable();println!("percentage replaced App: median_us_per_10_draws={} samples={samples:?}",samples[3]);
        assert_eq!(dimensions,[(40,20),(100,50),(40,20),(100,50)],"definite parent percentage height and bounds");
        for width in [640,480]{app.resize(width,480);for scroll in [0,60]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);let frame=app.draw();
            for (i,&node) in nodes.iter().enumerate(){let r=app.page.border_rects[node].unwrap();assert_eq!((r.width,r.height),dimensions[i]);let y=r.y+5;
                if y<scroll{continue;}
                assert_eq!(frame.pixels[(app.content_top()+y-scroll) as usize*frame.width+10],0x228844);
                assert_eq!(frame.pixels[(app.content_top()+y-scroll) as usize*frame.width+r.width as usize],0xffffff,"exclusive content edge/{i}");
                if i==0||i==3{assert_eq!(app.page.control_at(r.x+10,y),Some(node));assert_eq!(app.image_point_at(node,r.x+10,app.content_top()+y-scroll),Some((10,5)));}
            }
        }}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.getElementById('action').className='changed';");assert_eq!(outcome.errors,0);app.reflow();
        let c=app.page.controls.iter().find(|c|c.node==nodes[3]).unwrap();let i=c.image.as_ref().unwrap();assert_eq!((i.width,i.height),(50,25));let y=app.content_top()+c.y+5-app.scroll;
        app.pointer_down(10,y,false);app.pointer_up(10,y);assert_eq!(app.document.title,"Percentage activated","actual resized/scrolled image control click");
    }

    #[test]
    fn root_percentage_app_sections_images_actions_resize_scroll_and_measurement() {
        let files=Fixture::new();let mut ppm=b"P6\n80 40\n255\n".to_vec();for _ in 0..80*40{ppm.extend_from_slice(&[0x22,0x88,0x44]);}
        std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let path=files.write("root-percentage.html",r#"<!doctype html><html id=root><head><title>Root percentage page</title><style>html,body{height:100%;margin:0;background:white}header{height:30px}section{height:50%}img,input{display:block;padding:0;border:0;margin:0;image-rendering:pixelated}#reference{width:40px;height:20px}#photo,#action{height:25%}.half{height:50%!important}</style></head><body><header><input type=image id=reference src=Original.ppm alt='Reference action' onclick="document.title='Reference activated'"></header><section id=section><img id=photo src=Original.ppm alt=Photograph><input type=image id=action src=Original.ppm alt='Continue action' onclick="document.title='Root action activated'"></section><footer style='height:600px'></footer></body></html>"#);
        let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);
        let nodes=["root","section","reference","photo","action"].map(|id|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap());
        assert!(nodes[2..].iter().all(|n|app.images.contains_key(n)),"all three original images decoded");
        let dimensions:Vec<_>=nodes.iter().map(|&n|{let r=app.page.border_rects[n].unwrap();(r.width,r.height)}).collect();println!("root percentage App observed dimensions={dimensions:?} viewport={}",app.viewport_height());
        assert_eq!(dimensions[2],(40,20));app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let first=app.draw();assert_eq!(first.pixels[(app.content_top()+5) as usize*first.width+10],0x228844);
        let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..10{let frame=std::hint::black_box(app.draw());assert_eq!(frame.pixels,first.pixels);}samples.push(start.elapsed().as_micros());}samples.sort_unstable();println!("root percentage App: median_us_per_10_draws={} samples={samples:?}",samples[3]);
        assert_eq!(dimensions[0].1,app.viewport_height(),"root percentage follows browsing viewport");
        for (width,height) in [(640,480),(480,600)] {app.resize(width,height);let viewport=app.viewport_height();let section=(viewport as f32*0.5).round() as i32;let h=(section as f32*0.25).round() as i32;
            assert_eq!(app.page.border_rects[nodes[0]].unwrap().height,viewport);assert_eq!(app.page.border_rects[nodes[1]].unwrap().height,section);
            for scroll in [0,60] {app.set_scroll(scroll);assert_eq!(app.scroll,scroll);let frame=app.draw();
                for &n in &nodes[3..] {let r=app.page.border_rects[n].unwrap();assert_eq!((r.width,r.height),(h*2,h));let y=r.y+5;if y<scroll{continue;}
                    assert_eq!(frame.pixels[(app.content_top()+y-scroll) as usize*frame.width+10],0x228844);
                    assert_eq!(frame.pixels[(app.content_top()+y-scroll) as usize*frame.width+r.width as usize],0xffffff,"exclusive image edge");
                    if n==nodes[4] {assert_eq!(app.page.control_at(10,y),Some(n));assert_eq!(app.image_point_at(n,10,app.content_top()+y-scroll),Some((10,5)));}
                }
            }
        }
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.getElementById('root').className='half';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(20);
        let root=(app.viewport_height() as f32*0.5).round() as i32;let section=(root as f32*0.5).round() as i32;let h=(section as f32*0.25).round() as i32;assert_eq!(app.page.border_rects[nodes[0]].unwrap().height,root);
        let c=app.page.controls.iter().find(|c|c.node==nodes[4]).unwrap();let i=c.image.as_ref().unwrap();assert_eq!((i.width,i.height),(h*2,h));let y=app.content_top()+c.y+5-app.scroll;
        app.pointer_down(10,y,false);app.pointer_up(10,y);assert_eq!(app.document.title,"Root action activated","resized/scrolled action after root class mutation");
    }

    #[test]
    fn canvas_percentage_app_paint_resize_scroll_actions_and_measurement() {
        let files=Fixture::new();let path=files.write("canvas-percentage.html",r#"<!doctype html><html><head><title>Canvas page</title><style>html,body{margin:0;background:white}header{height:30px}section{height:100px}canvas{display:block;padding:0;border:0;background:#228844}#photo{height:50%}#bounded{width:120px;height:100px;max-height:25%}#minimum{width:80px;height:10px;min-height:50%}.tall{height:200px}button{width:100px;height:25px;margin:0;padding:0;border:0}</style></head><body><header><button id=reference onclick="document.title='Reference activated'">Continue</button></header><section id=box><canvas id=photo width=80 height=40></canvas></section><section><canvas id=bounded width=80 height=40></canvas></section><section><canvas id=minimum width=80 height=40></canvas></section><footer style='height:600px'></footer><script>for(var i=0;i<3;i++){var c=document.getElementById(['photo','bounded','minimum'][i]);var x=c.getContext('2d');x.fillStyle='#228844';x.fillRect(0,0,80,40);}</script></body></html>"#);
        let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
        let nodes=["photo","bounded","minimum","reference"].map(|id|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap());
        let dimensions:Vec<_>=nodes[..3].iter().map(|&n|{let r=app.page.border_rects[n].unwrap();(r.width,r.height)}).collect();println!("canvas percentage App observed dimensions={dimensions:?}");
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let first=app.draw();assert_eq!(first.pixels[(app.content_top()+35) as usize*first.width+10],0x228844,"positive canvas content");
        let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..10{let frame=std::hint::black_box(app.draw());assert_eq!(frame.pixels,first.pixels);}samples.push(start.elapsed().as_micros());}samples.sort_unstable();println!("canvas percentage App: median_us_per_10_draws={} samples={samples:?}",samples[3]);
        assert_eq!(dimensions,vec![(100,50),(120,25),(80,50)],"canvas percentage geometry in definite containers");
        for (width,height) in [(640,480),(480,600)] {app.resize(width,height);for scroll in [0,60] {app.set_scroll(scroll);assert_eq!(app.scroll,scroll);let frame=app.draw();
            for &n in &nodes[..3] {let r=app.page.border_rects[n].unwrap();let y=r.y+5;if y<scroll{continue;}
                let row=(app.content_top()+y-scroll) as usize;assert_eq!(frame.pixels[row*frame.width+10],0x228844);
                assert_eq!(frame.pixels[row*frame.width+r.width as usize],0xffffff,"exclusive canvas edge");
            }
        }}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.getElementById('box').className='tall';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(20);
        let r=app.page.border_rects[nodes[0]].unwrap();assert_eq!((r.width,r.height),(200,100));let frame=app.draw();assert_eq!(frame.pixels[(app.content_top()+r.y+95-app.scroll) as usize*frame.width+195],0x228844,"resized canvas lower corner");
        app.set_scroll(0);app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.title=document.getElementById('photo').width+':'+document.getElementById('photo').height;");assert_eq!(outcome.errors,0);assert_eq!(app.document.title,"80:40","CSS resize preserves natural backing dimensions");
    }

    #[test]
    fn canvas_ratio_app_paint_resize_scroll_links_and_measurement() {
        let files=Fixture::new();let path=files.write("canvas-ratio.html",r#"<!doctype html><html><head><title>Canvas ratio page</title><style>html,body{margin:0;background:white}header{height:30px}section{height:100px}canvas{display:block;padding:0;border:0;background:white}#photo{max-height:20px}#enlarged{min-height:80px}#tight{max-width:60px;max-height:20px}.roomy #photo{max-height:40px}button{width:100px;height:25px;margin:0;padding:0;border:0}</style></head><body><header><button id=reference onclick="document.title='Reference activated'">Continue</button></header><section id=box><a id=canvaslink href='#anchor' onclick="document.title='Canvas activated';event.preventDefault()"><canvas id=photo width=80 height=40></canvas></a></section><section><canvas id=enlarged width=80 height=40></canvas></section><section><canvas id=tight width=80 height=40></canvas></section><footer id=anchor style='height:600px'></footer><script>for(var i=0;i<3;i++){var c=document.getElementById(['photo','enlarged','tight'][i]);var x=c.getContext('2d');x.fillStyle='#228844';x.fillRect(0,0,40,40);x.fillStyle='#224488';x.fillRect(40,0,40,40);}</script></body></html>"#);
        let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
        let nodes=["photo","enlarged","tight","reference","canvaslink"].map(|id|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap());
        let dimensions:Vec<_>=nodes[..3].iter().map(|&n|{let r=app.page.border_rects[n].unwrap();(r.width,r.height)}).collect();println!("canvas ratio App observed dimensions={dimensions:?}");
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let first=app.draw();assert_eq!(first.pixels[(app.content_top()+35) as usize*first.width+5],0x228844,"positive canvas bitmap over white background");
        let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..10{let frame=std::hint::black_box(app.draw());assert_eq!(frame.pixels,first.pixels);}samples.push(start.elapsed().as_micros());}samples.sort_unstable();println!("canvas ratio App: median_us_per_10_draws={} samples={samples:?}",samples[3]);
        assert_eq!(dimensions,vec![(40,20),(160,80),(40,20)],"intrinsic ratio under minimum/maximum constraints");
        for (width,height) in [(640,480),(480,600)] {app.resize(width,height);for scroll in [0,60] {app.set_scroll(scroll);assert_eq!(app.scroll,scroll);let frame=app.draw();
            for &n in &nodes[..3] {let r=app.page.border_rects[n].unwrap();let y=r.y+5;if y<scroll{continue;}let row=(app.content_top()+y-scroll) as usize;
                assert_eq!(frame.pixels[row*frame.width+(r.width/4) as usize],0x228844);assert_eq!(frame.pixels[row*frame.width+(r.width*3/4) as usize],0x224488,"right bitmap half");assert_eq!(frame.pixels[row*frame.width+r.width as usize],0xffffff,"exclusive canvas edge");
            }
        }}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.getElementById('box').className='roomy';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(20);
        let r=app.page.border_rects[nodes[0]].unwrap();assert_eq!((r.width,r.height),(80,40));let frame=app.draw();let y=app.content_top()+r.y+5-app.scroll;assert_eq!(frame.pixels[y as usize*frame.width+60],0x224488);assert_eq!(app.page.link_at(10,r.y+5),Some("#anchor"));
        let (_,hit)=app.primary_anchor_down(10,y,false);assert!(hit.is_some(),"actual canvas anchor press");let (_,default)=app.release_anchor_pointer(hit,10,y,false,crate::scripting::AnchorMouseInput::default());assert!(matches!(default,Some(crate::app::anchor::AnchorDefault::Cancelled)),"author cancels actual anchor default");assert_eq!(app.document.title,"Canvas activated","actual resized/scrolled canvas link click");
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.title=document.getElementById('photo').width+':'+document.getElementById('photo').height;");assert_eq!(outcome.errors,0);assert_eq!(app.document.title,"80:40","CSS constraints preserve natural backing dimensions");
    }

    #[test]
    fn canvas_positioned_app_paint_resize_scroll_links_and_measurement() {
        let files=Fixture::new();let path=files.write("canvas-positioned.html",r#"<!doctype html><html><head><title>Positioned canvas page</title><style>html,body{margin:0;background:white}header{height:30px}section{position:relative;height:100px}canvas{position:absolute;left:0;top:0;display:block;padding:0;border:0;background:white}#photo{height:50%}#enlarged{min-height:80%}#tight{max-height:20%}section.roomy{height:200px}button{width:100px;height:25px;margin:0;padding:0;border:0}</style></head><body><header><button id=reference onclick="document.title='Reference activated'">Continue</button></header><section id=box><a id=canvaslink href='#anchor' onclick="document.title='Canvas activated';event.preventDefault()"><canvas id=photo width=80 height=40></canvas></a></section><section><canvas id=enlarged width=80 height=40></canvas></section><section><canvas id=tight width=80 height=40></canvas></section><footer id=anchor style='height:600px'></footer><script>for(var i=0;i<3;i++){var c=document.getElementById(['photo','enlarged','tight'][i]);var x=c.getContext('2d');x.fillStyle='#228844';x.fillRect(0,0,40,40);x.fillStyle='#224488';x.fillRect(40,0,40,40);}</script></body></html>"#);
        let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
        let nodes=["photo","enlarged","tight","reference","canvaslink"].map(|id|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap());
        let dimensions:Vec<_>=nodes[..3].iter().map(|&n|{let r=app.page.border_rects[n].unwrap();(r.width,r.height)}).collect();println!("positioned canvas App observed dimensions={dimensions:?}");
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let first=app.draw();assert_eq!(first.pixels[(app.content_top()+35) as usize*first.width+5],0x228844,"positive canvas bitmap over white background");
        let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..10{let frame=std::hint::black_box(app.draw());assert_eq!(frame.pixels,first.pixels);}samples.push(start.elapsed().as_micros());}samples.sort_unstable();println!("positioned canvas App: median_us_per_10_draws={} samples={samples:?}",samples[3]);
        assert_eq!(dimensions,vec![(100,50),(160,80),(40,20)],"positioned percentage basis reaches automatic width");
        for (width,height) in [(640,480),(480,600)] {app.resize(width,height);for scroll in [0,60] {app.set_scroll(scroll);assert_eq!(app.scroll,scroll);let frame=app.draw();
            for &n in &nodes[..3] {let r=app.page.border_rects[n].unwrap();let y=r.y+5;if y<scroll{continue;}let row=(app.content_top()+y-scroll) as usize;
                assert_eq!(frame.pixels[row*frame.width+(r.width/4) as usize],0x228844);assert_eq!(frame.pixels[row*frame.width+(r.width*3/4) as usize],0x224488,"right bitmap half");assert_eq!(frame.pixels[row*frame.width+r.width as usize],0xffffff,"exclusive canvas edge");
            }
        }}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.getElementById('box').className='roomy';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(20);
        let r=app.page.border_rects[nodes[0]].unwrap();assert_eq!((r.width,r.height),(200,100));let frame=app.draw();let y=app.content_top()+r.y+5-app.scroll;assert_eq!(frame.pixels[y as usize*frame.width+150],0x224488);assert_eq!(app.page.link_at(10,r.y+5),Some("#anchor"));
        let (_,hit)=app.primary_anchor_down(10,y,false);assert!(hit.is_some(),"actual canvas anchor press");let (_,default)=app.release_anchor_pointer(hit,10,y,false,crate::scripting::AnchorMouseInput::default());assert!(matches!(default,Some(crate::app::anchor::AnchorDefault::Cancelled)),"author cancels actual anchor default");assert_eq!(app.document.title,"Canvas activated","actual resized/scrolled canvas link click");
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.title=document.getElementById('photo').width+':'+document.getElementById('photo').height;");assert_eq!(outcome.errors,0);assert_eq!(app.document.title,"80:40","CSS constraints preserve natural backing dimensions");
    }

    #[test]
    fn table_width_guesses_app_pixels_scroll_styles_links_and_measurement() {
        let files=Fixture::new();let mut ppm=b"P6\n20 20\n255\n".to_vec();for _ in 0..400{ppm.extend_from_slice(&[0x66,0x33,0xaa]);}std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let mut html=String::from(r#"<!doctype html><html><head><title>Caption placement</title><style>html,body{margin:0;background:white}header{height:30px}button{width:100px;height:25px;padding:0;border:0;margin:0}#tables{margin-left:20px;padding-top:50px}.card{display:table;width:240px;--placement:bottom;caption-side:var(--placement);border-spacing:6px 8px;padding:5px;border:3px solid #224488;overflow:hidden;background:#eeddaa;font-size:16px;line-height:20px}.cap{display:table-caption;height:40px;padding:0;border:0;margin:0;background:#228844;text-align:left}.cell{width:50%;max-width:none;height:40px;padding:0;border:0}.value{width:auto;max-width:none}.photo{display:inline-block;width:20px;height:20px;padding:0;border:0;image-rendering:pixelated}.wide .card{width:360px;--placement:top}.wide .cap{background:#448822}#action{position:fixed;right:20px;top:34px;width:100px;height:25px;padding:0;border:0;margin:0}</style></head><body><header><button onclick="document.title='Reference activated'">Continue</button></header><input type=button id=action value=Continue onclick="document.title='Action activated'"><section id=tables>"#);
        for i in 0..24{html.push_str(&format!(r#"<table class=card id=table{i}><caption class=cap id=cap{i}><a href='#anchor' onclick="document.title='Caption activated';event.preventDefault()">CaptionCaptionCaptionCaption</a><img class=photo id=photo{i} src=Original.ppm alt='Original violet square'></caption><tbody><tr><td class=cell id=cell{i}>Label Label Label Label Label Label</td><td class="cell value" id=value{i}>Data</td></tr></tbody></table>"#));}html.push_str("</section><footer id=anchor style='height:4000px'></footer></body></html>");
        let path=files.write("captions.html",&html);let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
        let node=|app:&App,id:&str|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();let table=node(&app,"table0");let cap=node(&app,"cap0");let photo=node(&app,"photo0");let action=node(&app,"action");let original=app.images.get(&photo).map(|i|i.pixels.clone());let identities=[table,cap,photo,node(&app,"cell0")];
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let signature=|app:&App|format!("{:?}|{:?}|{:?}",app.page.border_rects,app.page.runs.iter().map(|r|(&r.text,r.x,r.y,r.width(),r.height(),r.link)).collect::<Vec<_>>(),app.page.controls.iter().map(|c|(c.node,c.x,c.y,c.width,c.height)).collect::<Vec<_>>());
        let geometry=signature(&app);let first=app.draw();let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}samples.push(start.elapsed().as_micros());assert_eq!(signature(&app),geometry);assert_eq!(app.draw().pixels,first.pixels);}samples.sort_unstable();println!("table width guesses App: median_us_per_3_reflows={} samples={samples:?}",samples[3]);
        println!("table width guesses observed label={:?} value={:?}",app.page.border_rects[node(&app,"cell0")],app.page.border_rects[node(&app,"value0")]);
        assert_eq!(app.page.border_rects[node(&app,"cell0")].unwrap().width,151,"percentage sizing stage must precede automatic preferred growth");
        let inspect=|app:&App,color:u32,bottom:bool|{
            println!("table width guesses observed caption={:?} grid={:?} photo={:?} caption_runs={}",app.page.border_rects[cap],app.page.border_rects[table],app.page.border_rects[photo],app.page.runs.iter().filter(|r|r.text=="CaptionCaptionCaptionCaption").count());
            let expected=(app.page.border_rects[table].unwrap().width-34)/2;assert_eq!(app.page.border_rects[node(app,"cell0")].unwrap().width,expected);assert_eq!(app.page.border_rects[node(app,"value0")].unwrap().width,expected);assert_eq!(app.page.border_rects[node(app,"cell0")].unwrap().height,60);assert_eq!(app.page.runs.iter().filter(|r|r.text=="Label").count(),144);
            let c=app.page.border_rects[cap].expect("caption content box must render outside grid");let t=app.page.border_rects[table].unwrap();let p=app.page.border_rects[photo].expect("caption image must render");let word=app.page.runs.iter().find(|r|r.text=="CaptionCaptionCaptionCaption").unwrap();assert!(c.width>=word.width(),"caption min-content must size its table wrapper: caption={} text={}",c.width,word.width());assert_eq!(c.y,if bottom{172}else{80});assert_eq!(c.height,40);assert_eq!(t.y,if bottom{80}else{120});if bottom{assert_eq!(c.y,t.y+t.height);}else{assert_eq!(t.y,c.y+c.height);}assert_eq!(t.height,92);assert_eq!((c.x,c.width),(t.x,t.width));assert_eq!(app.page.runs.iter().filter(|r|r.text=="CaptionCaptionCaptionCaption").count(),24);
            let frame=app.draw();let pixel=|x:i32,y:i32|frame.pixels[(app.content_top()+y-app.scroll)as usize*frame.width+x as usize];assert_eq!(pixel(c.x+c.width/2,c.y+c.height-4),color,"caption outside table overflow clip");assert_eq!(pixel(t.x+1,t.y+1),0x224488,"grid border stays below caption");assert_eq!(pixel(p.x+4,p.y+4),0x6633aa);assert_eq!([node(app,"table0"),node(app,"cap0"),node(app,"photo0"),node(app,"cell0")],identities);
        };
        inspect(&app,0x228844,true);assert!(original.is_some());assert!(app.page.border_rects[table].unwrap().width>=app.page.runs.iter().find(|r|r.text=="CaptionCaptionCaptionCaption").unwrap().width());
        for(width,height)in[(640,480),(480,600)]{app.resize(width,height);for scroll in[0,60]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);inspect(&app,0x228844,true);}}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.body.className='wide';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(60);assert_eq!(app.page.border_rects[table].unwrap().width,376);inspect(&app,0x448822,false);
        let changed=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"var t=document.getElementById('table0');t.style.setProperty('caption-side','bottom','important');if(t.style.captionSide!=='bottom'||t.style.getPropertyPriority('caption-side')!=='important')throw 'caption property';");assert_eq!(changed.errors,0);app.reflow();app.set_scroll(60);inspect(&app,0x448822,true);
        let changed=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"if(t.style.removeProperty('caption-side')!=='bottom'||t.style.captionSide!=='')throw 'caption removal';");assert_eq!(changed.errors,0);app.reflow();app.set_scroll(60);inspect(&app,0x448822,false);
        let run=app.page.runs.iter().find(|r|r.link.is_some()&&r.text=="CaptionCaptionCaptionCaption").unwrap();let(x,document_y)=(run.x+2,run.y+2);assert_eq!(app.page.link_at(x,document_y),Some("#anchor"));let y=app.content_top()+document_y-app.scroll;let(_,hit)=app.primary_anchor_down(x,y,false);assert!(hit.is_some(),"caption link stays outside grid clip");let(_,default)=app.release_anchor_pointer(hit,x,y,false,crate::scripting::AnchorMouseInput::default());assert!(matches!(default,Some(crate::app::anchor::AnchorDefault::Cancelled)));assert_eq!(app.document.title,"Caption activated");
        assert!(app.page.control_is_fixed(action));let c=app.page.controls.iter().find(|c|c.node==action).unwrap();let(x,y)=(c.x+5,app.content_top()+c.y+5-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);assert_eq!(app.document.title,"Action activated");assert_eq!(app.images.get(&photo).map(|i|i.pixels.clone()),original);
    }

    #[test]
    fn table_cell_minimum_app_pixels_scroll_styles_links_and_measurement() {
        let files=Fixture::new();let mut ppm=b"P6\n20 20\n255\n".to_vec();for _ in 0..400{ppm.extend_from_slice(&[0x66,0x33,0xaa]);}std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let mut html=String::from(r#"<!doctype html><html><head><title>Caption placement</title><style>html,body{margin:0;background:white}header{height:30px}button{width:100px;height:25px;padding:0;border:0;margin:0}#tables{margin-left:20px;padding-top:50px}.card{display:table;width:240px;--placement:bottom;caption-side:var(--placement);border-spacing:6px 8px;padding:5px;border:3px solid #224488;overflow:hidden;background:#eeddaa;font-size:16px;line-height:20px}.cap{display:table-caption;height:40px;padding:0;border:0;margin:0;background:#228844;text-align:left}.cell{width:0;max-width:40px;height:40px;padding:0;border:0}.value{width:auto;max-width:none}.photo{display:inline-block;width:20px;height:20px;padding:0;border:0;image-rendering:pixelated}.wide .card{width:360px;--placement:top}.wide .cap{background:#448822}#action{position:fixed;right:20px;top:34px;width:100px;height:25px;padding:0;border:0;margin:0}</style></head><body><header><button onclick="document.title='Reference activated'">Continue</button></header><input type=button id=action value=Continue onclick="document.title='Action activated'"><section id=tables>"#);
        for i in 0..24{html.push_str(&format!(r#"<table class=card id=table{i}><caption class=cap id=cap{i}><a href='#anchor' onclick="document.title='Caption activated';event.preventDefault()">CaptionCaptionCaptionCaption</a><img class=photo id=photo{i} src=Original.ppm alt='Original violet square'></caption><tbody><tr><td class=cell id=cell{i}>Label Label Label Label Label Label</td><td class="cell value" id=value{i}>Data</td></tr></tbody></table>"#));}html.push_str("</section><footer id=anchor style='height:4000px'></footer></body></html>");
        let path=files.write("captions.html",&html);let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
        let node=|app:&App,id:&str|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();let table=node(&app,"table0");let cap=node(&app,"cap0");let photo=node(&app,"photo0");let action=node(&app,"action");let original=app.images.get(&photo).map(|i|i.pixels.clone());let identities=[table,cap,photo,node(&app,"cell0")];
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let signature=|app:&App|format!("{:?}|{:?}|{:?}",app.page.border_rects,app.page.runs.iter().map(|r|(&r.text,r.x,r.y,r.width(),r.height(),r.link)).collect::<Vec<_>>(),app.page.controls.iter().map(|c|(c.node,c.x,c.y,c.width,c.height)).collect::<Vec<_>>());
        let geometry=signature(&app);let first=app.draw();let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}samples.push(start.elapsed().as_micros());assert_eq!(signature(&app),geometry);assert_eq!(app.draw().pixels,first.pixels);}samples.sort_unstable();println!("table cell minimum App: median_us_per_3_reflows={} samples={samples:?}",samples[3]);
        println!("table cell minimum observed label={:?} value={:?}",app.page.border_rects[node(&app,"cell0")],app.page.border_rects[node(&app,"value0")]);
        assert_eq!(app.page.border_rects[node(&app,"cell0")].unwrap().width,60,"max-width must not erase the actual unbreakable word floor");
        let inspect=|app:&App,color:u32,bottom:bool|{
            println!("table cell minimum observed caption={:?} grid={:?} photo={:?} caption_runs={}",app.page.border_rects[cap],app.page.border_rects[table],app.page.border_rects[photo],app.page.runs.iter().filter(|r|r.text=="CaptionCaptionCaptionCaption").count());
            assert_eq!(app.page.border_rects[node(app,"cell0")].unwrap().width,60);assert!(app.page.border_rects[node(app,"value0")].unwrap().width>100);assert_eq!(app.page.border_rects[node(app,"cell0")].unwrap().height,120);assert_eq!(app.page.runs.iter().filter(|r|r.text=="Label").count(),144);
            let c=app.page.border_rects[cap].expect("caption content box must render outside grid");let t=app.page.border_rects[table].unwrap();let p=app.page.border_rects[photo].expect("caption image must render");let word=app.page.runs.iter().find(|r|r.text=="CaptionCaptionCaptionCaption").unwrap();assert!(c.width>=word.width(),"caption min-content must size its table wrapper: caption={} text={}",c.width,word.width());assert_eq!(c.y,if bottom{232}else{80});assert_eq!(c.height,40);assert_eq!(t.y,if bottom{80}else{120});if bottom{assert_eq!(c.y,t.y+t.height);}else{assert_eq!(t.y,c.y+c.height);}assert_eq!(t.height,152);assert_eq!((c.x,c.width),(t.x,t.width));assert_eq!(app.page.runs.iter().filter(|r|r.text=="CaptionCaptionCaptionCaption").count(),24);
            let frame=app.draw();let pixel=|x:i32,y:i32|frame.pixels[(app.content_top()+y-app.scroll)as usize*frame.width+x as usize];assert_eq!(pixel(c.x+c.width/2,c.y+c.height-4),color,"caption outside table overflow clip");assert_eq!(pixel(t.x+1,t.y+1),0x224488,"grid border stays below caption");assert_eq!(pixel(p.x+4,p.y+4),0x6633aa);assert_eq!([node(app,"table0"),node(app,"cap0"),node(app,"photo0"),node(app,"cell0")],identities);
        };
        inspect(&app,0x228844,true);assert!(original.is_some());assert!(app.page.border_rects[table].unwrap().width>=app.page.runs.iter().find(|r|r.text=="CaptionCaptionCaptionCaption").unwrap().width());
        for(width,height)in[(640,480),(480,600)]{app.resize(width,height);for scroll in[0,60]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);inspect(&app,0x228844,true);}}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.body.className='wide';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(60);assert_eq!(app.page.border_rects[table].unwrap().width,376);inspect(&app,0x448822,false);
        let changed=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"var t=document.getElementById('table0');t.style.setProperty('caption-side','bottom','important');if(t.style.captionSide!=='bottom'||t.style.getPropertyPriority('caption-side')!=='important')throw 'caption property';");assert_eq!(changed.errors,0);app.reflow();app.set_scroll(60);inspect(&app,0x448822,true);
        let changed=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"if(t.style.removeProperty('caption-side')!=='bottom'||t.style.captionSide!=='')throw 'caption removal';");assert_eq!(changed.errors,0);app.reflow();app.set_scroll(60);inspect(&app,0x448822,false);
        let run=app.page.runs.iter().find(|r|r.link.is_some()&&r.text=="CaptionCaptionCaptionCaption").unwrap();let(x,document_y)=(run.x+2,run.y+2);assert_eq!(app.page.link_at(x,document_y),Some("#anchor"));let y=app.content_top()+document_y-app.scroll;let(_,hit)=app.primary_anchor_down(x,y,false);assert!(hit.is_some(),"caption link stays outside grid clip");let(_,default)=app.release_anchor_pointer(hit,x,y,false,crate::scripting::AnchorMouseInput::default());assert!(matches!(default,Some(crate::app::anchor::AnchorDefault::Cancelled)));assert_eq!(app.document.title,"Caption activated");
        assert!(app.page.control_is_fixed(action));let c=app.page.controls.iter().find(|c|c.node==action).unwrap();let(x,y)=(c.x+5,app.content_top()+c.y+5-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);assert_eq!(app.document.title,"Action activated");assert_eq!(app.images.get(&photo).map(|i|i.pixels.clone()),original);
    }

    #[test]
    fn table_cell_preferred_app_pixels_scroll_styles_links_and_measurement() {
        let files=Fixture::new();let mut ppm=b"P6\n20 20\n255\n".to_vec();for _ in 0..400{ppm.extend_from_slice(&[0x66,0x33,0xaa]);}std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let mut html=String::from(r#"<!doctype html><html><head><title>Caption placement</title><style>html,body{margin:0;background:white}header{height:30px}button{width:100px;height:25px;padding:0;border:0;margin:0}#tables{margin-left:20px;padding-top:50px}.card{display:table;width:240px;--placement:bottom;caption-side:var(--placement);border-spacing:6px 8px;padding:5px;border:3px solid #224488;overflow:hidden;background:#eeddaa;font-size:16px;line-height:20px}.cap{display:table-caption;height:40px;padding:0;border:0;margin:0;background:#228844;text-align:left}.cell{width:100px;height:40px;padding:0;border:0}.value{width:auto}.photo{display:inline-block;width:20px;height:20px;padding:0;border:0;image-rendering:pixelated}.wide .card{width:360px;--placement:top}.wide .cap{background:#448822}#action{position:fixed;right:20px;top:34px;width:100px;height:25px;padding:0;border:0;margin:0}</style></head><body><header><button onclick="document.title='Reference activated'">Continue</button></header><input type=button id=action value=Continue onclick="document.title='Action activated'"><section id=tables>"#);
        for i in 0..24{html.push_str(&format!(r#"<table class=card id=table{i}><caption class=cap id=cap{i}><a href='#anchor' onclick="document.title='Caption activated';event.preventDefault()">CaptionCaptionCaptionCaption</a><img class=photo id=photo{i} src=Original.ppm alt='Original violet square'></caption><tbody><tr><td class=cell id=cell{i}>Label Label Label Label Label Label</td><td class="cell value" id=value{i}>Data</td></tr></tbody></table>"#));}html.push_str("</section><footer id=anchor style='height:4000px'></footer></body></html>");
        let path=files.write("captions.html",&html);let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
        let node=|app:&App,id:&str|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();let table=node(&app,"table0");let cap=node(&app,"cap0");let photo=node(&app,"photo0");let action=node(&app,"action");let original=app.images.get(&photo).map(|i|i.pixels.clone());let identities=[table,cap,photo,node(&app,"cell0")];
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let signature=|app:&App|format!("{:?}|{:?}|{:?}",app.page.border_rects,app.page.runs.iter().map(|r|(&r.text,r.x,r.y,r.width(),r.height(),r.link)).collect::<Vec<_>>(),app.page.controls.iter().map(|c|(c.node,c.x,c.y,c.width,c.height)).collect::<Vec<_>>());
        let geometry=signature(&app);let first=app.draw();let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}samples.push(start.elapsed().as_micros());assert_eq!(signature(&app),geometry);assert_eq!(app.draw().pixels,first.pixels);}samples.sort_unstable();println!("table cell preferred App: median_us_per_3_reflows={} samples={samples:?}",samples[3]);
        println!("table cell preferred observed label={:?} value={:?}",app.page.border_rects[node(&app,"cell0")],app.page.border_rects[node(&app,"value0")]);
        assert_eq!(app.page.border_rects[node(&app,"cell0")].unwrap().width,100,"finite label must wrap at its admitted width");
        let inspect=|app:&App,color:u32,bottom:bool|{
            println!("table cell preferred observed caption={:?} grid={:?} photo={:?} caption_runs={}",app.page.border_rects[cap],app.page.border_rects[table],app.page.border_rects[photo],app.page.runs.iter().filter(|r|r.text=="CaptionCaptionCaptionCaption").count());
            assert_eq!(app.page.border_rects[node(app,"cell0")].unwrap().width,100);assert!(app.page.border_rects[node(app,"value0")].unwrap().width>100);assert_eq!(app.page.border_rects[node(app,"cell0")].unwrap().height,120);assert_eq!(app.page.runs.iter().filter(|r|r.text=="Label").count(),144);
            let c=app.page.border_rects[cap].expect("caption content box must render outside grid");let t=app.page.border_rects[table].unwrap();let p=app.page.border_rects[photo].expect("caption image must render");let word=app.page.runs.iter().find(|r|r.text=="CaptionCaptionCaptionCaption").unwrap();assert!(c.width>=word.width(),"caption min-content must size its table wrapper: caption={} text={}",c.width,word.width());assert_eq!(c.y,if bottom{232}else{80});assert_eq!(c.height,40);assert_eq!(t.y,if bottom{80}else{120});if bottom{assert_eq!(c.y,t.y+t.height);}else{assert_eq!(t.y,c.y+c.height);}assert_eq!(t.height,152);assert_eq!((c.x,c.width),(t.x,t.width));assert_eq!(app.page.runs.iter().filter(|r|r.text=="CaptionCaptionCaptionCaption").count(),24);
            let frame=app.draw();let pixel=|x:i32,y:i32|frame.pixels[(app.content_top()+y-app.scroll)as usize*frame.width+x as usize];assert_eq!(pixel(c.x+c.width/2,c.y+c.height-4),color,"caption outside table overflow clip");assert_eq!(pixel(t.x+1,t.y+1),0x224488,"grid border stays below caption");assert_eq!(pixel(p.x+4,p.y+4),0x6633aa);assert_eq!([node(app,"table0"),node(app,"cap0"),node(app,"photo0"),node(app,"cell0")],identities);
        };
        inspect(&app,0x228844,true);assert!(original.is_some());assert!(app.page.border_rects[table].unwrap().width>=app.page.runs.iter().find(|r|r.text=="CaptionCaptionCaptionCaption").unwrap().width());
        for(width,height)in[(640,480),(480,600)]{app.resize(width,height);for scroll in[0,60]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);inspect(&app,0x228844,true);}}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.body.className='wide';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(60);assert_eq!(app.page.border_rects[table].unwrap().width,376);inspect(&app,0x448822,false);
        let changed=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"var t=document.getElementById('table0');t.style.setProperty('caption-side','bottom','important');if(t.style.captionSide!=='bottom'||t.style.getPropertyPriority('caption-side')!=='important')throw 'caption property';");assert_eq!(changed.errors,0);app.reflow();app.set_scroll(60);inspect(&app,0x448822,true);
        let changed=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"if(t.style.removeProperty('caption-side')!=='bottom'||t.style.captionSide!=='')throw 'caption removal';");assert_eq!(changed.errors,0);app.reflow();app.set_scroll(60);inspect(&app,0x448822,false);
        let run=app.page.runs.iter().find(|r|r.link.is_some()&&r.text=="CaptionCaptionCaptionCaption").unwrap();let(x,document_y)=(run.x+2,run.y+2);assert_eq!(app.page.link_at(x,document_y),Some("#anchor"));let y=app.content_top()+document_y-app.scroll;let(_,hit)=app.primary_anchor_down(x,y,false);assert!(hit.is_some(),"caption link stays outside grid clip");let(_,default)=app.release_anchor_pointer(hit,x,y,false,crate::scripting::AnchorMouseInput::default());assert!(matches!(default,Some(crate::app::anchor::AnchorDefault::Cancelled)));assert_eq!(app.document.title,"Caption activated");
        assert!(app.page.control_is_fixed(action));let c=app.page.controls.iter().find(|c|c.node==action).unwrap();let(x,y)=(c.x+5,app.content_top()+c.y+5-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);assert_eq!(app.document.title,"Action activated");assert_eq!(app.images.get(&photo).map(|i|i.pixels.clone()),original);
    }

    #[test]
    fn table_auto_excess_app_pixels_scroll_styles_links_and_measurement() {
        let files=Fixture::new();let mut ppm=b"P6\n20 20\n255\n".to_vec();for _ in 0..400{ppm.extend_from_slice(&[0x66,0x33,0xaa]);}std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let mut html=String::from(r#"<!doctype html><html><head><title>Caption placement</title><style>html,body{margin:0;background:white}header{height:30px}button{width:100px;height:25px;padding:0;border:0;margin:0}#tables{margin-left:20px;padding-top:50px}.card{display:table;width:240px;--placement:bottom;caption-side:var(--placement);border-spacing:6px 8px;padding:5px;border:3px solid #224488;overflow:hidden;background:#eeddaa;font-size:16px;line-height:20px}.cap{display:table-caption;height:40px;padding:0;border:0;margin:0;background:#228844;text-align:left}.cell{width:100px;height:40px;padding:0;border:0}.value{width:auto}.photo{display:inline-block;width:20px;height:20px;padding:0;border:0;image-rendering:pixelated}.wide .card{width:360px;--placement:top}.wide .cap{background:#448822}#action{position:fixed;right:20px;top:34px;width:100px;height:25px;padding:0;border:0;margin:0}</style></head><body><header><button onclick="document.title='Reference activated'">Continue</button></header><input type=button id=action value=Continue onclick="document.title='Action activated'"><section id=tables>"#);
        for i in 0..24{html.push_str(&format!(r#"<table class=card id=table{i}><caption class=cap id=cap{i}><a href='#anchor' onclick="document.title='Caption activated';event.preventDefault()">CaptionCaptionCaptionCaption</a><img class=photo id=photo{i} src=Original.ppm alt='Original violet square'></caption><tbody><tr><td class=cell id=cell{i}>Body</td><td class="cell value" id=value{i}>Data</td></tr></tbody></table>"#));}html.push_str("</section><footer id=anchor style='height:4000px'></footer></body></html>");
        let path=files.write("captions.html",&html);let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
        let node=|app:&App,id:&str|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();let table=node(&app,"table0");let cap=node(&app,"cap0");let photo=node(&app,"photo0");let action=node(&app,"action");let original=app.images.get(&photo).map(|i|i.pixels.clone());let identities=[table,cap,photo,node(&app,"cell0")];
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let signature=|app:&App|format!("{:?}|{:?}|{:?}",app.page.border_rects,app.page.runs.iter().map(|r|(&r.text,r.x,r.y,r.width(),r.height(),r.link)).collect::<Vec<_>>(),app.page.controls.iter().map(|c|(c.node,c.x,c.y,c.width,c.height)).collect::<Vec<_>>());
        let geometry=signature(&app);let first=app.draw();let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}samples.push(start.elapsed().as_micros());assert_eq!(signature(&app),geometry);assert_eq!(app.draw().pixels,first.pixels);}samples.sort_unstable();println!("table auto excess App: median_us_per_3_reflows={} samples={samples:?}",samples[3]);
        println!("table excess observed label={:?} value={:?}",app.page.border_rects[node(&app,"cell0")],app.page.border_rects[node(&app,"value0")]);
        assert_eq!(app.page.border_rects[node(&app,"cell0")].unwrap().width,100,"specified label must not share automatic content excess");
        let inspect=|app:&App,color:u32,bottom:bool|{
            println!("table auto excess observed caption={:?} grid={:?} photo={:?} caption_runs={}",app.page.border_rects[cap],app.page.border_rects[table],app.page.border_rects[photo],app.page.runs.iter().filter(|r|r.text=="CaptionCaptionCaptionCaption").count());
            assert_eq!(app.page.border_rects[node(app,"cell0")].unwrap().width,100);assert!(app.page.border_rects[node(app,"value0")].unwrap().width>100);
            let c=app.page.border_rects[cap].expect("caption content box must render outside grid");let t=app.page.border_rects[table].unwrap();let p=app.page.border_rects[photo].expect("caption image must render");let word=app.page.runs.iter().find(|r|r.text=="CaptionCaptionCaptionCaption").unwrap();assert!(c.width>=word.width(),"caption min-content must size its table wrapper: caption={} text={}",c.width,word.width());assert_eq!(c.y,if bottom{152}else{80});assert_eq!(c.height,40);assert_eq!(t.y,if bottom{80}else{120});if bottom{assert_eq!(c.y,t.y+t.height);}else{assert_eq!(t.y,c.y+c.height);}assert_eq!(t.height,72);assert_eq!((c.x,c.width),(t.x,t.width));assert_eq!(app.page.runs.iter().filter(|r|r.text=="CaptionCaptionCaptionCaption").count(),24);
            let frame=app.draw();let pixel=|x:i32,y:i32|frame.pixels[(app.content_top()+y-app.scroll)as usize*frame.width+x as usize];assert_eq!(pixel(c.x+c.width/2,c.y+c.height-4),color,"caption outside table overflow clip");assert_eq!(pixel(t.x+1,t.y+1),0x224488,"grid border stays below caption");assert_eq!(pixel(p.x+4,p.y+4),0x6633aa);assert_eq!([node(app,"table0"),node(app,"cap0"),node(app,"photo0"),node(app,"cell0")],identities);
        };
        inspect(&app,0x228844,true);assert!(original.is_some());assert!(app.page.border_rects[table].unwrap().width>=app.page.runs.iter().find(|r|r.text=="CaptionCaptionCaptionCaption").unwrap().width());
        for(width,height)in[(640,480),(480,600)]{app.resize(width,height);for scroll in[0,60]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);inspect(&app,0x228844,true);}}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.body.className='wide';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(60);assert_eq!(app.page.border_rects[table].unwrap().width,376);inspect(&app,0x448822,false);
        let changed=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"var t=document.getElementById('table0');t.style.setProperty('caption-side','bottom','important');if(t.style.captionSide!=='bottom'||t.style.getPropertyPriority('caption-side')!=='important')throw 'caption property';");assert_eq!(changed.errors,0);app.reflow();app.set_scroll(60);inspect(&app,0x448822,true);
        let changed=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"if(t.style.removeProperty('caption-side')!=='bottom'||t.style.captionSide!=='')throw 'caption removal';");assert_eq!(changed.errors,0);app.reflow();app.set_scroll(60);inspect(&app,0x448822,false);
        let run=app.page.runs.iter().find(|r|r.link.is_some()&&r.text=="CaptionCaptionCaptionCaption").unwrap();let(x,document_y)=(run.x+2,run.y+2);assert_eq!(app.page.link_at(x,document_y),Some("#anchor"));let y=app.content_top()+document_y-app.scroll;let(_,hit)=app.primary_anchor_down(x,y,false);assert!(hit.is_some(),"caption link stays outside grid clip");let(_,default)=app.release_anchor_pointer(hit,x,y,false,crate::scripting::AnchorMouseInput::default());assert!(matches!(default,Some(crate::app::anchor::AnchorDefault::Cancelled)));assert_eq!(app.document.title,"Caption activated");
        assert!(app.page.control_is_fixed(action));let c=app.page.controls.iter().find(|c|c.node==action).unwrap();let(x,y)=(c.x+5,app.content_top()+c.y+5-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);assert_eq!(app.document.title,"Action activated");assert_eq!(app.images.get(&photo).map(|i|i.pixels.clone()),original);
    }

    #[test]
    fn table_caption_width_app_pixels_scroll_styles_links_and_measurement() {
        let files=Fixture::new();let mut ppm=b"P6\n20 20\n255\n".to_vec();for _ in 0..400{ppm.extend_from_slice(&[0x66,0x33,0xaa]);}std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let mut html=String::from(r#"<!doctype html><html><head><title>Caption placement</title><style>html,body{margin:0;background:white}header{height:30px}button{width:100px;height:25px;padding:0;border:0;margin:0}#tables{margin-left:20px;padding-top:50px}.card{display:table;width:240px;--placement:bottom;caption-side:var(--placement);border-spacing:6px 8px;padding:5px;border:3px solid #224488;overflow:hidden;background:#eeddaa;font-size:16px;line-height:20px}.cap{display:table-caption;height:40px;padding:0;border:0;margin:0;background:#228844;text-align:left}.cell{width:100px;height:40px;padding:0;border:0}.photo{display:inline-block;width:20px;height:20px;padding:0;border:0;image-rendering:pixelated}.wide .card{width:360px;--placement:top}.wide .cap{background:#448822}#action{position:fixed;right:20px;top:34px;width:100px;height:25px;padding:0;border:0;margin:0}</style></head><body><header><button onclick="document.title='Reference activated'">Continue</button></header><input type=button id=action value=Continue onclick="document.title='Action activated'"><section id=tables>"#);
        for i in 0..24{html.push_str(&format!(r#"<table class=card id=table{i}><caption class=cap id=cap{i}><a href='#anchor' onclick="document.title='Caption activated';event.preventDefault()">CaptionCaptionCaptionCaption</a><img class=photo id=photo{i} src=Original.ppm alt='Original violet square'></caption><tbody><tr><td class=cell id=cell{i}>Body</td><td class=cell>Data</td></tr></tbody></table>"#));}html.push_str("</section><footer id=anchor style='height:4000px'></footer></body></html>");
        let path=files.write("captions.html",&html);let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
        let node=|app:&App,id:&str|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();let table=node(&app,"table0");let cap=node(&app,"cap0");let photo=node(&app,"photo0");let action=node(&app,"action");let original=app.images.get(&photo).map(|i|i.pixels.clone());let identities=[table,cap,photo,node(&app,"cell0")];
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let signature=|app:&App|format!("{:?}|{:?}|{:?}",app.page.border_rects,app.page.runs.iter().map(|r|(&r.text,r.x,r.y,r.width(),r.height(),r.link)).collect::<Vec<_>>(),app.page.controls.iter().map(|c|(c.node,c.x,c.y,c.width,c.height)).collect::<Vec<_>>());
        let geometry=signature(&app);let first=app.draw();let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}samples.push(start.elapsed().as_micros());assert_eq!(signature(&app),geometry);assert_eq!(app.draw().pixels,first.pixels);}samples.sort_unstable();println!("table caption width App: median_us_per_3_reflows={} samples={samples:?}",samples[3]);
        let inspect=|app:&App,color:u32,bottom:bool|{
            println!("table caption width observed caption={:?} grid={:?} photo={:?} caption_runs={}",app.page.border_rects[cap],app.page.border_rects[table],app.page.border_rects[photo],app.page.runs.iter().filter(|r|r.text=="CaptionCaptionCaptionCaption").count());
            let c=app.page.border_rects[cap].expect("caption content box must render outside grid");let t=app.page.border_rects[table].unwrap();let p=app.page.border_rects[photo].expect("caption image must render");let word=app.page.runs.iter().find(|r|r.text=="CaptionCaptionCaptionCaption").unwrap();assert!(c.width>=word.width(),"caption min-content must size its table wrapper: caption={} text={}",c.width,word.width());assert_eq!(c.y,if bottom{152}else{80});assert_eq!(c.height,40);assert_eq!(t.y,if bottom{80}else{120});if bottom{assert_eq!(c.y,t.y+t.height);}else{assert_eq!(t.y,c.y+c.height);}assert_eq!(t.height,72);assert_eq!((c.x,c.width),(t.x,t.width));assert_eq!(app.page.runs.iter().filter(|r|r.text=="CaptionCaptionCaptionCaption").count(),24);
            let frame=app.draw();let pixel=|x:i32,y:i32|frame.pixels[(app.content_top()+y-app.scroll)as usize*frame.width+x as usize];assert_eq!(pixel(c.x+c.width/2,c.y+c.height-4),color,"caption outside table overflow clip");assert_eq!(pixel(t.x+1,t.y+1),0x224488,"grid border stays below caption");assert_eq!(pixel(p.x+4,p.y+4),0x6633aa);assert_eq!([node(app,"table0"),node(app,"cap0"),node(app,"photo0"),node(app,"cell0")],identities);
        };
        inspect(&app,0x228844,true);assert!(original.is_some());assert!(app.page.border_rects[table].unwrap().width>=app.page.runs.iter().find(|r|r.text=="CaptionCaptionCaptionCaption").unwrap().width());
        for(width,height)in[(640,480),(480,600)]{app.resize(width,height);for scroll in[0,60]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);inspect(&app,0x228844,true);}}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.body.className='wide';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(60);assert_eq!(app.page.border_rects[table].unwrap().width,376);inspect(&app,0x448822,false);
        let changed=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"var t=document.getElementById('table0');t.style.setProperty('caption-side','bottom','important');if(t.style.captionSide!=='bottom'||t.style.getPropertyPriority('caption-side')!=='important')throw 'caption property';");assert_eq!(changed.errors,0);app.reflow();app.set_scroll(60);inspect(&app,0x448822,true);
        let changed=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"if(t.style.removeProperty('caption-side')!=='bottom'||t.style.captionSide!=='')throw 'caption removal';");assert_eq!(changed.errors,0);app.reflow();app.set_scroll(60);inspect(&app,0x448822,false);
        let run=app.page.runs.iter().find(|r|r.link.is_some()&&r.text=="CaptionCaptionCaptionCaption").unwrap();let(x,document_y)=(run.x+2,run.y+2);assert_eq!(app.page.link_at(x,document_y),Some("#anchor"));let y=app.content_top()+document_y-app.scroll;let(_,hit)=app.primary_anchor_down(x,y,false);assert!(hit.is_some(),"caption link stays outside grid clip");let(_,default)=app.release_anchor_pointer(hit,x,y,false,crate::scripting::AnchorMouseInput::default());assert!(matches!(default,Some(crate::app::anchor::AnchorDefault::Cancelled)));assert_eq!(app.document.title,"Caption activated");
        assert!(app.page.control_is_fixed(action));let c=app.page.controls.iter().find(|c|c.node==action).unwrap();let(x,y)=(c.x+5,app.content_top()+c.y+5-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);assert_eq!(app.document.title,"Action activated");assert_eq!(app.images.get(&photo).map(|i|i.pixels.clone()),original);
    }

    #[test]
    fn table_caption_side_app_pixels_scroll_styles_links_and_measurement() {
        let files=Fixture::new();let mut ppm=b"P6\n20 20\n255\n".to_vec();for _ in 0..400{ppm.extend_from_slice(&[0x66,0x33,0xaa]);}std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let mut html=String::from(r#"<!doctype html><html><head><title>Caption placement</title><style>html,body{margin:0;background:white}header{height:30px}button{width:100px;height:25px;padding:0;border:0;margin:0}#tables{margin-left:20px;padding-top:50px}.card{display:table;width:240px;--placement:bottom;caption-side:var(--placement);border-spacing:6px 8px;padding:5px;border:3px solid #224488;overflow:hidden;background:#eeddaa;font-size:16px;line-height:20px}.cap{display:table-caption;height:40px;padding:0;border:0;margin:0;background:#228844;text-align:left}.cell{width:100px;height:40px;padding:0;border:0}.photo{display:inline-block;width:20px;height:20px;padding:0;border:0;image-rendering:pixelated}.wide .card{width:360px;--placement:top}.wide .cap{background:#448822}#action{position:fixed;right:20px;top:34px;width:100px;height:25px;padding:0;border:0;margin:0}</style></head><body><header><button onclick="document.title='Reference activated'">Continue</button></header><input type=button id=action value=Continue onclick="document.title='Action activated'"><section id=tables>"#);
        for i in 0..24{html.push_str(&format!(r#"<table class=card id=table{i}><caption class=cap id=cap{i}><a href='#anchor' onclick="document.title='Caption activated';event.preventDefault()">Caption</a><img class=photo id=photo{i} src=Original.ppm alt='Original violet square'></caption><tbody><tr><td class=cell id=cell{i}>Body</td><td class=cell>Data</td></tr></tbody></table>"#));}html.push_str("</section><footer id=anchor style='height:4000px'></footer></body></html>");
        let path=files.write("captions.html",&html);let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
        let node=|app:&App,id:&str|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();let table=node(&app,"table0");let cap=node(&app,"cap0");let photo=node(&app,"photo0");let action=node(&app,"action");let original=app.images.get(&photo).map(|i|i.pixels.clone());let identities=[table,cap,photo,node(&app,"cell0")];
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let signature=|app:&App|format!("{:?}|{:?}|{:?}",app.page.border_rects,app.page.runs.iter().map(|r|(&r.text,r.x,r.y,r.width(),r.height(),r.link)).collect::<Vec<_>>(),app.page.controls.iter().map(|c|(c.node,c.x,c.y,c.width,c.height)).collect::<Vec<_>>());
        let geometry=signature(&app);let first=app.draw();let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}samples.push(start.elapsed().as_micros());assert_eq!(signature(&app),geometry);assert_eq!(app.draw().pixels,first.pixels);}samples.sort_unstable();println!("table caption side App: median_us_per_3_reflows={} samples={samples:?}",samples[3]);
        let inspect=|app:&App,color:u32,bottom:bool|{
            println!("table caption side observed caption={:?} grid={:?} photo={:?} caption_runs={}",app.page.border_rects[cap],app.page.border_rects[table],app.page.border_rects[photo],app.page.runs.iter().filter(|r|r.text=="Caption").count());
            let c=app.page.border_rects[cap].expect("caption content box must render outside grid");let t=app.page.border_rects[table].unwrap();let p=app.page.border_rects[photo].expect("caption image must render");assert_eq!(c.y,if bottom{152}else{80});assert_eq!(c.height,40);assert_eq!(t.y,if bottom{80}else{120});if bottom{assert_eq!(c.y,t.y+t.height);}else{assert_eq!(t.y,c.y+c.height);}assert_eq!(t.height,72);assert_eq!((c.x,c.width),(t.x,t.width));assert_eq!(app.page.runs.iter().filter(|r|r.text=="Caption").count(),24);
            let frame=app.draw();let pixel=|x:i32,y:i32|frame.pixels[(app.content_top()+y-app.scroll)as usize*frame.width+x as usize];assert_eq!(pixel(c.x+4,c.y+c.height-4),color,"caption outside table overflow clip");assert_eq!(pixel(t.x+1,t.y+1),0x224488,"grid border stays below caption");assert_eq!(pixel(p.x+4,p.y+4),0x6633aa);assert_eq!([node(app,"table0"),node(app,"cap0"),node(app,"photo0"),node(app,"cell0")],identities);
        };
        inspect(&app,0x228844,true);assert!(original.is_some());assert_eq!(app.page.border_rects[table].unwrap().width,256);
        for(width,height)in[(640,480),(480,600)]{app.resize(width,height);for scroll in[0,60]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);inspect(&app,0x228844,true);}}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.body.className='wide';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(60);assert_eq!(app.page.border_rects[table].unwrap().width,376);inspect(&app,0x448822,false);
        let changed=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"var t=document.getElementById('table0');t.style.setProperty('caption-side','bottom','important');if(t.style.captionSide!=='bottom'||t.style.getPropertyPriority('caption-side')!=='important')throw 'caption property';");assert_eq!(changed.errors,0);app.reflow();app.set_scroll(60);inspect(&app,0x448822,true);
        let changed=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"if(t.style.removeProperty('caption-side')!=='bottom'||t.style.captionSide!=='')throw 'caption removal';");assert_eq!(changed.errors,0);app.reflow();app.set_scroll(60);inspect(&app,0x448822,false);
        let run=app.page.runs.iter().find(|r|r.link.is_some()&&r.text=="Caption").unwrap();let(x,document_y)=(run.x+2,run.y+2);assert_eq!(app.page.link_at(x,document_y),Some("#anchor"));let y=app.content_top()+document_y-app.scroll;let(_,hit)=app.primary_anchor_down(x,y,false);assert!(hit.is_some(),"caption link stays outside grid clip");let(_,default)=app.release_anchor_pointer(hit,x,y,false,crate::scripting::AnchorMouseInput::default());assert!(matches!(default,Some(crate::app::anchor::AnchorDefault::Cancelled)));assert_eq!(app.document.title,"Caption activated");
        assert!(app.page.control_is_fixed(action));let c=app.page.controls.iter().find(|c|c.node==action).unwrap();let(x,y)=(c.x+5,app.content_top()+c.y+5-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);assert_eq!(app.document.title,"Action activated");assert_eq!(app.images.get(&photo).map(|i|i.pixels.clone()),original);
    }

    #[test]
    fn table_caption_app_content_grid_clip_scroll_links_and_measurement() {
        let files=Fixture::new();let mut ppm=b"P6\n20 20\n255\n".to_vec();for _ in 0..400{ppm.extend_from_slice(&[0x66,0x33,0xaa]);}std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let mut html=String::from(r#"<!doctype html><html><head><title>Table captions</title><style>html,body{margin:0;background:white}header{height:30px}button{width:100px;height:25px;padding:0;border:0;margin:0}#tables{margin-left:20px;padding-top:50px}.card{display:table;width:240px;border-spacing:6px 8px;padding:5px;border:3px solid #224488;overflow:hidden;background:#eeddaa;font-size:16px;line-height:20px}.cap{display:table-caption;height:40px;padding:0;border:0;margin:0;background:#228844;text-align:left}.cell{width:100px;height:40px;padding:0;border:0}.photo{display:inline-block;width:20px;height:20px;padding:0;border:0;image-rendering:pixelated}.wide .card{width:360px}.wide .cap{background:#448822}#action{position:fixed;right:20px;top:34px;width:100px;height:25px;padding:0;border:0;margin:0}</style></head><body><header><button onclick="document.title='Reference activated'">Continue</button></header><input type=button id=action value=Continue onclick="document.title='Action activated'"><section id=tables>"#);
        for i in 0..24{html.push_str(&format!(r#"<table class=card id=table{i}><caption class=cap id=cap{i}><a href='#anchor' onclick="document.title='Caption activated';event.preventDefault()">Caption</a><img class=photo id=photo{i} src=Original.ppm alt='Original violet square'></caption><tbody><tr><td class=cell id=cell{i}>Body</td><td class=cell>Data</td></tr></tbody></table>"#));}html.push_str("</section><footer id=anchor style='height:4000px'></footer></body></html>");
        let path=files.write("captions.html",&html);let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
        let node=|app:&App,id:&str|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();let table=node(&app,"table0");let cap=node(&app,"cap0");let photo=node(&app,"photo0");let action=node(&app,"action");let original=app.images.get(&photo).map(|i|i.pixels.clone());let identities=[table,cap,photo,node(&app,"cell0")];
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let signature=|app:&App|format!("{:?}|{:?}|{:?}",app.page.border_rects,app.page.runs.iter().map(|r|(&r.text,r.x,r.y,r.width(),r.height(),r.link)).collect::<Vec<_>>(),app.page.controls.iter().map(|c|(c.node,c.x,c.y,c.width,c.height)).collect::<Vec<_>>());
        let geometry=signature(&app);let first=app.draw();let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}samples.push(start.elapsed().as_micros());assert_eq!(signature(&app),geometry);assert_eq!(app.draw().pixels,first.pixels);}samples.sort_unstable();println!("table caption App: median_us_per_3_reflows={} samples={samples:?}",samples[3]);
        let inspect=|app:&App,color:u32|{
            println!("table caption observed caption={:?} grid={:?} photo={:?} caption_runs={}",app.page.border_rects[cap],app.page.border_rects[table],app.page.border_rects[photo],app.page.runs.iter().filter(|r|r.text=="Caption").count());
            let c=app.page.border_rects[cap].expect("caption content box must render outside grid");let t=app.page.border_rects[table].unwrap();let p=app.page.border_rects[photo].expect("caption image must render");assert_eq!(c.y,80);assert_eq!(c.height,40);assert_eq!(t.y,c.y+c.height);assert_eq!(t.height,72);assert_eq!((c.x,c.width),(t.x,t.width));assert_eq!(app.page.runs.iter().filter(|r|r.text=="Caption").count(),24);
            let frame=app.draw();let pixel=|x:i32,y:i32|frame.pixels[(app.content_top()+y-app.scroll)as usize*frame.width+x as usize];assert_eq!(pixel(c.x+4,c.y+c.height-4),color,"caption outside table overflow clip");assert_eq!(pixel(t.x+1,t.y+1),0x224488,"grid border stays below caption");assert_eq!(pixel(p.x+4,p.y+4),0x6633aa);assert_eq!([node(app,"table0"),node(app,"cap0"),node(app,"photo0"),node(app,"cell0")],identities);
        };
        inspect(&app,0x228844);assert!(original.is_some());assert_eq!(app.page.border_rects[table].unwrap().width,256);
        for(width,height)in[(640,480),(480,600)]{app.resize(width,height);for scroll in[0,60]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);inspect(&app,0x228844);}}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.body.className='wide';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(60);assert_eq!(app.page.border_rects[table].unwrap().width,376);inspect(&app,0x448822);
        let run=app.page.runs.iter().find(|r|r.link.is_some()&&r.text=="Caption").unwrap();let(x,document_y)=(run.x+2,run.y+2);assert_eq!(app.page.link_at(x,document_y),Some("#anchor"));let y=app.content_top()+document_y-app.scroll;let(_,hit)=app.primary_anchor_down(x,y,false);assert!(hit.is_some(),"caption link stays outside grid clip");let(_,default)=app.release_anchor_pointer(hit,x,y,false,crate::scripting::AnchorMouseInput::default());assert!(matches!(default,Some(crate::app::anchor::AnchorDefault::Cancelled)));assert_eq!(app.document.title,"Caption activated");
        assert!(app.page.control_is_fixed(action));let c=app.page.controls.iter().find(|c|c.node==action).unwrap();let(x,y)=(c.x+5,app.content_top()+c.y+5-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);assert_eq!(app.document.title,"Action activated");assert_eq!(app.images.get(&photo).map(|i|i.pixels.clone()),original);
    }

    #[test]
    fn table_group_order_app_pixels_scroll_links_actions_and_measurement() {
        let files=Fixture::new();let mut ppm=b"P6\n20 20\n255\n".to_vec();for _ in 0..400{ppm.extend_from_slice(&[0x66,0x33,0xaa]);}std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let mut html=String::from(r#"<!doctype html><html><head><title>Table group order</title><style>html,body{margin:0;background:white}header{height:30px}button{width:100px;height:25px;padding:0;border:0;margin:0}#tables{margin-left:20px;padding-top:50px}.card{display:table;width:240px;border-spacing:6px 8px;padding:0;border:0;overflow:hidden;background:white;font-size:16px;line-height:20px}.body{display:table-row-group;background:#eeddaa}.header{display:table-header-group;background:#228844}.footer{display:table-footer-group;background:#224488}.extrahead{background:#884422}.extrafoot{background:#6633aa}.row{display:table-row}.cell{display:table-cell;width:100px;height:40px;padding:0;border:0}.photo{display:block;width:20px;height:20px;padding:0;border:0;image-rendering:pixelated}.wide .card{width:360px}.wide .header{background:#448822}#action{position:fixed;right:20px;top:34px;width:100px;height:25px;padding:0;border:0;margin:0}</style></head><body><header><button onclick="document.title='Reference activated'">Continue</button></header><input type=button id=action value=Continue onclick="document.title='Action activated'"><section id=tables>"#);
        for i in 0..24{html.push_str(&format!(r#"<div class=card id=table{i}><div class=footer><div class=row><div class=cell id=foot{i}>Footer</div><div class=cell>End</div></div></div><div class=body><div class=row><div class=cell id=body{i}>Body</div><div class=cell>Data</div></div></div><div class=header><div class=row><div class=cell id=head{i}><a href='#anchor' onclick="document.title='Link activated';event.preventDefault()">Header</a></div><div class=cell><img class=photo id=photo{i} src=Original.ppm alt='Original violet square'></div></div></div><div class='header extrahead'><div class=row><div class=cell id=extrahead{i}>ExtraHeader</div><div class=cell>Extra</div></div></div><div class='footer extrafoot'><div class=row><div class=cell id=extrafoot{i}>ExtraFooter</div><div class=cell>Extra</div></div></div></div>"#));}html.push_str("</section><footer id=anchor style='height:4000px'></footer></body></html>");
        let path=files.write("table-order.html",&html);let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
        let node=|app:&App,id:&str|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();let table=node(&app,"table0");let photo=node(&app,"photo0");let action=node(&app,"action");let original=app.images[&photo].pixels.clone();let identities:Vec<_>=["foot0","body0","head0","extrahead0","extrafoot0"].iter().map(|id|node(&app,id)).collect();
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let signature=|app:&App|format!("{:?}|{:?}|{:?}",app.page.border_rects,app.page.runs.iter().map(|r|(&r.text,r.x,r.y,r.width(),r.height(),r.link)).collect::<Vec<_>>(),app.page.controls.iter().map(|c|(c.node,c.x,c.y,c.width,c.height)).collect::<Vec<_>>());
        let geometry=signature(&app);let first=app.draw();let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}samples.push(start.elapsed().as_micros());assert_eq!(signature(&app),geometry);assert_eq!(app.draw().pixels,first.pixels);}samples.sort_unstable();println!("table order App: median_us_per_3_reflows={} samples={samples:?}",samples[3]);
        let inspect=|app:&App,color:u32|{
            let rect=|id|app.page.border_rects[node(app,id)].unwrap();let h=rect("head0");let b=rect("body0");let x=rect("extrahead0");let y=rect("extrafoot0");let f=rect("foot0");let p=rect("photo0");let t=app.page.border_rects[table].unwrap();let frame=app.draw();let pixel=|x:i32,y:i32|frame.pixels[(app.content_top()+y-app.scroll)as usize*frame.width+x as usize];let top_color=pixel(t.x+10,t.y+12);let photo_color=pixel(p.x+4,p.y+4);println!("table order observed header/body/extraheader/extrafooter/footer={:?} top={top_color:06x} photo={photo_color:06x} table={t:?}",[h.y,b.y,x.y,y.y,f.y]);
            assert!(h.y<b.y&&b.y<x.y&&x.y<y.y&&y.y<f.y,"first header/body/extra groups/first footer visual order");assert_eq!(top_color,color);assert_eq!(photo_color,0x6633aa);assert_eq!(t.height,248);assert_eq!(["foot0","body0","head0","extrahead0","extrafoot0"].iter().map(|id|node(app,id)).collect::<Vec<_>>(),identities);
        };
        inspect(&app,0x228844);
        for(width,height)in[(640,480),(480,600)]{app.resize(width,height);for scroll in[0,60]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);inspect(&app,0x228844);}}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.body.className='wide';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(60);assert_eq!(app.page.border_rects[table].unwrap().width,360);inspect(&app,0x448822);
        let run=app.page.runs.iter().find(|r|r.link.is_some()&&r.text=="Header").unwrap();let(x,document_y)=(run.x+2,run.y+2);assert_eq!(app.page.link_at(x,document_y),Some("#anchor"));let y=app.content_top()+document_y-app.scroll;let(_,hit)=app.primary_anchor_down(x,y,false);assert!(hit.is_some());let(_,default)=app.release_anchor_pointer(hit,x,y,false,crate::scripting::AnchorMouseInput::default());assert!(matches!(default,Some(crate::app::anchor::AnchorDefault::Cancelled)));assert_eq!(app.document.title,"Link activated");
        assert!(app.page.control_is_fixed(action));let c=app.page.controls.iter().find(|c|c.node==action).unwrap();let(x,y)=(c.x+5,app.content_top()+c.y+5-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);assert_eq!(app.document.title,"Action activated");assert_eq!(app.images[&photo].pixels,original);
    }

    #[test]
    fn table_background_app_pixels_spacing_scroll_actions_and_measurement() {
        let files=Fixture::new();let mut ppm=b"P6\n20 20\n255\n".to_vec();for _ in 0..400{ppm.extend_from_slice(&[0x66,0x33,0xaa]);}std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let mut html=String::from(r#"<!doctype html><html><head><title>Table layers</title><style>html,body{margin:0;background:white}header{height:30px}button{width:100px;height:25px;padding:0;border:0;margin:0}#tables{margin-left:20px;padding-top:50px}.card{display:table;width:240px;border-spacing:6px 8px;padding:0;border:0;overflow:hidden;background:#eeddaa;font-size:16px;line-height:20px}.group{display:table-row-group;background:#228844}.row{display:table-row}.cell{display:table-cell;width:100px;height:40px;padding:0;border:0}.override{background:#884422}.blue{background:#224488}.photo{display:block;width:20px;height:20px;padding:0;border:0;image-rendering:pixelated}.wide .card{width:360px}.wide .group{background:#448822}#action{position:fixed;right:20px;top:34px;width:100px;height:25px;padding:0;border:0;margin:0}</style></head><body><header><button onclick="document.title='Reference activated'">Continue</button></header><input type=button id=action value=Continue onclick="document.title='Action activated'"><section id=tables>"#);
        for i in 0..24{html.push_str(&format!(r#"<div class=card id=table{i}><div class=group><div class=row><div class=cell id=first{i}><a href='#anchor' onclick="document.title='Link activated';event.preventDefault()">First</a></div><div class=cell id=second{i}><img class=photo id=photo{i} src=Original.ppm alt='Original violet square'></div></div><div class='row override'><div class=cell id=row{i}>Row</div><div class='cell blue' id=blue{i}>Cell</div></div></div><div class=row><div class=cell id=tail{i}>Tail</div></div></div>"#));}html.push_str("</section><footer id=anchor style='height:4000px'></footer></body></html>");
        let path=files.write("table-layers.html",&html);let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
        let node=|app:&App,id:&str|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();let table=node(&app,"table0");let photo=node(&app,"photo0");let action=node(&app,"action");let original=app.images[&photo].pixels.clone();
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let signature=|app:&App|format!("{:?}|{:?}|{:?}",app.page.border_rects,app.page.runs.iter().map(|r|(&r.text,r.x,r.y,r.width(),r.height(),r.link)).collect::<Vec<_>>(),app.page.controls.iter().map(|c|(c.node,c.x,c.y,c.width,c.height)).collect::<Vec<_>>());
        let geometry=signature(&app);let first=app.draw();let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}samples.push(start.elapsed().as_micros());assert_eq!(signature(&app),geometry);assert_eq!(app.draw().pixels,first.pixels);}samples.sort_unstable();println!("table layers App: median_us_per_3_reflows={} samples={samples:?}",samples[3]);
        let inspect=|app:&App,group_color:u32|{
            let frame=app.draw();let rect=|id|app.page.border_rects[node(app,id)].unwrap();let sample=|x:i32,y:i32|frame.pixels[(app.content_top()+y-app.scroll)as usize*frame.width+x as usize];
            let a=rect("first0");let b=rect("second0");let r=rect("row0");let blue=rect("blue0");let tail=rect("tail0");let p=rect("photo0");
            let colors=[sample(a.x+4,a.y+a.height-4),sample(b.x+4,b.y+b.height-4),sample(r.x+4,r.y+r.height-4),sample(blue.x+4,blue.y+blue.height-4),sample(a.x+a.width+2,a.y+4),sample(a.x+4,a.y+a.height+2),sample(r.x+r.width+2,r.y+4),sample(tail.x+4,tail.y+tail.height-4),sample(b.x+4,tail.y+4),sample(p.x+4,p.y+4)];println!("table layers observed colors={colors:x?} first={a:?} second={b:?} table={:?}",app.page.border_rects[table]);
            assert_eq!(colors,[group_color,group_color,0x884422,0x224488,0xeeddaa,0xeeddaa,0xeeddaa,0xeeddaa,0xeeddaa,0x6633aa],"group/row/cell layers cover originating cells only; spacing and missing cells expose table");
        };
        inspect(&app,0x228844);
        for(width,height)in[(640,480),(480,600)]{app.resize(width,height);for scroll in[0,60]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);inspect(&app,0x228844);}}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.body.className='wide';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(60);assert_eq!(app.page.border_rects[table].unwrap().width,360);inspect(&app,0x448822);
        let run=app.page.runs.iter().find(|r|r.link.is_some()&&r.text.contains("First")).unwrap();let(x,document_y)=(run.x+2,run.y+2);assert_eq!(app.page.link_at(x,document_y),Some("#anchor"));let y=app.content_top()+document_y-app.scroll;let(_,hit)=app.primary_anchor_down(x,y,false);assert!(hit.is_some());let(_,default)=app.release_anchor_pointer(hit,x,y,false,crate::scripting::AnchorMouseInput::default());assert!(matches!(default,Some(crate::app::anchor::AnchorDefault::Cancelled)));assert_eq!(app.document.title,"Link activated");
        assert!(app.page.control_is_fixed(action));let c=app.page.controls.iter().find(|c|c.node==action).unwrap();let(x,y)=(c.x+5,app.content_top()+c.y+5-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);assert_eq!(app.document.title,"Action activated");assert_eq!(app.images[&photo].pixels,original);
    }

    #[test]
    fn table_column_minimum_app_pixels_scroll_links_actions_and_measurement() {
        let files=Fixture::new();let mut ppm=b"P6\n80 40\n255\n".to_vec();for _ in 0..40{for x in 0..80{ppm.extend_from_slice(if x<40{&[0x22,0x88,0x44]}else{&[0x22,0x44,0x88]});}}std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let mut html=String::from(r#"<!doctype html><html><head><title>Table columns</title><style>html,body{margin:0;background:white}header{height:30px}button{width:100px;height:25px;padding:0;border:0;margin:0}#tables{margin-left:20px;padding-top:50px}.card{display:table;width:100px;border-spacing:0;padding:0;border:2px solid red;box-sizing:border-box;overflow:hidden;background:white;font-size:16px;line-height:20px}.row{display:table-row}.first{display:table-cell;min-width:120px;padding:0;border:0}.second{display:table-cell;min-width:140px;padding:0;border:0}.photo{display:block;width:80px;height:40px;padding:0;border:0;image-rendering:pixelated}.wide .card{width:360px}#action{position:fixed;right:20px;top:34px;width:100px;height:25px;padding:0;border:0;margin:0}</style></head><body><header><button onclick="document.title='Reference activated'">Continue</button></header><input type=button id=action value=Continue onclick="document.title='Action activated'"><section id=tables>"#);
        for i in 0..32{html.push_str(&format!(r#"<div class=card id=table{i}><div class=row><div class=first><a id=link{i} href='#anchor' onclick="document.title='Link activated';event.preventDefault()">First column</a></div><div class=second><a href='#anchor'>Image column</a><img class=photo id=photo{i} src=Original.ppm alt='Original split photograph'></div></div></div>"#));}html.push_str("</section><footer id=anchor style='height:4000px'></footer></body></html>");
        let path=files.write("table-columns.html",&html);let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
        let node=|app:&App,id:&str|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();let table=node(&app,"table0");let photo=node(&app,"photo0");let action=node(&app,"action");assert!(app.images.contains_key(&photo));let original=app.images[&photo].pixels.clone();
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let signature=|app:&App|format!("{:?}|{:?}|{:?}",app.page.border_rects,app.page.runs.iter().map(|r|(&r.text,r.x,r.y,r.width(),r.height(),r.link)).collect::<Vec<_>>(),app.page.controls.iter().map(|c|(c.node,c.x,c.y,c.width,c.height)).collect::<Vec<_>>());
        let geometry=signature(&app);let first=app.draw();let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}samples.push(start.elapsed().as_micros());assert_eq!(signature(&app),geometry,"reflow preserves geometry and reading order");assert_eq!(app.draw().pixels,first.pixels);}samples.sort_unstable();println!("table column App: median_us_per_3_reflows={} samples={samples:?}",samples[3]);
        let r=app.page.border_rects[table].unwrap();let p=app.page.border_rects[photo].unwrap();let green=first.pixels[(app.content_top()+p.y+5)as usize*first.width+(p.x+5)as usize];let blue=first.pixels[(app.content_top()+p.y+5)as usize*first.width+(p.x+55)as usize];println!("table column observed table={r:?} photo={p:?} halves={green:06x}/{blue:06x}");
        assert_eq!(r.width,264,"table border and clip must contain admitted120+140 cell minima plus4 border pixels");assert_eq!(green,0x228844,"first image half must remain visible");assert_eq!(blue,0x224488,"second image half must remain visible");assert!(p.x+p.width<=r.x+r.width-2);
        for(width,height)in[(640,480),(480,600)]{app.resize(width,height);for scroll in[0,60]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);let frame=app.draw();let r=app.page.border_rects[table].unwrap();assert_eq!((r.x,r.y,r.width),(20,80,264));let y=app.content_top()+r.y+3-scroll;assert_eq!(frame.pixels[y as usize*frame.width+r.x as usize],0xff0000);let p=app.page.border_rects[photo].unwrap();let y=app.content_top()+p.y+5-scroll;assert_eq!(frame.pixels[y as usize*frame.width+(p.x+5)as usize],0x228844);assert_eq!(frame.pixels[y as usize*frame.width+(p.x+55)as usize],0x224488);}}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.body.className='wide';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(60);assert_eq!(app.page.border_rects[table].unwrap().width,360);
        let run=app.page.runs.iter().find(|r|r.link.is_some()&&r.text.contains("First")).unwrap();let(x,document_y)=(run.x+2,run.y+2);assert_eq!(app.page.link_at(x,document_y),Some("#anchor"));let y=app.content_top()+document_y-app.scroll;let(_,hit)=app.primary_anchor_down(x,y,false);assert!(hit.is_some());let(_,default)=app.release_anchor_pointer(hit,x,y,false,crate::scripting::AnchorMouseInput::default());assert!(matches!(default,Some(crate::app::anchor::AnchorDefault::Cancelled)));assert_eq!(app.document.title,"Link activated");
        assert!(app.page.control_is_fixed(action));let c=app.page.controls.iter().find(|c|c.node==action).unwrap();let(x,y)=(c.x+5,app.content_top()+c.y+5-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);assert_eq!(app.document.title,"Action activated");assert_eq!(app.images[&photo].pixels,original);
    }

    #[test]
    fn inline_reflow_app_geometry_paint_scroll_links_actions_and_measurement() {
        let files=Fixture::new();let mut ppm=b"P6\n80 40\n255\n".to_vec();for _ in 0..40{for x in 0..80{ppm.extend_from_slice(if x<40{&[0x22,0x88,0x44]}else{&[0x22,0x44,0x88]});}}std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let mut html=String::from(r#"<!doctype html><html><head><title>Inline content</title><style>html,body{margin:0;background:white}header{height:30px}button{width:100px;height:25px;padding:0;border:0;margin:0}.card{display:inline-block;vertical-align:top;width:300px;height:60px;padding:4px;border:2px solid red;box-sizing:border-box;font-size:16px;line-height:20px;white-space:pre;overflow:hidden;color:#112233;background:white}.wide .card{width:320px}#cards{margin-left:20px;padding-top:60px}.card a{color:#112233}#photo{position:absolute;left:350px;top:34px;width:80px;height:40px;padding:0;border:0;image-rendering:pixelated}#action{position:fixed;right:20px;top:34px;width:100px;height:25px;padding:0;border:0;margin:0}</style></head><body><header><button onclick="document.title='Reference activated'">Continue</button></header><img id=photo src=Original.ppm alt='Original photograph'><input type=button id=action value=Continue onclick="document.title='Action activated'">"#);
        html.push_str("<section id=cards>");for i in 0..48{html.push_str(&format!(r#"<div class=card id=card{i}><a id=link{i} href='#anchor' onclick="document.title='Link activated';event.preventDefault()">Original inline card{i}: {}</a></div>"#,"alpha beta gamma delta epsilon ".repeat(12)));}html.push_str("</section><footer id=anchor style='height:4000px'></footer></body></html>");
        let path=files.write("inline-reflow.html",&html);let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
        let node=|app:&App,id:&str|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();let card=node(&app,"card0");let photo=node(&app,"photo");let action=node(&app,"action");assert!(app.images.contains_key(&photo));let original=app.images[&photo].pixels.clone();
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let signature=|app:&App|format!("{:?}|{:?}|{:?}",app.page.border_rects,app.page.runs.iter().map(|r|(&r.text,r.x,r.y,r.width(),r.height(),r.link)).collect::<Vec<_>>(),app.page.controls.iter().map(|c|(c.node,c.x,c.y,c.width,c.height)).collect::<Vec<_>>());
        let hash=|bytes:&[u8]|bytes.iter().fold(0xcbf29ce484222325u64,|h,b|(h^u64::from(*b)).wrapping_mul(0x100000001b3));
        let geometry=signature(&app);let first=app.draw();assert_eq!(first.pixels[(app.content_top()+39)as usize*first.width+360],0x228844);assert_eq!(first.pixels[(app.content_top()+39)as usize*first.width+410],0x224488);
        let pixels=first.pixels.iter().fold(0xcbf29ce484222325u64,|h,p|(h^u64::from(*p)).wrapping_mul(0x100000001b3));println!("inline reflow fixture geometry_hash={:016x} pixels_hash={pixels:016x} shaped_runs={}",hash(geometry.as_bytes()),app.page.runs.iter().filter(|r|r.shaped.is_some()).count());
        let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}samples.push(start.elapsed().as_micros());assert_eq!(signature(&app),geometry,"reflow preserves geometry and reading order");assert_eq!(app.draw().pixels,first.pixels);}samples.sort_unstable();println!("inline reflow App: median_us_per_3_reflows={} samples={samples:?}",samples[3]);
        for(width,height)in[(640,480),(480,600)]{app.resize(width,height);for scroll in[0,60]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);let frame=app.draw();let r=app.page.border_rects[card].unwrap();assert_eq!((r.x,r.y,r.width,r.height),(20,90,300,60));let y=app.content_top()+r.y+3-scroll;assert_eq!(frame.pixels[y as usize*frame.width+r.x as usize],0xff0000,"inline border retained");let c=app.page.controls.iter().find(|c|c.node==action).unwrap();assert_eq!(c.width,100);}}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.body.className='wide';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(60);let r=app.page.border_rects[card].unwrap();assert_eq!((r.width,r.height),(320,60));
        let run=app.page.runs.iter().find(|r|r.link.is_some()&&r.text.contains("Original inline card0")).unwrap();let (x,document_y)=(run.x+2,run.y+2);assert_eq!(app.page.link_at(x,document_y),Some("#anchor"));let y=app.content_top()+document_y-app.scroll;let(_,hit)=app.primary_anchor_down(x,y,false);assert!(hit.is_some());let(_,default)=app.release_anchor_pointer(hit,x,y,false,crate::scripting::AnchorMouseInput::default());assert!(matches!(default,Some(crate::app::anchor::AnchorDefault::Cancelled)));assert_eq!(app.document.title,"Link activated");
        assert!(app.page.control_is_fixed(action));let c=app.page.controls.iter().find(|c|c.node==action).unwrap();assert_eq!(app.page.control_at(c.x+5,c.y+5),Some(action));let(x,y)=(c.x+5,app.content_top()+c.y+5-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);assert_eq!(app.document.title,"Action activated","fixed button remains interactive after scroll");assert_eq!(app.images[&photo].pixels,original);
    }


    #[test]
    fn positioned_reflow_app_geometry_paint_scroll_links_actions_and_measurement() {
        let files=Fixture::new();let mut ppm=b"P6\n80 40\n255\n".to_vec();for _ in 0..40{for x in 0..80{ppm.extend_from_slice(if x<40{&[0x22,0x88,0x44]}else{&[0x22,0x44,0x88]});}}std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let mut html=String::from(r#"<!doctype html><html><head><title>Positioned content</title><style>html,body{margin:0;background:white}header{height:30px}button{width:100px;height:25px;padding:0;border:0;margin:0}.card{position:absolute;left:20px;width:300px;height:60px;padding:4px;border:2px solid red;box-sizing:border-box;font-size:16px;line-height:20px;white-space:pre;overflow:hidden;color:#112233;background:white}.wide .card{width:320px}.card a{color:#112233}#photo{position:absolute;left:350px;top:80px;width:80px;height:40px;padding:0;border:0;image-rendering:pixelated}#action{position:fixed;right:20px;top:34px;width:100px;height:25px;padding:0;border:0;margin:0}</style></head><body><header><button onclick="document.title='Reference activated'">Continue</button></header><img id=photo src=Original.ppm alt='Original photograph'><input type=button id=action value=Continue onclick="document.title='Action activated'">"#);
        for i in 0..48{html.push_str(&format!(r#"<div class=card id=card{i} style='top:{}px'><a id=link{i} href='#anchor' onclick="document.title='Link activated';event.preventDefault()">Original positioned card{i}: {}</a></div>"#,80+i*72,"alpha beta gamma delta epsilon ".repeat(12)));}html.push_str("<footer id=anchor style='height:4000px'></footer></body></html>");
        let path=files.write("positioned-reflow.html",&html);let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
        let node=|app:&App,id:&str|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();let card=node(&app,"card0");let photo=node(&app,"photo");let action=node(&app,"action");assert!(app.images.contains_key(&photo));let original=app.images[&photo].pixels.clone();
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let signature=|app:&App|format!("{:?}|{:?}|{:?}",app.page.border_rects,app.page.runs.iter().map(|r|(&r.text,r.x,r.y,r.width(),r.height(),r.link)).collect::<Vec<_>>(),app.page.controls.iter().map(|c|(c.node,c.x,c.y,c.width,c.height)).collect::<Vec<_>>());
        let hash=|bytes:&[u8]|bytes.iter().fold(0xcbf29ce484222325u64,|h,b|(h^u64::from(*b)).wrapping_mul(0x100000001b3));
        let geometry=signature(&app);let first=app.draw();assert_eq!(first.pixels[(app.content_top()+85)as usize*first.width+360],0x228844);assert_eq!(first.pixels[(app.content_top()+85)as usize*first.width+410],0x224488);
        let pixels=first.pixels.iter().fold(0xcbf29ce484222325u64,|h,p|(h^u64::from(*p)).wrapping_mul(0x100000001b3));println!("positioned reflow fixture geometry_hash={:016x} pixels_hash={pixels:016x} shaped_runs={}",hash(geometry.as_bytes()),app.page.runs.iter().filter(|r|r.shaped.is_some()).count());
        let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}samples.push(start.elapsed().as_micros());assert_eq!(signature(&app),geometry,"reflow preserves geometry and reading order");assert_eq!(app.draw().pixels,first.pixels);}samples.sort_unstable();println!("positioned reflow App: median_us_per_3_reflows={} samples={samples:?}",samples[3]);
        for(width,height)in[(640,480),(480,600)]{app.resize(width,height);for scroll in[0,60]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);let frame=app.draw();let r=app.page.border_rects[card].unwrap();assert_eq!((r.x,r.y,r.width,r.height),(20,80,300,60));let y=app.content_top()+r.y+3-scroll;assert_eq!(frame.pixels[y as usize*frame.width+r.x as usize],0xff0000,"positioned border retained");let c=app.page.controls.iter().find(|c|c.node==action).unwrap();assert_eq!(c.width,100);}}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.body.className='wide';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(60);let r=app.page.border_rects[card].unwrap();assert_eq!((r.width,r.height),(320,60));
        let run=app.page.runs.iter().find(|r|r.link.is_some()&&r.text.contains("Original positioned card0")).unwrap();let (x,document_y)=(run.x+2,run.y+2);assert_eq!(app.page.link_at(x,document_y),Some("#anchor"));let y=app.content_top()+document_y-app.scroll;let(_,hit)=app.primary_anchor_down(x,y,false);assert!(hit.is_some());let(_,default)=app.release_anchor_pointer(hit,x,y,false,crate::scripting::AnchorMouseInput::default());assert!(matches!(default,Some(crate::app::anchor::AnchorDefault::Cancelled)));assert_eq!(app.document.title,"Link activated");
        assert!(app.page.control_is_fixed(action));let c=app.page.controls.iter().find(|c|c.node==action).unwrap();assert_eq!(app.page.control_at(c.x+5,c.y+5),Some(action));let(x,y)=(c.x+5,app.content_top()+c.y+5-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);assert_eq!(app.document.title,"Action activated","fixed button remains interactive after scroll");assert_eq!(app.images[&photo].pixels,original);
    }

    #[test]
    fn empty_image_outer_box_app_paint_flow_scroll_actions_and_measurement() {
        let files=Fixture::new();let mut ppm=b"P6\n80 40\n255\n".to_vec();
        for _ in 0..40 {for x in 0..80 {ppm.extend_from_slice(if x<40{&[0x22,0x88,0x44]}else{&[0x22,0x44,0x88]});}}
        std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let path=files.write("empty-image-boxes.html",r#"<!doctype html><html><head><title>Empty image boxes</title><style>html,body{margin:0;background:white}header{height:30px}section{height:100px}img,input{display:block;padding:4px;border:2px solid red;box-sizing:border-box;margin:0;background:white;image-rendering:pixelated}#positive{width:80px;height:40px;padding:0;border:0}#thin{width:8px;height:40px}.roomy #photo{width:40px;height:20px}button{width:100px;height:25px;margin:0;padding:0;border:0}#after{width:20px;height:5px;background:blue}</style></head><body><header><button id=reference onclick="document.title='Reference activated'">Continue</button></header><section><img id=positive src=Original.ppm alt='Original photograph'></section><section id=box><a id=photolink href='#anchor' onclick="document.title='Image link activated';event.preventDefault()"><img id=photo width=8 height=8 src=Original.ppm alt='Photograph'></a><div id=after></div></section><section><img id=thin src=Original.ppm alt='Thin photograph'></section><section><input type=image id=action width=8 height=8 src=Original.ppm alt='Continue image' onclick="document.title='Image activated'"></section><footer id=anchor style='height:600px'></footer></body></html>"#);
        let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
        let nodes=["positive","photo","thin","action","after","photolink"].map(|id|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap());
        assert!(nodes[..4].iter().all(|n|app.images.contains_key(n)),"all original images decoded");
        let originals:Vec<_>=nodes[..4].iter().map(|n|{let b=&app.images[n];assert_eq!((b.width,b.height),(80,40));b.pixels.clone()}).collect();
        let dimensions:Vec<_>=nodes[1..4].iter().map(|&n|app.page.border_rects[n].map(|r|(r.width,r.height))).collect();println!("empty image App observed dimensions={dimensions:?}");
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let first=app.draw();assert_eq!(first.pixels[(app.content_top()+35)as usize*first.width+10],0x228844,"positive original decoded pixels");assert_eq!(first.pixels[(app.content_top()+35)as usize*first.width+60],0x224488);
        let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..10{let frame=std::hint::black_box(app.draw());assert_eq!(frame.pixels,first.pixels);}samples.push(start.elapsed().as_micros());}samples.sort_unstable();println!("empty image App: median_us_per_10_draws={} samples={samples:?}",samples[3]);
        assert_eq!(dimensions,vec![Some((12,12)),Some((12,40)),Some((12,12))],"empty content retains nonempty borders and padding");
        for (width,height) in [(640,480),(480,600)] {app.resize(width,height);for scroll in [0,60]{app.set_scroll(scroll);assert_eq!(app.scroll,scroll);let frame=app.draw();
            for (i,&n) in nodes[1..4].iter().enumerate(){let r=app.page.border_rects[n].unwrap();assert_eq!(Some((r.width,r.height)),dimensions[i]);let row=(app.content_top()+r.y+3-scroll)as usize;
                assert_eq!(frame.pixels[row*frame.width+r.x as usize],0xff0000,"visible left border");assert_eq!(frame.pixels[row*frame.width+(r.x+3)as usize],0xffffff,"padding does not paint decoded content");assert_eq!(frame.pixels[row*frame.width+(r.x+r.width)as usize],0xffffff,"exclusive outer edge");
                if i==2{assert_eq!(app.page.control_at(r.x+3,r.y+3),Some(n));assert_eq!(app.page.control_at(r.x+r.width,r.y+3),None);assert_eq!(app.image_point_at(n,r.x+3,app.content_top()+r.y+3-scroll),Some((-3,-3)));}
            }
            let r=app.page.border_rects[nodes[1]].unwrap();let after=app.page.border_rects[nodes[4]].unwrap();assert_eq!(after.y,r.y+r.height,"next block follows retained outer height");
        }}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.getElementById('box').className='roomy';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(60);
        let r=app.page.border_rects[nodes[1]].unwrap();assert_eq!((r.width,r.height),(40,20));let frame=app.draw();let (x,y)=(r.x+10,app.content_top()+r.y+8-app.scroll);assert_eq!(frame.pixels[y as usize*frame.width+x as usize],0x228844);assert_eq!(app.page.link_at(x,r.y+8),Some("#anchor"));
        let (_,hit)=app.primary_anchor_down(x,y,false);assert!(hit.is_some());let (_,default)=app.release_anchor_pointer(hit,x,y,false,crate::scripting::AnchorMouseInput::default());assert!(matches!(default,Some(crate::app::anchor::AnchorDefault::Cancelled)));assert_eq!(app.document.title,"Image link activated");
        let c=app.page.controls.iter().find(|c|c.node==nodes[3]).unwrap();let (x,y)=(c.x+3,app.content_top()+c.y+3-app.scroll);assert_eq!(app.image_point_at(nodes[3],x,y),Some((-3,-3)));app.pointer_down(x,y,false);app.pointer_up(x,y);assert_eq!(app.document.title,"Image activated","actual resized/scrolled empty-content image action");
        for (i,n) in nodes[..4].iter().enumerate(){let b=&app.images[n];assert_eq!((b.width,b.height),(80,40));assert_eq!(b.pixels,originals[i],"CSS empty sizing preserves decoded resource pixels");}
    }

    #[test]
    fn positioned_image_hint_app_pixels_resize_scroll_links_actions_and_measurement() {
        let files=Fixture::new();let mut ppm=b"P6\n80 40\n255\n".to_vec();
        for _ in 0..40 {for x in 0..80 {ppm.extend_from_slice(if x<40{&[0x22,0x88,0x44]}else{&[0x22,0x44,0x88]});}}
        std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let path=files.write("positioned-image-hints.html",r#"<!doctype html><html><head><title>Positioned image hints</title><style>html,body{margin:0;background:white}header{height:30px}section{position:relative;height:100px}img,input{position:absolute;left:0;top:0;display:block;padding:4px;border:2px solid red;box-sizing:border-box;margin:0;background:white;image-rendering:pixelated}.roomy #photo{box-sizing:content-box}button{width:100px;height:25px;margin:0;padding:0;border:0}</style></head><body><header><button id=reference onclick="document.title='Reference activated'">Continue</button></header><section id=box><a id=photolink href='#anchor' onclick="document.title='Image link activated';event.preventDefault()"><img id=photo width=100 height=60 src=Original.ppm alt='Photograph'></a></section><section><img id=enlarged width=100 src=Original.ppm alt='Large photograph'></section><section><input type=image id=action width=100 height=60 src=Original.ppm alt='Continue image' onclick="document.title='Image activated'"></section><footer id=anchor style='height:600px'></footer></body></html>"#);
        let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
        let nodes=["photo","enlarged","action","reference","photolink"].map(|id|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap());
        assert!(nodes[..3].iter().all(|n|app.images.contains_key(n)),"all original images decoded");
        let originals:Vec<_>=nodes[..3].iter().map(|n|{let b=&app.images[n];assert_eq!((b.width,b.height),(80,40));b.pixels.clone()}).collect();
        let dimensions:Vec<_>=nodes[..3].iter().map(|&n|{let r=app.page.border_rects[n].unwrap();(r.width,r.height)}).collect();println!("positioned hint App observed dimensions={dimensions:?}");
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let first=app.draw();assert_eq!(first.pixels[(app.content_top()+41) as usize*first.width+11],0x228844,"positive decoded pixels over white background");
        let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..10{let frame=std::hint::black_box(app.draw());assert_eq!(frame.pixels,first.pixels);}samples.push(start.elapsed().as_micros());}samples.sort_unstable();println!("positioned hint App: median_us_per_10_draws={} samples={samples:?}",samples[3]);
        assert_eq!(dimensions,vec![(100,60),(100,56),(100,60)],"HTML dimension hints define positioned border-box dimensions");
        let image_sizes:Vec<_>=nodes[..3].iter().map(|&n|if n==nodes[2]{let i=app.page.controls.iter().find(|c|c.node==n).unwrap().image.as_ref().unwrap();(i.width,i.height)}else{app.page.items.iter().find_map(|i|match i{crate::layout::PaintItem::Image{node,width,height,..}if *node==n=>Some((*width,*height)),_=>None}).unwrap()}).collect();assert_eq!(image_sizes,vec![(88,48),(88,44),(88,48)]);
        for (width,height) in [(640,480),(480,600)] {app.resize(width,height);for scroll in [0,60] {app.set_scroll(scroll);assert_eq!(app.scroll,scroll);let frame=app.draw();
            for (i,&n) in nodes[..3].iter().enumerate() {let r=app.page.border_rects[n].unwrap();assert_eq!((r.width,r.height),dimensions[i]);let y=r.y+11;if y<scroll{continue;}let row=(app.content_top()+y-scroll) as usize;
                assert_eq!(frame.pixels[row*frame.width+(r.width/4) as usize],0x228844);assert_eq!(frame.pixels[row*frame.width+(r.width*3/4) as usize],0x224488,"right image half");assert_eq!(frame.pixels[row*frame.width+r.width as usize],0xffffff,"exclusive image edge");assert_eq!(frame.pixels[row*frame.width],0xff0000,"painted border");assert_eq!(frame.pixels[row*frame.width+(r.width-6) as usize],0xffffff,"exclusive content image edge before padding");
                if i==2{assert_eq!(app.page.control_at(r.x+16,y),Some(n));assert_eq!(app.image_point_at(n,r.x+16,app.content_top()+y-scroll),Some((10,5)));}
            }
        }}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.getElementById('box').className='roomy';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(20);
        let r=app.page.border_rects[nodes[0]].unwrap();assert_eq!((r.width,r.height),(112,72));let frame=app.draw();let y=app.content_top()+r.y+11-app.scroll;assert_eq!(frame.pixels[y as usize*frame.width+75],0x224488);assert_eq!(app.page.link_at(16,r.y+11),Some("#anchor"));
        let (_,hit)=app.primary_anchor_down(16,y,false);assert!(hit.is_some());let (_,default)=app.release_anchor_pointer(hit,16,y,false,crate::scripting::AnchorMouseInput::default());assert!(matches!(default,Some(crate::app::anchor::AnchorDefault::Cancelled)));assert_eq!(app.document.title,"Image link activated");
        let c=app.page.controls.iter().find(|c|c.node==nodes[2]).unwrap();let (x,y)=(c.x+16,app.content_top()+c.y+11-app.scroll);assert_eq!(app.image_point_at(nodes[2],x,y),Some((10,5)));app.pointer_down(x,y,false);app.pointer_up(x,y);assert_eq!(app.document.title,"Image activated","actual positioned resized/scrolled image action");
        for (i,n) in nodes[..3].iter().enumerate(){let b=&app.images[n];assert_eq!((b.width,b.height),(80,40));assert_eq!(b.pixels,originals[i],"CSS sizing preserves decoded resource pixels");}
    }

    #[test]
    fn positioned_decoded_image_app_pixels_resize_scroll_links_actions_and_measurement() {
        let files=Fixture::new();let mut ppm=b"P6\n80 40\n255\n".to_vec();
        for _ in 0..40 {for x in 0..80 {ppm.extend_from_slice(if x<40{&[0x22,0x88,0x44]}else{&[0x22,0x44,0x88]});}}
        std::fs::write(files.0.join("Original.ppm"),ppm).unwrap();
        let path=files.write("positioned-images.html",r#"<!doctype html><html><head><title>Positioned images</title><style>html,body{margin:0;background:white}header{height:30px}section{position:relative;height:100px}img,input{position:absolute;left:0;top:0;display:block;padding:0;border:0;margin:0;background:white;image-rendering:pixelated}#photo{max-height:20%}#enlarged{min-height:80%}#action{height:100px;max-height:25%}.roomy #photo{max-height:40%}button{width:100px;height:25px;margin:0;padding:0;border:0}</style></head><body><header><button id=reference onclick="document.title='Reference activated'">Continue</button></header><section id=box><a id=photolink href='#anchor' onclick="document.title='Image link activated';event.preventDefault()"><img id=photo src=Original.ppm alt='Photograph'></a></section><section><img id=enlarged src=Original.ppm alt='Large photograph'></section><section><input type=image id=action src=Original.ppm alt='Continue image' onclick="document.title='Image activated'"></section><footer id=anchor style='height:600px'></footer></body></html>"#);
        let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&path);
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);
        while app.is_loading()&&std::time::Instant::now()<deadline{app.poll_load();std::thread::sleep(std::time::Duration::from_millis(1));}
        assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
        let nodes=["photo","enlarged","action","reference","photolink"].map(|id|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap());
        assert!(nodes[..3].iter().all(|n|app.images.contains_key(n)),"all original images decoded");
        let originals:Vec<_>=nodes[..3].iter().map(|n|{let b=&app.images[n];assert_eq!((b.width,b.height),(80,40));b.pixels.clone()}).collect();
        let dimensions:Vec<_>=nodes[..3].iter().map(|&n|{let r=app.page.border_rects[n].unwrap();(r.width,r.height)}).collect();println!("positioned decoded App observed dimensions={dimensions:?}");
        app.pointer_down(10,app.content_top()+5,false);app.pointer_up(10,app.content_top()+5);assert_eq!(app.document.title,"Reference activated");
        let first=app.draw();assert_eq!(first.pixels[(app.content_top()+35) as usize*first.width+5],0x228844,"positive decoded pixels over white background");
        let mut samples=Vec::new();for _ in 0..7{let start=std::time::Instant::now();for _ in 0..10{let frame=std::hint::black_box(app.draw());assert_eq!(frame.pixels,first.pixels);}samples.push(start.elapsed().as_micros());}samples.sort_unstable();println!("positioned decoded App: median_us_per_10_draws={} samples={samples:?}",samples[3]);
        assert_eq!(dimensions,vec![(40,20),(160,80),(50,25)],"positioned decoded intrinsic constraints before automatic-axis derivation");
        for (width,height) in [(640,480),(480,600)] {app.resize(width,height);for scroll in [0,60] {app.set_scroll(scroll);assert_eq!(app.scroll,scroll);let frame=app.draw();
            for (i,&n) in nodes[..3].iter().enumerate() {let r=app.page.border_rects[n].unwrap();assert_eq!((r.width,r.height),dimensions[i]);let y=r.y+5;if y<scroll{continue;}let row=(app.content_top()+y-scroll) as usize;
                assert_eq!(frame.pixels[row*frame.width+(r.width/4) as usize],0x228844);assert_eq!(frame.pixels[row*frame.width+(r.width*3/4) as usize],0x224488,"right image half");assert_eq!(frame.pixels[row*frame.width+r.width as usize],0xffffff,"exclusive image edge");
                if i==2{assert_eq!(app.page.control_at(r.x+10,y),Some(n));assert_eq!(app.image_point_at(n,r.x+10,app.content_top()+y-scroll),Some((10,5)));}
            }
        }}
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.getElementById('box').className='roomy';");assert_eq!(outcome.errors,0);app.reflow();app.set_scroll(20);
        let r=app.page.border_rects[nodes[0]].unwrap();assert_eq!((r.width,r.height),(80,40));let frame=app.draw();let y=app.content_top()+r.y+5-app.scroll;assert_eq!(frame.pixels[y as usize*frame.width+60],0x224488);assert_eq!(app.page.link_at(10,r.y+5),Some("#anchor"));
        let (_,hit)=app.primary_anchor_down(10,y,false);assert!(hit.is_some());let (_,default)=app.release_anchor_pointer(hit,10,y,false,crate::scripting::AnchorMouseInput::default());assert!(matches!(default,Some(crate::app::anchor::AnchorDefault::Cancelled)));assert_eq!(app.document.title,"Image link activated");
        let c=app.page.controls.iter().find(|c|c.node==nodes[2]).unwrap();let (x,y)=(c.x+10,app.content_top()+c.y+5-app.scroll);assert_eq!(app.image_point_at(nodes[2],x,y),Some((10,5)));app.pointer_down(x,y,false);app.pointer_up(x,y);assert_eq!(app.document.title,"Image activated","actual positioned resized/scrolled image action");
        for (i,n) in nodes[..3].iter().enumerate(){let b=&app.images[n];assert_eq!((b.width,b.height),(80,40));assert_eq!(b.pixels,originals[i],"CSS sizing preserves decoded resource pixels");}
    }

    #[test]
    fn responsive_density_and_object_fit_reach_layout_paint_links_and_image_controls() {
        let files = Fixture::new();
        let picture="data:image/x-portable-pixmap,P3%204%202%20255%20255%200%200%200%20255%200%200%200%20255%20255%20255%20255%200%200%200%20255%20255%200%20255%200%20255%200%20255%20255";
        let path=files.write("presentation.html",&format!("<title>Image presentation</title><body style='margin:0;background:#123456;image-rendering:crisp-edges'><a href=next.html><img id=contained src='{picture}' style='display:block;width:4px;height:4px;object-fit:contain;object-position:left bottom'></a><img id=density srcset='{picture} 2x' style='display:block'><form action=next.html><input id=button type=image src='{picture}' style='display:block;width:4px;height:4px;border:0;padding:0;object-fit:cover;object-position:left top'></form>"));
        files.write("next.html", "<title>Image link reached</title>");
        let mut app = App::new();
        app.open(&path);
        assert!(!app.failed, "{}", app.status);
        let node = |id| {
            app.document
                .nodes
                .iter()
                .enumerate()
                .find(|(n, _)| app.document.attr(*n, "id") == Some(id))
                .unwrap()
                .0
        };
        let (contained, density, button) = (node("contained"), node("density"), node("button"));
        let rect = |node| {
            app.page
                .items
                .iter()
                .find_map(|item| match item {
                    PaintItem::Image {
                        node: n,
                        x,
                        y,
                        width,
                        height,
                        ..
                    } if *n == node => Some((*x, *y, *width, *height)),
                    _ => None,
                })
                .unwrap()
        };
        let (x, y, w, h) = rect(contained);
        assert_eq!((w, h), (4, 4));
        let (_, _, w, h) = rect(density);
        assert_eq!((w, h), (2, 1));
        assert_eq!(app.images[&density].width, 4);
        let canvas = app.draw();
        let top = app.content_top();
        let pixel = |x: i32, y: i32| canvas.pixels[(y + top) as usize * canvas.width + x as usize];
        assert_eq!(pixel(x, y), 0x123456);
        assert_eq!(pixel(x, y + 2), 0xff0000);
        assert_eq!(pixel(x + 3, y + 3), 0x00ffff);
        let control = app.page.controls.iter().find(|c| c.node == button).unwrap();
        let image = control.image.as_ref().unwrap();
        assert_eq!(pixel(control.x + image.x, control.y + image.y), 0xff0000);
        assert_eq!(
            pixel(control.x + image.x + 3, control.y + image.y),
            0x00ff00
        );
        // Transparent padding inside the image box remains part of its link.
        assert!(app.wants_hand(x, y + top));
        app.pointer_down(x, y + top, false);
        app.pointer_up(x, y + top);
        assert_eq!(app.document.title, "Image link reached");
    }

    #[test]
    fn extreme_valid_image_densities_are_bounded_before_layout() {
        let bitmap = Arc::new(Bitmap {
            width: 4,
            height: 2,
            pixels: vec![0; 8],
        });
        let images = HashMap::from([
            (1, bitmap.clone()),
            (2, bitmap.clone()),
            (3, bitmap.clone()),
            (4, bitmap),
        ]);
        let sizes = natural_image_sizes(
            &images,
            &HashMap::from([
                (1, 0.0),
                (2, f64::INFINITY),
                (3, 2.0),
                (4, f64::MIN_POSITIVE),
            ]),
        );
        assert_eq!(sizes[&1], (32768, 16384));
        assert_eq!(sizes[&2], (0, 0));
        assert_eq!(sizes[&3], (2, 1));
        assert_eq!(sizes[&4], (32768, 16384));
    }

    #[test]
    fn overflow_clipping_matches_painted_pixels_and_pointer_navigation() {
        let files = Fixture::new();
        let path = files.write("clipped.html", "<title>Clipping</title><body style='margin:0'><div style='width:30px;height:20px;overflow:hidden'><a href=next.html style='display:block;width:100px;height:100px;background:red'></a></div></body>");
        files.write("next.html", "<title>Visible link</title>");
        let mut app = App::new();
        app.open(&path);
        let canvas = app.draw();
        let top = app.content_top();
        let pixel = |x: i32, y: i32| canvas.pixels[y as usize * canvas.width + x as usize];
        assert_eq!(pixel(2, top + 2), 0xff0000);
        assert_eq!(pixel(29, top + 19), 0xff0000);
        assert_eq!(pixel(30, top + 2), 0xffffff);
        assert_eq!(pixel(2, top + 20), 0xffffff);
        assert_eq!(
            pixel(0, 0),
            app.browser_palette().chrome,
            "document clip must not affect browser chrome"
        );
        assert!(app.wants_hand(2, top + 2));
        assert!(!app.wants_hand(35, top + 2));
        app.pointer_down(35, top + 2, false);
        app.pointer_up(35, top + 2);
        assert_eq!(app.document.title, "Clipping");
        app.pointer_down(2, top + 2, false);
        app.pointer_up(2, top + 2);
        assert_eq!(app.document.title, "Visible link");
    }
    #[test]
    fn scripted_overflow_clips_pixels_and_hit_targets_and_can_be_removed() {
        let files=Fixture::new();
        let path=files.write("script-clip.html","<body style='margin:0'><div id=p style='width:30px;height:20px'><a href=next.html style='display:block;width:100px;height:100px;background:red'></a></div><script>var p=document.getElementById('p');p.style.overflow='hidden';if(p.style.getPropertyValue('overflow')!=='hidden')throw 'declaration';</script>");
        files.write("next.html","<title>Next</title>");
        let mut app=App::new();app.set_javascript_enabled(true);app.open(&path);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
        let top=app.content_top();let canvas=app.draw();
        assert_eq!(canvas.pixels[(top+2) as usize*canvas.width+35],0xffffff);
        assert!(app.wants_hand(2,top+2));assert!(!app.wants_hand(35,top+2));
        let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"if(p.style.removeProperty('overflow')!=='hidden')throw 'old value';");
        assert_eq!(result.errors,0);app.reflow();
        let canvas=app.draw();assert_eq!(canvas.pixels[(top+2) as usize*canvas.width+35],0xff0000);assert!(app.wants_hand(35,top+2));
    }
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "chezcat-app-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        fn write(&self, name: &str, content: &str) -> PathBuf {
            let p = self.0.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, content).unwrap();
            p
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct LiveSite {
        url: String,
        requests: Arc<Mutex<Vec<String>>>,
        headers: Arc<Mutex<Vec<String>>>,
        stop: Arc<std::sync::atomic::AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }
    impl LiveSite {
        fn new() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let port = listener.local_addr().unwrap().port();
            let requests = Arc::new(Mutex::new(Vec::new()));
            let seen = requests.clone();
            let headers = Arc::new(Mutex::new(Vec::new()));
            let seen_headers = headers.clone();
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let ending = stop.clone();
            let thread = std::thread::spawn(move || {
                let mut clients = Vec::new();
                while !ending.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            // Accepted Winsock sockets inherit the polling listener mode.
                            stream.set_nonblocking(false).unwrap();
                            let seen = seen.clone();
                            let seen_headers = seen_headers.clone();
                            clients.push(std::thread::spawn(move || {
                                stream.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
                                let mut request = Vec::new(); let mut byte = [0u8; 1];
                                while request.len() < 8192 && !request.ends_with(b"\r\n\r\n") {
                                    if stream.read(&mut byte).unwrap_or(0) == 0 { return; } request.push(byte[0]);
                                }
                                let text = String::from_utf8(request).unwrap();
                                let path = text.split_whitespace().nth(1).unwrap_or("/").to_owned();
                                seen.lock().unwrap().push(path.clone());
                                seen_headers.lock().unwrap().push(text);
                                let mut extra = String::new(); let mut mime = "text/html;charset=utf-8"; let mut status = 200;
                                let body = match path.as_str() {
                                    "/redirect" => { status = 302; extra = "Location: /doc#target\r\n".to_owned(); String::new() }
                                    "/location-redirect" => { status = 302; extra = "Location: /location-page?q=%23#target\r\n".to_owned(); String::new() }
                                    path if path.starts_with("/location-page") => "<html><head><base href='/assets/'></head><body><button id=read type=button>Read</button><p id=target>Target</p><script>var saved=location,stringify=location.toString;function readURL(){if(saved!==window.location || saved!==document.location || stringify!==location.toString)throw Error('location identity');if(document.URL!==saved.href || document.documentURI!==saved.href)throw Error('document URL');document.title=stringify.call(saved);}readURL();document.getElementById('read').onclick=readURL;</script></body></html>".to_owned(),
                                    "/doc" => format!("<title>Network page</title><base href='/assets/'><link rel=stylesheet href=style.css><img src=pixel.ppm><img src='http://localhost:{port}/blocked'><img src='file:///blocked'><p>Start</p>{}<p id=target>Target</p>{}", "<p>Before</p>".repeat(20), "<p>After</p>".repeat(20)),
                                    "/assets/style.css" => { mime = "text/css"; "p{color:#123456}".to_owned() }
                                    "/assets/pixel.ppm" => { mime = "image/x-portable-pixmap"; "P3\n1 1\n255\n255 0 0\n".to_owned() }
                                    "/slow" | "/slow2" => { std::thread::sleep(std::time::Duration::from_millis(600)); "<title>Stale slow page</title><p>Slow</p>".to_owned() }
                                    "/empty" => { status = 204; String::new() }
                                    "/reset" => { status = 205; String::new() }
                                    "/unknown-type" => { mime = "application/x-unknown"; "data".to_owned() }
                                    "/initial-viewport" => concat!(
                                        "<!doctype html><style>body{margin:0}#probe{display:block;width:40px;height:20px;background:#228844}",
                                        "@media (min-width:700px){#probe{width:120px}}</style><a id=probe href=/next>Go</a>",
                                        "<input type=checkbox id=option checked>"
                                    ).to_owned(),
                                    "/resize-script" => concat!(
                                        "<!doctype html><style>body{margin:0}#probe.ready{display:block;width:40px;height:20px;background:#228844}",
                                        "@media (min-width:700px){#probe.ready{width:120px}}</style>",
                                        "<a id=probe href=/next>Go</a><script>document.getElementById('probe').className='ready';",
                                        "document.title='scripted resize';</script>"
                                    ).to_owned(),
                                    "/compat" => "<title>Compatibility controls</title><style>body{margin:0} .atomic{display:inline-block} .atomic button{display:block} .padded{display:inline-block;padding:12px} input{width:200px}</style><center><h1>Find something</h1><form action='/form'><table cellpadding=0 cellspacing=0><tr><td width='25%'></td><td align=center><input name=q value=seed></td><td width='25%'><a class=padded href='/fast'>Open</a></td></tr><tr><td></td><td align=center><span class=atomic><button name=go value=send>Search</button></span> <span class=atomic><button type=reset>Reset</button></span></td><td></td></tr></table></form></center>".to_owned(),
                                    path if path == "/form" || path.starts_with("/form?") => "<title>Live form</title><form action='/form' method=get><label for=q>Query</label><input id=q name=q value=hello required><input type=hidden name=source value=fixture><label><input type=checkbox name=details value=yes checked>Details</label><button name=go value=send>Submit</button><button type=reset>Reset</button></form>".to_owned(),
                                    _ => "<title>Next page</title><p>Fast</p>".to_owned(),
                                };
                                // An answer without content says nothing of its length.
                                let length = if status == 204 { String::new() } else { format!("Content-Length: {}\r\n", body.len()) };
                                let response = format!("HTTP/1.1 {status} Test\r\nContent-Type: {mime}\r\n{length}{extra}Connection: close\r\n\r\n{body}");
                                let _ = stream.write_all(response.as_bytes());
                            }));
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(std::time::Duration::from_millis(2))
                        }
                        Err(e) => panic!("Fixture accept failed: {e}"),
                    }
                }
                for client in clients {
                    client.join().unwrap();
                }
            });
            Self {
                url: format!("http://127.0.0.1:{port}"),
                requests,
                headers,
                stop,
                thread: Some(thread),
            }
        }
        fn wait_for_request(&self, path: &str) {
            let started = std::time::Instant::now();
            while !self.requests.lock().unwrap().iter().any(|r| r == path) {
                assert!(started.elapsed() < std::time::Duration::from_secs(3));
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
    }
    impl Drop for LiveSite {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(thread) = self.thread.take() {
                thread.join().unwrap();
            }
        }
    }

    #[test]
    fn command_line_files_preserve_literal_characters_and_use_the_working_directory() {
        let files = Fixture::new();
        let path = files.write(
            "folder # 100%/page.html",
            "<title>Literal filename</title><p>Local</p>",
        );
        let mut app = App::new();
        app.open_argument(path.as_os_str());
        assert!(!app.failed, "{}", app.status);
        assert_eq!(app.document.title, "Literal filename");
        app.use_home_file(path.clone());
        app.open_argument(std::ffi::OsStr::new("pages/second.html"));
        assert!(!app.failed, "{}", app.status);
        assert_eq!(
            app.location,
            navigation::explicit(Path::new("pages/second.html")).unwrap()
        );
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let name = std::ffi::OsString::from_vec(b"native-\xff.html".to_vec());
            let path = files.0.join(name);
            std::fs::write(&path, b"<title>Native filename</title>").unwrap();
            app.open_argument(path.as_os_str());
            assert!(!app.failed, "{}", app.status);
            assert_eq!(app.document.title, "Native filename");
        }
    }

    #[test]
    fn saved_activity_export_omits_address_payload_but_interactive_report_keeps_it() {
        let mut app = App::new();
        let (url, fragment) = crate::url::parse(
            "https://example.test/secret-PATH877?token=QUERY877#FRAG877").unwrap();
        app.location = navigation::Location { url: Some(url), path: None, root: None, fragment };
        app.events.push(format!("HTML/text loaded: {}", app.location.display()));
        let interactive = app.activity_report();
        assert!(interactive.contains("secret-PATH877"));
        assert!(interactive.contains("QUERY877"));
        let saved = app.activity_report_export();
        assert!(saved.contains("https://example.test/[path omitted]?[query omitted]#[fragment omitted]"));
        for marker in ["secret-PATH877", "QUERY877", "FRAG877"] {
            assert!(!saved.contains(marker), "{marker}: {saved}");
        }
        assert_eq!(app.location.display(),
            "https://example.test/secret-PATH877?token=QUERY877#FRAG877");
        let local = redact_activity_export_text(
            "TRUST FILE: C:\\private-ROOT877\\roots.pem (98 roots)\nDOCUMENT: file:///C:/private-ROOT877/secret-PATH877.html");
        assert!(!local.contains("private-ROOT877"));
        assert!(!local.contains("secret-PATH877"));
        assert!(local.contains("[local path omitted]"));
        assert!(saved.contains(app.trust.report_description()));
        let bracketed = redact_activity_export_text(
            "Resource https://[::1]:8443/(secret-PAREN877)?token=QUERY877#FRAG877");
        assert!(!bracketed.contains("secret-PAREN877"));
        assert!(!bracketed.contains("QUERY877"));
        assert!(bracketed.contains("https://[::1]:8443/[path omitted]"));
        assert_eq!(redact_activity_export_text("Comment //[not-ipv6]/keep"), "Comment //[not-ipv6]/keep");
        assert_eq!(redact_activity_export_text("metadata: available"), "metadata: available");
        assert!(!redact_activity_export_text("Source data:text/plain,secret-DATA877")
            .contains("secret-DATA877"));
    }


    #[test]
    fn saved_activity_export_redacts_uppercase_url_schemes() {
        let mut app = App::new();
        app.events.push("Upper HTTPS://example.test/private-UPPER967?token=QUERY967".into());
        app.events.push("Local FILE:///C:/private-FILE967/report.txt".into());
        app.events.push("Opaque DATA:text/plain,private-DATA967 BLOB:https://example.test/private-BLOB967".into());
        let interactive = app.activity_report();
        assert!(interactive.contains("private-UPPER967"));
        let saved = app.activity_report_export();
        for marker in ["private-UPPER967", "QUERY967", "private-FILE967", "private-DATA967", "private-BLOB967"] {
            assert!(!saved.contains(marker), "{marker}: {saved}");
        }
    }

    #[test]
    fn saved_activity_export_redacts_windows_unc_paths() {
        let mut app = App::new();
        app.events.push(r"Share \\server\private-UNC967\file.txt".into());
        assert!(app.activity_report().contains("private-UNC967"));
        let saved = app.activity_report_export();
        assert!(!saved.contains("private-UNC967"), "{saved}");
        assert!(saved.contains("[local path omitted]"));
    }

    #[test]
    fn saved_activity_export_redacts_unsupported_script_and_contact_addresses() {
        let mut app = App::new();
        app.events.push("Blocked JAVASCRIPT:private-CODE969 + private-TAIL969".into());
        app.events.push("Contact MAILTO:private-MAIL969@example.test".into());
        app.events.push("Call TEL:+1555-private-TEL969".into());
        let interactive = app.activity_report();
        for marker in ["private-CODE969", "private-TAIL969", "private-MAIL969", "private-TEL969"] {
            assert!(interactive.contains(marker));
        }
        let saved = app.activity_report_export();
        for marker in ["private-CODE969", "private-TAIL969", "private-MAIL969", "private-TEL969"] {
            assert!(!saved.contains(marker), "{marker}: {saved}");
        }
        assert!(saved.contains("Status:"));
    }

    #[test]
    fn saved_activity_export_redacts_other_network_address_forms() {
        let mut app = App::new();
        app.events.push("Socket WSS://media.example.test/live?token=private-WSS972".into());
        app.events.push("Socket ws://media.example.test/live?token=private-WS972".into());
        app.events.push("Transfer ftp://media.example.test/private-FTP972".into());
        app.events.push("Relative //media.example.test/private-REL972?token=one".into());
        app.events.push("IPv6 //[2001:db8::1]:8443/private-IPV6973?token=secret".into());
        let interactive = app.activity_report();
        let saved = app.activity_report_export();
        for marker in ["private-WSS972", "private-WS972", "private-FTP972", "private-REL972", "private-IPV6973"] {
            assert!(interactive.contains(marker), "{marker}: {interactive}");
            assert!(!saved.contains(marker), "{marker}: {saved}");
        }
        assert!(saved.contains("Status:"));
    }

    #[test]
    fn failed_navigation_keeps_the_page_and_exposes_the_attempt_in_resources() {
        let files = Fixture::new();
        let path = files.write(
            "page.html",
            "<title>Current page</title><p>Keep this page</p>",
        );
        let mut app = App::new();
        app.open(&path);
        let before = app.location.clone();
        app.open_address("https://127.0.0.1:9/");
        app.wait_for_load();
        assert!(app.failed);
        assert_eq!(app.location, before);
        assert_eq!(app.document.title, "Current page");
        assert_eq!(app.address.text(), before.display());
        let report = app.activity_report();
        assert!(report.starts_with(crate::http::USER_AGENT));
        assert!(report.contains("LAST FAILED NAVIGATION:"));
        assert!(report.contains("https://127.0.0.1:9/"));
        assert!(report.contains("Page title: Current page"));
        assert_eq!(app.location, before);
        assert!(matches!(app.view, View::Page));
        app.show_resources();
        let text = app
            .page
            .runs
            .iter()
            .map(|r| r.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(text.contains("LAST FAILED NAVIGATION:"), "{text}");
        assert!(text.contains("https://127.0.0.1:9/"), "{text}");
        assert!(text.contains("TRUST FILE:"), "{text}");
        app.show_resources();
        let missing = files.0.join("missing-page.html");
        app.open_argument(missing.as_os_str());
        assert!(app.failed);
        assert!(app.activity_report().contains("missing-page.html"));
        assert_eq!(app.location, before);
        assert_eq!(app.document.title, "Current page");
        app.open(&path);
        assert!(app.last_failed_navigation.is_none());
    }

    #[test]
    fn full_reload_shortcuts_refetch_assets_and_do_not_leak_to_normal_navigation() {
        let site = LiveSite::new();
        let mut app = App::new();
        app.open_address(&format!("{}/doc", site.url));
        app.wait_for_load();
        assert!(!app.failed, "{}", app.status);
        app.scroll_by(160);
        let scroll = app.scroll;
        let history = (app.history.len(), app.history_index);
        for (key, ctrl, shift, force) in [
            (0x74, true, false, true),
            (0x74, false, false, false),
            (0x52, true, true, true),
            (0x52, true, false, false),
        ] {
            let start = site.headers.lock().unwrap().len();
            app.key(key, ctrl, shift, false);
            assert!(app.is_loading());
            app.wait_for_load();
            assert!(!app.failed, "{}", app.status);
            assert_eq!((app.history.len(), app.history_index), history);
            assert_eq!(app.scroll, scroll);
            assert_eq!(
                app.events.iter().any(|e| e.starts_with("FULL RELOAD:")),
                force
            );
            let headers = site.headers.lock().unwrap();
            let requests = &headers[start..];
            assert_eq!(requests.len(), 3);
            let mut paths: Vec<_> = requests
                .iter()
                .map(|r| r.split_whitespace().nth(1).unwrap())
                .collect();
            // The page asks for its sheet while the picture loads.
            paths[1..].sort();
            assert_eq!(paths, ["/doc", "/assets/pixel.ppm", "/assets/style.css"]);
            for request in requests {
                assert_eq!(request.contains("\r\nCache-Control: no-cache\r\n"), force);
                assert_eq!(request.contains("\r\nPragma: no-cache\r\n"), force);
                assert!(
                    !request.contains("If-None-Match:") && !request.contains("If-Modified-Since:")
                );
            }
        }
        let start = site.headers.lock().unwrap().len();
        app.open_address(&format!("{}/fast", site.url));
        app.wait_for_load();
        assert!(!app.failed, "{}", app.status);
        assert!(!site.headers.lock().unwrap()[start].contains("Cache-Control:"));
    }

    #[test]
    fn full_reload_restarts_pending_redirects_and_preserves_history_semantics() {
        let site = LiveSite::new();
        let mut app = App::new();
        app.open_address(&format!("{}/redirect", site.url));
        app.key(0x74, true, false, false);
        assert_eq!(
            app.pending.as_ref().unwrap().mode,
            crate::http::FetchMode::FullReload
        );
        app.wait_for_load();
        assert!(!app.failed, "{}", app.status);
        assert_eq!(app.history.len(), 2);
        assert_eq!(app.history_index, 1);
        assert_eq!(app.location.fragment.as_deref(), Some("target"));
        let headers = site.headers.lock().unwrap();
        let mut full_paths: Vec<_> = headers
            .iter()
            .filter(|r| r.contains("\r\nCache-Control: no-cache\r\n"))
            .map(|r| r.split_whitespace().nth(1).unwrap())
            .collect();
        full_paths[2..].sort();
        assert_eq!(
            full_paths,
            [
                "/redirect",
                "/doc",
                "/assets/pixel.ppm",
                "/assets/style.css"
            ]
        );
    }

    #[test]
    fn centered_table_controls_remain_clickable_after_resize_zoom_and_find() {
        let site = LiveSite::new();
        let mut app = App::new();
        for (width, zoom) in [(920, 1.0), (480, 1.25)] {
            app.open_address(&format!("{}/compat", site.url));
            app.wait_for_load();
            assert!(!app.failed, "{}", app.status);
            app.resize(width, 650);
            app.set_zoom(zoom);
            app.search("Find something");
            assert_eq!(app.matches.len(), 1);
            app.key(0x1b, false, false, false);
            let query = *app
                .forms
                .controls
                .iter()
                .find(|(_, c)| c.name == "q")
                .unwrap()
                .0;
            let reset = *app
                .forms
                .controls
                .iter()
                .find(|(_, c)| c.kind == Kind::Reset)
                .unwrap()
                .0;
            let submit = *app
                .forms
                .controls
                .iter()
                .find(|(_, c)| c.name == "go")
                .unwrap()
                .0;
            for (node, text) in [
                (query, Some("edited")),
                (reset, None),
                (query, Some("layout + café")),
                (submit, None),
            ] {
                let field = app
                    .page
                    .controls
                    .iter()
                    .find(|c| c.node == node)
                    .unwrap()
                    .clone();
                let (x, y) = (field.x + 6, field.y + app.content_top() - app.scroll + 6);
                assert!(
                    (0..app.width).contains(&x)
                        && (app.content_top()..app.height - FOOT_HEIGHT).contains(&y)
                );
                app.pointer_down(x, y, false);
                app.pointer_up(x, y);
                if let Some(text) = text {
                    assert!(app.focus == Focus::Control(query));
                    app.key(0x41, true, false, false);
                    app.paste(text);
                    assert_eq!(app.forms.controls[&query].value.text(), text);
                } else if node == reset {
                    assert_eq!(app.forms.controls[&query].value.text(), "seed");
                }
            }
            app.wait_for_load();
            assert!(!app.failed, "{}", app.status);
            assert_eq!(app.document.title, "Live form");
            assert!(site
                .requests
                .lock()
                .unwrap()
                .iter()
                .any(|r| r == "/form?q=layout+%2B+caf%C3%A9&go=send"));
        }
    }

    #[test]
    fn live_form_edit_submit_and_same_url_resubmit_reach_the_server() {
        let site = LiveSite::new();
        let mut app = App::new();
        app.open_address(&format!("{}/form", site.url));
        app.wait_for_load();
        assert!(!app.failed, "{}", app.status);
        let node = *app
            .forms
            .controls
            .iter()
            .find(|(_, c)| c.name == "q")
            .unwrap()
            .0;
        let field = app
            .page
            .controls
            .iter()
            .find(|c| c.node == node)
            .unwrap()
            .clone();
        let (x, y) = (field.x + 10, field.y + app.content_top() + 8);
        app.pointer_down(x, y, false);
        app.pointer_up(x, y);
        app.key(0x41, true, false, false);
        app.paste("café +&");
        app.key(0x09, false, false, false);
        let checkbox = *app
            .forms
            .controls
            .iter()
            .find(|(_, c)| c.kind == Kind::Checkbox)
            .unwrap()
            .0;
        assert!(app.focus == Focus::Control(checkbox));
        app.key(0x20, false, false, false);
        assert!(!app.forms.controls[&checkbox].checked);
        app.key(0x09, false, true, false);
        assert!(app.focus == Focus::Control(node));
        app.key(0x0d, false, false, false);
        app.wait_for_load();
        assert!(!app.failed, "{}", app.status);
        assert!(site
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|r| r == "/form?q=caf%C3%A9+%2B%26&source=fixture&go=send"));
        assert_eq!(app.document.title, "Live form");
        // Recreate the same values. Explicit GET submission must fetch even if
        // the full URL equals the current document (fragment navigation does not).
        app.focus_control(node);
        app.key(0x41, true, false, false);
        app.paste("café +&");
        app.forms.toggle(checkbox);
        let before = site.requests.lock().unwrap().len();
        app.key(0x0d, false, false, false);
        app.wait_for_load();
        assert_eq!(site.requests.lock().unwrap().len(), before + 1);
    }

    #[test]
    fn form_labels_reset_readonly_clipboard_and_mouse_cancellation() {
        let fixture = Fixture::new();
        let file = fixture.write("form.html", "<form><input id=edit name=q value=seed maxlength=6><input id=ro name=r value=kept readonly><input name=skip disabled><label for=c>Choice</label><input id=c type=checkbox name=c><button type=reset>Reset</button></form>");
        let mut app = App::new();
        app.resize(900, 500);
        app.open(&file);
        let node = *app
            .forms
            .controls
            .iter()
            .find(|(_, c)| c.name == "q")
            .unwrap()
            .0;
        app.focus_control(node);
        app.key(0x41, true, false, false);
        let PlatformAction::Cut(text) = app.key(0x58, true, false, false) else {
            panic!("Cut action");
        };
        assert_eq!(app.forms.controls[&node].value.text(), "seed");
        app.cut_copied(&text);
        app.paste("é🦀abcd");
        assert_eq!(app.forms.controls[&node].value.text(), "é🦀abc");
        app.key(0x09, false, false, false);
        let readonly = *app
            .forms
            .controls
            .iter()
            .find(|(_, c)| c.name == "r")
            .unwrap()
            .0;
        assert!(app.focus == Focus::Control(readonly));
        app.key(0x41, true, false, false);
        assert!(matches!(
            app.key(0x58, true, false, false),
            PlatformAction::Copy(_)
        ));
        app.paste("overwrite");
        app.key(0x08, false, false, false);
        assert_eq!(app.forms.controls[&readonly].value.text(), "kept");
        let checkbox = *app
            .forms
            .controls
            .iter()
            .find(|(_, c)| c.kind == Kind::Checkbox)
            .unwrap()
            .0;
        let label = app.page.runs.iter().find(|r| r.text == "Choice").unwrap();
        let (x, y) = (label.x + 2, label.y + app.content_top() + 2);
        app.pointer_down(x, y, false);
        app.pointer_up(x, y);
        assert!(app.forms.controls[&checkbox].checked);
        let rect = app
            .page
            .controls
            .iter()
            .find(|c| c.node == checkbox)
            .unwrap()
            .clone();
        let (x, y) = (rect.x + 2, rect.y + app.content_top() + 2);
        app.pointer_down(x, y, false);
        app.pointer_up(800, 450);
        assert!(app.forms.controls[&checkbox].checked);
        let reset = *app
            .forms
            .controls
            .iter()
            .find(|(_, c)| c.kind == Kind::Reset)
            .unwrap()
            .0;
        app.activate_control(reset);
        assert_eq!(app.forms.controls[&node].value.text(), "seed");
        assert!(!app.forms.controls[&checkbox].checked);
        app.draw(); // Controls paint using the same live value/checked state.
    }

    #[test]
    fn live_http_redirect_base_assets_and_fragment_history() {
        let site = LiveSite::new();
        let mut app = App::new();
        app.resize(640, 420);
        app.open_address(&format!("{}/redirect", site.url));
        app.wait_for_load();
        assert!(!app.failed, "{}", app.status);
        assert_eq!(app.document.title, "Network page");
        assert_eq!(app.location.url.as_ref().unwrap().path, "/doc");
        assert_eq!(app.location.fragment.as_deref(), Some("target"));
        assert_eq!(app.base_location.url.as_ref().unwrap().path, "/assets/");
        assert_eq!(app.styles.len(), 1);
        assert_eq!(app.images.len(), 1);
        assert!(app.scroll > 0);
        assert_eq!(site.requests.lock().unwrap().len(), 4);
        assert!(app.events.iter().any(|e| e.contains("Cross-origin image requires an exact host in img-src.")), "{:?}", app.events);
        app.open_address(&format!("{}/doc#top", site.url));
        let request_count = site.requests.lock().unwrap().len();
        app.history_move(-1);
        assert!(!app.is_loading());
        assert_eq!(app.location.fragment.as_deref(), Some("target"));
        assert!(app.scroll > 0);
        assert_eq!(site.requests.lock().unwrap().len(), request_count);
        app.follow("../next");
        app.wait_for_load();
        assert_eq!(app.location.url.as_ref().unwrap().path, "/next");
        assert_eq!(app.document.title, "Next page");
    }

    #[test]
    fn script_location_uses_final_redirect_and_ignores_pending_or_failed_targets() {
        let site = LiveSite::new();
        let mut app = App::new();
        app.open_address(&format!("{}/location-redirect", site.url));
        app.wait_for_load();
        assert!(!app.failed, "{}", app.status);
        let original = format!("{}/location-page?q=%23#target", site.url);
        assert_eq!(app.location.display(), original);
        assert_eq!(
            app.document.title,
            original,
            "{}",
            app.scripting.as_ref().unwrap().report()
        );
        assert_eq!(app.base_location.url.as_ref().unwrap().path, "/assets/");
        let read = app
            .document
            .nodes
            .iter()
            .enumerate()
            .find_map(|(node, _)| (app.document.attr(node, "id") == Some("read")).then_some(node))
            .unwrap();
        let next = format!("{}/location-page?q=%23#next%20part", site.url);
        let requests = site.requests.lock().unwrap().len();
        app.open_address(&next);
        assert!(!app.is_loading());
        app.activate_control(read);
        assert_eq!(app.document.title, next);
        app.history_move(-1);
        app.activate_control(read);
        assert_eq!(app.document.title, original);
        app.history_move(1);
        app.activate_control(read);
        assert_eq!(app.document.title, next);
        assert_eq!(site.requests.lock().unwrap().len(), requests);
        app.open_address(&format!("{}/slow", site.url));
        assert!(app.is_loading());
        assert_ne!(app.address.text(), next);
        app.activate_control(read);
        assert_eq!(app.document.title, next);
        app.stop_loading();
        let access = app.resource_network.document_access(false).unwrap().unwrap();
        assert_eq!(access.generation, app.local_network_access.generation().unwrap(),
            "stopped provisional navigation must restore the retained page's network authority");
        // No content is no failure, and a type that cannot be shown is one.
        // The document keeps its address after both.
        app.open_address(&format!("{}/empty", site.url));
        app.wait_for_load();
        assert!(!app.failed, "{}", app.status);
        let access = app.resource_network.document_access(false).unwrap().unwrap();
        assert_eq!(access.generation, app.local_network_access.generation().unwrap(),
            "a navigation without a document must restore the retained page's network authority");
        app.activate_control(read);
        assert_eq!(app.document.title, next);
        app.open_address(&format!("{}/unknown-type", site.url));
        app.wait_for_load();
        assert!(app.failed);
        let access = app.resource_network.document_access(false).unwrap().unwrap();
        assert_eq!(access.generation, app.local_network_access.generation().unwrap(),
            "failed provisional navigation must restore the retained page's network authority");
        app.activate_control(read);
        assert_eq!(app.document.title, next);
        assert_eq!(app.location.display(), next);
        assert_eq!(
            app.scripting.as_ref().unwrap().error_count(),
            0,
            "{}",
            app.scripting.as_ref().unwrap().report()
        );
    }

    #[test]
    fn replacing_and_stopping_a_live_request_keep_stale_pages_out() {
        let site = LiveSite::new();
        let mut app = App::new();
        app.open_address(&format!("{}/slow", site.url));
        site.wait_for_request("/slow");
        app.open_address(&format!("{}/fast", site.url));
        app.wait_for_load();
        assert!(!app.failed, "{}", app.status);
        assert_eq!(app.document.title, "Next page");
        std::thread::sleep(std::time::Duration::from_millis(650));
        app.poll_load();
        assert_eq!(app.document.title, "Next page");
        app.open_address(&format!("{}/slow2", site.url));
        site.wait_for_request("/slow2");
        app.stop_loading();
        std::thread::sleep(std::time::Duration::from_millis(250));
        app.poll_load();
        assert!(!app.is_loading());
        assert_eq!(app.document.title, "Next page");
        assert_eq!(app.address.text(), app.location.display());
    }

    #[test]
    fn an_http_no_content_response_keeps_the_current_document() {
        let site = LiveSite::new();
        let mut app = App::new();
        let title = app.document.title.clone();
        for (path, status) in [("empty", "204"), ("reset", "205")] {
            app.open_address(&format!("{}/{path}", site.url));
            app.wait_for_load();
            assert!(!app.failed && app.last_failed_navigation.is_none(), "{}", app.status);
            assert!(app.status.contains(status), "{}", app.status);
            assert_eq!(app.document.title, title);
            assert_eq!(app.address.text(), app.location.display());
        }
    }

    #[test]
    fn navigation_history_scroll_reload_and_failed_load() {
        let f = Fixture::new();
        let a = f.write(
            "a.html",
            &format!(
                "<title>A</title><a href='b.html'>Next</a>{}<p id='target'>Target</p>{}",
                "<p>Before</p>".repeat(20),
                "<p>After</p>".repeat(20)
            ),
        );
        f.write("b.html", "<title>B</title><p>Second page</p>");
        let mut app = App::new();
        app.resize(640, 420);
        app.open(&a);
        app.scroll_by(120);
        app.follow("b.html");
        assert_eq!(app.document.title, "B");
        app.history_move(-1);
        assert_eq!(app.document.title, "A");
        assert_eq!(app.scroll, 120);
        app.follow("#target");
        assert!(app.scroll > 120);
        assert_eq!(app.history_index + 1, app.history.len());
        let title = app.document.title.clone();
        app.follow("https://example.com/");
        app.wait_for_load();
        assert!(app.failed);
        assert_eq!(app.document.title, title);
        f.write("a.html", "<title>Edited</title><p>Saved change</p>");
        app.reload();
        assert_eq!(app.document.title, "Edited");
        assert!(!app.failed);
        assert_eq!(app.scroll, 0);
    }

    #[test]
    fn local_assets_and_inert_content_use_the_selected_root() {
        let f = Fixture::new();
        f.write("outside.css", "p { color:red; }");
        f.write("site/style.css", "p { color:#123456; }");
        f.write("site/pixel.ppm", "P3\n1 1\n255\n255 40 20\n");
        let file = f.write("site/index.html", "<link rel='stylesheet' href='style.css'><link rel='stylesheet' href='../outside.css'><template><img src='absent.png'></template><p>Styled</p><img src='pixel.ppm'>");
        let mut app = App::new();
        app.open(&file);
        assert!(!app.failed);
        assert_eq!(app.styles.len(), 1);
        assert_eq!(app.images.len(), 1);
        assert_eq!(
            app.page
                .runs
                .iter()
                .find(|r| r.text == "Styled")
                .unwrap()
                .color,
            0x123456
        );
        assert!(app
            .events
            .iter()
            .any(|e| e.contains("outside.css") && e.contains("SKIPPED")));
        assert!(!app.events.iter().any(|e| e.contains("absent.png")));
    }

    #[test]
    fn address_editing_and_unicode_input_preserve_text() {
        let f = Fixture::new();
        let file = f.write("space page.html", "<title>Address</title><p>Opened</p>");
        let mut app = App::new();
        app.key(0x4c, true, false, false);
        app.paste(&file.display().to_string());
        app.key(0x0d, false, false, false);
        assert_eq!(app.document.title, "Address");
        app.key(0x4c, true, false, false);
        app.utf16_input(0xd83e);
        app.utf16_input(0xdd80);
        assert_eq!(app.address.text(), "🦀");
        app.text_input('é');
        assert_eq!(app.address.text(), "🦀é");
        app.key(0x41, true, false, false);
        match app.key(0x43, true, false, false) {
            PlatformAction::Copy(text) => assert_eq!(text, "🦀é"),
            _ => panic!("No clipboard action"),
        }
        app.key(0x1b, false, false, false);
        assert_eq!(app.address.text(), app.location.display());
    }

    #[test]
    fn find_reopens_and_closing_it_clamps_scroll() {
        let mut app = App::new();
        app.resize(640, 400);
        app.search("page");
        assert!(!app.matches.is_empty());
        let count = app.matches.len();
        app.key(0x1b, false, false, false);
        assert!(app.matches.is_empty());
        app.key(0x46, true, false, false);
        assert_eq!(app.matches.len(), count);
        app.scroll = app.max_scroll();
        app.pointer_down(app.width - 20, app.chrome_bottom() + 20, false);
        app.pointer_up(app.width - 20, app.chrome_bottom() + 20);
        assert!(!app.find_open);
        assert_eq!(app.scroll, app.max_scroll());
        app.show_source();
        assert!(app.page.runs.iter().any(|r| r.text.contains("doctype")));
        app.show_source();
        assert!(app.view == View::Page);
    }

    #[test]
    fn link_drag_and_capture_cancel_do_not_navigate() {
        let f = Fixture::new();
        let file = f.write(
            "a.html",
            "<title>A</title><a href='b.html'>Open next page</a>",
        );
        f.write("b.html", "<title>B</title><p>Second</p>");
        let mut app = App::new();
        app.open(&file);
        let run = &app.page.runs[0];
        let (x, y) = (run.x + 1, run.y + app.content_top() + 1);
        app.pointer_down(x, y, false);
        app.pointer_move(x + 20, y, true);
        app.pointer_up(x + 20, y);
        assert_eq!(app.document.title, "A");
        assert!(!app.selected_text().is_empty());
        app.pointer_down(x, y, false);
        app.pointer_cancel();
        app.pointer_up(x, y);
        assert_eq!(app.document.title, "A");
        app.pointer_down(x, y, false);
        app.pointer_up(x, y);
        assert_eq!(app.document.title, "B");
    }

    #[test]
    fn flex_reflow_keeps_editing_links_find_and_anchor_navigation_working() {
        let files = Fixture::new();
        let file = files.write("flex.html", &format!(
            "<title>Flex interactions</title><style>body{{margin:8px}}.row{{display:flex;flex-wrap:wrap;align-items:center;gap:16px}}.reverse{{flex-direction:row-reverse}}</style>\
            <div class='row reverse'><a href='next.html'>Open</a><span>Alpha</span><a href='#target'>Jump</a></div>\
            <form><div class=row><label for=q>Query</label><input id=q name=q value=seed size=10><button type=reset>Reset</button></div></form>\
            {}<div class='row reverse'><p id=target>Target</p><p>Neighbor</p></div>{}",
            "<p>Before</p>".repeat(20), "<p>After</p>".repeat(20)));
        files.write("next.html", "<title>Next flex page</title><p>Arrived</p>");
        let mut app = App::new();
        app.open(&file);
        let node = *app
            .forms
            .controls
            .iter()
            .find(|(_, c)| c.name == "q")
            .unwrap()
            .0;
        for (width, zoom) in [(900, 1.0), (460, 1.5)] {
            app.resize(width, 650);
            app.set_zoom(zoom);
            app.scroll = 0;
            let field = app
                .page
                .controls
                .iter()
                .find(|c| c.node == node)
                .unwrap()
                .clone();
            let (x, y) = (field.x + 8, field.y + app.content_top() + 8);
            app.pointer_down(x, y, false);
            app.pointer_up(x, y);
            assert!(app.focus == Focus::Control(node));
            app.key(0x41, true, false, false);
            app.paste("updated");
            assert_eq!(app.forms.controls[&node].value.text(), "updated");
            app.key(0x09, false, false, false);
            let reset = *app
                .forms
                .controls
                .iter()
                .find(|(_, c)| c.kind == Kind::Reset)
                .unwrap()
                .0;
            assert!(app.focus == Focus::Control(reset));
            let rect = app
                .page
                .controls
                .iter()
                .find(|c| c.node == reset)
                .unwrap()
                .clone();
            let (x, y) = (rect.x + 5, rect.y + app.content_top() - app.scroll + 5);
            app.pointer_down(x, y, false);
            app.pointer_up(x, y);
            assert_eq!(app.forms.controls[&node].value.text(), "seed");
            app.search("Alpha");
            assert_eq!(app.matches.len(), 1);
            app.selection = app.matches.first().copied();
            assert_eq!(app.selected_text(), "Alpha");
            app.key(0x1b, false, false, false);
        }
        app.scroll = 0;
        let jump = app.page.runs.iter().find(|r| r.text == "Jump").unwrap();
        let (x, y) = (jump.x + 2, jump.y + app.content_top() + 2);
        assert!(app.wants_hand(x, y));
        app.pointer_down(x, y, false);
        app.pointer_up(x, y);
        let target = app
            .page
            .anchors
            .iter()
            .find(|(name, _)| name == "target")
            .unwrap()
            .1;
        assert!(app.scroll > 0);
        assert!(
            (0..=16).contains(&(target - app.scroll)),
            "anchor should remain just below the viewport top"
        );
        let text = app.page.runs.iter().find(|r| r.text == "Target").unwrap();
        assert!(
            (text.y - target).abs() < 64,
            "moved anchor must follow its text"
        );
        app.scroll = 0;
        let link = app.page.runs.iter().find(|r| r.text == "Open").unwrap();
        let (x, y) = (link.x + 2, link.y + app.content_top() + 2);
        app.pointer_down(x, y, false);
        app.pointer_up(x, y);
        assert_eq!(app.document.title, "Next flex page");
    }

    #[test]
    fn positioned_controls_links_find_and_history_follow_the_visible_geometry() {
        let files = Fixture::new();
        let markup = format!(
            "<title>Positioned</title><style>body{{margin:16px}} .stage{{position:relative;height:160px}} .absolute{{position:absolute;left:30px;top:24px;width:180px;background:#ccefe0}} .pin{{position:fixed;right:8px;bottom:8px;width:240px;height:160px;background:#17394a;color:white}} .pin p{{margin:0}} </style><div class=stage><div class=absolute><a href='next.html'>Absolute</a></div></div><p>Before</p><div style='position:absolute;left:20px;top:200px'>Middle</div><p>After</p>{}<h2 id=target>Destination</h2>{}<div class=pin id=pin><p><a href='#target'>Pinned</a></p><form><input name=q value=original><button type=reset>Reset</button></form></div>",
            "<p>Normal document flow.</p>".repeat(25),
            "<p>More normal document flow.</p>".repeat(20),
        );
        let file = files.write("position.html", &markup);
        files.write(
            "next.html",
            "<title>Next positioned page</title><p>Arrived</p>",
        );
        let mut app = App::new();
        app.open(&file);
        app.resize(780, 620);
        let node = *app
            .forms
            .controls
            .iter()
            .find(|(_, c)| c.name == "q")
            .unwrap()
            .0;
        assert!(app.page.control_is_fixed(node));
        let pin_y =
            |app: &App| app.page.runs.iter().find(|r| r.text == "Pinned").unwrap().y - app.scroll;
        let initial_y = pin_y(&app);
        // Fixed positioning anchors the border box. Text can start below its
        // top edge because of font metrics and line leading.
        let assert_pin = |app: &App, bottom: i32, height: i32| {
            let pin = (0..app.document.nodes.len())
                .find(|&n| app.document.attr(n, "id") == Some("pin")).unwrap();
            let rect = app.page.border_rects[pin].unwrap();
            assert!(rect.fixed);
            assert_eq!(rect.y, app.viewport_height() - bottom - height);
            assert_eq!(rect.height, height);
            let glyph = app.page.runs.iter().find(|r| r.text == "Pinned").unwrap();
            let glyph_y = glyph.y - app.scroll;
            assert!(glyph_y >= rect.y && glyph_y + glyph.height() <= rect.y + rect.height);
        };
        assert_pin(&app, 8, 160);
        let document_height = app.page.height;
        for scroll in [300, 700, 0, 400] {
            app.set_scroll(scroll);
            assert_eq!(pin_y(&app), initial_y);
            assert_eq!(app.page.height, document_height);
            let rect = app.page.controls.iter().find(|r| r.node == node).unwrap();
            let (x, y) = (rect.x + 8, rect.y - app.scroll + app.content_top() + 8);
            app.pointer_down(x, y, false);
            app.pointer_up(x, y);
            assert!(app.focus == Focus::Control(node));
            assert_eq!(app.scroll, scroll);
            app.key(0x41, true, false, false);
            app.paste("updated");
            assert_eq!(app.forms.controls[&node].value.text(), "updated");
            let reset = app
                .forms
                .controls
                .iter()
                .find(|(_, c)| c.kind == Kind::Reset)
                .unwrap()
                .0;
            let rect = app.page.controls.iter().find(|r| r.node == *reset).unwrap();
            let (x, y) = (rect.x + 5, rect.y - app.scroll + app.content_top() + 5);
            app.pointer_down(x, y, false);
            app.pointer_up(x, y);
            assert_eq!(app.forms.controls[&node].value.text(), "original");
        }
        app.focus = Focus::Page;
        app.search("Pinned");
        assert_eq!(app.scroll, 400);
        assert_pin(&app, 8, 160);
        app.selection = app.matches.first().copied();
        assert_eq!(app.selected_text(), "Pinned");
        app.key(0x1b, false, false, false);
        assert_eq!(pin_y(&app), initial_y);
        app.follow("#pin");
        assert_eq!(
            app.scroll, 400,
            "an already visible fixed anchor must not scroll the document"
        );
        app.resize(780, 480);
        assert_pin(&app, 8, 160);
        app.set_zoom(1.5);
        assert_pin(&app, 12, 240);
        let link = app.page.runs.iter().find(|r| r.text == "Pinned").unwrap();
        let (x, y) = (link.x + 2, link.y - app.scroll + app.content_top() + 2);
        assert!(app.wants_hand(x, y));
        let point = app.point_at(x, y).unwrap();
        assert_eq!(app.page.runs[point.run].text, "Pinned");
        app.pointer_down(x, y, false);
        app.pointer_up(x, y);
        let target = app
            .page
            .anchors
            .iter()
            .find(|(id, _)| id == "target")
            .unwrap()
            .1;
        assert!((0..=16).contains(&(target - app.scroll)));
        app.set_scroll(0);
        let absolute = app.page.runs.iter().find(|r| r.text == "Absolute").unwrap();
        let (x, y) = (absolute.x + 2, absolute.y + app.content_top() + 2);
        app.pointer_down(x, y, false);
        app.pointer_up(x, y);
        assert_eq!(app.document.title, "Next positioned page");
        app.history_move(-1);
        assert_eq!(app.document.title, "Positioned");
        assert_eq!(app.scroll, 0);
        assert_pin(&app, 12, 240);
        let words: Vec<_> = app.page.runs.iter().map(|r| r.text.as_str()).collect();
        let before = words.iter().position(|&word| word == "Before").unwrap();
        let middle = words.iter().position(|&word| word == "Middle").unwrap();
        let after = words.iter().position(|&word| word == "After").unwrap();
        assert!(
            before < middle && middle < after,
            "copy/find order must remain source order"
        );
    }

    #[test]
    fn jpeg_assets_load_through_the_resource_loader_and_keep_image_links() {
        let files = Fixture::new();
        std::fs::write(
            files.0.join("baseline.jpg"),
            include_bytes!("../pages/images/jpeg-landscape.jpg"),
        )
        .unwrap();
        std::fs::write(
            files.0.join("progressive.jpg"),
            include_bytes!("../pages/images/jpeg-progressive.jpg"),
        )
        .unwrap();
        std::fs::write(
            files.0.join("oriented.jpg"),
            include_bytes!("../pages/images/jpeg-oriented.jpg"),
        )
        .unwrap();
        let file = files.write("jpeg.html", "<title>JPEGs</title><a href=next.html><img src=baseline.jpg width=350></a><img src=progressive.jpg width=350><img src=oriented.jpg>");
        files.write("next.html", "<title>JPEG link</title><p>Arrived</p>");
        let mut app = App::new();
        app.open(&file);
        assert_eq!(app.images.len(), 3);
        assert!(app
            .events
            .iter()
            .filter(|e| e.starts_with("IMAGE "))
            .all(|e| !e.contains("SKIPPED")));
        let oriented = app
            .document
            .nodes
            .iter()
            .enumerate()
            .find(|(i, _)| app.document.attr(*i, "src") == Some("oriented.jpg"))
            .unwrap()
            .0;
        assert_eq!(
            (app.images[&oriented].width, app.images[&oriented].height),
            (320, 180)
        );
        let (x, y) = app
            .page
            .items
            .iter()
            .find_map(|item| match item {
                PaintItem::Image { x, y, .. } => Some((*x + 10, *y + 10 + app.content_top())),
                _ => None,
            })
            .unwrap();
        assert!(app.wants_hand(x, y));
        app.pointer_down(x, y, false);
        app.pointer_up(x, y);
        assert_eq!(app.document.title, "JPEG link");
    }

    #[test]
    fn fine_wheel_zoom_and_resize_keep_scroll_bounded() {
        let mut app = App::new();
        app.resize(640, 400);
        for _ in 0..120 {
            app.wheel(-1, false);
        }
        assert_eq!(app.scroll, 72);
        app.scroll_by(i32::MAX);
        assert_eq!(app.scroll, app.max_scroll());
        app.set_zoom(3.0);
        assert!(app.scroll <= app.max_scroll());
        app.resize(1200, 800);
        assert!(app.scroll <= app.max_scroll());
        app.scroll_by(i32::MIN);
        assert_eq!(app.scroll, 0);
    }

    #[test]
    fn cut_waits_for_clipboard_success_and_empty_copy_is_a_noop() {
        let mut app = App::new();
        assert!(matches!(
            app.key(0x43, true, false, false),
            PlatformAction::None
        ));
        app.focus_address();
        app.address.set("Keep this");
        app.address.select_all();
        match app.key(0x58, true, false, false) {
            PlatformAction::Cut(text) => {
                assert_eq!(app.address.text(), "Keep this");
                app.cut_copied(&text);
                assert_eq!(app.address.text(), "");
            }
            _ => panic!("Expected deferred cut"),
        }
    }

    #[test]
    fn find_and_copy_reconstruct_wrapped_words_and_inline_styles() {
        let f = Fixture::new();
        let long = "abcdefghijklmnopqrstuvxyz".repeat(5);
        let path = f.write(
            "index.html",
            &format!(
                "<p>{}</p><p>to<strong style='font-size:32px'>get</strong>her again</p>",
                long
            ),
        );
        let mut app = App::new();
        app.open(&path);
        app.resize(280, 400);
        app.search(&long);
        assert_eq!(app.matches.len(), 1);
        app.selection = app.matches.first().copied();
        assert_eq!(app.selected_text(), long);
        app.search("together");
        assert_eq!(app.matches.len(), 1);
        app.selection = app.matches.first().copied();
        assert_eq!(app.selected_text(), "together");
    }
}

#[cfg(test)]
#[path="app_media_query_tests.rs"]
mod media_query_tests;

#[cfg(test)]
#[path="app_child_nodes_tests.rs"]
mod child_nodes_tests;

#[cfg(test)]
#[path="app_comment_tests.rs"]
mod comment_tests;

#[cfg(test)]
#[path = "app_select_fragment_tests.rs"]
mod select_fragment_tests;

#[cfg(test)]
#[path="app_rgba_border_tests.rs"]
mod rgba_border_tests;

#[cfg(test)]
#[path="app_css_background_tests.rs"]
mod css_background_tests;

#[cfg(test)]
#[path="app_css_color_tests.rs"]
mod css_color_tests;

#[cfg(test)]
#[path="app_css_font_size_tests.rs"]
mod css_font_size_tests;

#[cfg(test)]
#[path="app_native_padding_tests.rs"]
mod native_padding_tests;

#[cfg(test)]
#[path="app_native_padding_detail_tests.rs"]
mod native_padding_detail_tests;

#[cfg(test)]
#[path = "app_computed_custom_style_tests.rs"]
mod computed_custom_style_tests;

#[cfg(test)]
#[path = "app_overflow_axes_tests.rs"]
mod overflow_axes_tests;

#[cfg(test)]
#[path = "app_offset_parent_tests.rs"]
mod offset_parent_tests;

#[cfg(test)]
#[path = "app_offset_coordinate_tests.rs"]
mod offset_coordinate_tests;

#[cfg(test)]
#[path = "app_translate_transform_tests.rs"]
mod translate_transform_tests;

#[cfg(test)]
#[path = "app_scroll_offset_tests.rs"]
mod scroll_offset_tests;
#[cfg(test)]
#[path = "app_scroll_start_tests.rs"]
mod scroll_start_tests;

#[cfg(test)]
#[path = "app_computed_position_tests.rs"]
mod computed_position_tests;
#[cfg(test)]
#[path = "app_computed_opacity_tests.rs"]
mod computed_opacity_tests;
#[cfg(test)]
#[path = "app_opacity_paint_tests.rs"]
mod opacity_paint_tests;
#[cfg(test)]
#[path="app_stylesheet_cache_tests.rs"]
mod stylesheet_cache_tests;

#[cfg(test)]
#[path="app_element_sibling_tests.rs"]
mod element_sibling_tests;

#[cfg(test)]
#[path="app_document_fragment_tests.rs"]
mod document_fragment_tests;

#[cfg(test)]
#[path = "app_literal_prototype_tests.rs"]
mod literal_prototype_tests;

#[cfg(test)]
#[path = "app_string_concat_tests.rs"]
mod string_concat_tests;
#[cfg(test)]
#[path = "app_utf16_string_split_tests.rs"]
mod utf16_string_split_tests;
#[cfg(test)]
#[path = "app_string_last_index_utf16_tests.rs"]
mod string_last_index_utf16_tests;

#[cfg(test)]
#[path = "app_hidden_input_tests.rs"]
mod hidden_input_tests;

#[cfg(test)]
#[path = "app_css_supports_tests.rs"]
mod css_supports_tests;

#[cfg(test)]
#[path = "app_css_variable_tests.rs"]
mod css_variable_tests;

#[cfg(test)]
#[path = "app_css_radius_tests.rs"]
mod css_radius_tests;

#[cfg(test)]
#[path = "app_css_line_height_tests.rs"]
mod css_line_height_tests;

#[cfg(test)]
#[path = "app_css_root_selector_tests.rs"]
mod css_root_selector_tests;

#[cfg(test)]
#[path = "app_rounded_border_tests.rs"]
mod rounded_border_tests;

#[cfg(test)]
#[path = "app_background_clip_tests.rs"]
mod background_clip_tests;

#[cfg(test)]
#[path = "app_control_select_tests.rs"]
mod control_select_tests;
#[cfg(test)]
#[path = "app_text_input_tests.rs"]
mod text_input_tests;

#[cfg(test)]
#[path = "app_created_button_tests.rs"]
mod created_button_tests;

#[cfg(test)]
#[path="app_checkbox_move_tests.rs"]
mod checkbox_move_tests;
#[cfg(test)]
#[path = "app_input_checkedness_tests.rs"]
mod input_checkedness_tests;

#[cfg(test)]
#[path = "app_base_class_tests.rs"]
mod base_class_tests;
#[cfg(test)]
#[path = "app_derived_class_tests.rs"]
mod derived_class_tests;
#[cfg(test)]
#[path = "app_document_properties_tests.rs"]
mod document_properties_tests;

#[cfg(test)]
#[path = "app_range_tests.rs"]
mod range_tests;

#[cfg(test)]
#[path="app_xhr_tests.rs"]
mod xhr_tests;

#[cfg(test)]
#[path="app_animation_event_tests.rs"]
mod animation_event_tests;

#[cfg(test)]
#[path="app_iframe_sandbox_tests.rs"]
mod iframe_sandbox_tests;

#[cfg(test)]
#[path="app_wheel_event_tests.rs"]
mod wheel_event_tests;

#[cfg(test)]
#[path="app_nested_template_tests.rs"]
mod nested_template_tests;

#[cfg(test)]
#[path="app_error_event_tests.rs"]
mod error_event_tests;

#[cfg(test)]
#[path="app_inert_selector_tests.rs"]
mod inert_selector_tests;

#[cfg(test)]
#[path="app_passive_html_import_tests.rs"]
mod passive_html_import_tests;

#[cfg(test)]
#[path="app_native_control_import_tests.rs"]
mod native_control_import_tests;

#[cfg(test)]
#[path="app_style_import_tests.rs"]
mod style_import_tests;

#[cfg(test)]
#[path="app_template_main_import_tests.rs"]
mod template_main_import_tests;

#[cfg(test)]
#[path="app_dynamic_svg_tests.rs"]
mod dynamic_svg_tests;

#[cfg(test)]
#[path="app_inert_observation_tests.rs"]
mod inert_observation_tests;

#[cfg(test)]
#[path="app_content_observation_tests.rs"]
mod content_observation_tests;

#[cfg(test)]
#[path="app_attribute_notification_tests.rs"]
mod attribute_notification_tests;

#[cfg(test)]
#[path="app_style_slot_notification_tests.rs"]
mod style_slot_notification_tests;

#[cfg(test)]
#[path="app_transient_observation_tests.rs"]
mod transient_observation_tests;

#[cfg(test)]
#[path="app_placeholder_tests.rs"]
mod placeholder_tests;

#[cfg(test)]
#[path="app_layout_variable_tests.rs"]
mod layout_variable_tests;

#[cfg(test)]
#[path="app_computed_presentation_tests.rs"]
mod computed_presentation_tests;

#[cfg(test)]
#[path="app_sizing_math_tests.rs"]
mod sizing_math_tests;

#[cfg(test)]
#[path="app_viewport_sizing_tests.rs"]
mod viewport_sizing_tests;

#[cfg(test)]
#[path="app_css_text_tests.rs"]
mod css_text_tests;

#[cfg(test)]
#[path="app_inline_flex_tests.rs"]
mod inline_flex_tests;

#[cfg(test)]
#[path="app_structural_selector_tests.rs"]
mod structural_selector_tests;

#[cfg(test)]
#[path="app_native_focus_selector_tests.rs"]
mod native_focus_selector_tests;

#[cfg(test)]
#[path="app_native_hover_tests.rs"]
mod native_hover_tests;

#[path="app_native_hover.rs"]
mod native_hover;
#[path="app_formula_action.rs"]
mod formula_action;

#[cfg(test)]
#[path="app_visibility_hit_tests.rs"]
mod visibility_hit_tests;

#[cfg(test)]
#[path="app_stacking_tests.rs"]
mod stacking_tests;

#[cfg(test)]
#[path="app_p2_shell_package_tests.rs"]
mod p2_shell_package_tests;

#[cfg(test)]
#[path="app_html_reflector_tests.rs"]
mod html_reflector_tests;

#[cfg(test)]
#[path="app_aria_reflection_tests.rs"]
mod aria_reflection_tests;

#[cfg(test)]
#[path="app_inert_replace_tests.rs"]
mod inert_replace_tests;

#[cfg(test)]
#[path="app_replace_self_tests.rs"]
mod replacement_self_tests;

#[cfg(test)]
#[path="app_svg_geometry_tests.rs"]
mod svg_geometry_tests;

#[cfg(test)]
#[path="app_svg_cascade_paint_tests.rs"]
mod svg_cascade_paint_tests;

#[cfg(test)]
#[path="app_console_diagnostics_tests.rs"]
mod console_diagnostics_tests;

#[cfg(test)]
#[path="app_svg_shared_paint_tests.rs"]
mod svg_shared_paint_tests;

#[cfg(test)]
#[path="app_selected_component_tests.rs"]
mod selected_component_tests;

#[cfg(test)]
#[path="app_flat_behavior_tests.rs"]
mod flat_behavior_tests;

#[cfg(test)]
#[path="app_character_data_properties_tests.rs"]
mod character_data_properties_tests;

#[cfg(test)]
#[path="app_bigint_width_tests.rs"]
mod bigint_width_tests;

#[cfg(test)]
#[path="app_svg_author_properties_tests.rs"]
mod svg_author_properties_tests;

#[cfg(test)]
#[path="app_fragment_author_prototype_tests.rs"]
mod fragment_author_prototype_tests;

#[cfg(test)]
#[path="app_custom_host_content_tests.rs"]
mod custom_host_content_tests;

#[cfg(test)]
#[path="app_native_dom_string_tests.rs"]
mod native_dom_string_tests;

#[cfg(test)]
#[path="app_native_document_records_tests.rs"]
mod native_document_records_tests;

#[cfg(test)]
#[path="app_native_expanded_names_tests.rs"]
mod native_expanded_names_tests;

#[cfg(test)]
#[path="app_native_xml_document_tests.rs"]
mod native_xml_document_tests;

#[cfg(test)]
#[path="app_native_cdata_tests.rs"]
mod native_cdata_tests;

#[cfg(test)]
#[path="app_xml_doctype_adoption_tests.rs"]
mod xml_doctype_adoption_tests;

#[cfg(test)]
#[path="app_document_children_tests.rs"]
mod document_children_tests;

#[cfg(test)]
#[path="app_document_clone_tests.rs"]
mod document_clone_tests;

#[cfg(test)]
#[path="app_node_adoption_tests.rs"]
mod node_adoption_tests;

#[cfg(test)]
#[path="app_inert_direct_insertion_tests.rs"]
mod inert_direct_insertion_tests;

#[cfg(test)]
#[path="app_xml_factory_root_identity_tests.rs"]
mod xml_factory_root_identity_tests;

#[cfg(test)]
#[path="app_domparser_node_identity_tests.rs"]
mod domparser_node_identity_tests;

#[cfg(test)]
#[path="app_inert_attribute_factory_tests.rs"]
mod inert_attribute_factory_tests;

#[cfg(test)]
#[path="app_inert_attribute_attachment_tests.rs"]
mod inert_attribute_attachment_tests;

#[cfg(test)]
#[path="app_inert_foreign_attribute_tests.rs"]
mod inert_foreign_attribute_tests;

#[cfg(test)]
#[path="app_attribute_namespace_tests.rs"]
mod attribute_namespace_tests;

#[cfg(test)]
#[path="app_attribute_name_tests.rs"]
mod attribute_name_tests;

#[cfg(test)]
#[path="app_attribute_clone_tests.rs"]
mod attribute_clone_tests;

#[cfg(test)]
#[path="app_element_name_units_tests.rs"]
mod element_name_units_tests;

#[cfg(test)]
#[path="app_attribute_filter_units_tests.rs"]
mod attribute_filter_units_tests;

#[cfg(test)]
#[path="app_loaded_clone_snapshot_tests.rs"]
mod loaded_clone_snapshot_tests;

#[cfg(test)]
#[path="app_inert_document_import_tests.rs"]
mod inert_document_import_tests;

#[cfg(test)]
#[path="app_template_document_owner_tests.rs"]
mod template_document_owner_tests;

#[cfg(test)]
#[path="app_inert_template_import_tests.rs"]
mod inert_template_import_tests;

#[cfg(test)]
#[path="app_generic_document_tests.rs"]
mod generic_document_tests;

#[cfg(test)]
#[path="app_document_template_clone_tests.rs"]
mod document_template_clone_tests;

#[cfg(test)]
#[path="app_template_document_children_tests.rs"]
mod template_document_children_tests;

#[cfg(test)]
#[path="app_template_host_children_tests.rs"]
mod template_host_children_tests;

#[cfg(test)]
#[path="app_loaded_document_clone_tests.rs"]
mod loaded_document_clone_tests;

#[cfg(test)]
#[path="app_foreign_content_tests.rs"]
mod foreign_content_tests;
#[cfg(test)]
#[path="app_html_tree_tests.rs"]
mod html_tree_tests;
#[cfg(test)]
#[path="app_html_tokenizer_tests.rs"]
mod html_tokenizer_tests;

#[cfg(test)]
#[path="app_node_namespace_lookup_tests.rs"]
mod node_namespace_lookup_tests;

#[cfg(test)]
#[path="app_node_equality_tests.rs"]
mod node_equality_tests;

#[cfg(test)]
#[path="app_inert_position_tests.rs"]
mod inert_position_tests;

#[cfg(test)]
#[path="app_inert_attribute_units_tests.rs"]
mod inert_attribute_units_tests;

#[cfg(test)]
#[path="app_identifier_lookup_tests.rs"]
mod identifier_lookup_tests;

#[cfg(test)]
#[path="app_pi_domstring_validation_tests.rs"]
mod pi_domstring_validation_tests;

#[cfg(test)]
#[path="app_character_substring_tests.rs"]
mod character_substring_tests;

#[cfg(test)]
#[path="app_character_splice_tests.rs"]
mod character_splice_tests;

#[cfg(test)]
#[path="app_text_whole_tests.rs"]
mod text_whole_tests;

#[cfg(test)]
#[path="app_text_split_tests.rs"]
mod text_split_tests;

#[cfg(test)]
#[path="app_shared_normalize_tests.rs"]
mod shared_normalize_tests;

#[cfg(test)]
#[path = "app_string_index_utf16_tests.rs"]
mod string_index_utf16_tests;

#[cfg(test)]
#[path = "app_string_box_utf16_tests.rs"]
mod string_box_utf16_tests;

#[cfg(test)]
#[path = "app_reflect_own_keys_tests.rs"]
mod reflect_own_keys_tests;

#[cfg(test)]
#[path = "app_from_char_code_utf16_tests.rs"]
mod from_char_code_utf16_tests;

#[cfg(test)]
#[path = "app_character_position_tests.rs"]
mod character_position_tests;

#[cfg(test)]
#[path = "app_trim_utf16_tests.rs"]
mod trim_utf16_tests;

#[cfg(test)]
#[path = "app_token_list_exact_reads_tests.rs"]
mod token_list_exact_reads_tests;

#[cfg(test)]
#[path = "app_token_list_interface_tests.rs"]
mod token_list_interface_tests;

#[cfg(test)]
#[path="app_css_class_exact_tests.rs"]
mod css_class_exact_tests;

#[cfg(test)]
#[path="app_selector_ident_start_tests.rs"]
mod selector_ident_start_tests;

#[cfg(test)]
#[path="app_html_class_domstring_tests.rs"]
mod html_class_domstring_tests;

#[cfg(test)]
#[path="app_token_list_exact_mutation_tests.rs"]
mod token_list_exact_mutation_tests;

#[cfg(test)]
#[path="app_token_list_toggle_tests.rs"]
mod token_list_toggle_tests;

#[cfg(test)]
#[path="app_token_list_replace_tests.rs"]
mod token_list_replace_tests;

#[cfg(test)]
#[path="app_token_list_for_each_tests.rs"]
mod token_list_for_each_tests;

#[cfg(test)]
#[path="app_node_list_for_each_tests.rs"]
mod node_list_for_each_tests;

#[cfg(test)]
#[path="app_node_list_item_tests.rs"]
mod node_list_item_tests;

#[cfg(test)]
#[path="app_html_title_domstring_tests.rs"]
mod html_title_domstring_tests;

#[cfg(test)]
#[path="app_html_language_domstring_tests.rs"]
mod html_language_domstring_tests;

#[cfg(test)]
#[path="app_css_id_exact_tests.rs"]
mod css_id_exact_tests;

#[cfg(test)]
#[path="app_collection_named_exact_tests.rs"]
mod collection_named_exact_tests;

#[cfg(test)]
#[path="app_visual_id_exact_tests.rs"]
mod visual_id_exact_tests;

#[cfg(test)]
#[path="app_form_named_exact_tests.rs"]
mod form_named_exact_tests;

#[cfg(test)]
#[path="app_element_id_accessor_tests.rs"]
mod element_id_accessor_tests;

#[cfg(test)]
#[path="app_form_owner_id_exact_tests.rs"]
mod form_owner_id_exact_tests;

#[cfg(test)]
#[path="app_html_id_domstring_tests.rs"]
mod html_id_domstring_tests;

#[cfg(test)]
#[path="app_html_id_materialization_tests.rs"]
mod html_id_materialization_tests;

#[cfg(test)]
#[path="app_live_name_domstring_tests.rs"]
mod live_name_domstring_tests;

#[cfg(test)]
#[path="app_document_name_method_tests.rs"]
mod document_name_method_tests;

#[cfg(test)]
#[path="app_owned_name_list_tests.rs"]
mod owned_name_list_tests;

#[cfg(test)]
#[path="app_passive_name_domstring_tests.rs"]
mod passive_name_domstring_tests;

#[cfg(test)]
#[path="app_passive_name_materialization_tests.rs"]
mod passive_name_materialization_tests;

#[cfg(test)]
#[path="app_html_metadata_materialization_tests.rs"]
mod html_metadata_materialization_tests;

#[cfg(test)]
#[path="app_element_class_name_accessor_tests.rs"]
mod element_class_name_accessor_tests;

#[cfg(test)]
#[path="app_element_class_list_accessor_tests.rs"]
mod element_class_list_accessor_tests;

#[cfg(test)]
#[path="app_inert_html_class_list_tests.rs"]
mod inert_html_class_list_tests;

#[cfg(test)]
#[path="app_inert_element_properties_tests.rs"]
mod inert_element_properties_tests;

#[cfg(test)]
#[path="app_inert_foreign_class_list_tests.rs"]
mod inert_foreign_class_list_tests;

#[cfg(test)]
#[path="app_inert_reflection_namespace_tests.rs"]
mod inert_reflection_namespace_tests;

#[cfg(test)]
#[path="app_aria_domstring_reflection_tests.rs"]
mod aria_domstring_reflection_tests;

#[cfg(test)]
#[path="app_html_aria_domstring_tests.rs"]
mod html_aria_domstring_tests;

#[cfg(test)]
#[path="app_html_label_for_domstring_tests.rs"]
mod html_label_for_domstring_tests;

#[cfg(test)]
#[path="app_html_label_for_accessor_tests.rs"]
mod html_label_for_accessor_tests;

#[cfg(test)]
#[path="app_html_label_control_tests.rs"]
mod html_label_control_tests;

#[cfg(test)]
#[path="app_html_label_form_tests.rs"]
mod html_label_form_tests;

#[cfg(test)]
#[path="app_html_input_labels_tests.rs"]
mod html_input_labels_tests;

#[cfg(test)]
#[path="app_button_textarea_labels_tests.rs"]
mod button_textarea_labels_tests;

#[cfg(test)]
#[path="app_remaining_builtin_labels_tests.rs"]
mod remaining_builtin_labels_tests;

#[cfg(test)]
#[path="app_output_for_domstring_tests.rs"]
mod output_for_domstring_tests;

#[cfg(test)]
#[path="app_output_html_for_tests.rs"]
mod output_html_for_tests;

#[cfg(test)]
#[path="app_output_form_tests.rs"]
mod output_form_tests;

#[cfg(test)]
#[path="app_output_name_type_tests.rs"]
mod output_name_type_tests;

#[cfg(test)]
#[path="app_output_text_replacement_tests.rs"]
mod output_text_replacement_tests;

#[cfg(test)]
#[path="app_descendant_text_tests.rs"]
mod descendant_text_tests;

#[cfg(test)]
#[path="app_output_value_default_tests.rs"]
mod output_value_default_tests;

#[cfg(test)]
#[path="app_output_reset_tests.rs"]
mod output_reset_tests;

#[cfg(test)]
#[path="app_output_form_attribute_tests.rs"]
mod output_form_attribute_tests;

#[cfg(test)]
#[path="app_output_validation_tests.rs"]
mod output_validation_tests;

#[cfg(test)]
#[path="app_output_validity_state_tests.rs"]
mod output_validity_state_tests;

#[cfg(test)]
#[path="app_control_form_accessor_tests.rs"]
mod control_form_accessor_tests;

#[cfg(test)]
#[path="app_control_type_tests.rs"]
mod control_type_tests;

#[cfg(test)]
#[path="app_form_length_tests.rs"]
mod form_length_tests;

#[cfg(test)]
#[path="app_fieldset_metadata_tests.rs"]
mod fieldset_metadata_tests;

#[cfg(test)]
#[path="app_fieldset_name_tests.rs"]
mod fieldset_name_tests;

#[cfg(test)]
#[path="app_fieldset_disabled_tests.rs"]
mod fieldset_disabled_tests;

#[cfg(test)]
#[path="app_fieldset_validation_tests.rs"]
mod fieldset_validation_tests;

#[cfg(test)]
#[path="app_fieldset_validity_tests.rs"]
mod fieldset_validity_tests;

#[cfg(test)]
#[path="app_fieldset_form_attribute_tests.rs"]
mod fieldset_form_attribute_tests;

#[cfg(test)]
#[path="app_legend_form_tests.rs"]
mod legend_form_tests;

#[cfg(test)]
#[path="app_progress_numeric_tests.rs"]
mod progress_numeric_tests;

#[cfg(test)]
#[path="app_meter_numeric_tests.rs"]
mod meter_numeric_tests;

#[cfg(test)]
#[path="app_gauge_lifecycle_tests.rs"]
mod gauge_lifecycle_tests;

#[cfg(test)]
#[path="app_time_datetime_tests.rs"]
mod time_datetime_tests;

#[cfg(test)]
#[path="app_data_value_tests.rs"]
mod data_value_tests;

#[cfg(test)]
#[path="app_quote_interface_tests.rs"]
mod quote_interface_tests;

#[cfg(test)]
#[path="app_heading_interface_tests.rs"]
mod heading_interface_tests;

#[cfg(test)]
#[path="app_heading_align_tests.rs"]
mod heading_align_tests;

#[cfg(test)]
#[path="app_div_align_tests.rs"]
mod div_align_tests;

#[cfg(test)]
#[path="app_legend_align_tests.rs"]
mod legend_align_tests;

#[cfg(test)]
#[path="app_legend_inert_import_tests.rs"]
mod legend_inert_import_tests;

#[cfg(test)]
#[path="app_legend_native_copy_tests.rs"]
mod legend_native_copy_tests;

#[cfg(test)]
#[path="app_paragraph_align_tests.rs"]
mod paragraph_align_tests;

#[cfg(test)]
#[path="app_ul_type_tests.rs"]
mod ul_type_tests;

#[cfg(test)]
#[path="app_ul_compact_tests.rs"]
mod ul_compact_tests;

#[cfg(test)]
#[path="app_span_interface_tests.rs"]
mod span_interface_tests;

#[cfg(test)]
#[path="app_dl_compact_tests.rs"]
mod dl_compact_tests;

#[cfg(test)]
#[path="app_li_type_tests.rs"]
mod li_type_tests;

#[cfg(test)]
#[path="app_li_value_tests.rs"]
mod li_value_tests;

#[cfg(test)]
#[path="app_ol_type_tests.rs"]
mod ol_type_tests;

#[cfg(test)]
#[path="app_ol_reversed_tests.rs"]
mod ol_reversed_tests;

#[cfg(test)]
#[path="app_ol_start_tests.rs"]
mod ol_start_tests;

#[cfg(test)]
#[path="app_ol_compact_tests.rs"]
mod ol_compact_tests;

#[cfg(test)]
#[path="app_pre_width_tests.rs"]
mod pre_width_tests;

#[cfg(test)]
#[path="app_hr_align_tests.rs"]
mod hr_align_tests;

#[cfg(test)]
#[path="app_hr_color_tests.rs"]
mod hr_color_tests;

#[cfg(test)]
#[path="app_hr_no_shade_tests.rs"]
mod hr_no_shade_tests;

#[cfg(test)]
#[path="app_hr_size_tests.rs"]
mod hr_size_tests;

#[cfg(test)]
#[path="app_hr_width_tests.rs"]
mod hr_width_tests;

#[cfg(test)]
#[path="app_br_clear_tests.rs"]
mod br_clear_tests;

#[cfg(test)]
#[path="app_menu_compact_tests.rs"]
mod menu_compact_tests;

#[cfg(test)]
#[path="app_dir_compact_tests.rs"]
mod dir_compact_tests;

#[cfg(test)]
#[path="app_font_color_tests.rs"]
mod font_color_tests;

#[cfg(test)]
#[path="app_font_face_tests.rs"]
mod font_face_tests;

#[cfg(test)]
#[path="app_font_size_tests.rs"]
mod font_size_tests;

#[cfg(test)]
#[path="app_pre_alias_tests.rs"]
mod pre_alias_tests;

#[cfg(test)]
#[path="app_unknown_interface_tests.rs"]
mod unknown_interface_tests;

#[cfg(test)]
#[path="app_historical_html_tests.rs"]
mod historical_html_tests;

#[cfg(test)]
#[path="app_semantic_html_tests.rs"]
mod semantic_html_tests;

#[cfg(test)]
#[path="app_unknown_fallback_tests.rs"]
mod unknown_fallback_tests;

#[cfg(test)]
#[path="app_mod_datetime_tests.rs"]
mod mod_datetime_tests;

#[cfg(test)]
#[path="app_map_name_tests.rs"]
mod map_name_tests;

#[cfg(test)]
#[path="app_map_areas_tests.rs"]
mod map_areas_tests;

#[cfg(test)]
#[path="app_area_alt_tests.rs"]
mod area_alt_tests;

#[cfg(test)]
#[path="app_area_coords_tests.rs"]
mod area_coords_tests;

#[cfg(test)]
#[path="app_area_shape_tests.rs"]
mod area_shape_tests;

#[cfg(test)]
#[path="app_area_download_tests.rs"]
mod area_download_tests;

#[cfg(test)]
#[path="app_area_rel_tests.rs"]
mod area_rel_tests;

#[cfg(test)]
#[path="app_area_ping_tests.rs"]
mod area_ping_tests;

#[cfg(test)]
#[path="app_area_rel_list_tests.rs"]
mod area_rel_list_tests;

#[cfg(test)]
#[path="app_area_target_tests.rs"]
mod area_target_tests;

#[cfg(test)]
#[path="app_area_hreflang_tests.rs"]
mod area_hreflang_tests;

#[cfg(test)]
#[path="app_area_type_tests.rs"]
mod area_type_tests;

#[cfg(test)]
#[path="app_area_referrer_policy_tests.rs"]
mod area_referrer_policy_tests;

#[cfg(test)]
#[path="app_crypto_random_tests.rs"]
mod crypto_random_tests;

#[cfg(test)]
#[path="app_area_href_tests.rs"]
mod area_href_tests;

#[cfg(test)]
#[path="app_area_url_tests.rs"]
mod area_url_tests;

#[cfg(test)]
#[path="app_hyperlink_stringifier_tests.rs"]
mod hyperlink_stringifier_tests;

#[cfg(test)]
#[path="app_area_no_href_tests.rs"]
mod area_no_href_tests;

#[cfg(test)]
#[path="app_area_detached_copy_tests.rs"]
mod area_detached_copy_tests;

#[cfg(test)]
#[path="app_area_connection_tests.rs"]
mod area_connection_tests;

#[cfg(test)]
#[path="app_param_name_tests.rs"]
mod param_name_tests;

#[cfg(test)]
#[path="app_param_metadata_tests.rs"]
mod param_metadata_tests;

#[cfg(test)]
#[path="app_param_detached_copy_tests.rs"]
mod param_detached_copy_tests;

#[cfg(test)]
#[path="app_param_connection_tests.rs"]
mod param_connection_tests;

#[cfg(test)]
#[path="app_datalist_interface_tests.rs"]
mod datalist_interface_tests;

#[cfg(test)]
#[path="app_datalist_options_tests.rs"]
mod datalist_options_tests;

#[cfg(test)]
#[path="app_datalist_detached_copy_tests.rs"]
mod datalist_detached_copy_tests;

#[cfg(test)]
#[path="app_datalist_connection_tests.rs"]
mod datalist_connection_tests;

#[cfg(test)]
#[path="app_option_interface_tests.rs"]
mod option_interface_tests;

#[cfg(test)]
#[path="app_option_disabled_tests.rs"]
mod option_disabled_tests;

#[cfg(test)]
#[path="app_option_form_tests.rs"]
mod option_form_tests;

#[cfg(test)]
#[path="app_option_index_tests.rs"]
mod option_index_tests;

#[cfg(test)]
#[path="app_optgroup_interface_tests.rs"]
mod optgroup_interface_tests;

#[cfg(test)]
#[path="app_optgroup_disabled_tests.rs"]
mod optgroup_disabled_tests;

#[cfg(test)]
#[path="app_optgroup_label_tests.rs"]
mod optgroup_label_tests;

#[cfg(test)]
#[path="app_optgroup_detached_copy_tests.rs"]
mod optgroup_detached_copy_tests;

#[cfg(test)]
#[path="app_optgroup_connection_tests.rs"]
mod optgroup_connection_tests;

#[cfg(test)]
#[path="app_optgroup_fragment_tests.rs"]
mod optgroup_fragment_tests;

#[cfg(test)]
#[path="app_optgroup_adoption_tests.rs"]
mod optgroup_adoption_tests;

#[cfg(test)]
#[path="app_optgroup_content_tests.rs"]
mod optgroup_content_tests;

#[cfg(test)]
#[path="app_option_label_tests.rs"]
mod option_label_tests;

#[cfg(test)]
#[path="app_option_value_tests.rs"]
mod option_value_tests;

#[cfg(test)]
#[path="app_option_text_tests.rs"]
mod option_text_tests;

#[cfg(test)]
#[path="app_option_default_selected_tests.rs"]
mod app_option_default_selected_tests;

#[cfg(test)]
#[path="app_select_disabled_tests.rs"]
mod app_select_disabled_tests;

#[cfg(test)]
#[path="app_select_required_tests.rs"]
mod app_select_required_tests;

#[cfg(test)]
#[path="app_select_name_tests.rs"]
mod app_select_name_tests;

#[cfg(test)]
#[path="app_textarea_name_tests.rs"]
mod app_textarea_name_tests;

#[cfg(test)]
#[path="app_textarea_disabled_tests.rs"]
mod app_textarea_disabled_tests;

#[cfg(test)]
#[path="app_textarea_required_tests.rs"]
mod app_textarea_required_tests;

#[cfg(test)]
#[path="app_textarea_read_only_tests.rs"]
mod app_textarea_read_only_tests;

#[cfg(test)]
#[path="app_textarea_dimensions_tests.rs"]
mod app_textarea_dimensions_tests;

#[cfg(test)]
#[path="app_textarea_text_length_tests.rs"]
mod app_textarea_text_length_tests;

#[cfg(test)]
#[path="app_textarea_default_value_tests.rs"]
mod textarea_default_value_tests;

#[cfg(test)]
#[path="app_textarea_max_length_tests.rs"]
mod textarea_max_length_tests;

#[cfg(test)]
#[path="app_textarea_min_length_tests.rs"]
mod textarea_min_length_tests;

#[cfg(test)]
#[path = "app_word_tests.rs"]
mod word_tests;
#[cfg(test)]
#[path = "app_control_direction_tests.rs"]
mod control_direction_tests;

#[cfg(test)]
#[path="app_textarea_wrap_tests.rs"]
mod textarea_wrap_tests;

#[cfg(test)]
#[path="app_textarea_autocomplete_tests.rs"]
mod textarea_autocomplete_tests;

#[cfg(test)]
#[path="app_select_autocomplete_tests.rs"]
mod select_autocomplete_tests;

#[cfg(test)]
#[path="app_input_autocomplete_tests.rs"]
mod input_autocomplete_tests;

#[cfg(test)]
#[path="app_form_autocomplete_tests.rs"]
mod form_autocomplete_tests;

#[cfg(test)]
#[path="app_form_name_tests.rs"]
mod form_name_tests;

#[cfg(test)]
#[path="app_form_no_validate_tests.rs"]
mod form_no_validate_tests;

#[cfg(test)]
#[path="app_form_accept_charset_tests.rs"]
mod form_accept_charset_tests;

#[cfg(test)]
#[path="app_form_target_tests.rs"]
mod form_target_tests;

#[cfg(test)]
#[path="app_form_rel_tests.rs"]
mod form_rel_tests;

#[cfg(test)]
#[path="app_form_rel_list_tests.rs"]
mod form_rel_list_tests;

#[cfg(test)]
#[path="app_form_method_tests.rs"]
mod form_method_tests;

#[cfg(test)]
#[path="app_form_enctype_tests.rs"]
mod form_enctype_tests;

#[cfg(test)]
#[path="app_form_action_tests.rs"]
mod form_action_tests;

#[cfg(test)]
#[path="app_input_form_action_tests.rs"]
mod input_form_action_tests;

#[cfg(test)]
#[path="app_button_form_action_tests.rs"]
mod button_form_action_tests;

#[cfg(test)]
#[path="app_submitter_form_method_input_tests.rs"]
mod submitter_form_method_input_tests;

#[cfg(test)]
#[path="app_submitter_form_method_button_tests.rs"]
mod submitter_form_method_button_tests;

#[cfg(test)]
#[path="app_submitter_form_enctype_input_tests.rs"]
mod submitter_form_enctype_input_tests;

#[cfg(test)]
#[path="app_submitter_form_enctype_button_tests.rs"]
mod submitter_form_enctype_button_tests;

#[cfg(test)]
#[path="app_submitter_form_no_validate_input_tests.rs"]
mod submitter_form_no_validate_input_tests;

#[cfg(test)]
#[path="app_submitter_form_no_validate_button_tests.rs"]
mod submitter_form_no_validate_button_tests;

#[cfg(test)]
#[path="app_submitter_form_target_input_tests.rs"]
mod submitter_form_target_input_tests;

#[cfg(test)]
#[path="app_submitter_form_target_button_tests.rs"]
mod submitter_form_target_button_tests;

#[cfg(test)]
#[path="app_control_names_input_tests.rs"]
mod control_names_input_tests;

#[cfg(test)]
#[path="app_control_names_button_tests.rs"]
mod control_names_button_tests;

#[cfg(test)]
#[path="app_control_disabled_input_tests.rs"]
mod control_disabled_input_tests;

#[cfg(test)]
#[path="app_control_disabled_button_tests.rs"]
mod control_disabled_button_tests;

#[cfg(test)]
#[path="app_input_constraint_flags_tests.rs"]
mod input_constraint_flags_tests;

#[cfg(test)]
#[path="app_input_max_length_tests.rs"]
mod input_max_length_tests;

#[cfg(test)]
#[path="app_input_min_length_tests.rs"]
mod input_min_length_tests;

#[cfg(test)]
#[path="app_input_constraint_metadata_tests.rs"]
mod input_constraint_metadata_tests;

#[cfg(test)]
#[path="app_button_type_value_tests.rs"]
mod button_type_value_tests;

#[cfg(test)]
#[path="app_form_reset_tests.rs"]
mod form_reset_tests;

#[cfg(test)]
#[path="app_form_reset_output_tests.rs"]
mod form_reset_output_tests;

#[cfg(test)]
#[path="app_submit_event_tests.rs"]
mod submit_event_tests;

#[cfg(test)]
#[path="app_invalid_event_tests.rs"]
mod invalid_event_tests;

#[cfg(test)]
#[path="app_form_validation_tests.rs"]
mod form_validation_tests;

#[cfg(test)]
#[path="app_form_request_tests.rs"]
mod form_request_tests;

#[cfg(test)]
#[path="app_control_eligibility_tests.rs"]
mod control_eligibility_tests;

#[cfg(test)]
#[path="app_inert_control_eligibility_tests.rs"]
mod inert_control_eligibility_tests;

#[cfg(test)]
#[path="app_control_validation_tests.rs"]
mod control_validation_tests;

#[cfg(test)]
#[path="app_control_custom_validity_tests.rs"]
mod control_custom_validity_tests;

#[cfg(test)]
#[path="app_candidate_validity_tests.rs"]
mod candidate_validity_tests;

#[cfg(test)]
#[path="app_text_length_validation_tests.rs"]
mod text_length_validation_tests;

#[cfg(test)]
#[path="app_pattern_validation_tests.rs"]
mod pattern_validation_tests;

#[cfg(test)]
#[path="app_password_input_tests.rs"]
mod password_input_tests;

#[cfg(test)]
#[path="app_text_type_transition_tests.rs"]
mod text_type_transition_tests;

#[cfg(test)]
#[path="app_text_family_admission_tests.rs"]
mod text_family_admission_tests;

#[cfg(test)]
#[path="app_domparser_template_publication_tests.rs"]
mod domparser_template_publication_tests;

#[cfg(test)]
#[path="app_tree_walker_filter_tests.rs"]
mod tree_walker_filter_tests;

#[cfg(test)]
#[path="app_range_clone_contents_tests.rs"]
mod range_clone_contents_tests;

#[cfg(test)]
#[path="app_range_comparison_tests.rs"]
mod range_comparison_tests;

#[cfg(test)]
#[path="app_static_range_tests.rs"]
mod static_range_tests;

#[cfg(test)]
#[path="app_static_range_inert_tests.rs"]
mod static_range_inert_tests;

#[cfg(test)]
#[path="app_node_iterator_state_tests.rs"]
mod node_iterator_state_tests;

#[cfg(test)]
#[path="app_node_iterator_live_tests.rs"]
mod node_iterator_live_tests;

#[cfg(test)]
#[path="app_inert_traversal_factory_tests.rs"]
mod inert_traversal_factory_tests;

#[cfg(test)]
#[path="app_child_traversal_tests.rs"]
mod child_traversal_tests;

#[cfg(test)]
#[path="app_static_range_child_tests.rs"]
mod static_range_child_tests;

#[cfg(test)]
#[path="app_range_delete_tests.rs"]
mod range_delete_tests;

#[cfg(test)]
#[path="app_range_extract_tests.rs"]
mod range_extract_tests;

#[cfg(test)]
#[path="app_range_insert_tests.rs"]
mod range_insert_tests;

#[cfg(test)]
#[path="app_range_surround_tests.rs"]
mod range_surround_tests;

#[cfg(test)]
#[path="app_range_attr_tests.rs"]
mod range_attr_tests;

#[cfg(test)]
#[path="app_range_child_tests.rs"]
mod range_child_tests;

#[cfg(test)]
#[path="app_range_inert_tests.rs"]
mod range_inert_tests;

#[cfg(test)]
#[path="app_range_native_cloning_tests.rs"]
mod range_native_cloning_tests;

#[cfg(test)]
#[path="app_range_inert_deletion_tests.rs"]
mod range_inert_deletion_tests;

#[cfg(test)]
#[path="app_range_inert_extraction_tests.rs"]
mod range_inert_extraction_tests;

#[cfg(test)]
#[path="app_range_inert_wrapping_tests.rs"]
mod range_inert_wrapping_tests;

#[cfg(test)]
#[path="app_range_clone_realm_tests.rs"]
mod range_clone_realm_tests;

#[cfg(test)]
#[path="app_event_inert_paths_tests.rs"]
mod event_inert_paths_tests;

#[cfg(test)]
#[path="app_event_listener_signal_tests.rs"]
mod event_listener_signal_tests;

#[cfg(test)]
#[path="app_event_default_passive_tests.rs"]
mod event_default_passive_tests;

#[cfg(test)]
#[path="app_event_child_paths_tests.rs"]
mod event_child_paths_tests;

#[cfg(test)]
#[path="app_event_type_units_tests.rs"]
mod event_type_units_tests;

#[cfg(test)]
#[path="app_event_child_methods_tests.rs"]
mod event_child_methods_tests;

#[cfg(test)]
#[path="app_abort_signal_timeout_tests.rs"]
mod abort_signal_timeout_tests;

#[cfg(test)]
#[path="app_abort_signal_any_tests.rs"]
mod abort_signal_any_tests;

#[cfg(test)]
#[path="app_pi_pseudo_attributes_tests.rs"]
mod pi_pseudo_attributes_tests;

#[cfg(test)]
#[path="app_parent_node_variadic_tests.rs"]
mod parent_node_variadic_tests;

#[cfg(test)]
#[path="app_child_node_variadic_tests.rs"]
mod child_node_variadic_tests;

#[cfg(test)]
#[path="app_state_preserving_move_tests.rs"]
mod state_preserving_move_tests;

#[cfg(test)]
#[path="app_import_node_binding_order_tests.rs"]
mod import_node_binding_order_tests;

#[cfg(test)]
#[path="app_dataset_native_writes_tests.rs"]
mod dataset_native_writes_tests;

#[cfg(test)]
#[path="app_dataset_native_interface_tests.rs"]
mod dataset_native_interface_tests;

#[cfg(test)]
#[path="app_dataset_native_accessors_tests.rs"]
mod dataset_native_accessors_tests;

#[cfg(test)]
#[path="app_dataset_raw_named_read_tests.rs"]
mod dataset_raw_named_read_tests;

#[cfg(test)]
#[path="app_dataset_raw_inspection_tests.rs"]
mod dataset_raw_inspection_tests;

#[cfg(test)]
#[path="app_dataset_raw_deletion_tests.rs"]
mod dataset_raw_deletion_tests;

#[cfg(test)]
#[path="app_attribute_namespace_presence_tests.rs"]
mod attribute_namespace_presence_tests;

#[cfg(test)]
#[path="app_attribute_list_presence_tests.rs"]
mod attribute_list_presence_tests;

#[cfg(test)]
#[path="app_dom_implementation_feature_tests.rs"]
mod dom_implementation_feature_tests;

#[cfg(test)]
#[path="app_dataset_raw_assignment_tests.rs"]
mod dataset_raw_assignment_tests;

#[cfg(test)]
#[path="app_dataset_native_definitions_tests.rs"]
mod dataset_native_definitions_tests;

#[cfg(test)]
#[path="app_dataset_own_key_snapshot_tests.rs"]
mod dataset_own_key_snapshot_tests;

#[cfg(test)]
#[path="app_dataset_inherited_keys_tests.rs"]
mod dataset_inherited_keys_tests;

#[cfg(test)]
#[path="app_dataset_bulk_definitions_tests.rs"]
mod dataset_bulk_definitions_tests;

#[cfg(test)]
#[path="app_dataset_reflect_set_tests.rs"]
mod dataset_reflect_set_tests;

#[cfg(test)]
#[path="app_dataset_integrity_tests.rs"]
mod dataset_integrity_tests;

#[cfg(test)]
#[path="app_dataset_symbol_properties_tests.rs"]
mod dataset_symbol_properties_tests;

#[cfg(test)]
#[path="app_dataset_reflect_get_tests.rs"]
mod dataset_reflect_get_tests;

#[cfg(test)]
#[path="app_script_data_block_tree_tests.rs"]
mod script_data_block_tree_tests;

#[cfg(test)]
#[path="app_noscript_loader_context_tests.rs"]
mod noscript_loader_context_tests;

#[cfg(test)]
#[path="app_noscript_fragment_context_tests.rs"]
mod noscript_fragment_context_tests;

#[cfg(test)]
#[path = "app_noscript_host_retirement_tests.rs"]
mod app_noscript_host_retirement_tests;

#[cfg(test)]
#[path="app_noscript_host_clone_tests.rs"]
mod app_noscript_host_clone_tests;

#[cfg(test)]
#[path="app_noscript_inert_import_tests.rs"]
mod app_noscript_inert_import_tests;

#[cfg(test)]
#[path="app_noscript_text_content_tests.rs"]
mod app_noscript_text_content_tests;

#[cfg(test)]
#[path="app_noscript_character_data_tests.rs"]
mod app_noscript_character_data_tests;

#[cfg(test)]
#[path="app_noscript_inner_html_tests.rs"]
mod app_noscript_inner_html_tests;

#[cfg(test)]
#[path="app_noscript_text_algorithms_tests.rs"]
mod app_noscript_text_algorithms_tests;

#[cfg(test)]
#[path="app_noscript_text_children_tests.rs"]
mod app_noscript_text_children_tests;

#[cfg(test)]
#[path="app_noscript_text_fragments_tests.rs"]
mod app_noscript_text_fragments_tests;

#[cfg(test)]
#[path="app_replace_all_source_ancestry_tests.rs"]
mod app_replace_all_source_ancestry_tests;

#[cfg(test)]
#[path="app_noscript_replace_children_tests.rs"]
mod app_noscript_replace_children_tests;

#[cfg(test)]
#[path="app_noscript_variadic_text_tests.rs"]
mod app_noscript_variadic_text_tests;

#[cfg(test)]
#[path="app_noscript_text_move_before_tests.rs"]
mod app_noscript_text_move_before_tests;

#[cfg(test)]
#[path="app_noscript_text_ranges_tests.rs"]
mod app_noscript_text_ranges_tests;

#[cfg(test)]
#[path="app_select_hr_construction_tests.rs"]
mod app_select_hr_construction_tests;

#[cfg(test)]
#[path="app_range_contextual_fragment_tests.rs"]
mod app_range_contextual_fragment_tests;

#[cfg(test)]
#[path="app_range_fragment_controls_tests.rs"]
mod app_range_fragment_controls_tests;

#[cfg(test)]
#[path="app_range_fragment_passive_content_tests.rs"]
mod app_range_fragment_passive_content_tests;

#[cfg(test)]
#[path="app_range_fragment_buttons_tests.rs"]
mod app_range_fragment_buttons_tests;

#[cfg(test)]
#[path="app_range_fragment_raw_text_tests.rs"]
mod app_range_fragment_raw_text_tests;

#[cfg(test)]
#[path="app_range_fragment_rcdata_tests.rs"]
mod app_range_fragment_rcdata_tests;

#[cfg(test)]
#[path="app_noscript_inner_html_units_tests.rs"]
mod app_noscript_inner_html_units_tests;

#[cfg(test)]
#[path="app_textarea_inner_html_tests.rs"]
mod app_textarea_inner_html_tests;

#[cfg(test)]
#[path="app_title_inner_html_tests.rs"]
mod app_title_inner_html_tests;

#[cfg(test)]
#[path="app_inner_html_buttons_tests.rs"]
mod inner_html_buttons_tests;

#[cfg(test)]
#[path="app_formless_button_tests.rs"]
mod formless_button_tests;

#[cfg(test)]
#[path="app_svg_html_serialization_tests.rs"]
mod svg_html_serialization_tests;
#[cfg(test)]
#[path="app_template_html_serialization_tests.rs"]
mod app_template_html_serialization_tests;

#[cfg(test)]
#[path="app_template_parser_owner_tests.rs"]
mod app_template_parser_owner_tests;

#[cfg(test)]
#[path="app_relational_selector_tests.rs"]
mod relational_selector_tests;

#[cfg(test)]
#[path="app_email_url_input_tests.rs"]
mod email_url_input_tests;

#[cfg(test)]
mod tab_size_selection_tests {
 use super::*;
 #[test]
 fn tab_size_copy_and_find_keep_tabs_in_real_text_runs() {
  for (body,expected) in [("a\tb","a\tb"),("\ta\t","\ta\t"),("x<span style='display:inline-block'>\ta</span>","x\ta")] {
   let doc=crate::html::parse(&format!("<body style='white-space:pre;tab-size:19px'>{body}</body>"));
   let mut app=App::new();app.page=layout::build_viewport(&doc,400,480,1.0,&HashMap::new(),&HashMap::new());app.document=doc;
   let end=app.page.runs.len()-1;app.selection=Some(Selection{start:TextPoint{run:0,offset:0},end:TextPoint{run:end,offset:app.page.runs[end].text.chars().count()}});
   assert_eq!(app.selected_text(),expected,"{body}");
   if body == "a\tb" { app.search("ab");assert!(app.matches.is_empty());app.search("b");assert_eq!(app.matches.len(),1);app.selection=app.matches.first().copied();assert_eq!(app.selected_text(),"b"); }
  }
 }
}

#[cfg(test)]
mod tab_size_paint_tests {
 use super::*;
 #[test]
 fn tab_size_selected_underline_matches_actual_gap_including_zero() {
  for size in ["0","3px","19px"] {
   let doc=crate::html::parse(&format!("<body style='white-space:pre;tab-size:{size};text-decoration:underline'>a\tb</body>"));
   let page=layout::build_viewport(&doc,200,100,1.0,&HashMap::new(),&HashMap::new());let tab=page.runs.iter().find(|run|run.text=="\t").unwrap();
   let mut canvas=Canvas::new(200,100);canvas.pixels.fill(0xffffff);highlight_text(&mut canvas,tab,0,0,1);
   assert_eq!(canvas.pixels.iter().filter(|&&pixel|pixel==0x182b3b).count(),tab.width() as usize,"{size}");
   for x in tab.x..tab.x+tab.width() { assert_eq!(canvas.pixels[(tab.ascent()+2) as usize*200+x as usize],0x182b3b); }
  }
 }
}
