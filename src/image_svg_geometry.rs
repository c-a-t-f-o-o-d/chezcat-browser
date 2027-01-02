//! Element-specific SVG geometry values in user coordinates.
//! https://www.w3.org/TR/SVG2/geometry.html
use super::*;
use length::{Length, Units};
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Value {
    Auto,
    Length(Length),
}
impl Value {
    /// The computed value. A length out of range is an error.
    fn text(&self) -> ImageResult<String> {
        match self {
            Self::Auto => Ok("auto".into()),
            Self::Length(length) => length.text(),
        }
    }
    pub(super) fn resolve(&self, reference: f64) -> ImageResult<Option<f64>> {
        match self {
            Self::Auto => Ok(None),
            Self::Length(length) => length.resolve(reference).map(Some),
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Geometry {
    values: [Value; 9],
}
impl Default for Geometry {
    fn default() -> Self {
        let zero = Value::Length(Length::default());
        Self {
            values: [
                zero.clone(),
                zero.clone(),
                zero.clone(),
                zero.clone(),
                zero,
                Value::Auto,
                Value::Auto,
                Value::Auto,
                Value::Auto,
            ],
        }
    }
}
pub(super) fn property(key: &str) -> Option<usize> {
    Some(match key {
        "x" => 0,
        "y" => 1,
        "cx" => 2,
        "cy" => 3,
        "r" => 4,
        "rx" => 5,
        "ry" => 6,
        "width" => 7,
        "height" => 8,
        _ => return None,
    })
}
fn applies(tag: &str, index: usize, outer: bool) -> bool {
    match index {
        0 | 1 => matches!(tag, "svg" | "symbol" | "use" | "rect" | "image" | "foreignObject"),
        2 | 3 => matches!(tag, "circle" | "ellipse"),
        4 => tag == "circle",
        5 | 6 => matches!(tag, "rect" | "ellipse"),
        7 | 8 => matches!(tag, "svg" | "symbol" | "use" | "rect" | "image" | "foreignObject"),
        _ => false,
    }
}
pub(super) fn parse(text: &str, css: bool, auto: bool, units: Units) -> ImageResult<Option<Value>> {
    if text.trim().eq_ignore_ascii_case("auto") {
        return Ok(auto.then_some(Value::Auto));
    }
    Ok(length::parse(text, css, units)?.map(Value::Length))
}
pub(super) fn apply(
    style: &mut Style,
    parent: &Style,
    tag: &str,
    key: &str,
    text: &str,
    css: bool,
    outer: bool,
) -> ImageResult<()> {
    let Some(index) = property(key) else {
        return Ok(());
    };
    if !applies(tag, index, outer) {
        return Ok(());
    }
    let initial = Geometry::default().values[index].clone();
    let text = text.trim();
    let value = if text.eq_ignore_ascii_case("inherit") {
        parent
            .geometry
            .as_deref()
            .map_or(initial, |g| g.values[index].clone())
    } else if text.eq_ignore_ascii_case("initial") || text.eq_ignore_ascii_case("unset") {
        initial
    } else if matches!(text, "revert" | "revert-layer") {
        return Err("SVG geometry cascade rollback is not implemented.".into());
    } else {
        match parse(text, css, index >= 5, style.units())? {
            // A negative size leaves the initial value.
            Some(Value::Length(length)) if index >= 4 => length.nonnegative().map_or(initial, Value::Length),
            Some(value) => value,
            None => return Ok(()),
        }
    };
    Arc::make_mut(
        style
            .geometry
            .get_or_insert_with(|| Arc::new(Geometry::default())),
    )
    .values[index] = value;
    Ok(())
}
pub(super) fn resolve(style: &Style, key: &str, reference: f64) -> ImageResult<Option<f64>> {
    let index = property(key).ok_or("Unknown SVG geometry property.")?;
    if style.geometry_unknown&(1<<index)!=0 {return Err("SVG computed geometry is unavailable.".into());}
    style
        .geometry
        .as_deref()
        .map_or_else(|| Geometry::default().values[index].resolve(reference), |g| g.values[index].resolve(reference))
}
/// The computed value of a property. Without a style it is the initial one.
pub(super) fn text(style: Option<&Geometry>, key: &str) -> ImageResult<String> {
    let index = property(key).ok_or("Unknown SVG geometry property.")?;
    style.map_or_else(|| Geometry::default().values[index].text(), |own| own.values[index].text())
}
pub(super) fn font_size(
    style: &mut Style,
    parent: &Style,
    text: &str,
    css: bool,
) -> ImageResult<()> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("inherit") || text.eq_ignore_ascii_case("unset") {
        style.font_size = parent.font_size;
        return Ok(());
    }
    if text.eq_ignore_ascii_case("initial") {
        style.font_size = 16.;
        return Ok(());
    }
    if let Some(value) = computed_font_size(text, parent, css)? {
        style.font_size = value;
    }
    Ok(())
}

/// A valid font size against its parent, including the CSS size keywords.
pub(super) fn computed_font_size(text: &str, parent: &Style, css: bool) -> ImageResult<Option<f64>> {
    let size = match text.to_ascii_lowercase().as_str() {
        "xx-small" => 9.,
        "x-small" => 10.,
        "small" => 13.,
        "medium" => 16.,
        "large" => 18.,
        "x-large" => 24.,
        "xx-large" => 32.,
        "xxx-large" => 48.,
        "smaller" => parent.font_size / 1.2,
        "larger" => parent.font_size * 1.2,
        _ => {
            return length::parse(text, css, parent.units())?.and_then(Length::nonnegative)
                .map(|value| value.resolve(parent.font_size)).transpose();
        }
    };
    Ok(Some(size))
}

pub(super) fn valid(tag: &str, key: &str, text: &str, outer: bool) -> ImageResult<bool> {
    let Some(index) = property(key) else { return Ok(false); };
    if !applies(tag,index,outer) { return Ok(false); }
    if matches!(text.trim().to_ascii_lowercase().as_str(),"inherit"|"initial"|"unset"|"revert"|"revert-layer") { return Ok(true); }
    Ok(match parse(text,true,index>=5,length::Units{letters:[Some(0.);10],..Style::default().units()})? {
        // A size below zero is no value, so that an earlier one stays.
        Some(Value::Length(length)) if index >= 4 => length.nonnegative().is_some(),
        value => value.is_some(),
    })
}
