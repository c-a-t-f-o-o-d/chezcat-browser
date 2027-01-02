//! How a counter is written in the predefined styles.
//! Data and ranges follow CSS Counter Styles 3, 27 July 2021.
use super::*;

/// The symbol or the number without what stands around it in a marker.
pub(crate) fn representation(style: ListStyle, count: i32) -> String {
    match style {
        ListStyle::None => String::new(),
        ListStyle::Disc => "\u{2022}".into(),
        ListStyle::Circle => "\u{25e6}".into(),
        ListStyle::Square => "\u{25aa}".into(),
        ListStyle::Decimal => count.to_string(),
        ListStyle::DecimalLeadingZero if (0..10).contains(&count) => format!("0{count}"),
        ListStyle::DecimalLeadingZero => count.to_string(),
        ListStyle::LowerAlpha | ListStyle::LowerLatin => alphabetic(count, b'a'),
        ListStyle::UpperAlpha | ListStyle::UpperLatin => alphabetic(count, b'A'),
        ListStyle::LowerRoman => roman(count, false),
        ListStyle::UpperRoman => roman(count, true),
    }
}

fn alphabetic(count: i32, first: u8) -> String {
    if count <= 0 {
        return count.to_string();
    }
    let mut value = count as u32;
    let mut reverse = String::new();
    // Each iteration divides the positive i32 input by 26: at most 7 bytes.
    while value != 0 {
        value -= 1;
        reverse.push(char::from(first + (value % 26) as u8));
        value /= 26;
    }
    reverse.chars().rev().collect()
}

fn roman(count: i32, upper: bool) -> String {
    // The selected predefined additive styles specify this inclusive range.
    if !(1..=3999).contains(&count) {
        return count.to_string();
    }
    let mut value = count;
    let mut result = String::new();
    for (weight, symbol) in [
        (1000, "m"), (900, "cm"), (500, "d"), (400, "cd"),
        (100, "c"), (90, "xc"), (50, "l"), (40, "xl"),
        (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i"),
    ] {
        while value >= weight {
            result.push_str(symbol);
            value -= weight;
        }
    }
    if upper {
        result.make_ascii_uppercase();
    }
    result
}

#[cfg(test)]
#[path = "css_counter_style_tests.rs"]
mod tests;
