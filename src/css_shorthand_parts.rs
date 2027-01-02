//! The values of the longhands that the value of a shorthand sets, and the
//! shorthand that says the same as its longhands.
//! https://www.w3.org/TR/cssom-1/#serialize-a-css-value
use super::*;
use super::super::*;
use std::sync::LazyLock;

const LIST: &[&str] = &["list-style-position", "list-style-image", "list-style-type"];
const MARKERS: &[&str] = &["marker-start", "marker-mid", "marker-end"];
const COLUMNS: &[&str] = &["grid-column-start", "grid-column-end"];
/// The first values of `background-image` and the longhands after it.
const BACKGROUND: [&str; 8] = ["none", "0% 0%", "auto", "repeat", "scroll", "padding-box", "border-box", "transparent"];

/// The longhands of a shorthand in the order of their values. `font`, its
/// parts and the two of scrolling have their own ways in a declaration block.
/// Nothing has the longhands of `border-image`, so `border` is without them.
pub(crate) fn parts(name: &str) -> Option<&'static [&'static str]> {
    match name {
        "border" => priority_components(name).map(|parts| &parts[..12]),
        "list-style" => Some(LIST),
        "marker" => Some(MARKERS),
        "grid-column" => Some(COLUMNS),
        "font" | "font-synthesis" | "font-variant" | "scroll-margin" | "scroll-padding" => None,
        _ => priority_components(name),
    }
}

/// Every shorthand with its longhands.
pub(crate) fn shorthands() -> &'static [(&'static str, &'static [&'static str])] {
    static ALL: LazyLock<Vec<(&'static str, &'static [&'static str])>> = LazyLock::new(|| STYLED.iter().filter_map(|name| Some((*name, parts(name)?))).collect());
    &ALL
}

fn wide(value: &str) -> bool { ["inherit", "initial", "unset", "revert", "revert-layer"].iter().any(|word| value.eq_ignore_ascii_case(word)) }

/// The first values of the longhands, where a shorthand can leave them out.
fn first(name: &str) -> Option<&'static [&'static str]> {
    Some(match name {
        "list-style" => &["outside", "none", "disc"],
        "flex-flow" => &["row", "nowrap"],
        "text-decoration" => &["none", "auto", "solid", "currentcolor"],
        "text-emphasis" => &["none", "currentcolor"],
        "vertical-align" => &["auto", "baseline", "0"],
        "white-space" => &["collapse", "wrap", "none"],
        name if border(name) => &["medium", "none", "currentcolor"],
        _ => return None,
    })
}

/// Whether this one sets the width, style and color of one side or of two.
fn border(name: &str) -> bool {
    matches!(name, "border" | "border-top" | "border-right" | "border-bottom" | "border-left" | "border-block" | "border-block-start" | "border-block-end"
        | "border-inline" | "border-inline-start" | "border-inline-end")
}

/// One value for each longhand of a valid value without comments. Nothing for
/// a value that waits for its variables.
pub(crate) fn split(name: &str, value: &str) -> Option<Vec<String>> {
    let parts = parts(name)?;
    let value = syntax::trim(value);
    if wide(value) { return Some(vec![value.to_owned(); parts.len()]); }
    if value.is_empty() || syntax::substituted(value) { return None; }
    let lower = value.to_ascii_lowercase();
    let all = |value: &str| vec![value.to_owned(); parts.len()];
    Some(match name {
        "marker" => all(value),
        "list-style" => list_style::pieces(value)?.to_vec(),
        "background" => background(value)?,
        "border-radius" => {
            let (x, y) = match slash(value) { Some(at) => (sides(&value[..at])?, sides(&value[at + 1..])?), None => (sides(value)?, sides(value)?) };
            x.into_iter().zip(y).map(|(x, y)| if x == y { x } else { format!("{x} {y}") }).collect()
        }
        "margin" | "padding" | "inset" | "border-width" | "border-style" | "border-color" => sides(value)?,
        "place-content" | "place-items" | "place-self" => alignments(name, value)?,
        "grid-column" => match slash(value) {
            Some(at) => vec![syntax::trim(&value[..at]).to_owned(), syntax::trim(&value[at + 1..]).to_owned()],
            // A name stands for both lines.
            None => {
                let named = !value.contains(|c: char| c.is_ascii_whitespace()) && lower != "auto" && !value.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+') && value[1..].starts_with(|c: char| c.is_ascii_digit())) && !value.contains('(');
                vec![value.to_owned(), if named { value } else { "auto" }.to_owned()]
            }
        },
        "flex" => {
            let words: &[&str] = match &*lower { "none" => &["0", "0", "auto"], "auto" => &["1", "1", "auto"], _ => &[] };
            if !words.is_empty() { return Some(words.iter().map(|&word| word.to_owned()).collect()); }
            let (mut factors, mut basis) = (Vec::new(), None);
            for part in border_parts(value)? {
                if factors.len() < 2 && flex_factor(&part.to_ascii_lowercase()).is_some() { factors.push(part); } else if basis.replace(part).is_some() { return None; }
            }
            vec![factors.first().unwrap_or(&"1").to_string(), factors.get(1).unwrap_or(&"1").to_string(), basis.unwrap_or("0%").to_owned()]
        }
        "text-align" => match &*lower {
            "justify-all" => all("justify"),
            "match-parent" => all(value),
            _ => vec![value.to_owned(), "auto".to_owned()],
        },
        "white-space" => {
            let words: &[&str] = match &*lower {
                "normal" => &["collapse", "wrap", "none"], "pre" => &["preserve", "nowrap", "none"], "nowrap" => &["collapse", "nowrap", "none"],
                "pre-wrap" => &["preserve", "wrap", "none"], "pre-line" => &["preserve-breaks", "wrap", "none"], "break-spaces" => &["break-spaces", "wrap", "none"],
                _ => &[],
            };
            if !words.is_empty() { return Some(words.iter().map(|&word| word.to_owned()).collect()); }
            sorted(name, lower.split_ascii_whitespace(), |word| match word { "wrap" | "nowrap" => 1, word if SpaceTrim::keyword(word) => 2, _ => 0 })?
        }
        "flex-flow" => sorted(name, value.split_ascii_whitespace(), |word| usize::from(flex_direction(&word.to_ascii_lowercase()).is_none()))?,
        "vertical-align" => sorted(name, border_parts(value)?.into_iter(), |word| {
            let word = word.to_ascii_lowercase();
            if word != "auto" && vertical_align::valid("baseline-source", &word) { 0 } else if vertical_align::valid("alignment-baseline", &word) { 1 } else { 2 }
        })?,
        "text-decoration" => sorted(name, shorthand_names::items(value)?.into_iter(), |word| {
            let word = word.to_ascii_lowercase();
            if word == "none" || text_decoration::valid("text-decoration-line", &word) { 0 } else if text_decoration::valid("text-decoration-style", &word) { 2 }
            else if parse_solid_color(&word).is_some() { 3 } else { 1 }
        })?,
        "text-emphasis" => sorted(name, text_emphasis::items(value)?.into_iter(), |word| usize::from(parse_solid_color(word).is_some()))?,
        name if border(name) => {
            let one = sorted(name, border_parts(value)?.into_iter(), |word| {
                let word = word.to_ascii_lowercase();
                if border_length(&word).is_some() { 0 } else if border_style_value(&word).is_some() { 1 } else { 2 }
            })?;
            // All sides have the same width, then the same style and color.
            let each = parts.len() / one.len();
            one.into_iter().flat_map(|value| vec![value; each]).collect()
        }
        // The start and the end, or the two axes.
        _ if parts.len() == 2 => {
            let words = border_parts(value)?;
            vec![words.first()?.to_string(), words.get(1).unwrap_or(&words[0]).to_string()]
        }
        _ => return None,
    })
}

/// Words that say by themselves to which longhand they belong. What is
/// missing has its first value.
fn sorted<'a>(name: &str, words: impl Iterator<Item = &'a str>, place: impl Fn(&str) -> usize) -> Option<Vec<String>> {
    let mut values = vec![String::new(); first(name)?.len()];
    for word in words {
        let value = &mut values[place(word)];
        if !value.is_empty() { value.push(' '); }
        value.push_str(word);
    }
    Some(values.into_iter().zip(first(name)?).map(|(value, first)| if value.is_empty() { (*first).to_owned() } else { value }).collect())
}

/// The values for the top, right, bottom and left.
fn sides(value: &str) -> Option<Vec<String>> {
    let words = border_parts(value)?;
    let right = words.get(1).or(words.first())?;
    Some([words[0], right, words.get(2).unwrap_or(&words[0]), words.get(3).unwrap_or(right)].iter().map(|&word| word.to_owned()).collect())
}

/// The place of a `/` outside of brackets.
fn slash(value: &str) -> Option<usize> {
    let mut depth = 0usize;
    value.bytes().position(|byte| { match byte { b'(' => depth += 1, b')' => depth = depth.saturating_sub(1), _ => {} } depth == 0 && byte == b'/' })
}

/// One alignment for both axes, or two with one word or more each.
fn alignments(name: &str, value: &str) -> Option<Vec<String>> {
    let fits = |block: &str, inline: &str| {
        let both = (block.to_ascii_lowercase(), inline.to_ascii_lowercase());
        let (block, inline) = (&*both.0, &*both.1);
        match name {
            "place-content" => flex_alignment_value("align-content", block) && flex_alignment_value("justify-content", inline),
            "place-items" => flex_alignment_value("align-items", block) && specified_grid_alignment("justify-items", inline).is_some(),
            _ => flex_alignment_value("align-self", block) && specified_grid_alignment("justify-self", inline).is_some(),
        }
    };
    if fits(value, value) { return Some(vec![value.to_owned(); 2]); }
    value.match_indices(|c: char| c.is_ascii_whitespace()).map(|(at, _)| (syntax::trim(&value[..at]), syntax::trim(&value[at..])))
        .find(|(block, inline)| fits(block, inline)).map(|(block, inline)| vec![block.to_owned(), inline.to_owned()])
}

/// The longhands of `background`, with a value of each layer.
fn background(value: &str) -> Option<Vec<String>> {
    let items = shorthand_names::items(value)?;
    let mut values = vec![String::new(); BACKGROUND.len()];
    let layers: Vec<&[&str]> = items.split(|item| *item == ",").collect();
    for (at, layer) in layers.iter().enumerate() {
        let mut own: [Vec<&str>; 8] = Default::default();
        let mut sized = false;
        for &item in *layer {
            let lower = item.to_ascii_lowercase();
            let place = match &*lower {
                "/" => { sized = true; continue; }
                "none" => 0,
                "scroll" | "fixed" | "local" => 4,
                // One box is for the place and for the clip. `text` clips only.
                "text" => 6,
                "border-box" | "padding-box" | "content-box" => if own[5].is_empty() { 5 } else { 6 },
                "repeat-x" | "repeat-y" | "repeat" | "no-repeat" | "space" | "round" => 3,
                lower if parse_solid_color(lower).is_some() => 7,
                lower if shorthand_names::function(lower).is_some_and(|name| !math::is_function(name)) => 0,
                // At most two sizes follow the `/`.
                _ => if sized && own[2].len() < 2 { 2 } else { 1 },
            };
            if place != 2 { sized = false; }
            own[place].push(item);
        }
        if own[6].is_empty() { own[6] = own[5].clone(); }
        for (place, own) in own.iter().enumerate() {
            // Only the last layer has a color.
            if place == 7 && at + 1 < layers.len() { continue; }
            if at > 0 && place != 7 { values[place].push_str(", "); }
            values[place].push_str(&if own.is_empty() { BACKGROUND[place].to_owned() } else { own.join(" ") });
        }
    }
    Some(values)
}

fn same(one: &str, other: &str) -> bool { one.eq_ignore_ascii_case(other) }

/// The shortest of up to four values for the sides.
fn short(values: &[&str]) -> String {
    let long = if !same(values[1], values[3]) { 4 } else if !same(values[0], values[2]) { 3 } else if !same(values[0], values[1]) { 2 } else { 1 };
    values[..long].join(" ")
}

/// The value of a shorthand that sets these values. Nothing when none does.
pub(crate) fn join(name: &str, values: &[&str]) -> Option<String> {
    let parts = parts(name)?;
    if values.len() != parts.len() || values.iter().any(|value| value.is_empty()) { return None; }
    if values.iter().any(|value| wide(value)) { return values.iter().all(|value| same(value, values[0])).then(|| values[0].to_owned()); }
    let mut tries = Vec::new();
    let without = |values: &[&str], all: &str| {
        let words: Vec<&str> = values.iter().zip(first(name).unwrap_or(&[])).filter(|(value, first)| !same(value, first)).map(|(value, _)| *value).collect();
        if words.is_empty() { all.to_owned() } else { words.join(" ") }
    };
    match name {
        "margin" | "padding" | "inset" | "border-width" | "border-style" | "border-color" => tries.push(short(values)),
        "border-radius" => {
            let axes: Vec<(&str, &str)> = values.iter().map(|value| border_parts(value).and_then(|both| Some((*both.first()?, *both.last()?)))).collect::<Option<_>>()?;
            let (x, y): (Vec<_>, Vec<_>) = axes.into_iter().unzip();
            let (x, y) = (short(&x), short(&y));
            tries.push(if same(&x, &y) { x } else { format!("{x} / {y}") });
        }
        "flex" => tries.push(values.join(" ")),
        "grid-column" => tries.extend([values[0].to_owned(), values.join(" / ")]),
        "text-align" => tries.extend([values[0].to_owned(), "justify-all".to_owned()]),
        "white-space" => {
            tries.extend(["normal", "pre", "nowrap", "pre-wrap", "pre-line", "break-spaces"].map(str::to_owned));
            tries.push(without(values, "normal"));
        }
        "background" => tries.push(layer(values)),
        name if border(name) => {
            let each = parts.len() / 3;
            let one: Vec<&str> = (0..3).map(|at| values[at * each]).collect();
            tries.push(without(&one, "medium"));
        }
        "flex-flow" => tries.push(without(values, "row")),
        "list-style" => tries.push(without(values, "outside")),
        "vertical-align" => tries.push(without(values, "baseline")),
        "text-decoration" | "text-emphasis" => tries.push(without(values, "none")),
        _ => tries.extend([values[0].to_owned(), values.join(" ")]),
    }
    // Each way back is the proof, whatever the values are.
    tries.into_iter().find(|text| split(name, text).is_some_and(|back| back.iter().zip(values).all(|(back, value)| same(back, value))))
}

/// One layer of a background.
fn layer(values: &[&str]) -> String {
    let mut words: Vec<&str> = Vec::new();
    let other = |at: usize| !same(values[at], BACKGROUND[at]);
    if other(0) { words.push(values[0]); }
    if other(1) || other(2) { words.push(values[1]); }
    if other(2) { words.extend(["/", values[2]]); }
    if other(3) { words.push(values[3]); }
    if other(4) { words.push(values[4]); }
    if other(5) || other(6) { words.push(values[5]); if !same(values[5], values[6]) { words.push(values[6]); } }
    if other(7) { words.push(values[7]); }
    if words.is_empty() { "none".to_owned() } else { words.join(" ") }
}
