//! Style sheets that other style sheets import. The text of an imported sheet
//! takes the place of its rule, inside of its layer and its conditions, so the
//! cascade needs to know nothing about files.
//! https://www.w3.org/TR/css-cascade-5/#at-import
use super::{selector_names::Namespaces, *};
use crate::navigation::{self, Location};
use crate::text_codec::Encoding;

/// How many sheets may import each other in a row.
const MAX_DEPTH: usize = 64;

/// A sheet that has arrived.
pub(crate) struct Sheet {
    pub(crate) source: String,
    /// The address behind all redirects.
    pub(crate) base: Location,
    pub(crate) encoding: Encoding,
}
/// A sheet that another one imports.
pub(crate) struct Wanted {
    pub(crate) target: Location,
    /// The encoding of the other sheet.
    pub(crate) environment: Encoding,
}
crate::wire::wire!(struct Wanted { target, environment });

/// One file of the graph, with the place of the file for each import.
struct Part {
    source: String,
    base: Location,
    address: String,
    imports: Vec<(Import, Option<usize>)>,
    names: Namespaces,
}

/// Imports lead back to a sheet by its address without a fragment.
fn address(location: &Location) -> String { Location { fragment: None, ..location.clone() }.display() }

/// The address in a report, which leaves out what can be secret.
fn shown(location: &Location) -> String {
    match &location.url {
        Some(url) => crate::http::redacted_activity_url(url).unwrap_or_else(|_| "[address omitted]".into()),
        None => location.display(),
    }
}

/// The sheet with everything that it imports, or nothing if it imports nothing.
/// `fetch` answers a list of wanted sheets in its order. One that fails is left
/// out. All sheets together may have `limit` bytes.
pub(crate) fn whole(main: Sheet, limit: usize, fetch: &mut dyn FnMut(&[Wanted], usize) -> Result<Vec<Result<Sheet, String>>, String>,
    events: &mut Vec<String>) -> Result<Option<String>, String> {
    if !main.source.contains('@') { return Ok(None); }
    let mut left = limit.checked_sub(main.source.len()).ok_or(Room::FULL)?;
    // The files by address and by the encoding that they fall back to.
    let mut places = HashMap::from([((address(&main.base), main.encoding.name()), 0)]);
    let mut parts: Vec<Option<Part>> = vec![None];
    let mut arrived = vec![(0, main)];
    for depth in 0.. {
        let mut wanted = Vec::new();
        for (place, sheet) in arrived {
            let source = syntax::prepared(sheet.source.into()).into_owned();
            let imports = imports(&source).into_iter().map(|import| {
                // An empty address stands for no sheet.
                if import.address.trim().is_empty() || !import.wanted() { return (import, None); }
                let target = match navigation::resolve(&import.address, &sheet.base) {
                    Ok(target) => target,
                    Err(error) => { events.push(format!("IMPORTED STYLESHEET: {error}")); return (import, None); }
                };
                let next = parts.len() + wanted.len();
                let found = *places.entry((address(&target), sheet.encoding.name())).or_insert_with(|| {
                    wanted.push(Wanted { target, environment: sheet.encoding });
                    next
                });
                (import, Some(found))
            }).collect();
            parts[place] = Some(Part { names: Namespaces::of(&source), source, address: address(&sheet.base), base: sheet.base, imports });
        }
        if wanted.is_empty() { break; }
        if depth == MAX_DEPTH { events.push(format!("IMPORTED STYLESHEET: more than {MAX_DEPTH} sheets import each other in a row. The last ones are left out.")); break; }
        let first = parts.len();
        parts.resize_with(first + wanted.len(), || None);
        arrived = Vec::new();
        for ((place, sheet), wanted) in fetch(&wanted, left)?.into_iter().enumerate().zip(&wanted) {
            match sheet {
                Ok(sheet) => {
                    left = left.checked_sub(sheet.source.len()).ok_or(Room::FULL)?;
                    arrived.push((first + place, sheet));
                }
                Err(error) => events.push(format!("IMPORTED STYLESHEET {}: {error}", shown(&wanted.target))),
            }
        }
    }
    if parts[0].as_ref().is_none_or(|main| main.imports.is_empty()) { return Ok(None); }
    joined(&parts, &mut vec![0], &mut Room { left: limit }).map(Some)
}

/// The text of the last file of the chain with its imports in their places.
fn joined(parts: &[Option<Part>], chain: &mut Vec<usize>, room: &mut Room) -> Result<String, String> {
    let Some(part) = chain.last().and_then(|&place| parts[place].as_ref()) else { return Ok(String::new()) };
    // Each sheet has its own namespaces, so one with any needs a mark at all.
    let named = parts.iter().flatten().any(|part| !part.names.is_empty());
    // Addresses of the outermost sheet can stay as they are.
    let nested = chain.len() > 1;
    let absolute = |address: &str| navigation::selection_url(address, &part.base).ok();
    let imports: Vec<_> = part.imports.iter().map(|(import, _)| import).collect();
    inserted(&part.source, &imports, |at, room| {
        let scope = |names: &Namespaces| if named { names.scope() } else { String::new() };
        let nothing = Ok((scope(&Namespaces::default()), None));
        let Some((place, next)) = part.imports[at].1.and_then(|place| Some((place, parts.get(place)?.as_ref()?))) else { return nothing };
        // A sheet inside of itself would have no end.
        if chain.len() > MAX_DEPTH || chain.iter().any(|&place| parts[place].as_ref().is_some_and(|outer| outer.address == next.address)) { return nothing; }
        chain.push(place);
        let text = joined(parts, chain, room);
        chain.pop();
        Ok((scope(&next.names), Some(enclosed(&text?).into_owned())))
    }, nested.then_some(&absolute), room)
}

/// An import that can apply.
#[derive(Clone, Debug, PartialEq)]
struct Import {
    /// The place of the whole rule.
    start: usize,
    end: usize,
    address: String,
    /// The name of the layer, which is empty for one without a name.
    layer: Option<String>,
    media: String,
}

impl Import {
    /// Whether the sheet can apply when the window or the medium changes.
    fn wanted(&self) -> bool { media::media_can_match(&self.media) }
}

/// The imports of a prepared sheet in their order. They stand before all other
/// valid rules, except for layers that are only named before the first of them.
fn imports(source: &str) -> Vec<Import> {
    let mut found = Vec::new();
    // Most sheets import nothing.
    if !source.contains(['@']) { return found; }
    let mut at = 0;
    while let Some(rule) = syntax::rule(source, at, false) {
        let (start, end, behind, block) = match rule {
            syntax::Rule::Statement(start, end, behind) => (start, end, behind, false),
            syntax::Rule::Block(start, open, _) => (start, open, syntax::block(source, open).1, true),
            syntax::Rule::Close(_) => break,
        };
        at = behind;
        if source.as_bytes()[start] != b'@' {
            if block && parse_selector_list(&source[start..end], true).is_some_and(|list| !list.is_empty()) { break; }
            continue;
        }
        let Some((name, prelude)) = syntax::name_at(source, start + 1) else { continue };
        match (&*name.to_ascii_lowercase(), block) {
            ("import", false) => if let Some((address, layer, media)) = parts(&source[prelude..end]) {
                found.push(Import { start, end: behind, address, layer, media });
            },
            ("layer", false) if found.is_empty() => {}
            ("namespace", false) => break,
            (name, block) if ends_the_head(name, block) => break,
            _ => {}
        }
    }
    found
}

/// Whether imports and namespaces cannot stand behind this valid at-rule.
pub(super) fn ends_the_head(name: &str, block: bool) -> bool {
    if !block { return name == "layer"; }
    matches!(name, "layer" | "media" | "supports" | "container" | "scope" | "starting-style" | "font-face" | "font-feature-values"
        | "font-palette-values" | "keyframes" | "-webkit-keyframes" | "page" | "property" | "counter-style" | "view-transition" | "position-try")
}
/// Whether the text behind the name of an import makes one.
pub(super) fn valid(prelude: &str) -> bool { parts(prelude).is_some() }

/// Whether a sheet names others to import, also when none of them can apply.
pub(crate) fn any(source: &str) -> bool { source.contains('@') && !imports(&syntax::prepared(source.into())).is_empty() }

/// The address, the layer and the media queries of a rule. An import whose
/// condition does not hold applies never.
fn parts(prelude: &str) -> Option<(String, Option<String>, String)> {
    // The end of the sheet closes a string and an address.
    let prelude = without_comments(&syntax::closed(prelude));
    let text = syntax::trim(&prelude);
    let (address, mut rest) = if text.starts_with(['"', '\'']) {
        let (address, end) = syntax::string_at(text, 0)?;
        (address.into_owned(), &text[end..])
    } else {
        let (name, open) = syntax::name_at(text, 0)?;
        if text.as_bytes().get(open) != Some(&b'(') || !["url", "src"].iter().any(|known| name.eq_ignore_ascii_case(known)) { return None; }
        let (end, behind) = syntax::block(text, open);
        let argument = &text[open + 1..end];
        if name.eq_ignore_ascii_case("src") && !syntax::trim(argument).starts_with(['"', '\'']) { return None; }
        (css_address(argument)?, &text[behind..])
    };
    rest = syntax::trim(rest);
    let mut layer = None;
    if let Some((_, end)) = syntax::name_at(rest, 0).filter(|(name, _)| name.eq_ignore_ascii_case("layer")) {
        if rest.as_bytes().get(end) == Some(&b'(') {
            let (close, behind) = syntax::block(rest, end);
            // What is no name of a layer belongs to a query that nothing matches.
            if let Some(name) = media::import_layer(&rest[end + 1..close]) {
                layer = Some(name.to_owned());
                rest = syntax::trim(&rest[behind..]);
            }
        } else {
            layer = Some(String::new());
            rest = syntax::trim(&rest[end..]);
        }
    }
    let mut holds = true;
    if let Some((_, open)) = syntax::name_at(rest, 0).filter(|(name, open)| name.eq_ignore_ascii_case("supports") && rest.as_bytes().get(*open) == Some(&b'(')) {
        let (close, behind) = syntax::block(rest, open);
        holds = super::supports::either(&rest[open + 1..close]);
        rest = syntax::trim(&rest[behind..]);
    }
    // A loose bracket would end the block that the queries get.
    Some((address, layer, if !holds || !syntax::whole(rest) { "not all".into() } else { rest.to_owned() }))
}

/// What a sheet with everything in it may still grow.
struct Room { left: usize }
impl Room {
    const FULL: &str = "Complete stylesheet refused: its imported sheets exceed the byte allowance.";
    fn push(&mut self, out: &mut String, text: &str) -> Result<(), String> {
        self.left = self.left.checked_sub(text.len()).ok_or(Self::FULL)?;
        out.try_reserve(text.len()).map_err(|_| "Imported stylesheet allocation failed.")?;
        out.push_str(text);
        Ok(())
    }
}

/// The sheet with the text of its imports in their places. A missing sheet
/// leaves the name of its layer. `sheets` gives the start of the block for the
/// namespaces of a sheet too, if one is needed. `resolve` gives the absolute
/// address of one that is written in this sheet, or nothing if it can stay.
fn inserted(source: &str, imports: &[&Import], mut sheets: impl FnMut(usize, &mut Room) -> Result<(String, Option<String>), String>,
    resolve: Option<&dyn Fn(&str) -> Option<String>>, room: &mut Room) -> Result<String, String> {
    let mut out = String::new();
    let mut at = 0;
    for (place, import) in imports.iter().enumerate() {
        absolute(&source[at..import.start], resolve, &mut out, room)?;
        at = import.end;
        // Rules count even where nothing comes of them, so that sheets which
        // import each other many times come to an end.
        room.left = room.left.checked_sub(import.end - import.start).ok_or(Room::FULL)?;
        let (scope, sheet) = sheets(place, room)?;
        if sheet.is_none() && import.layer.is_none() { continue; }
        let media = if import.media.is_empty() { String::new() } else { format!("@media {}{{", import.media) };
        let layer = import.layer.as_ref().map_or(String::new(), |name| format!("@layer {name}{{"));
        for start in [&scope, &media, &layer] { room.push(&mut out, start)?; }
        // The text of the sheet has its place already.
        if let Some(sheet) = sheet {
            out.try_reserve(sheet.len()).map_err(|_| "Imported stylesheet allocation failed.")?;
            out.push_str(&sheet);
        }
        for opened in [&layer, &media, &scope] { if !opened.is_empty() { room.push(&mut out, "}")?; } }
    }
    absolute(&source[at..], resolve, &mut out, room)?;
    Ok(out)
}

/// The text of a whole sheet as it can stand in a block: everything is closed,
/// a loose bracket does not end the block around it, and the signs of HTML
/// comments, which mean nothing between the rules of a sheet, are left out.
fn enclosed(source: &str) -> std::borrow::Cow<'_, str> {
    // Places to fill with a sign that makes a rule invalid, or with space.
    let mut marks: Vec<(usize, usize, u8)> = Vec::new();
    let signs = |from: usize, to: usize, marks: &mut Vec<_>| for sign in ["<!--", "-->"] {
        marks.extend(source[from..to].match_indices(sign).map(|(at, _)| (from + at, from + at + sign.len(), b' ')));
    };
    let mut at = 0;
    while let Some(rule) = syntax::rule(source, at, false) {
        let (start, end, behind) = match rule {
            syntax::Rule::Statement(start, end, behind) => (start, end, behind),
            syntax::Rule::Block(start, open, possible) => {
                let behind = syntax::block(source, open).1;
                // A custom property is no rule, but it would be one in a block.
                if !possible { marks.push((start, behind, b' ')); }
                (start, if possible { open } else { start }, behind)
            }
            syntax::Rule::Close(behind) => (at, at, behind),
        };
        signs(at, start, &mut marks);
        let mut next = start;
        while next < end {
            next = syntax::find(source, next, |byte| byte == b'}');
            if next < end { marks.push((next, next + 1, b'!')); }
            next += 1;
        }
        at = behind;
    }
    signs(at, source.len(), &mut marks);
    if marks.is_empty() { return syntax::closed(source); }
    let mut text = source.as_bytes().to_vec();
    for (from, to, sign) in marks { text[from..to].fill(sign); }
    let text = String::from_utf8(text).expect("whole characters are replaced");
    syntax::closed(&text).into_owned().into()
}

/// Write a string as a style sheet has it.
pub(super) fn write_string(text: &str, out: &mut String) {
    out.push('"');
    for character in text.chars() {
        match character {
            '"' | '\\' => { out.push('\\'); out.push(character); }
            character if character.is_control() => out.push_str(&format!("\\{:x} ", u32::from(character))),
            character => out.push(character),
        }
    }
    out.push('"');
}

/// Write the text with absolute addresses.
fn absolute(text: &str, resolve: Option<&dyn Fn(&str) -> Option<String>>, out: &mut String, room: &mut Room) -> Result<(), String> {
    let Some(resolve) = resolve else { return room.push(out, text) };
    let (mut at, mut start) = (0, 0);
    while let Some((name, open)) = syntax::function(text, at, "url") {
        let (end, behind) = syntax::block(text, open);
        at = behind.max(open + 1);
        let Some(address) = css_address(&text[open + 1..end]).filter(|_| behind > end) else { continue };
        // A part of the document and data have no base.
        if address.is_empty() || address.starts_with('#') || crate::image_data::is_data(&address) { continue; }
        let Some(address) = resolve(&address) else { continue };
        room.push(out, &text[start..name])?;
        room.push(out, "url(")?;
        let mut written = String::with_capacity(address.len() + 2);
        write_string(&address, &mut written);
        room.push(out, &written)?;
        room.push(out, ")")?;
        start = behind;
    }
    room.push(out, &text[start..])
}

#[cfg(test)]
#[path = "css_imports_tests.rs"]
mod tests;
