//! Original, bounded HTML responsive-image selection. This module performs no
//! I/O. The loader fetches only the selected URL and applies its normal policy.
//! References: WHATWG HTML 4.8.4.3.7–12, CSS Values 4 and Media Queries 4.
//! Selection uses the captured document viewport. What a new size of the window
//! changes is in `choices`.

use crate::html::{Document, NodeKind};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[path = "picture_choices.rs"]
pub(crate) mod choices;

const MAX_ATTRIBUTE: usize = 64 * 1024;
const MAX_CANDIDATES: usize = 128;
const MAX_SOURCES: usize = 64;
const MAX_EXPRESSION: usize = 4096;
const MAX_TOKENS: usize = 256;
const MAX_DEPTH: usize = 16;
const MAX_DIAGNOSTICS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Environment {
    pub viewport_width: f64,
    pub viewport_height: f64,
    /// Device pixels per CSS pixel, including the browser's page zoom.
    pub density: f64,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            viewport_width: 1024.0,
            viewport_height: 768.0,
            density: 1.0,
        }
    }
}

impl Environment {
    /// The window of the style sheets, with its density.
    pub(crate) fn new(window: crate::css::MediaEnvironment, density: f64) -> Self {
        Self { viewport_width: window.width, viewport_height: window.height, density }
    }

    /// The same window for conditions, with the mouse of the App.
    fn media(self) -> crate::css::MediaEnvironment {
        crate::css::MediaEnvironment { width: self.viewport_width, height: self.viewport_height, hover: crate::css::Hover::Hover }
    }

    fn bounded(self) -> Self {
        let finite = |value: f64, default: f64| {
            if value.is_finite() && value > 0.0 {
                value.min(1_000_000.0)
            } else {
                default
            }
        };
        Self {
            viewport_width: finite(self.viewport_width, 1024.0),
            viewport_height: finite(self.viewport_height, 768.0),
            density: finite(self.density, 1.0).min(64.0),
        }
    }
}

#[derive(Debug)]
pub struct SelectedImage {
    pub url: String,
    /// w / source-size, an x descriptor, or 1 for an ordinary src. Valid 0x
    /// yields zero; a zero source-size with a w descriptor yields infinity.
    /// The caller must bound resulting natural dimensions before layout.
    pub density: f64,
    pub source_node: usize,
    pub responsive: bool,
}

#[derive(Debug, Default)]
pub struct Selection {
    pub image: Option<SelectedImage>,
    /// Short bounded explanations; never source URLs or data-URL payloads.
    pub diagnostics: Vec<String>,
}

fn note(notes: &mut Vec<String>, text: &str) {
    if notes.len() < MAX_DIAGNOSTICS && !notes.iter().any(|old| old == text) {
        notes.push(text.to_owned());
    }
}

/// Whether `sizes` begins with the keyword for the size on the page.
/// https://html.spec.whatwg.org/multipage/images.html#sizes-attributes
pub(crate) fn sizes_auto(value: &str) -> bool {
    value.get(..4).is_some_and(|word| word.eq_ignore_ascii_case("auto")) && matches!(value.as_bytes().get(4), None | Some(b','))
}

/// Whether an image chooses by the width that it has on the page.
/// https://html.spec.whatwg.org/multipage/embedded-content.html#allows-auto-sizes
pub(crate) fn allows_auto_sizes(doc: &Document, node: usize) -> bool {
    crate::scripting::script_lazy_images::is_lazy(doc, node) && doc.attr(node, "sizes").is_some_and(sizes_auto)
}

pub struct Selector<'a> {
    document: &'a Document,
    /// The widths of images on the page, in CSS pixels.
    widths: Option<&'a HashMap<usize, f64>>,
    /// The sources of each `picture` that was asked for, with their positions.
    picture_sources: RefCell<HashMap<usize, Rc<Vec<(usize, usize)>>>>,
    environment: Environment,
}

impl<'a> Selector<'a> {
    pub fn new(document: &'a Document, environment: Environment) -> Self {
        Self { document, widths: None, picture_sources: RefCell::default(), environment: environment.bounded() }
    }

    /// Images that allow it take their size from here.
    pub(crate) fn with_widths(self, widths: &'a HashMap<usize, f64>) -> Self { Self { widths: Some(widths), ..self } }

    fn sources(&self, picture: usize) -> Rc<Vec<(usize, usize)>> {
        self.picture_sources.borrow_mut().entry(picture).or_insert_with(|| {
            let children = self.document.nodes[picture].children.iter().enumerate();
            Rc::new(children.filter(|&(_, &child)| self.tag(child, "source")).map(|(position, &child)| (child, position)).take(MAX_SOURCES + 1).collect())
        }).clone()
    }

    pub fn select(&self, node: usize) -> Selection {
        let mut result = Selection::default();
        if !self.tag(node, "img") {
            result.image = self.default_source(node);
            return result;
        }
        let width = self.widths.and_then(|widths| widths.get(&node).copied()).filter(|_| allows_auto_sizes(self.document, node));
        if let Some((source, candidates)) = self.picture_source(node, &mut result.diagnostics) {
            let sizes = self.document.attr(source, "sizes").unwrap_or("");
            let size = source_size(sizes, self.environment, width, &mut result.diagnostics);
            result.image = choose(candidates, size, self.environment.density, source, true);
            if result.image.is_some() { return result; }
        }
        let value = self.document.attr(node, "srcset").unwrap_or("");
        let mut candidates = parse_srcset(value, &mut result.diagnostics);
        let responsive = has_srcset_tokens(value);
        let has_width = candidates
            .iter()
            .any(|c| matches!(c.descriptor, Descriptor::Width(_)));
        let has_one = candidates.iter().any(|c| {
            matches!(c.descriptor, Descriptor::Density(d) if d == 1.0)
                || matches!(c.descriptor, Descriptor::None)
        });
        if !has_width && !has_one {
            if let Some(default) = self.default_source(node) {
                candidates.push(Candidate {
                    url: default.url,
                    descriptor: Descriptor::None,
                });
            }
        }
        let size = source_size(
            self.document.attr(node, "sizes").unwrap_or(""),
            self.environment,
            width,
            &mut result.diagnostics,
        );
        result.image = choose(candidates, size, self.environment.density, node, responsive);
        result
    }

    /// The first source of the picture around an image that can be used.
    fn picture_source(&self, node: usize, notes: &mut Vec<String>) -> Option<(usize, Vec<Candidate>)> {
        let (picture, place) = self.picture(node).zip(self.document.nodes.position(node))?;
        for (examined, &(source, position)) in self.sources(picture).iter().enumerate() {
            if position >= place { break; }
            if examined == MAX_SOURCES {
                note(notes, "Picture source limit reached (64); using the img source set.");
                break;
            }
            let Some(value) = self.document.attr(source, "srcset") else { continue };
            if self.document.attr(source, "type").is_some_and(|mime| !supported_mime(mime)) {
                note(notes, "A picture source has an unsupported image MIME type and was skipped.");
                continue;
            }
            if let Some(media) = self.document.attr(source, "media") {
                match self.environment.media().picture_media(media, self.environment.density) {
                    Some(true) => {}
                    Some(false) => continue,
                    None => {
                        note(notes, "Unsupported or invalid picture media condition skipped.");
                        continue;
                    }
                }
            }
            let candidates = parse_srcset(value, notes);
            if !candidates.is_empty() { return Some((source, candidates)); }
        }
        None
    }

    /// The element whose `width` and `height` attributes count for an image.
    /// https://html.spec.whatwg.org/multipage/images.html#concept-img-dimension-attribute-source
    pub(crate) fn dimension_source(&self, node: usize) -> usize {
        let sized = |source: usize| ["width", "height"].iter().any(|name| self.document.attr(source, name).is_some());
        let Some(picture) = self.picture(node).filter(|_| self.tag(node, "img")) else { return node };
        if !self.sources(picture).iter().any(|&(source, _)| sized(source)) { return node; }
        self.picture_source(node, &mut Vec::new()).map(|(source, _)| source).filter(|&source| sized(source)).unwrap_or(node)
    }

    /// A picture's initial fallback can still change when its media matches.
    pub(crate) fn environment_sensitive(&self, node: usize) -> bool {
        self.tag(node, "img")
            && (self.document.attr(node, "srcset").is_some_and(has_srcset_tokens)
                || self.picture(node).is_some())
    }

    fn picture(&self, node: usize) -> Option<usize> {
        self.document.nodes.parent(node).filter(|&parent| self.tag(parent, "picture"))
    }

    fn default_source(&self, node: usize) -> Option<SelectedImage> {
        let url = trim(self.document.attr(node, "src")?);
        if url.is_empty() {
            return None;
        }
        Some(SelectedImage {
            url: url.to_owned(),
            density: 1.0,
            source_node: node,
            responsive: false,
        })
    }

    fn tag(&self, node: usize, wanted: &str) -> bool {
        self.document
            .nodes
            .get(node)
            .is_some_and(|n| matches!(&n.kind,NodeKind::Element{tag,..} if tag==wanted))
    }
}

/// MIME capabilities of the actual decoder families; recognition of an
/// unsupported container in the file chooser is not advertised support here.
pub fn supported_mime(value: &str) -> bool {
    if value.len() > 1024 {
        return false;
    }
    let essence = trim(value.split(';').next().unwrap_or("")).to_ascii_lowercase();
    matches!(
        essence.as_str(),
        "image/png"
            | "image/apng"
            | "image/jpeg"
            | "image/jpg"
            | "image/pjpeg"
            | "image/gif"
            | "image/bmp"
            | "image/x-ms-bmp"
            | "image/x-icon"
            | "image/vnd.microsoft.icon"
            | "image/svg+xml"
            | "image/webp"
            | "image/tiff"
            | "image/qoi"
            | "image/x-qoi"
            | "image/x-portable-bitmap"
            | "image/x-portable-graymap"
            | "image/x-portable-pixmap"
            | "image/x-portable-anymap"
            | "image/x-portable-arbitrarymap"
            | "image/x-tga"
            | "image/tga"
            | "image/x-pcx"
            | "image/pcx"
    )
}

fn whitespace(byte: u8) -> bool {
    matches!(byte, b'\t' | b'\n' | b'\x0c' | b'\r' | b' ')
}
/// A list containing only candidate separators cannot override the fallback.
/// Leave every other list to the responsive selector, even when malformed.
pub(crate) fn has_srcset_tokens(value: &str) -> bool {
    value.len() > MAX_ATTRIBUTE || value.bytes().any(|b| !whitespace(b) && b != b',')
}

fn trim(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_ascii() && whitespace(c as u8))
}

#[derive(Clone, Copy, Debug)]
enum Descriptor {
    None,
    Width(f64),
    Density(f64),
}
#[derive(Debug)]
struct Candidate {
    url: String,
    descriptor: Descriptor,
}

fn choose(
    candidates: Vec<Candidate>,
    size: f64,
    target: f64,
    source_node: usize,
    responsive: bool,
) -> Option<SelectedImage> {
    let mut normalized: Vec<(Candidate, f64)> = Vec::new();
    for candidate in candidates {
        let density = match candidate.descriptor {
            Descriptor::None => 1.0,
            Descriptor::Width(w) => w / size,
            Descriptor::Density(d) => d,
        };
        if !normalized.iter().any(|(_, d)| *d == density) {
            normalized.push((candidate, density));
        }
    }
    normalized.sort_by(|a, b| a.1.total_cmp(&b.1));
    let selected = normalized
        .iter()
        .position(|(_, d)| *d >= target)
        .unwrap_or(normalized.len().saturating_sub(1));
    if normalized.is_empty() {
        return None;
    }
    let (candidate, density) = normalized.swap_remove(selected);
    Some(SelectedImage {
        url: candidate.url,
        density,
        source_node,
        responsive,
    })
}

fn parse_srcset(input: &str, notes: &mut Vec<String>) -> Vec<Candidate> {
    if input.len() > MAX_ATTRIBUTE {
        note(
            notes,
            "Srcset exceeds 64 KiB; the candidate list was ignored.",
        );
        return Vec::new();
    }
    let bytes = input.as_bytes();
    let mut at = 0;
    let mut result = Vec::new();
    let mut attempted = 0;
    while at < bytes.len() {
        while bytes.get(at).is_some_and(|b| whitespace(*b) || *b == b',') {
            at += 1;
        }
        if at == bytes.len() {
            break;
        }
        attempted += 1;
        if attempted > MAX_CANDIDATES {
            note(
                notes,
                "Srcset candidate limit reached (128); remaining candidates were ignored.",
            );
            break;
        }
        let start = at;
        while bytes.get(at).is_some_and(|b| !whitespace(*b)) {
            at += 1;
        }
        let mut url = &input[start..at];
        let mut descriptors = Vec::new();
        let mut too_many = false;
        if url.ends_with(',') {
            url = url.trim_end_matches(',');
        } else {
            while bytes.get(at).is_some_and(|b| whitespace(*b)) {
                at += 1;
            }
            let mut begin = at;
            let mut parentheses = false;
            while at < bytes.len() {
                let b = bytes[at];
                if parentheses {
                    if b == b')' {
                        parentheses = false;
                    }
                    at += 1;
                } else if b == b'(' {
                    parentheses = true;
                    at += 1;
                } else if b == b',' || whitespace(b) {
                    if begin < at {
                        if descriptors.len() < 4 {
                            descriptors.push(&input[begin..at]);
                        } else {
                            too_many = true;
                        }
                    }
                    at += 1;
                    if b == b',' {
                        begin = at;
                        break;
                    }
                    while bytes.get(at).is_some_and(|b| whitespace(*b)) {
                        at += 1;
                    }
                    begin = at;
                } else {
                    at += 1;
                }
            }
            if begin < at && at == bytes.len() {
                if descriptors.len() < 4 {
                    descriptors.push(&input[begin..at]);
                } else {
                    too_many = true;
                }
            }
        }
        if !too_many && !url.is_empty() {
            if let Some(descriptor) = parse_descriptors(&descriptors) {
                result.push(Candidate {
                    url: url.to_owned(),
                    descriptor,
                });
                continue;
            }
        }
        note(notes, "One or more invalid srcset candidates were ignored.");
    }
    result
}

fn integer(value: &str) -> Option<f64> {
    if value.is_empty() || value.len() > 20 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let result = value.parse::<u64>().ok()?;
    (result > 0).then_some(result as f64)
}

fn html_float(value: &str) -> Option<f64> {
    let bytes = value.as_bytes();
    let mut at = usize::from(bytes.first() == Some(&b'-'));
    let first = at;
    while bytes.get(at).is_some_and(u8::is_ascii_digit) {
        at += 1;
    }
    let digits = at - first;
    if bytes.get(at) == Some(&b'.') {
        at += 1;
        let start = at;
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        if at == start {
            return None;
        }
    } else if digits == 0 {
        return None;
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        at += 1;
        if matches!(bytes.get(at), Some(b'+' | b'-')) {
            at += 1;
        }
        let start = at;
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        if at == start {
            return None;
        }
    }
    if at != bytes.len() || value.len() > 128 {
        return None;
    }
    let value = value.parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}

fn parse_descriptors(values: &[&str]) -> Option<Descriptor> {
    let mut width = None;
    let mut density = None;
    let mut height = None;
    for value in values {
        if let Some(number) = value.strip_suffix('w') {
            if width.is_some() || density.is_some() {
                return None;
            }
            width = Some(integer(number)?);
        } else if let Some(number) = value.strip_suffix('x') {
            if width.is_some() || density.is_some() || height.is_some() {
                return None;
            }
            let n = html_float(number)?;
            if n < 0.0 {
                return None;
            }
            density = Some(n);
        } else {
            let number = value.strip_suffix('h')?;
            if height.is_some() || density.is_some() {
                return None;
            }
            height = Some(integer(number)?);
        }
    }
    if height.is_some() && width.is_none() {
        return None;
    }
    Some(width.map_or_else(
        || density.map_or(Descriptor::None, Descriptor::Density),
        Descriptor::Width,
    ))
}

/// Parenthesis-aware top-level split; no CSS strings are meaningful in the
/// supported media/size expressions. Escapes/quotes deliberately fail parsing.
fn split_top(text: &str, delimiter: u8) -> Result<Vec<&str>, ()> {
    let mut depth = 0usize;
    let mut start = 0;
    let mut out = Vec::new();
    for (at, b) in text.bytes().enumerate() {
        match b {
            b'(' => {
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err(());
                }
            }
            b')' => {
                depth = depth.checked_sub(1).ok_or(())?;
            }
            b if b == delimiter && depth == 0 => {
                out.push(&text[start..at]);
                start = at + 1;
                if out.len() > MAX_CANDIDATES {
                    return Err(());
                }
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err(());
    }
    out.push(&text[start..]);
    Ok(out)
}

/// `width` is that of the image on the page, if it may count and is known.
fn source_size(input: &str, env: Environment, width: Option<f64>, notes: &mut Vec<String>) -> f64 {
    if input.is_empty() {
        return env.viewport_width;
    }
    if input.len() > MAX_EXPRESSION {
        note(
            notes,
            "Sizes exceeds 4096 bytes; using the default 100vw source size.",
        );
        return env.viewport_width;
    }
    let Ok(clean) = without_comments(input) else {
        note(
            notes,
            "Invalid sizes syntax; using the default 100vw source size.",
        );
        return env.viewport_width;
    };
    let Ok(parts) = split_top(&clean, b',') else {
        note(
            notes,
            "Invalid sizes syntax; using the default 100vw source size.",
        );
        return env.viewport_width;
    };
    for part in parts {
        let part = trim_css(part);
        if part.is_empty() {
            continue;
        }
        // The last CSS component is the source-size value. Functions form one
        // component even when their argument list contains spaces or commas.
        let mut depth = 0usize;
        let mut start = 0;
        for (at, b) in part.bytes().enumerate() {
            match b {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 && at + 1 < part.len() {
                        start = at + 1;
                    }
                }
                _ if depth == 0 && (whitespace(b) || b == 1) => start = at + 1,
                _ => {}
            }
        }
        let size = trim_css(&part[start..]);
        let condition = trim_css(&part[..start]);
        let auto = size.eq_ignore_ascii_case("auto");
        if auto && width.is_none() {
            note(
                notes,
                "Sizes auto has no width of a lazy image here; using the next size or 100vw.",
            );
            continue;
        }
        let Some(value) = width.filter(|_| auto).or_else(|| length(size, env)) else {
            note(notes, "Unsupported or invalid sizes value skipped.");
            continue;
        };
        if value < 0.0 {
            continue;
        }
        if condition.is_empty() {
            return value;
        }
        // A condition has no media type, such as screen. A comment stands for
        // itself again.
        match env.media().picture_condition(&condition.replace('\x01', "/**/"), env.density) {
            Some(true) => return value,
            Some(false) => {}
            None => note(
                notes,
                "Unsupported or invalid sizes media condition skipped.",
            ),
        }
    }
    env.viewport_width
}

fn without_comments(input: &str) -> Result<String, ()> {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("/*") {
        output.push_str(&rest[..start]);
        let end = rest[start + 2..].find("*/").ok_or(())?;
        // A comment separates tokens, but is not a whitespace token. Preserve
        // that distinction for calc's mandatory spacing around + and -.
        output.push('\x01');
        rest = &rest[start + 2 + end + 2..];
    }
    output.push_str(rest);
    Ok(output)
}

fn trim_css(input: &str) -> &str {
    input.trim_matches(|c: char| c == '\x01' || (c.is_ascii() && whitespace(c as u8)))
}

fn operator_space(bytes: &[u8], at: usize, before: bool) -> bool {
    if before {
        bytes[..at]
            .iter()
            .rev()
            .find(|&&b| b != 1)
            .is_some_and(|b| whitespace(*b))
    } else {
        bytes[at + 1..]
            .iter()
            .find(|&&b| b != 1)
            .is_some_and(|b| whitespace(*b))
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64, String),
    Word(String),
    Open,
    Close,
    Comma,
    Plus,
    Minus,
    Star,
    Slash,
}

fn tokens(input: &str) -> Result<Vec<Token>, ()> {
    if input.len() > MAX_EXPRESSION || !input.is_ascii() {
        return Err(());
    }
    let input = without_comments(input)?;
    let b = input.as_bytes();
    let mut at = 0;
    let mut out = Vec::new();
    while at < b.len() {
        if whitespace(b[at]) || b[at] == 1 {
            at += 1;
            continue;
        }
        let signed_number = matches!(b[at], b'+' | b'-')
            && (b.get(at + 1).is_some_and(u8::is_ascii_digit)
                || (b.get(at + 1) == Some(&b'.') && b.get(at + 2).is_some_and(u8::is_ascii_digit)));
        let token = match b[at] {
            b'(' => {
                at += 1;
                Token::Open
            }
            b')' => {
                at += 1;
                Token::Close
            }
            b',' => {
                at += 1;
                Token::Comma
            }
            b'+' | b'-'
                if !signed_number && b.get(at + 1).is_none_or(|n| !n.is_ascii_alphabetic()) =>
            {
                // CSS arithmetic requires whitespace around binary + and -.
                // A sign adjoining a number instead belongs to that number.
                if !operator_space(b, at, true) || !operator_space(b, at, false) {
                    return Err(());
                }
                let plus = b[at] == b'+';
                at += 1;
                if plus {
                    Token::Plus
                } else {
                    Token::Minus
                }
            }
            b'*' => {
                at += 1;
                Token::Star
            }
            b'/' => {
                at += 1;
                Token::Slash
            }
            b'0'..=b'9' | b'.' | b'+' | b'-'
                if b[at].is_ascii_digit() || b[at] == b'.' || signed_number =>
            {
                let start = at;
                let mut digits = 0;
                if signed_number {
                    at += 1;
                }
                while b.get(at).is_some_and(u8::is_ascii_digit) {
                    at += 1;
                    digits += 1;
                }
                if b.get(at) == Some(&b'.') && b.get(at + 1).is_some_and(u8::is_ascii_digit) {
                    at += 1;
                    while b.get(at).is_some_and(u8::is_ascii_digit) {
                        at += 1;
                        digits += 1;
                    }
                }
                if digits == 0 {
                    return Err(());
                }
                if matches!(b.get(at), Some(b'e' | b'E')) {
                    let exponent = at;
                    let mut end = at + 1;
                    if matches!(b.get(end), Some(b'+' | b'-')) {
                        end += 1;
                    }
                    let first = end;
                    while b.get(end).is_some_and(u8::is_ascii_digit) {
                        end += 1;
                    }
                    if end > first {
                        at = end;
                    } else {
                        at = exponent;
                    }
                }
                let number = input[start..at].parse::<f64>().map_err(|_| ())?;
                if !number.is_finite() {
                    return Err(());
                }
                let start = at;
                while b.get(at).is_some_and(u8::is_ascii_alphabetic) {
                    at += 1;
                }
                Token::Number(number, input[start..at].to_ascii_lowercase())
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'-' => {
                let start = at;
                at += 1;
                while b
                    .get(at)
                    .is_some_and(|x| x.is_ascii_alphanumeric() || *x == b'-')
                {
                    at += 1;
                }
                let word = input[start..at].to_ascii_lowercase();
                // The name of a function stands directly before its '('.
                if matches!(word.as_str(), "calc" | "min" | "max" | "clamp") && b.get(at) != Some(&b'(') {
                    return Err(());
                }
                Token::Word(word)
            }
            _ => return Err(()),
        };
        out.push(token);
        if out.len() > MAX_TOKENS {
            return Err(());
        }
    }
    Ok(out)
}

#[derive(Clone, Copy)]
struct Quantity {
    value: f64,
    length: bool,
}

struct Math<'a> {
    tokens: &'a [Token],
    at: usize,
    env: Environment,
}
impl Math<'_> {
    fn expression(&mut self, depth: usize) -> Option<Quantity> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut left = self.product(depth + 1)?;
        while let Some(token @ (Token::Plus | Token::Minus)) = self.tokens.get(self.at) {
            let add = *token == Token::Plus;
            self.at += 1;
            let right = self.product(depth + 1)?;
            if left.length != right.length {
                return None;
            }
            left.value = if add {
                left.value + right.value
            } else {
                left.value - right.value
            };
            if !left.value.is_finite() {
                return None;
            }
        }
        Some(left)
    }
    fn product(&mut self, depth: usize) -> Option<Quantity> {
        let mut left = self.atom(depth + 1)?;
        while let Some(token @ (Token::Star | Token::Slash)) = self.tokens.get(self.at) {
            let multiply = *token == Token::Star;
            self.at += 1;
            let right = self.atom(depth + 1)?;
            if multiply {
                if left.length && right.length {
                    return None;
                }
                left = Quantity {
                    value: left.value * right.value,
                    length: left.length || right.length,
                };
            } else {
                if right.length || right.value == 0.0 {
                    return None;
                }
                left.value /= right.value;
            }
            if !left.value.is_finite() {
                return None;
            }
        }
        Some(left)
    }
    fn atom(&mut self, depth: usize) -> Option<Quantity> {
        if depth > MAX_DEPTH {
            return None;
        }
        let token = self.tokens.get(self.at)?;
        self.at += 1;
        match token {
            Token::Number(value, unit) => {
                let factor = match unit.as_str() {
                    "" => 1.0,
                    "px" => 1.0,
                    "em" | "rem" => 16.0,
                    "vw" => self.env.viewport_width / 100.0,
                    "vh" => self.env.viewport_height / 100.0,
                    "vmin" => self.env.viewport_width.min(self.env.viewport_height) / 100.0,
                    "vmax" => self.env.viewport_width.max(self.env.viewport_height) / 100.0,
                    "in" => 96.0,
                    "cm" => 96.0 / 2.54,
                    "mm" => 96.0 / 25.4,
                    "q" => 96.0 / 101.6,
                    "pt" => 96.0 / 72.0,
                    "pc" => 16.0,
                    _ => return None,
                };
                let n = value * factor;
                n.is_finite().then_some(Quantity {
                    value: n,
                    length: !unit.is_empty(),
                })
            }
            Token::Open => {
                let n = self.expression(depth + 1)?;
                if self.tokens.get(self.at) != Some(&Token::Close) {
                    return None;
                }
                self.at += 1;
                Some(n)
            }
            Token::Word(name) if matches!(name.as_str(), "calc" | "min" | "max" | "clamp") => {
                if self.tokens.get(self.at) != Some(&Token::Open) {
                    return None;
                }
                self.at += 1;
                let mut values = vec![self.expression(depth + 1)?];
                while self.tokens.get(self.at) == Some(&Token::Comma) {
                    self.at += 1;
                    values.push(self.expression(depth + 1)?);
                    if values.len() > 32 {
                        return None;
                    }
                }
                if self.tokens.get(self.at) != Some(&Token::Close) {
                    return None;
                }
                self.at += 1;
                if values.iter().any(|v| v.length != values[0].length) {
                    return None;
                }
                let value = match name.as_str() {
                    "calc" if values.len() == 1 => values[0].value,
                    "min" => values.iter().map(|v| v.value).fold(f64::INFINITY, f64::min),
                    "max" => values
                        .iter()
                        .map(|v| v.value)
                        .fold(f64::NEG_INFINITY, f64::max),
                    "clamp" if values.len() == 3 => {
                        values[0].value.max(values[1].value.min(values[2].value))
                    }
                    _ => return None,
                };
                Some(Quantity {
                    value,
                    length: values[0].length,
                })
            }
            _ => None,
        }
    }
}

fn length(text: &str, env: Environment) -> Option<f64> {
    let values = tokens(text).ok()?;
    if values.is_empty() {
        return None;
    }
    // Outside a math function a length is one dimension (or bare zero), not
    // an arbitrary expression or parenthesized sum.
    if !matches!(values.first(), Some(Token::Number(..) | Token::Word(_))) {
        return None;
    }
    let function = matches!(values.first(), Some(Token::Word(_)));
    let mut parser = Math {
        tokens: &values,
        at: 0,
        env,
    };
    let mut value = parser.atom(0)?;
    if parser.at != values.len() || !value.value.is_finite() || value.value.abs() > 1_000_000.0 {
        return None;
    }
    if value.value < 0.0 {
        if !function {
            return None;
        }
        // Range-checking is deferred inside CSS math and clamps the final
        // result, while a negative literal is an invalid source size.
        value.value = 0.0;
    }
    // A bare unitless zero is a valid length. calc(0) remains a number.
    (value.length || values == [Token::Number(0.0, String::new())]).then_some(value.value)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn selected(markup: &str, width: f64, density: f64) -> Selection {
        let doc = crate::html::parse(markup);
        let node = doc
            .nodes
            .iter()
            .position(|n| matches!(&n.kind,NodeKind::Element{tag,..}if tag=="img"))
            .unwrap();
        Selector::new(
            &doc,
            Environment {
                viewport_width: width,
                viewport_height: 600.0,
                density,
            },
        )
        .select(node)
    }
    fn result(markup: &str, width: f64, density: f64) -> (String, f64) {
        let image = selected(markup, width, density).image.unwrap();
        (image.url, image.density)
    }

    #[test]
    fn picture_skips_unsupported_types_and_conditions_then_uses_first_matching_source() {
        let source="<picture><source type=image/avif srcset=unsupported.avif><source media='(max-width:500px)' srcset='small.webp 1x, small2.webp 2x' type=image/webp><source media='(prefers-color-scheme:dark)' srcset=unknown.webp><source type=image/png srcset=wide.png><img src=fallback.jpg><source srcset=too-late.png></picture>";
        assert_eq!(result(source, 480.0, 2.0), ("small2.webp".into(), 2.0));
        assert_eq!(result(source, 900.0, 1.0), ("wide.png".into(), 1.0));
        assert!(!selected(source, 900.0, 1.0).diagnostics.is_empty());
        assert_eq!(result("<picture><source srcset='bad.png -2x'><span><img src=fallback.png></span></picture>",400.0,1.0).0,"fallback.png");
    }

    #[test]
    fn srcset_density_width_default_and_duplicate_rules() {
        assert_eq!(
            result(
                "<img src=one.png srcset='two.png 2x, three.png 3x'>",
                500.0,
                1.0
            ),
            ("one.png".into(), 1.0)
        );
        assert_eq!(
            result(
                "<img src=unused.png srcset='one.png, duplicate.png 1x, two.png 2x'>",
                500.0,
                1.0
            )
            .0,
            "one.png"
        );
        assert_eq!(result("<img src=unused.png srcset='small.png 400w, medium.png 800w, large.png 1600w' sizes='50vw'>",800.0,1.5),("medium.png".into(),2.0));
        assert_eq!(
            result(
                "<img src=unused.png srcset='small.png 400w, large.png 800w'>",
                1000.0,
                2.0
            ),
            ("large.png".into(), 0.8)
        );
        assert_eq!(
            result(
                "<img src=fallback.png srcset='broken.png 100w 2x, okay.png 2x'>",
                500.0,
                1.0
            )
            .0,
            "fallback.png"
        );
        assert_eq!(
            result(
                "<img src=fallback.png srcset='candidate.png 1.'>",
                500.0,
                1.0
            )
            .0,
            "fallback.png"
        );
    }

    #[test]
    fn comma_urls_and_future_height_descriptors_follow_the_tokenizer() {
        assert_eq!(
            result(
                "<img srcset='data:image/png;base64,AAAA 1x, two.png 2x'>",
                500.0,
                1.0
            )
            .0,
            "data:image/png;base64,AAAA"
        );
        assert_eq!(
            result(
                "<img srcset='one.png,two.png 1x, three.png 2x'>",
                500.0,
                1.0
            )
            .0,
            "one.png,two.png"
        );
        assert_eq!(
            result("<img srcset='a.png,,, b.png 2x'>", 500.0, 1.0).0,
            "a.png"
        );
        assert_eq!(
            result(
                "<img srcset='a.png nonsense(with,comma), b.png 2x'>",
                500.0,
                1.0
            )
            .0,
            "b.png"
        );
        assert_eq!(
            result(
                "<img srcset='a.png 400w 300h, b.png 2x' sizes=400px>",
                500.0,
                1.0
            )
            .0,
            "a.png"
        );
        assert_eq!(
            result("<img src=fallback srcset='a.png 300h'>", 500.0, 1.0).0,
            "fallback"
        );
    }

    #[test]
    fn sizes_media_math_and_fallbacks() {
        let image="<img srcset='small.png 400w, middle.png 800w, large.png 1600w' sizes='(max-width:30em) 100vw, (width <= 50em) calc(50vw - 20px), min(800px, 100vw)'>";
        assert_eq!(result(image, 400.0, 1.0).0, "small.png");
        assert_eq!(result(image, 800.0, 2.0).0, "middle.png");
        assert_eq!(result(image, 1200.0, 1.0).0, "middle.png");
        let mut notes = Vec::new();
        let env = Environment::default();
        assert_eq!(
            source_size(
                "auto, (min-width:1px) clamp(100px, 50vw, 600px)",
                env,
                None,
                &mut notes
            ),
            512.0
        );
        // The width of the image counts where the keyword stands.
        for (sizes, size) in [("auto, 50vw", 320.0), ("AUTO", 320.0), ("(max-width:1px) auto, 20px", 20.0), ("(min-width:1px) auto, 20px", 320.0), ("30px, auto", 30.0)] {
            assert_eq!(source_size(sizes, env, Some(320.0), &mut Vec::new()), size, "{sizes}");
        }
        for (sizes, auto) in [("auto", true), ("Auto, 9px", true), ("AUTO,", true), (" auto", false), ("auto 9px", false), ("automatic", false), ("9px, auto", false), ("", false), ("aut\u{f6}", false)] {
            assert_eq!(sizes_auto(sizes), auto, "{sizes}");
        }
        assert_eq!(
            source_size("(unknown:1) 10px, bad(20px), 75vw", env, None, &mut notes),
            768.0
        );
        assert_eq!(
            source_size("50%, var(--size), -20px", env, None, &mut notes),
            1024.0
        );
        assert_eq!(
            source_size("calc(100vw / 2 - 20px)", env, None, &mut notes),
            492.0
        );
    }

    #[test]
    fn media_boolean_ranges_resolution_and_unknowns() {
        let env = Environment {
            viewport_width: 800.0,
            viewport_height: 600.0,
            density: 2.0,
        };
        for input in [
            "screen and (min-width:40em)",
            "(400px < width <= 800px)",
            "(width >= 800px)",
            "(aspect-ratio:4/3)",
            "(resolution:192dpi)",
            "(orientation:landscape)",
            "not print",
            "print, (min-resolution:2dppx)",
            "((width:800px) and (height:600px))",
        ] {
            assert_eq!(env.media().picture_media(input, env.density), Some(true), "{input}");
        }
        for input in [
            "print",
            "(width > 800px)",
            "(orientation:portrait)",
            "not screen and (width:800px)",
        ] {
            assert_eq!(env.media().picture_media(input, env.density), Some(false), "{input}");
        }
        for input in [
            "not (unsupported:1)",
            "(width:800px) garbage",
            "screen or (width:1px)",
            "(width:800px) and (height:600px) or (width:1px)",
        ] {
            assert!(env.media().picture_media(input, env.density).is_none(), "{input}");
        }
    }

    #[test]
    fn zero_density_and_zero_sizes_remain_explicit_and_limits_are_bounded() {
        assert_eq!(result("<img srcset='zero.png 0x'>", 500.0, 1.0).1, 0.0);
        assert!(result("<img srcset='zero.png 400w' sizes=0px>", 500.0, 1.0)
            .1
            .is_infinite());
        let huge = "<img src=fallback srcset='".to_owned() + &"x".repeat(MAX_ATTRIBUTE + 1) + "'>";
        assert_eq!(result(&huge, 500.0, 1.0).0, "fallback");
        let input = (0..200)
            .map(|n| format!("{n}.png {}x", n + 1))
            .collect::<Vec<_>>()
            .join(", ");
        let mut notes = Vec::new();
        assert_eq!(parse_srcset(&input, &mut notes).len(), 128);
        assert!(!notes.is_empty());
        assert!(!supported_mime("image/avif"));
        assert!(supported_mime(" IMAGE/WEBP; test=value "));
    }

    #[test]
    fn a_source_reads_its_media_like_a_style_sheet() {
        let chosen = |media: &str| result(&format!("<picture><source media='{media}' srcset=/source><img src=/plain></picture>"), 640.0, 2.0).0 == "/source";
        for media in [
            "", " ", "(width: 1px) or (orientation: landscape)", "(future: 1) or (width: 640px)", "not ((width: 1px) or (height: 1px))",
            "(prefers-color-scheme: light)", "(prefers-reduced-motion: no-preference)", "(hover) and (pointer: fine)", "only screen and (min-width:/**/640px)",
            "(future: 1), (width >= 640px)", "tv, screen", "(min-width: calc(30em + 10vw))", "(min-resolution: 1.5dppx) and (width)", "(1x < resolution <= 192dpi)", "(resolution)",
            "(max-resolution: 76dpcm)",
        ] { assert!(chosen(media), "{media}"); }
        for media in [
            "(prefers-color-scheme: dark)", "(prefers-reduced-motion: reduce)", "(hover: none)", "(future: 1)", "not (future: 1)", "(min-width: 641px)", "print",
            "(width: 640px) and (width: 640px) or (width: 1px)", "screen or (width: 640px)", "(resolution: 1x)", "(min-resolution: 2)", "(min-resolution: 2px)", "(resolution > 2x)",
        ] { assert!(!chosen(media), "{media}"); }
    }

    #[test]
    fn a_size_has_a_condition_without_a_type() {
        let env = Environment { viewport_width: 640.0, viewport_height: 480.0, density: 2.0 };
        for (condition, expected) in [
            ("(width: 1px) or (width: 640px)", true), ("((width: 640px) and (not (height: 1px)))", true), ("not (width: 1px)", true), ("(prefers-color-scheme: light)", true),
            ("(min-width:/* a, b */640px)", true), ("(resolution: 2x)", true), ("(future: 1) or (width)", true),
            ("(width: 1px)", false), ("(resolution: 1x)", false), ("screen", false), ("not print", false), ("only screen and (width)", false), ("(future: 1)", false), ("not (future: 1)", false),
        ] {
            let mut notes = Vec::new();
            assert_eq!(source_size(&format!("{condition} 10px, 20px"), env, None, &mut notes), if expected { 10.0 } else { 20.0 }, "{condition}");
            assert_eq!(notes.is_empty(), expected || condition.ends_with(": 1px)") || condition.ends_with(": 1x)"), "{condition} {notes:?}");
        }
    }
}
