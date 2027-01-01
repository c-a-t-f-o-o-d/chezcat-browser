//! The first letters of blocks, which rules style with `::first-letter`. The
//! letter inherits from the element that holds it, so it is looked for when
//! all elements have their styles. First lines get their styles here too.
//! https://www.w3.org/TR/css-pseudo-4/#first-letter-pseudo
use super::*;
use crate::javascript::regexp::in_categories;
use crate::text_graphemes;
use std::ops::Range;
use std::sync::Arc;

/// The first letter of one or more blocks with its punctuation.
#[derive(Clone, Debug)]
pub(crate) struct FirstLetter {
    /// Its text node, and the characters there.
    pub(crate) text: usize,
    pub(crate) range: Range<usize>,
    /// The styles of its boxes. The first is around the others.
    pub(crate) boxes: Vec<Arc<Style>>,
    /// The punctuation before and behind it, if rules style that.
    pub(crate) parts: [Option<Part>; 2],
}

/// The punctuation on one side of a letter, inside of its innermost box.
#[derive(Clone, Debug)]
pub(crate) struct Part { pub(crate) range: Range<usize>, pub(crate) boxes: Vec<Arc<Style>> }

/// A block with the rules for its first letter, and for the punctuation
/// before and behind that.
pub(super) type AskedLetter = (usize, [Vec<(usize, (u16, u16, u16))>; 3]);

/// The name of such a part right behind that of the letter in a selector.
/// https://www.w3.org/TR/css-pseudo-4/#selectordef-first-letter-prefix
pub(super) fn part_at(source: &str, mut at: usize) -> Option<(SelectorTarget, usize)> {
    let bytes = source.as_bytes();
    selector_comments::skip(bytes, &mut at);
    for _ in 0..2 {
        if bytes.get(at) != Some(&b':') { return None; }
        at += 1;
        selector_comments::skip(bytes, &mut at);
    }
    let (name, end) = syntax::name_at(source, at)?;
    let target = if name.eq_ignore_ascii_case("prefix") { SelectorTarget::Prefix } else if name.eq_ignore_ascii_case("suffix") { SelectorTarget::Suffix } else { return None };
    Some((target, end))
}

/// The rules that match the first letter or the first line of a block.
pub(super) struct Asked { pub(super) block: usize, pub(super) rules: Vec<(usize, (u16, u16, u16))> }

/// What the styles of letters are computed from.
pub(super) struct Sources<'a, 'f> {
    pub(super) doc: &'a Document,
    pub(super) parents: &'a [Option<usize>],
    pub(super) rules: &'a [Rule],
    pub(super) styles: &'a [Arc<Style>],
    pub(super) variables: &'a [custom_properties::Variables],
    pub(super) fonts: &'a glyph_units::Fonts<'f>,
    pub(super) window: Option<MediaEnvironment>,
    pub(super) root: glyph_units::Own,
}

/// The characters of the first letter in a text that nothing but white space
/// was before. The letter takes the punctuation on its sides along.
/// https://www.w3.org/TR/css-pseudo-4/#first-letter-pattern
fn in_text(text: &[char], keeps_lines: bool, dutch: bool) -> Option<Found> {
    let mut start = 0;
    while let Some(&character) = text.get(start) {
        if !matches!(character, ' ' | '\t' | '\n' | '\r' | '\u{c}') { break; }
        if keeps_lines && matches!(character, '\n' | '\r') { return Some(Found::Nothing); }
        start += 1;
    }
    if start == text.len() { return None; }
    let punctuation = |character: char| in_categories(character, &["P"]);
    let space = |character: char| character != '\u{3000}' && in_categories(character, &["Zs"]);
    let mut letter = start;
    while text.get(letter).is_some_and(|&character| punctuation(character) || letter > start && space(character)) { letter = text_graphemes::after(text, letter); }
    if !text.get(letter).is_some_and(|&character| in_categories(character, &["L", "N", "S"])) { return Some(Found::Nothing); }
    let mut end = text_graphemes::after(text, letter);
    if dutch && matches!(text[letter..], ['i', 'j', ..] | ['I', 'J', ..]) { end = text_graphemes::after(text, letter + 1); }
    let mut next = end;
    let inner = letter..end;
    while let Some(&character) = text.get(next) {
        if punctuation(character) && !in_categories(character, &["Ps", "Pd"]) {
            next = text_graphemes::after(text, next);
            end = next;
        } else if space(character) && !matches!(character, ' ' | '\u{a0}') { next += 1; } else { break; }
    }
    Some(Found::Letter(start..end, inner))
}

/// The letter with its punctuation, and without it.
enum Found { Letter(Range<usize>, Range<usize>), Nothing }

/// Whether the lines of an element can be the first ones of a block around it.
pub(super) fn holds_lines(doc: &Document, styles: &[Arc<Style>], node: usize) -> bool {
    let NodeKind::Element { tag, .. } = &doc.nodes[node].kind else { return false };
    let style = &styles[node];
    matches!(style.display, Display::Block | Display::InlineBlock | Display::TableCell) && !style.skip_contents && !stands_alone(doc, node, tag)
        && !(doc.is_details(node) && doc.attr(node, "open").is_none())
}

/// Whether something else than its text shows for an element.
pub(crate) fn stands_alone(doc: &Document, node: usize, tag: &str) -> bool {
    use crate::html::Namespace;
    match doc.nodes[node].namespace {
        Namespace::Html => matches!(tag, "img" | "video" | "audio" | "canvas" | "iframe" | "object" | "embed" | "br" | "hr" | "meter" | "progress") || crate::forms::kind(doc, node).is_some(),
        Namespace::None => false,
        _ => true,
    }
}

/// Whether each end of a line in the text ends a line of the page.
pub(crate) fn keeps_lines(mode: WhiteSpace) -> bool {
    matches!(mode, WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::PreLine | WhiteSpace::PreLineNoWrap | WhiteSpace::BreakSpaces | WhiteSpace::BreakSpacesNoWrap)
}

/// The first letter on the first line of a block.
/// https://www.w3.org/TR/css-pseudo-4/#application-in-css
fn find(doc: &Document, styles: &[Arc<Style>], block: usize) -> Option<(usize, [Range<usize>; 2])> {
    if !holds_lines(doc, styles, block) { return None; }
    let mut steps: Vec<usize> = doc.nodes[block].children.iter().rev().copied().collect();
    while let Some(node) = steps.pop() {
        let style = styles.get(node)?;
        match &doc.nodes[node].kind {
            NodeKind::Text(text) | NodeKind::Cdata(text) => {
                if style.display == Display::None { continue; }
                let keeps_lines = keeps_lines(style.white_space);
                // Nobody reads on for a letter behind this many signs.
                let characters: Vec<char> = text.chars().skip_while(|character| !keeps_lines && character.is_ascii_whitespace()).take(256).collect();
                let skipped = if keeps_lines { 0 } else { text.chars().take_while(char::is_ascii_whitespace).count() };
                match in_text(&characters, keeps_lines, style.language == Some(*b"NLD ")) {
                    Some(Found::Letter(range, inner)) => return Some((node, [range, inner].map(|range| range.start + skipped..range.end + skipped))),
                    Some(Found::Nothing) => return None,
                    None => {}
                }
            }
            NodeKind::Element { tag, .. } => {
                // What floats or has a place of its own is not in the line.
                if style.display == Display::None { continue; }
                if style.display != Display::Contents && (style.float != FloatSide::None || matches!(style.position, Position::Absolute | Position::Fixed)) { continue; }
                if stands_alone(doc, node, tag) { return None; }
                if style.display.block_level() {
                    if !holds_lines(doc, styles, node) { return None; }
                    steps.clear();
                } else if style.display.atomic_inline() || style.skip_contents { return None; }
                steps.extend(doc.nodes[node].children.iter().rev());
            }
            _ => {}
        }
    }
    None
}

/// Whether a property has an effect on a first letter.
/// https://www.w3.org/TR/css-pseudo-4/#first-letter-styling
fn applies(name: &str) -> bool {
    name.starts_with("--") || ["font", "background", "margin", "padding", "border", "text-"].iter().any(|start| name.starts_with(start))
        && !matches!(name, "border-collapse" | "border-spacing") && name != "text-align" && !name.starts_with("text-align-")
        || matches!(name, "all" | "color" | "opacity" | "float" | "line-height" | "letter-spacing" | "word-spacing" | "vertical-align" | "baseline-shift" | "baseline-source"
            | "alignment-baseline" | "initial-letter" | "initial-letter-align" | "initial-letter-wrap" | "hanging-punctuation" | "visibility" | "line-break" | "word-break" | "overflow-wrap" | "hyphens" | "tab-size")
}

/// Sizes that only an initial letter takes. Others are boxes in a line.
/// https://www.w3.org/TR/2024/WD-css-inline-3-20241218/#initial-letter-box
fn sizes(name: &str) -> bool {
    name == "box-sizing" || matches!(name.strip_prefix("min-").or_else(|| name.strip_prefix("max-")).unwrap_or(name), "width" | "height" | "inline-size" | "block-size")
}

fn applies_to_letter(name: &str) -> bool { applies(name) || sizes(name) }

impl Sources<'_, '_> {
    /// Find the letters that these blocks ask for. Outer blocks come first.
    #[inline(never)]
    pub(super) fn letters(&self, asked: &[AskedLetter], budget: &mut custom_properties::Budget, mut charge: impl FnMut(usize) -> Result<(), String>) -> Result<Vec<FirstLetter>, String> {
        let mut letters: Vec<FirstLetter> = Vec::new();
        let mut places: HashMap<usize, usize> = HashMap::new();
        // The parts stand in the innermost box, so they come after all boxes.
        let mut later: Vec<(usize, usize, Asked)> = Vec::new();
        for (block, rules) in asked {
            charge(16)?;
            let Some((text, [range, inner])) = find(self.doc, self.styles, *block) else { continue };
            let Some(holder) = self.parents[text] else { continue };
            let count = rules.iter().flatten().map(|&(rule, _)| self.rules[rule].declarations.len()).sum::<usize>();
            charge(count.saturating_mul(8).saturating_add(range.end))?;
            let around = places.get(&text).map(|&at| &letters[at].boxes[letters[at].boxes.len() - 1]).unwrap_or(&self.styles[holder]).clone();
            let style = Arc::new(self.letter_style(&Asked { block: *block, rules: rules[0].clone() }, &around, budget));
            let sides = [range.start..inner.start, inner.end..range.end];
            let at = *places.entry(text).or_insert(letters.len());
            if at == letters.len() { letters.push(FirstLetter { text, range, boxes: Vec::new(), parts: [None, None] }); }
            letters[at].boxes.push(style);
            for (side, range) in sides.into_iter().enumerate() {
                if rules[side + 1].is_empty() || range.is_empty() { continue; }
                if letters[at].parts[side].is_none() { letters[at].parts[side] = Some(Part { range, boxes: Vec::new() }); }
                later.push((at, side, Asked { block: *block, rules: rules[side + 1].clone() }));
            }
        }
        for (at, side, asked) in later {
            let letter = &letters[at];
            let Some(part) = &letter.parts[side] else { continue };
            let around = part.boxes.last().unwrap_or(&letter.boxes[letter.boxes.len() - 1]).clone();
            let style = Arc::new(self.letter_style(&asked, &around, budget));
            if let Some(part) = &mut letters[at].parts[side] { part.boxes.push(style); }
        }
        Ok(letters)
    }

    fn letter_style(&self, asked: &Asked, parent: &Arc<Style>, budget: &mut custom_properties::Budget) -> Style {
        let mut style = self.style(asked, parent, budget, applies_to_letter);
        style.display = if style.float == FloatSide::None { Display::Inline } else { Display::Block };
        if style.initial.lines.is_none() || style.float != FloatSide::None {
            let usual = Style::default();
            (style.width, style.height, style.min_width, style.min_height) = (usual.width, usual.height, usual.min_width, usual.min_height);
            (style.max_width, style.max_height, style.border_box, style.sized) = (usual.max_width, usual.max_height, usual.border_box, usual.sized);
        }
        style
    }

    /// The style of a first line. It has no edges, whatever `all` says.
    pub(super) fn line_style(&self, asked: &Asked, parent: &Arc<Style>, budget: &mut custom_properties::Budget) -> Style {
        let style = self.style(asked, parent, budget, first_line::applies);
        let mut line = Style::inherited(&style);
        (line.spacing_rtl, line.writing, line.visible) = (parent.spacing_rtl, parent.writing, parent.visible);
        (line.background, line.background_current_color, line.opacity) = (style.background, style.background_current_color, style.opacity);
        line.decoration = style.decoration;
        line.background_image = style.background_image;
        line.background_repeat = style.background_repeat;
        line.background_position = style.background_position;
        line.background_size = style.background_size;
        line.background_clip = style.background_clip;
        line.background_origin = style.background_origin;
        (line.baseline_source, line.alignment_baseline, line.baseline_shift) = (style.baseline_source, style.alignment_baseline, style.baseline_shift);
        line.display = Display::Inline;
        line
    }

    /// The style of a part of an element in a box with the style `parent`.
    fn style(&self, asked: &Asked, parent: &Arc<Style>, budget: &mut custom_properties::Budget, applies: fn(&str) -> bool) -> Style {
        let mut entries: Vec<defaulting::Entry<'_>> = asked.rules.iter().flat_map(|&(rule, specificity)| self.rules[rule].declarations.iter().enumerate()
            .filter(|(_, declaration)| applies(&declaration.name))
            .map(move |(at, declaration)| ((declaration.important, false, specificity, rule, at), declaration))).collect();
        entries.sort_by_key(|&(priority, _)| {
            let layer = self.rules[priority.3].layer;
            (priority.0, if priority.0 { usize::MAX - layer } else { layer }, priority.2, priority.3, priority.4)
        });
        let given = &self.variables[asked.block];
        let resets = entries.iter().any(|(_, declaration)| defaulting::concerns(declaration)) || asked.rules.iter().any(|&(rule, _)| self.rules[rule].resets);
        let variables = if resets { defaulting::variables(self.rules, &entries, given, budget) }
            else { custom_properties::Variables::cascade(given, entries.iter().map(|(_, declaration)| *declaration), budget) };
        let mut style = Style::inherited(parent);
        (style.root_font_size, style.spacing_rtl, style.writing) = (parent.root_font_size, parent.spacing_rtl, parent.writing);
        let own_look = style.clone();
        let settled = if resets { defaulting::settle(self.rules, &entries, style.axes(), &variables, budget) } else { defaulting::Settled { list: entries, runs: Vec::new() } };
        settled.each(&mut style, |style, list| font_choice::cascade(style, parent, list.iter().map(|(_, declaration)| *declaration), &variables, budget));
        mathml::cascade(&mut style, parent, false, settled.list.iter().map(|(_, declaration)| *declaration), &variables, budget);
        let parent_own = self.fonts.own(parent);
        let parent_units = glyph_units::Units::new(self.window, self.fonts).of(parent_own).below(self.root);
        let mut status = Status::INITIAL;
        let mut cache = font_values::LiteralCache::default();
        let mut turns = defaulting::Turns::new(&settled, &style, status);
        let mut rounded = false;
        for step in settled.steps() {
            let Some((priority, declaration)) = step else {
                if let Some(turns) = &mut turns { turns.turn(&settled, &mut style, &mut status); }
                continue;
            };
            if defaulting::revert(priority, declaration, (&mut style, &mut status), (&own_look, true)) { continue; }
            let typed = self.rules[priority.3].typed.get(priority.4);
            if typed.is_some_and(|typed| typed.apply(&mut style, parent, declaration.stylesheet)) { continue; }
            let name = declaration.name.as_str();
            if radius::property(name) { rounded = true; continue; }
            if logical_names::known(name) { logical_names::apply(&mut style, parent, declaration, &variables, budget, true); continue; }
            // A refused value leaves the one before it.
            let _refused = match name {
                "font-size" => {
                    if let Some(typed_values::Typed::FontSize(size)) = typed { (style.font_size, status.font) = size.computed(parent, style.root_font_size, budget, true, true, parent_units); }
                    else { custom_properties::apply_font_size_with_environment(&mut style, parent, declaration, &variables, budget, &mut status.font, true, true, parent_units); }
                    Ok(true)
                }
                "opacity" => {
                    if let Some(typed_values::Typed::Opacity(value)) = typed { style.opacity = *value; }
                    else { opacity::apply(&mut style, declaration, (parent.opacity, true), &mut status.opacity, &variables, budget); }
                    Ok(true)
                }
                "overflow-wrap" => overflow_wrap::apply(&mut style, parent, declaration, &variables, budget, true),
                "text-indent" => text_indent::apply_known(&mut style, parent, declaration, &variables, budget, true),
                "letter-spacing" => letter_spacing::apply(&mut style, parent, declaration, &variables, budget, true),
                "word-spacing" => word_spacing::apply(&mut style, parent, declaration, &variables, budget, true),
                "line-height" => {
                    if let Some(typed_values::Typed::LineHeight(value)) = typed { style.line_height = value.clone(); Ok(true) }
                    else { line_height::apply_known(&mut style, parent, declaration, &variables, budget) }
                }
                _ if word_break::property(name) => word_break::apply(&mut style, parent, declaration, &variables, budget, true),
                _ if font_values::property(name) => font_values::apply_with_environment(&mut style, parent, declaration, &variables, budget, true, &mut status.font, true, true,
                    &mut cache, Some((priority.3, priority.4)), parent_units),
                _ if text_values::property(name) => text_values::apply(&mut style, parent, declaration, &variables, budget, true),
                _ => {
                    let known = interaction_style::apply(&mut style, parent, declaration, false, &variables, budget)
                        || background_origin::apply(&mut style, parent, declaration, &variables, budget) || background_clip::apply(&mut style, parent, declaration, &variables, budget)
                        || custom_properties::apply_box_with_parent(&mut style, parent, declaration, &variables, budget, true);
                    if !known { apply(&mut style, parent, declaration, true); }
                    Ok(true)
                }
            };
        }
        if style.background_current_color { style.background = Some(style.color); }
        let units = if matches!(style.line_height, LineHeight::Length(Length::Math(_))) { parent_units.of(self.fonts.own(&style)).with_line_of(parent_own) } else { parent_units };
        style.line_height = line_height::computed(style.line_height, style.font_size, style.root_font_size, units);
        let units = parent_units.of(self.fonts.own(&style)).below(self.root);
        for value in style.margin.iter_mut().chain(&mut style.padding).chain(&mut style.border_width).chain([&mut style.text_indent.length, &mut style.letter_spacing, &mut style.word_spacing]) {
            if value.waits() { *value = sizing_math::resolve_viewport(std::mem::replace(value, Length::Auto), units); }
        }
        image_placement::computed(&mut style, units);
        vertical_align::computed(&mut style, units);
        initial_letter::computed(&mut style, units);
        if rounded {
            style.border_radius = settled.corners(|list| radius::cascade((parent.border_radius.clone(), parent.axes()), style.axes(), style.font_size, style.root_font_size, units,
                list.iter().rev().map(|(priority, declaration)| (*declaration, priority.1)), &variables, budget));
        }
        style
    }
}

#[cfg(test)]
#[path = "css_pseudo_elements_tests.rs"]
mod tests;
