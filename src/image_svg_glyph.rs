//! Glyphs that a font describes with SVG documents. A document is static and
//! on its own: nothing in it is fetched, moves or answers to the page.
//! https://learn.microsoft.com/en-us/typography/opentype/spec/svg
use super::*;
use std::collections::HashSet;

/// Work for one glyph of any size, and more of it for each pixel. A page can
/// have thousands of glyphs, so this is much less than for an image. Common
/// artwork needs less than a quarter of it.
const GLYPH_WORK: usize = 400_000;
const PIXEL_WORK: usize = 16;
/// Attributes and properties whose value is a color.
const COLORS: [&str; 6] = ["fill", "stroke", "color", "stop-color", "flood-color", "lighting-color"];

pub(crate) struct GlyphDocument {
    nodes: Vec<Node>,
    ids: HashMap<String, usize>,
    /// Style sheets can depend on all elements.
    styled: bool,
    /// Whether it asks for the color of the text.
    current: bool,
}

impl std::fmt::Debug for GlyphDocument {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(out, "document of {} nodes", self.nodes.len()) }
}

/// How a font wants its glyph.
pub(crate) struct GlyphView<'a> {
    /// Units of the font for the font size, which are those of the document.
    pub(crate) units: f64,
    /// Pixels for one unit.
    pub(crate) scale: f64,
    /// Units that the glyph moves the pen.
    pub(crate) advance: f64,
    pub(crate) text: u32,
    /// Alpha, red, green and blue of the first palette.
    pub(crate) palette: &'a [u32],
}

pub(crate) struct GlyphPicture {
    pub(crate) left: i32,
    /// From the baseline, downward.
    pub(crate) top: i32,
    pub(crate) bitmap: Bitmap,
    /// Whether the color of the text is in it.
    pub(crate) foreground: bool,
}

/// What the painter needs in place of a file.
pub(super) struct Glyph {
    pub(super) nodes: Vec<Node>,
    pub(super) units: f64,
    /// From units to the pixels of the canvas.
    pub(super) matrix: Matrix,
    pub(super) canvas: (usize, usize),
    pub(super) color: u32,
    pub(super) variables: stylesheet::Variables,
}

/// Elements that fonts may not use. They are not rendered.
fn restricted(name: &str) -> bool {
    matches!(name, "text" | "tspan" | "tref" | "textPath" | "altGlyph" | "font" | "font-face" | "glyph" | "missing-glyph" | "foreignObject" | "switch" | "script" | "a" | "view" | "color-profile")
}

/// Whether a length counts in the size of a font.
fn font_relative(value: &str) -> bool {
    value.split(|c: char| c.is_ascii_whitespace() || c == ',').any(|word| {
        ["em", "ex"].iter().any(|unit| word.len() > 2 && word.is_char_boundary(word.len() - 2) && word[word.len() - 2..].eq_ignore_ascii_case(unit) && word[..word.len() - 2].parse::<f64>().is_ok())
    })
}

/// Colors of SVG 1.1. System colors and the functions of later standards are
/// not for fonts, but a color of the palette is.
fn plain_color(value: &str) -> bool {
    let value = value.trim().to_ascii_lowercase();
    if let Some(digits) = value.strip_prefix('#') { return matches!(digits.split_ascii_whitespace().next().unwrap_or("").len(), 3 | 6); }
    if let Some(rest) = value.strip_prefix("var(") { return rest.strip_suffix(')').is_some_and(|rest| rest.split_once(',').is_none_or(|(_, other)| plain_color(other))); }
    match value.split_once('(') {
        Some((name, _)) => matches!(name, "rgb" | "url"),
        None => !SYSTEM_COLORS.contains(&value.as_str()),
    }
}

const SYSTEM_COLORS: [&str; 28] = ["activeborder", "activecaption", "appworkspace", "background", "buttonface", "buttonhighlight", "buttonshadow", "buttontext", "captiontext", "graytext", "highlight",
    "highlighttext", "inactiveborder", "inactivecaption", "inactivecaptiontext", "infobackground", "infotext", "menu", "menutext", "scrollbar", "threeddarkshadow", "threedface", "threedhighlight",
    "threedlightshadow", "threedshadow", "window", "windowframe", "windowtext"];

/// A style sheet without its blocks for certain media, which never count here.
fn without_media(text: &str) -> String {
    let text = crate::css::without_comments(text);
    let mut out = String::with_capacity(text.len());
    let mut rest = &*text;
    while let Some(at) = rest.as_bytes().windows(6).position(|part| part.eq_ignore_ascii_case(b"@media")) {
        out.push_str(&rest[..at]);
        let (mut depth, mut quote, mut end) = (0usize, None, rest.len());
        let mut characters = rest[at..].char_indices();
        while let Some((index, character)) = characters.next() {
            match (quote, character) {
                (_, '\\') => { characters.next(); }
                (Some(open), _) => if character == open { quote = None },
                (None, '"' | '\'') => quote = Some(character),
                (None, '{') => depth += 1,
                (None, '}') if depth <= 1 => { end = at + index + 1; break; }
                (None, '}') => depth -= 1,
                (None, ';') if depth == 0 => { end = at + index + 1; break; }
                _ => {}
            }
        }
        rest = &rest[end..];
    }
    out + rest
}

/// Whether the picture of a data URL is one that fonts may use.
fn admitted_picture(address: &str) -> bool {
    crate::image_data::is_data(address) && crate::image_data::prepare(address).and_then(|data| data.bytes(&|| Ok(())))
        .is_ok_and(|bytes| bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.starts_with(b"\xff\xd8"))
}

/// The names behind the number signs in a value.
fn references(value: &str) -> impl Iterator<Item = &str> {
    value.split('#').skip(1).map(|rest| rest.split(|c: char| c.is_whitespace() || matches!(c, ')' | '"' | '\'')).next().unwrap_or(""))
}

impl GlyphDocument {
    pub(crate) fn parse(data: &[u8]) -> ImageResult<Self> {
        if data.len() > MAX_SOURCE { return Err("The SVG document of a glyph exceeds the limit of 8 MiB.".into()); }
        let text = std::str::from_utf8(data).map_err(|_| "SVG documents of fonts must use UTF-8.")?;
        let check = || Ok(());
        let mut work = Work { left: MAX_WORK, since_check: 0, segments: 0, clips: 0, layers: 0, filtered: 0, scissor: Rect::default(), damage: Rect::default(), parent: None, check: &check };
        let mut nodes = parse_xml(text, true, &mut work)?;
        // The box of the root never cuts a glyph.
        nodes[0].attrs.retain(|(key, _)| !matches!(key.as_str(), "overflow" | "clip"));
        for node in &mut nodes {
            let sized = |(key, value): &(String, String)| !matches!(key.as_str(), "id" | "class" | "style" | "d" | "font-family" | "href" | "xlink:href") && font_relative(value);
            // Descriptions are never drawn.
            if restricted(&node.name) || node.attrs.iter().any(sized) { node.name = "desc".into(); }
            node.attrs.retain(|(key, value)| !COLORS.contains(&key.as_str()) || plain_color(value));
            match node.name.as_str() {
                // Filters can also take in an element of the document.
                "image" | "feImage" => node.attrs.retain(|(key, value)| !matches!(key.as_str(), "href" | "xlink:href") || value.trim_start().starts_with('#') || admitted_picture(value)),
                "style" => {
                    if !matches!(node.attr("media").map(str::trim), None | Some("" | "all")) { node.name = "desc".into(); }
                    node.text = without_media(&node.text);
                }
                _ => {}
            }
        }
        let mut ids = HashMap::new();
        for (index, node) in nodes.iter().enumerate() {
            if let Some(id) = node.attr("id").filter(|id| !id.is_empty()) { ids.entry(id.to_owned()).or_insert(index); }
        }
        let asks = |text: &str| text.as_bytes().windows(12).any(|part| part.eq_ignore_ascii_case(b"currentcolor"));
        Ok(Self {
            styled: nodes.iter().any(|node| node.name == "style"),
            current: nodes.iter().any(|node| node.attrs.iter().any(|(_, value)| asks(value)) || node.name == "style" && asks(&node.text)),
            nodes, ids,
        })
    }

    /// The elements that one glyph needs, all as definitions, and the use of
    /// its own element.
    fn part(&self, id: &str, target: usize) -> Vec<Node> {
        if target == 0 { return self.nodes.clone(); }
        let mut kept = vec![self.styled; self.nodes.len()];
        if !self.styled {
            let (mut open, mut whole) = (vec![target], HashSet::new());
            while let Some(index) = open.pop() {
                if !whole.insert(index) { continue; }
                let node = &self.nodes[index];
                open.extend(&node.children);
                open.extend(node.attrs.iter().filter(|(_, value)| value.contains('#')).flat_map(|(_, value)| references(value)).filter_map(|id| self.ids.get(id)));
                // Definitions inherit from the elements around them.
                let mut above = Some(index);
                while let Some(index) = above.filter(|index| !std::mem::replace(&mut kept[*index], true)) { above = self.nodes[index].parent; }
            }
            kept[0] = true;
        }
        // The definitions come right after the root.
        let mut places = vec![0; self.nodes.len()];
        let mut count = 2;
        for index in (1..self.nodes.len()).filter(|index| kept[*index]) { places[index] = count; count += 1; }
        let node = |name: &str, attrs, children| Node { name: name.into(), attrs, children, parent: Some(0), text: String::new() };
        let mut nodes = Vec::with_capacity(count + 1);
        for (index, own) in self.nodes.iter().enumerate().filter(|(index, _)| kept[*index]) {
            let children = own.children.iter().filter(|child| kept[**child]).map(|child| places[*child]).collect();
            let parent = own.parent.map(|parent| if parent == 0 { 1 } else { places[parent] });
            nodes.push(Node { name: own.name.clone(), attrs: own.attrs.clone(), children, parent, text: own.text.clone() });
            if index == 0 {
                let children = std::mem::replace(&mut nodes[0].children, vec![1, count]);
                nodes.push(node("defs", Vec::new(), children));
            }
        }
        nodes.push(node("use", vec![("href".into(), format!("#{id}"))], Vec::new()));
        nodes
    }

    /// The picture of the element with this name. None when there is no such
    /// element.
    pub(crate) fn draw(&self, id: &str, view: &GlyphView<'_>) -> ImageResult<Option<GlyphPicture>> {
        let Some(&target) = self.ids.get(id) else { return Ok(None) };
        let variables = view.palette.iter().enumerate().map(|(index, color)| (format!("--color{index}"), format!("#{:08x}", color.rotate_left(8)))).collect::<HashMap<_, _>>();
        let mut glyph = Glyph {
            nodes: self.part(id, target), units: view.units, matrix: Matrix::ID, canvas: (0, 0), color: 0xff00_0000 | view.text, variables: std::sync::Arc::new(variables),
        };
        // Nothing says how far a glyph reaches. Look further while it touches
        // an edge.
        let em = view.units * view.scale;
        let mut found = None;
        for margin in [0.25, 1.0, 4.0] {
            let [left, top, right, bottom] = [-margin, -1.0 - margin, (view.advance / view.units).max(1.0) + margin, 0.25 + margin].map(|side| (side * em).round() as i32);
            let (width, height) = ((right - left).max(1) as usize, (bottom - top).max(1) as usize);
            if found.is_some() && dimensions(width, height).is_err() { break; }
            let work = std::cell::Cell::new((GLYPH_WORK + PIXEL_WORK * width * height).min(MAX_WORK));
            glyph.canvas = (width, height);
            glyph.matrix = Matrix([view.scale, 0., 0., view.scale, f64::from(-left), f64::from(-top)]);
            let raster = rasterize(b"", Target { glyph: Some(&glyph), depth: picture::MAX_EMBEDDED, work: Some(&work), ..Target::default() }, None, &|| Ok(()))?;
            let SvgRaster::Painted(bitmap) = raster else { return Ok(Some(GlyphPicture { left: 0, top: 0, bitmap: Bitmap { width: 0, height: 0, pixels: Vec::new() }, foreground: false })) };
            let edges = inked(&bitmap);
            let whole = edges.is_none_or(|[a, b, c, d]| a > 0 && b > 0 && c < width && d < height);
            found = Some((left, top, bitmap, edges));
            if whole { break; }
        }
        Ok(found.map(|(left, top, bitmap, edges)| {
            let [a, b, c, d] = edges.unwrap_or_default();
            let pixels = (b..d).flat_map(|row| bitmap.pixels[row * bitmap.width + a..row * bitmap.width + c].iter().copied()).collect();
            GlyphPicture { left: left + a as i32, top: top + b as i32, bitmap: Bitmap { width: c - a, height: d - b, pixels }, foreground: self.current }
        }))
    }
}

/// Left, top, right and bottom edge of all pixels that are not transparent.
fn inked(bitmap: &Bitmap) -> Option<[usize; 4]> {
    let mut edges: Option<[usize; 4]> = None;
    for (row, line) in bitmap.pixels.chunks_exact(bitmap.width).enumerate() {
        let Some(first) = line.iter().position(|pixel| pixel >> 24 != 0) else { continue };
        let last = line.iter().rposition(|pixel| pixel >> 24 != 0).unwrap_or(first) + 1;
        edges = Some(edges.map_or([first, row, last, row + 1], |[a, b, c, _]| [a.min(first), b, c.max(last), row + 1]));
    }
    edges
}

#[cfg(test)]
#[path = "image_svg_glyph_tests.rs"]
mod tests;
