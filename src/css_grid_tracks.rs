//! Explicit grid column tracks and numeric row-flow placement.
//! https://www.w3.org/TR/2025/CRD-css-grid-2-20250326/#track-sizing
use super::*;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Breadth {
    Auto,
    MinContent,
    MaxContent,
    Length(Length),
    Flex(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Track {
    pub(crate) min: Breadth,
    pub(crate) max: Breadth,
}

/// None denotes the initial implicit grid. An explicit list is shared while
/// styles are copied; repeat expansion is admitted before allocating it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridColumns(pub(crate) Option<Arc<Vec<Track>>>);

impl GridColumns {
    pub(crate) fn tracks(&self) -> Option<&[Track]> {
        self.0.as_deref().map(Vec::as_slice)
    }
}

fn wide(value: &str) -> bool {
    matches!(value, "inherit" | "initial" | "unset" | "revert" | "revert-layer")
}

fn breadth(source: &str, flexible: bool) -> Option<Breadth> {
    Some(match source {
        "auto" => Breadth::Auto,
        "min-content" => Breadth::MinContent,
        "max-content" => Breadth::MaxContent,
        _ if source.ends_with("fr") && flexible => {
            let number = &source[..source.len() - 2];
            let value = syntax::whole_number(number)? as f32;
            if value < 0.0 { return None; }
            Breadth::Flex(value)
        }
        _ => Breadth::Length(sizing_value(source, Length::Auto).filter(|v| *v != Length::Auto)?),
    })
}

fn split_comma(source: &str) -> Option<(&str, &str)> {
    let mut level = 0usize;
    let mut comma = None;
    for (at, byte) in source.bytes().enumerate() {
        match byte {
            b'(' => level += 1,
            b')' => level = level.checked_sub(1)?,
            b',' if level == 0 => { if comma.replace(at).is_some() { return None; } }
            _ => {}
        }
    }
    if level != 0 { return None; }
    let comma = comma?;
    Some((source[..comma].trim_ascii(), source[comma + 1..].trim_ascii()))
}

fn track(source: &str) -> Option<Track> {
    if let Some(body) = source.strip_prefix("minmax(").and_then(|v| v.strip_suffix(')')) {
        let (min, max) = split_comma(body)?;
        return Some(Track { min: breadth(min, false)?, max: breadth(max, true)? });
    }
    let value = breadth(source, true)?;
    Some(Track { min: if matches!(value, Breadth::Flex(_)) { Breadth::Auto } else { value.clone() }, max: value })
}

fn reserve(tracks: &mut Vec<Track>, count: usize, budget: &mut custom_properties::Budget) -> Result<(), ()> {
    budget.work(count)?;
    let size = std::mem::size_of::<Track>();
    let bytes = count.checked_add(tracks.len()).and_then(|n| n.checked_mul(size)).ok_or(())?;
    budget.copy(bytes)?;
    tracks.try_reserve_exact(count).map_err(|_| ())
}

fn list(source: &str, repeats: bool, budget: &mut custom_properties::Budget) -> Result<Option<Vec<Track>>, ()> {
    let bytes = source.as_bytes();
    let mut at = 0;
    let mut tracks = Vec::new();
    while at < bytes.len() {
        while bytes.get(at).is_some_and(u8::is_ascii_whitespace) { at += 1; }
        if at == bytes.len() { break; }
        let start = at;
        let mut level = 0usize;
        while at < bytes.len() {
            match bytes[at] {
                b'(' => level += 1,
                b')' => { let Some(next) = level.checked_sub(1) else { return Ok(None); }; level = next; }
                b if b.is_ascii_whitespace() && level == 0 => break,
                _ => {}
            }
            at += 1;
        }
        if level != 0 { return Ok(None); }
        let token = &source[start..at];
        if let Some(body) = token.strip_prefix("repeat(").and_then(|v| v.strip_suffix(')')) {
            if !repeats { return Ok(None); }
            let Some((count, body)) = split_comma(body) else { return Ok(None); };
            let count = if math::starts(count) {
                let Some(count) = self::count(count, 1) else { return Ok(None); };
                count as usize
            } else {
                let digits = count.strip_prefix('+').unwrap_or(count);
                if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) { return Ok(None); }
                digits.parse::<usize>().map_err(|_| ())?
            };
            if count == 0 { return Ok(None); }
            let Some(repeated) = list(body, false, budget)? else { return Ok(None); };
            let total = repeated.len().checked_mul(count).ok_or(())?;
            reserve(&mut tracks, total, budget)?;
            for _ in 0..count { tracks.extend_from_slice(&repeated); }
        } else {
            let Some(track) = track(token) else { return Ok(None); };
            reserve(&mut tracks, 1, budget)?;
            tracks.push(track);
        }
    }
    Ok((!tracks.is_empty()).then_some(tracks))
}

fn parse(source: &str, budget: &mut custom_properties::Budget) -> Result<Option<GridColumns>, ()> {
    budget.work(source.len().saturating_mul(4))?;
    budget.copy(source.len().saturating_mul(2))?;
    let cleaned = without_comments(source);
    let value = cleaned.trim_ascii().to_ascii_lowercase();
    if value == "none" { return Ok(Some(GridColumns::default())); }
    if math::contained(&value) {
        let (work, copies) = sizing_math::cost(&value);
        budget.work(work)?; budget.copy(copies)?;
    }
    list(&value, true, budget).map(|value| value.map(|tracks| GridColumns(Some(Arc::new(tracks)))))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum GridLine {
    #[default]
    Auto,
    Line(i32),
    Span(usize),
}

/// A whole number, also from a calculation, which ends at the least one allowed.
fn count(source: &str, least: i32) -> Option<i32> {
    if math::starts(source) { return sizing_math::integer(source).map(|value| value.max(least)); }
    source.parse().ok().filter(|value| *value >= least)
}

fn grid_line(value: &str) -> Option<GridLine> {
    match border_parts(value)?[..] {
        ["auto"] => Some(GridLine::Auto),
        // There is no line with the number zero.
        [line] => count(line, i32::MIN).filter(|line| *line != 0).map(GridLine::Line),
        ["span", size] | [size, "span"] => count(size, 1).map(|size| GridLine::Span(size as usize)),
        _ => None,
    }
}

/// The parts of a value between slashes that are not in a function.
fn between_slashes(value: &str) -> Vec<&str> {
    let mut level = 0usize;
    value.split(|ch| {
        match ch { '(' => level += 1, ')' => level = level.saturating_sub(1), _ => {} }
        ch == '/' && level == 0
    }).collect()
}

fn placement(name: &str, value: &str, mut lines: [GridLine; 2]) -> Option<[GridLine; 2]> {
    match name {
        "grid-column-start" => lines[0] = grid_line(value)?,
        "grid-column-end" => lines[1] = grid_line(value)?,
        "grid-column" => lines = match between_slashes(value)[..] {
            [start] => [grid_line(start)?, GridLine::Auto],
            [start, end] => [grid_line(start)?, grid_line(end)?],
            _ => return None,
        },
        _ => return None,
    }
    Some(lines)
}

/// Whether a declaration of `grid-column` or one of its parts is valid.
pub(super) fn valid_place(name: &str, value: &str) -> bool { placement(name, value.trim(), [GridLine::Auto; 2]).is_some() }

fn apply_placement(
    style: &mut Style, parent: &Style, name: &str, value: &str, variable: bool,
) {
    let mut next = style.grid_column;
    if !wide(value) {
        if let Some(parsed) = placement(name, value, next) {
            next = parsed;
        } else if !variable {
            return;
        } else {
            next = placement(name, "auto", next).unwrap();
        }
    } else {
        let source = match value {
            "inherit" => parent.grid_column,
            _ => [GridLine::Auto; 2],
        };
        match name {
            "grid-column-start" => next[0] = source[0],
            "grid-column-end" => next[1] = source[1],
            _ => next = source,
        }
    }
    style.grid_column = next;
}

pub(super) fn apply(
    style: &mut Style, parent: &Style, declaration: &Declaration,
    variables: &custom_properties::Variables,
    budget: &mut custom_properties::Budget,
) -> Result<(), ()> {
    let variable = custom_properties::has_var(&declaration.value);
    let substituted;
    let source = if variable {
        substituted = variables.substitute(&declaration.value, budget)?;
        substituted.as_deref().unwrap_or("unset")
    } else { &declaration.value };
    budget.work(source.len())?;
    budget.copy(source.len())?;
    let value = source.trim_ascii().to_ascii_lowercase();
    if declaration.name != "grid-template-columns" {
        apply_placement(style, parent, &declaration.name, &value, variable);
        return Ok(());
    }
    let next = if value == "inherit" { Some(parent.grid_columns.clone()) }
        else if wide(&value) { Some(GridColumns::default()) }
        else { parse(source, budget)?.or_else(|| variable.then(GridColumns::default)) };
    if let Some(next) = next {
        style.grid_columns = next;
    }
    Ok(())
}

pub(super) fn computed(style: &mut Style, environment: Option<MediaEnvironment>, budget: &mut custom_properties::Budget) -> Result<(), ()> {
    let Some(tracks) = style.grid_columns.tracks() else { return Ok(()); };
    budget.work(tracks.len())?;
    budget.copy(tracks.len().checked_mul(std::mem::size_of::<Track>()).ok_or(())?)?;
    let mut computed = Vec::new();
    computed.try_reserve_exact(tracks.len()).map_err(|_| ())?;
    let value = |breadth| match breadth {
        Breadth::Length(length) => {
            let length = sizing_math::resolve_viewport(length, environment);
            Breadth::Length(match length {
                Length::Em(_) | Length::Rem(_) => Length::Px(length.resolve(0.0, style.font_size, style.root_font_size).unwrap()),
                Length::Calc(_) | Length::Math(_) => custom_properties::inherited_layout_length(length, style),
                _ => length,
            })
        }
        _ => breadth,
    };
    computed.extend(tracks.iter().map(|track| Track { min: value(track.min.clone()), max: value(track.max.clone()) }));
    style.grid_columns = GridColumns(Some(Arc::new(computed)));
    Ok(())
}

/// Keep author variables case-sensitive. A refusal is separate from invalid
/// syntax, so script setters can preserve the attribute and report exhaustion.
pub(crate) fn specified(source: &str, meter: &mut CssBudget<'_>) -> Result<Option<String>, String> {
    let mut budget = custom_properties::Budget::with_remaining(meter.remaining_work(), meter.remaining_copies());
    let result = (|| {
        budget.work(source.len())?; budget.copy(source.len().saturating_mul(3))?;
        let clean = without_comments(source);
        let value = clean.trim_ascii();
        let lower = value.to_ascii_lowercase();
        if wide(&lower) { return Ok(Some(lower)); }
        if custom_properties::has_var(value) {
            return Ok(custom_properties::valid_syntax(value).then(|| value.to_owned()));
        }
        Ok(parse(&lower, &mut budget)?.map(|_| lower))
    })();
    let (work, copies, _, _) = budget.usage();
    meter.work(work)?; meter.copies(copies)?;
    result.map_err(|()| "Grid track parsing work or storage allowance reached.".into())
}
