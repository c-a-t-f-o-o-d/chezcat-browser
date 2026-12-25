use super::*;

fn solid(text: &str) -> u32 {
    match parse_solid_color(text) {
        Some(ParsedColor::Solid(color)) => color,
        other => panic!("{text}: {other:?}"),
    }
}

/// Every channel differs by at most one step from the expected color.
fn near(text: &str, expected: u32) {
    close(text, solid(text), expected);
}

fn close(text: &str, color: u32, expected: u32) {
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
        // Linear light of 0.627404, 0.069097 and 0.016391 with a gamma of 2.4.
        ("color(rec2020 0.823435 0.328461 0.180314)", 0xffff0000),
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
fn color_functions_refuse_invalid_values() {
    for text in [
        "", "nonsense", "#", "#12345", "#gggggg", "red blue", "hsl(1)", "hsl(1 2% 3% 4%)", "hsl(1, 2, 3)", "hsl(none, 2%, 3%)",
        "hsl(1%, 2%, 3%)", "hsl(1 2% 3%", "hwb(1, 2%, 3%)", "lab(1, 2, 3)", "lab(1deg 2 3)", "rgb(1, 2%, 3)", "rgb(1, 2, 3, none)",
        "rgb(1 2 3 / / 1)", "rgb(1 2 3 / 1 2)", "rgb(1, 2, 3 / 1)", "rgb(1,, 2, 3)", "rgb(1, 2, 3,)", "color(1 1 1)",
        "color(unknown 1 1 1)", "color(srgb 1 1)", "color(srgb, 1, 1, 1)", "oklch(nonsense)", "nonsense(1 2 3)",
        "hsl(1e999 0% 0%)", "rgb((1) 2 3))", "rgb(1 2 3) 4", "rgb (1 2 3)",
        // Calculations with a wrong type.
        "rgb(calc(1deg) 0 0)", "rgb(calc(1px) 0 0)", "hsl(calc(10%) 0% 0%)", "rgb(calc(1 + 2%) 0 0)", "rgb(calc(1), 2%, 3%)", "rgb(0 0 0 / min(2, 80%))",
        "color-mix(red, blue 101%)", "color-mix(red, blue -1%)", "color-mix(in srgb)", "color-mix(in srgb, )", "color-mix()",
        "color-mix(in nonsense, red, blue)", "color-mix(in srgb shorter hue, red, blue)", "color-mix(in lch shorter, red, blue)",
        "color-mix(in lch sideways hue, red, blue)", "color-mix(srgb, red, blue)", "color-mix(in srgb, red 10% 20%, blue)",
        "color-mix(in srgb red, blue)", "color-mix(in srgb, red 10, blue)",
        "rgb(from red r, g, b)", "rgb(from red r g)", "rgb(from red r g x)", "rgb(from red h g b)", "rgb(from r g b)", "rgb(r g b)",
        "hsl(from red r s l)", "color(from red r g b)", "rgb(from nonsense r g b)", "rgb(from red calc(r + 1%) g b)",
        "alpha(red / 0.5)", "alpha(from red)", "alpha(from red / 1deg)", "alpha(from red / r)", "light-dark(red)",
        "light-dark(red, nonsense)", "light-dark(red blue)", "contrast-color(red, blue)", "contrast-color()",
        "device-cmyk(0 0 0)", "device-cmyk(0, 0, 0, 10%)", "device-cmyk(0, 0, 0, 0, 0)",
    ] {
        assert_eq!(parse_solid_color(text), None, "{text}");
    }
}

#[test]
fn color_values_can_be_written_without_spaces_and_with_comments() {
    for (text, expected) in [
        ("rgb(1 2 3/50%)", 0x80010203),
        ("hsl(120 100%25%)", 0xff008000),
        ("rgb(10+20-30)", 0xff0a1400),
        ("rgb(calc(1)calc(2)3)", 0xff010203),
        ("RGB(/* red */ 1/**/2 3)", 0xff010203),
        ("\n\tCrimson /**/ ", 0xffdc143c),
        ("color-mix(in srgb,#fff,#000)", 0xff808080),
    ] {
        assert_eq!(solid(text), expected, "{text}");
    }
}

#[test]
fn color_functions_calculate_their_values() {
    for (text, expected) in [
        ("rgb(calc(1 + 2) 0 0)", 0xff030000),
        ("rgb(calc(50% + 50%), 0%, max(10%, 20%))", 0xffff0033),
        ("rgb(calc(infinity) calc(-infinity) calc(nan))", 0xffff0000),
        ("hsl(calc(0.5turn - 60deg) 100% calc(25 * 1%))", 0xff008000),
        ("rgb(0 0 0 / calc(1 / 4))", 0x40000000),
    ] {
        assert_eq!(solid(text), expected, "{text}");
    }
}

/// Each result is the one of the standard's example.
#[test]
fn color_mix_gives_the_results_of_the_standard() {
    for (text, expected) in [
        ("color-mix(in lch, peru 40%, palegoldenrod)", "lch(79.7256% 40.448 84.771)"),
        ("color-mix(in lch, teal 65%, olive)", "rgb(7.7377% 52.5730% 37.3213%)"),
        ("color-mix(in oklch, teal 0%, olive 0%)", "oklch(56.19% 0.10965 152.3 / 0)"),
        ("color-mix(in oklab, teal, olive, blue)", "oklab(52.53% -0.0550 -0.0720)"),
        ("color-mix(in lch, purple 50%, plum 50%)", "rgb(68.51% 36.01% 68.29%)"),
        ("color-mix(in lch, plum, purple)", "rgb(68.51% 36.01% 68.29%)"),
        ("color-mix(in lch, purple 80%, plum 80%)", "rgb(68.51% 36.01% 68.29%)"),
        ("color-mix(in lch, purple 30%, plum 30%)", "rgb(68.51% 36.01% 68.29% / 0.6)"),
        ("color-mix(in lch, white, black)", "lch(50% 0 none)"),
        ("color-mix(in xyz, white, black)", "lch(76% 0 none)"),
        ("color-mix(in srgb, white, black)", "lch(53.4% 0 none)"),
        ("color-mix(in xyz-d50, rgb(82.02% 30.21% 35.02%) 75.23%, rgb(5.64% 55.94% 85.31%))", "rgb(72.300% 38.639% 53.557%)"),
        ("color-mix(in lch, white, blue)", "lch(64.7841% 65.6008 301.364)"),
        ("color-mix(in oklch, white, blue)", "oklch(72.601% 0.15661 264.052)"),
        ("color-mix(in srgb, white, blue)", "rgb(50% 50% 100%)"),
        ("color-mix(in hsl, color(display-p3 0 1 0) 80%, yellow)", "color(srgb -0.3387 1.0943 -0.48899)"),
        ("color-mix(in srgb, rgb(100% 0% 0% / 0.7) 25%, rgb(0% 100% 0% / 0.2))", "color(srgb 0.53846 0.46154 0 / 0.325)"),
        ("color-mix(in srgb, rgb(100% 0% 0% / 0.7) 20%, rgb(0% 100% 0% / 0.2) 60%)", "color(srgb 0.53846 0.46154 0 / 0.260)"),
        // The space is Oklab without a method, and the order of a percentage is free.
        ("color-mix(firebrick, goldenrod)", "color-mix(in oklab, 50% firebrick, goldenrod)"),
        ("color-mix(in srgb, red calc(10% * 2), blue)", "color-mix(in srgb, blue 80%, red)"),
        ("color-mix(in srgb, red)", "red"),
        ("color-mix(in srgb, red 40%)", "rgb(255 0 0 / 40%)"),
    ] {
        near(text, solid(expected));
    }
}

#[test]
fn color_mix_goes_around_the_hues_in_each_direction() {
    for (path, first, second, hue) in [
        ("", "30", "90", 60.), (" shorter hue", "30", "90", 60.), (" longer hue", "30", "90", 240.),
        (" shorter hue", "350", "30", 10.), (" shorter hue", "30", "350", 10.), (" longer hue", "350", "30", 190.),
        (" increasing hue", "30", "190", 110.), (" increasing hue", "30", "230", 130.), (" increasing hue", "230", "30", 310.),
        (" decreasing hue", "30", "190", 290.), (" decreasing hue", "190", "30", 110.),
        // Equal hues make a whole turn on the longer way.
        (" longer hue", "40", "40", 220.),
        // A missing hue is the one of the other color.
        ("", "none", "90", 90.), (" longer hue", "90", "none", 270.),
    ] {
        let text = format!("color-mix(in hsl{path}, hsl({first} 100% 50%), hsl({second} 100% 50%))");
        near(&text, solid(&format!("hsl({hue} 100% 50%)")));
    }
    // Gray takes the hue of the other color instead of red.
    near("color-mix(in hsl, gray, hsl(120 100% 50%))", solid("hsl(120 50% 50.1%)"));
    // A missing alpha is the one of the other color.
    near("color-mix(in srgb, rgb(255 0 0 / none), rgb(0 0 255 / 0.5))", solid("rgb(127.5 0 127.5 / 0.5)"));
}

/// Most results are the ones of the standard's examples.
#[test]
fn relative_colors_change_the_components_of_another_color() {
    for (text, expected) in [
        ("rgb(from indianred 255 g b)", "rgb(255 92 92)"),
        ("rgb(from darkblue 16 32 b / 0.5)", "rgb(16 32 139 / 0.5)"),
        ("lch(from peru calc(l * 0.8) c h)", "lch(49.80256 54.0114 63.6769)"),
        ("lch(from lightseagreen l c calc(h + 180))", "lch(65.4937 39.4484 370.1013)"),
        ("hsl(from lightseagreen calc(h + 180) s l)", "hsl(356.7 69.5% 41.2%)"),
        ("lab(from orchid l 0 0)", "rgb(59.515% 59.515% 59.515%)"),
        ("lch(from lch(from orchid l 0 h) l 30 h)", "rgb(72.710% 53.293% 71.224%)"),
        ("oklab(from oklab(54.3% -22.5% -5%) calc(1.0 - l) calc(a * 0.8) b)", "oklab(0.457 -0.072 -0.02)"),
        ("color(from color(display-p3 1 1 0) srgb r g calc(b + 0.5))", "rgb(100% 100% 15.37%)"),
        ("rgb(from red calc(r * .3 + g * .59 + b * .11) calc(r * .3 + g * .59 + b * .11) calc(r * .3 + g * .59 + b * .11))", "rgb(76.5 76.5 76.5)"),
        ("oklch(from oklch(78% 0.06 75 / 0.7) l c h / calc(alpha * 2))", "oklch(78% 0.06 75)"),
        ("color(from color(srgb 0 0 0 / 60%) srgb alpha 0.6 0.6 / 0.9)", "color(srgb 0.6 0.6 0.6 / 0.9)"),
        ("rgb(from rgb(0 0 0 / 60%) alpha 153 153 / 0.9)", "rgb(0.6 153 153 / 0.9)"),
        ("oklch(from hsl(none 3% 50%) calc(l * 0.8) c h)", "oklch(0.474 0.009 none)"),
        ("lch(from lch(60% 90 320) l c calc(h - 120))", "color(srgb -0.6 0.698 0.772)"),
        ("hsl(from lch(60% 90 320) calc(h - 120) s l)", "hsl(169.18 93.136% 65.531%)"),
        ("alpha(from oklch(60% 0.25 315 / 0.8) / calc(alpha * 0.5))", "oklch(60% 0.25 315 / 0.4)"),
        ("alpha(from red / 25%)", "rgb(255 0 0 / 25%)"),
        // The alpha is the one of the origin, and components can change places.
        ("rgb(from rgb(1 2 3 / 0.5) b r g)", "rgb(3 1 2 / 0.5)"),
        ("hwb(from #33cccc h w b)", "#33cccc"),
        ("color(from red xyz x y z)", "red"),
        ("rgb(from color-mix(in srgb, red, blue) r g 0)", "rgb(127.5 0 0)"),
        // Percentages and angles stand beside the names.
        ("hsl(from red 120deg 100% l)", "lime"),
    ] {
        near(text, solid(expected));
    }
}

#[test]
fn colors_choose_a_scheme_a_contrast_and_mix_inks() {
    for (text, expected) in [
        ("light-dark(red, blue)", 0xffff0000),
        ("contrast-color(navy)", 0xffffffff),
        ("contrast-color(yellow)", 0xff000000),
        ("contrast-color(white)", 0xff000000),
        ("contrast-color(rgb(from navy r g b / 0))", 0xffffffff),
        // The standard gives both results for these inks.
        ("device-cmyk(0 81% 81% 30%)", 0xffb22222),
        ("device-cmyk(0.091777 0.043303 0.312816 0.000000)", 0xffe8f4af),
        ("device-cmyk(0, 0, 0, 1)", 0xff000000),
        ("device-cmyk(none 0 0 0 / 50%)", 0x80ffffff),
        ("CanvasText", 0xff00_0000 | INITIAL_COLOR),
        ("WindowText", 0xff00_0000 | INITIAL_COLOR),
        ("ThreeDFace", solid("ButtonFace")),
    ] {
        near(text, expected);
    }
}

#[test]
fn colors_with_the_current_color_are_resolved_later() {
    let resolved = |text: &str, current: u32| {
        let color = parse_solid_color(text).unwrap_or_else(|| panic!("{text}"));
        assert!(color.needs_current(), "{text}");
        color.resolve(current)
    };
    for (text, current, expected) in [
        ("currentColor", 0x80123456, 0x80123456),
        ("color-mix(in srgb, currentcolor, blue)", 0xffff0000, 0xff800080),
        ("color-mix(in srgb, currentcolor 20%, transparent)", 0xffff0000, 0x33ff0000),
        ("rgb(from currentcolor b g r / calc(alpha / 2))", 0xff102030, 0x80302010),
        ("alpha(from currentcolor / 0.5)", 0xff102030, 0x80102030),
        ("contrast-color(currentcolor)", 0xff000080, 0xffffffff),
        ("contrast-color(currentcolor)", 0xffffff00, 0xff000000),
        ("rgb(from color-mix(in srgb, currentcolor, black) r 0 0)", 0xffff0000, 0xff800000),
    ] {
        close(text, resolved(text, current), expected);
    }
    // Nothing is left to resolve if the part with the current color is not used.
    assert_eq!(parse_solid_color("light-dark(red, currentcolor)"), Some(ParsedColor::Solid(0xffff0000)));
}

#[test]
fn nested_colors_need_little_stack() {
    let nested = |start: &str, end: &str| {
        let count = 2000 / (start.len() + end.len());
        format!("{}currentcolor{}", start.repeat(count), end.repeat(count))
    };
    std::thread::Builder::new().stack_size(128 * 1024).spawn(move || {
        for (start, end) in [("lab(from ", " l a b)"), ("color-mix(", ",#fff)"), ("contrast-color(", ")"), ("light-dark(red,", ")")] {
            let text = nested(start, end);
            let color = parse_solid_color(&text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(color.clone(), color);
            color.resolve(0xff112233);
        }
        let brackets = format!("rgb({}1{} 0 0)", "calc(".repeat(300), ")".repeat(300));
        assert_eq!(solid(&brackets), 0xff010000);
    }).unwrap().join().unwrap();
}
