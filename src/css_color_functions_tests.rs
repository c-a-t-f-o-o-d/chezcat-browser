use super::*;

fn solid(text: &str) -> u32 {
    match color_function(text) {
        Some(ColorFunction::Solid(color)) => color,
        other => panic!("{text}: {other:?}"),
    }
}

/// Every channel differs by at most one step from the expected color.
fn near(text: &str, expected: u32) {
    let color = solid(text);
    for shift in [24, 16, 8, 0] {
        assert!((color >> shift & 255).abs_diff(expected >> shift & 255) <= 1, "{text}: {color:08x}, not {expected:08x}");
    }
}

#[test]
fn color_functions_follow_their_hue_and_channel_definitions() {
    for (text, expected) in [
        ("hsl(120 100% 25%)", 0xff008000),
        ("HSL(0.5turn, 100%, 50%)", 0xff00ffff),
        ("hsla(-120, 100%, 50%, .5)", 0x800000ff),
        ("hsl(480deg 100 50 / 20%)", 0x3300ff00),
        ("hsl(none 0% 60%)", 0xff999999),
        ("hwb(60 0% 0%)", 0xffffff00),
        ("hwb(200grad 20% 20%)", 0xff33cccc),
        ("hwb(10 60% 60%)", 0xff808080),
        ("rgb(none 50% 255)", 0xff0080ff),
        ("rgb(300 -5 0 / 2)", 0xffff0000),
        ("color(srgb 1 50% 0 / 50%)", 0x80ff8000),
        ("color(srgb-linear .5 .5 .5)", 0xffbcbcbc),
    ] {
        assert_eq!(solid(text), expected, "{text}");
    }
}

#[test]
fn color_functions_convert_wide_spaces_to_srgb() {
    for (text, expected) in [
        ("lab(50% 0 0)", 0xff777777),
        ("lab(29.2345% 39.3825 20.0664)", 0xff7d2329),
        ("lab(100 0 0)", 0xffffffff),
        ("lch(52.2345% 72.2 56.2)", 0xffc65d07),
        ("oklab(40.101% 0.1147 0.0453)", 0xff7d2329),
        ("oklch(62.8% .2577 29.23)", 0xffff0000),
        ("oklab(1 0 0)", 0xffffffff),
        // The same red in every space.
        ("color(display-p3 0.917488 0.200287 0.138561)", 0xffff0000),
        ("color(a98-rgb 0.858659 0 0)", 0xffff0000),
        ("color(prophoto-rgb 0.702245 0.275724 0.103578)", 0xffff0000),
        ("color(rec2020 0.791977 0.230976 0.0737621)", 0xffff0000),
        ("color(xyz 0.412391 0.212639 0.0193308)", 0xffff0000),
        ("color(xyz-d50 0.436066 0.222493 0.0139239)", 0xffff0000),
    ] {
        near(text, expected);
    }
    for space in ["srgb", "srgb-linear", "display-p3", "display-p3-linear", "a98-rgb", "prophoto-rgb", "rec2020"] {
        near(&format!("color({space} 1 1 1)"), 0xffffffff);
        near(&format!("color({space} 0 0 0)"), 0xff000000);
    }
    // Colors outside the range of sRGB are limited per channel.
    near("color(display-p3 0 1 0)", 0xff00ff00);
}

#[test]
fn color_functions_separate_invalid_from_unevaluated_syntax() {
    for text in [
        "red", "#fff", "hsl(1)", "hsl(1 2% 3% 4%)", "hsl(1, 2, 3)", "hsl(none, 2%, 3%)", "hsl(1%, 2%, 3%)", "hsl(1 2% 3%",
        "hwb(1, 2%, 3%)", "lab(1, 2, 3)", "lab(1deg 2 3)", "rgb(1, 2%, 3)", "rgb(1, 2, 3, none)", "rgb(1 2 3 / / 1)",
        "rgb(1 2 3 / 1 2)", "rgb(1, 2, 3 / 1)", "color(1 1 1)", "color(unknown 1 1 1)", "color(srgb 1 1)", "color(srgb, 1, 1, 1)",
        "oklch(nonsense)", "nonsense(1 2 3)", "hsl(1e999 0% 0%)", "rgb((1) 2 3))", "",
    ] {
        assert_eq!(color_function(text), None, "{text}");
    }
    for text in ["rgb(from red r g b)", "rgb(calc(1 + 2) 0 0)", "color-mix(in srgb, red, blue)", "light-dark(red, blue)"] {
        assert_eq!(color_function(text), Some(ColorFunction::Unsupported), "{text}");
    }
}
