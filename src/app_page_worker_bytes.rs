//! The byte form of the messages between the window and a page, in test builds.
//! Each message that has one crosses as bytes there, so the tests of pages
//! show that nothing in it depends on memory that both sides share.
use super::*;
use crate::csp::ScriptInsertion;
use crate::html::MetaReferrerPolicy;
use crate::http::script_referrer::Policy;
use crate::http::{CorsSettingsMode, FetchMode, FormPostEncoding, Request, ScriptCredentials, ScriptMethod, ScriptOriginHeader, ScriptRedirect, ScriptRequest};
use crate::http::script_request::ScriptResponseKind;
use crate::app::{svg_animation::Layer, Focus, SelectPopup, Selection, TextPoint, View};
use crate::css::{Hover, MediaEnvironment};
use crate::image::{Animation, Bitmap};
use crate::javascript::ClassicErrorVisibility;
use crate::navigation::Location;
use crate::paint::ClipRect;
use crate::script_request_core::{Consumer, Failure, TargetScope, TransferNews};
use crate::scripting::{DynamicImage, Navigation as PageNavigation};
use crate::session_history::ScrollRestoration;
use crate::url::HttpUrl;
use crate::wire::{once, read_whole, wire, Broken, Input, Output, Pick, Wire};

wire!(struct PageKey { tab, document, generation });
wire!(struct Ticket { page_key, sequence });
wire!(struct Presentation<P> { ticket, value });
wire!(struct PageView<P> { page, base, history });
wire!(struct FragmentFocusRequest { location, entry_revision, node, focusable, previous_focus, dom_generation });
wire!(enum InspectorCommand { Evaluate(source), Clear });
wire!(struct HistoryCommit { target, controls, updated, fragment_target, moved });
wire!(struct InitialFragmentCommit { target, history, selection_entry_revision, moved });
wire!(enum ScriptHistoryResult { Noop, Reload(history), SameDocument(commit), CrossDocument(target, controls) });
wire!(enum Navigation { New, Replace, Reload, Traverse(target) });
wire!(struct KeyboardInput { down, target, key, code, ctrl, shift, alt, meta, repeat, location, key_code, caps_lock, num_lock, scroll_lock, alt_graph });
wire!(struct Outcome { prevented, layout_changed, errors });
wire!(enum IndicatedPart { Top, Element(node), Missing });
wire!(struct Location { path, url, fragment, root });
wire!(struct HttpUrl { secure, host, port, path, query });
wire!(enum ScrollRestoration { Auto, Manual });
wire!(enum Request { Get, Script { request, origin, origin_header }, FormPost { body, origin, encoding } });
wire!(struct ScriptRequest { method, headers, body });
wire!(enum ScriptMethod { Get, Head, Post, Put, Patch, Delete, Options, Extension(name) });
wire!(enum ScriptOriginHeader { Owner, Null });
wire!(enum FormPostEncoding { UrlEncoded, PlainText, Multipart(boundary) });

wire!(struct Script { node, source, label });
wire!(enum ClassicErrorVisibility { DiagnosticOnly, Report, Muted });
wire!(enum MetaReferrerPolicy { Parsed { node, policy }, Changed(policy) });
wire!(enum Policy { NoReferrer, NoReferrerWhenDowngrade, Origin, OriginWhenCrossOrigin, SameOrigin, StrictOrigin, StrictOriginWhenCrossOrigin, UnsafeUrl });
wire!(struct TransferNews { number, news });
wire!(enum Failure { Network(reason), Timeout, Storage });
wire!(enum ScriptResponseKind { Basic, Cors, Opaque, OpaqueRedirect });
wire!(enum Consumer { XmlHttpRequest, Fetch });
wire!(enum TargetScope { Cors, NoCors, SameOrigin });
wire!(enum ScriptCredentials { Omit, SameOrigin, Include });
wire!(enum ScriptRedirect { Follow, Error, Manual });
wire!(enum FetchMode { Normal, NoStore, FullReload });
wire!(enum CorsSettingsMode { NoCors, Anonymous, UseCredentials });
wire!(struct ImageKey { address, cors });
wire!(enum ScriptInsertion { Parser, Created });
use crate::http::image_request::{ImageKey, ImageMarks, Priority};
wire!(enum Priority { Low, Auto, High });
wire!(struct ImageMarks { cors, referrer, priority });
wire!(struct DynamicImage { marks, node, generation, source, density, base, origin, policy, outside, available });
wire!(struct PageNavigation { target, request, form_policy, replace, reload, fragment_navigation });
// Pictures are decoded on the page side, and nobody changes them later.
once!(Bitmap { width, height, pixels } if |read| read.width.checked_mul(read.height) == Some(read.pixels.len()));
impl Bitmap {
    fn sample(pick: &mut Pick) -> Self {
        let (width, height) = (pick.below(3), pick.below(3));
        Self { width, height, pixels: (0..width * height).map(|_| Wire::any(pick)).collect() }
    }
}
// Whoever shows an animation starts with its first frame.
use crate::image::ImageFrame;
wire!(struct ImageFrame { bitmap, delay_ms });
/// The source of an SVG file that draws its own frames has no bytes yet. One
/// that has several frames crosses like a picture.
impl Wire for Animation {
    fn write(&self, out: &mut Output) {
        let Self { frames, plays, film } = self;
        assert!(film.is_none());
        frames.write(out);
        plays.write(out);
    }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
        let (frames, plays) = Wire::read(input)?;
        let read = Self { frames, plays, film: None };
        if read.frames.is_empty() { Err(Broken::Value) } else { Ok(read) }
    }
    fn any(pick: &mut Pick) -> Self {
        Self { frames: (0..1 + pick.below(3)).map(|_| Wire::any(pick)).collect(), plays: Wire::any(pick), film: None }
    }
    fn write_shared(value: &Arc<Self>, out: &mut Output) {
        value.film.is_some().write(out);
        if value.film.is_some() { crate::wire::write_number(value, out); } else { crate::wire::write_once(value, out); }
    }
    fn read_shared(input: &mut Input<'_>) -> Result<Arc<Self>, Broken> {
        if bool::read(input)? { crate::wire::read_number(input) } else { crate::wire::read_once(input) }
    }
}
wire!(enum Layer { Image, Background });
wire!(struct MediaEnvironment { width, height, hover });
wire!(enum Hover { Unknown, None, Hover });
wire!(enum Focus { Page, Address, Find, Control(node) });
wire!(enum View { Page, Source, Resources });
wire!(struct Selection { start, end });
wire!(struct TextPoint { run, offset });
wire!(struct SelectPopup { node, highlighted, first, wheel_remainder });
wire!(struct ClipRect { left, top, right, bottom });

wire!(struct NavigationInstall<C> { pending, epoch, location, request, redirected, prior_scroll, document, sources, policy, context });

wire!(some of Command<C> {
    Install { document_epoch, document, sources, policy, context }, InstallNavigation(install),
    StartAdmitted { page_key, document, sources, policy, context },
    FinishLoading(page_key), Timer(page_key), Startup(page_key), Visibility(page_key, visible),
    BeforeUnload(page_key), ValidateBeforeUnloadHistory(page_key, target), Present(page_key), PaintStopped(page_key), Animate(page_key, request),
    SelectHistory(page_key, target), ScriptHistory(page_key, delta, scroll), TraverseSameDocument(page_key, target, scroll),
    Fragment(page_key, controls, location, replace, scroll), InitialFragment(page_key, location),
    FocusFragment(page_key, request), BeginNavigation(page_key, request, kind), CancelNavigation(pending),
    AdmitNavigation { pending, document_epoch, location, request, redirected, prior_scroll },
    CollectRequests(page_key), Background(ticket, active), NetworkResult(page_key, news), FetchBodyReadResult(page_key, number),
    Resource(page_key, command), DynamicScript { page_key, number, result },
    Keyboard(page_key, input), NativeInput(page_key, input), PasswordFill(page_key, fill, view), Inspector(page_key, command), Media(page_key, command),
    Resume(page_key), ResumeForNavigation(page_key), ResumeCommitted(page_key),
});

wire!(some of Completion {
    Installed(outcome), Finished(outcome), Timer(outcome), Visibility,
    BeforeUnload(leave, history), BeforeUnloadHistory(target), Presented { projected }, Moved(areas),
    HistorySelection(target), ScriptHistory(result), HistoryTraversed(commit), HistoryFragment(commit),
    InitialFragment(commit), FocusedFragment(found), NavigationPending(pending, controls), NavigationAdmitted(restoration),
    NavigationCancelled(cancelled, controls), NavigationRejected(reason),
    Requests(requests, history), Resource(result), DynamicScript(outcome), NetworkResult(outcome), Media(result), Keyboard(outcome), NativeInput(result), Inspector { evaluated, available },
    PasswordFilled(result), Hover, Resumed, Failed(reason), Retired,
});

impl<C: Wire> Command<C> {
    /// What the other side gets of this command.
    pub(super) fn across(self, side: Side) -> Self {
        let mut bytes = Output::of(side);
        if self.write_some(&mut bytes) { read_whole(bytes, Self::read_some) } else { self }
    }
}

impl<P: Wire> Presentation<P> {
    /// What the window gets of a finished frame. All of it is on the screen or
    /// for the window, so nothing has to be erased here.
    pub(super) fn across(self, side: Side) -> Self {
        let mut bytes = Output::of(side);
        self.write(&mut bytes);
        let mut input = Input::of(side, &bytes);
        let view = Self::read(&mut input).expect("a frame can be read");
        input.end().expect("a frame is read whole");
        view
    }
}

impl Completion {
    /// What the other side gets of this result.
    pub(super) fn across(self, side: Side) -> Self {
        let mut bytes = Output::of(side);
        if self.write_some(&mut bytes) { read_whole(bytes, Self::read_some) } else { self }
    }
}
