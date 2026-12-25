//! The color names of CSS, in the order of the alphabet.
//! https://www.w3.org/TR/css-color-4/#named-colors

use super::INITIAL_COLOR;

const NAMES: [(&str, u32); 148] = [
    ("aliceblue", 0xf0f8ff), ("antiquewhite", 0xfaebd7), ("aqua", 0x00ffff), ("aquamarine", 0x7fffd4),
    ("azure", 0xf0ffff), ("beige", 0xf5f5dc), ("bisque", 0xffe4c4), ("black", 0x000000), ("blanchedalmond", 0xffebcd),
    ("blue", 0x0000ff), ("blueviolet", 0x8a2be2), ("brown", 0xa52a2a), ("burlywood", 0xdeb887), ("cadetblue", 0x5f9ea0),
    ("chartreuse", 0x7fff00), ("chocolate", 0xd2691e), ("coral", 0xff7f50), ("cornflowerblue", 0x6495ed),
    ("cornsilk", 0xfff8dc), ("crimson", 0xdc143c), ("cyan", 0x00ffff), ("darkblue", 0x00008b), ("darkcyan", 0x008b8b),
    ("darkgoldenrod", 0xb8860b), ("darkgray", 0xa9a9a9), ("darkgreen", 0x006400), ("darkgrey", 0xa9a9a9),
    ("darkkhaki", 0xbdb76b), ("darkmagenta", 0x8b008b), ("darkolivegreen", 0x556b2f), ("darkorange", 0xff8c00),
    ("darkorchid", 0x9932cc), ("darkred", 0x8b0000), ("darksalmon", 0xe9967a), ("darkseagreen", 0x8fbc8f),
    ("darkslateblue", 0x483d8b), ("darkslategray", 0x2f4f4f), ("darkslategrey", 0x2f4f4f), ("darkturquoise", 0x00ced1),
    ("darkviolet", 0x9400d3), ("deeppink", 0xff1493), ("deepskyblue", 0x00bfff), ("dimgray", 0x696969),
    ("dimgrey", 0x696969), ("dodgerblue", 0x1e90ff), ("firebrick", 0xb22222), ("floralwhite", 0xfffaf0),
    ("forestgreen", 0x228b22), ("fuchsia", 0xff00ff), ("gainsboro", 0xdcdcdc), ("ghostwhite", 0xf8f8ff),
    ("gold", 0xffd700), ("goldenrod", 0xdaa520), ("gray", 0x808080), ("green", 0x008000), ("greenyellow", 0xadff2f),
    ("grey", 0x808080), ("honeydew", 0xf0fff0), ("hotpink", 0xff69b4), ("indianred", 0xcd5c5c), ("indigo", 0x4b0082),
    ("ivory", 0xfffff0), ("khaki", 0xf0e68c), ("lavender", 0xe6e6fa), ("lavenderblush", 0xfff0f5),
    ("lawngreen", 0x7cfc00), ("lemonchiffon", 0xfffacd), ("lightblue", 0xadd8e6), ("lightcoral", 0xf08080),
    ("lightcyan", 0xe0ffff), ("lightgoldenrodyellow", 0xfafad2), ("lightgray", 0xd3d3d3), ("lightgreen", 0x90ee90),
    ("lightgrey", 0xd3d3d3), ("lightpink", 0xffb6c1), ("lightsalmon", 0xffa07a), ("lightseagreen", 0x20b2aa),
    ("lightskyblue", 0x87cefa), ("lightslategray", 0x778899), ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xb0c4de), ("lightyellow", 0xffffe0), ("lime", 0x00ff00), ("limegreen", 0x32cd32),
    ("linen", 0xfaf0e6), ("magenta", 0xff00ff), ("maroon", 0x800000), ("mediumaquamarine", 0x66cdaa),
    ("mediumblue", 0x0000cd), ("mediumorchid", 0xba55d3), ("mediumpurple", 0x9370db), ("mediumseagreen", 0x3cb371),
    ("mediumslateblue", 0x7b68ee), ("mediumspringgreen", 0x00fa9a), ("mediumturquoise", 0x48d1cc),
    ("mediumvioletred", 0xc71585), ("midnightblue", 0x191970), ("mintcream", 0xf5fffa), ("mistyrose", 0xffe4e1),
    ("moccasin", 0xffe4b5), ("navajowhite", 0xffdead), ("navy", 0x000080), ("oldlace", 0xfdf5e6), ("olive", 0x808000),
    ("olivedrab", 0x6b8e23), ("orange", 0xffa500), ("orangered", 0xff4500), ("orchid", 0xda70d6),
    ("palegoldenrod", 0xeee8aa), ("palegreen", 0x98fb98), ("paleturquoise", 0xafeeee), ("palevioletred", 0xdb7093),
    ("papayawhip", 0xffefd5), ("peachpuff", 0xffdab9), ("peru", 0xcd853f), ("pink", 0xffc0cb), ("plum", 0xdda0dd),
    ("powderblue", 0xb0e0e6), ("purple", 0x800080), ("rebeccapurple", 0x663399), ("red", 0xff0000),
    ("rosybrown", 0xbc8f8f), ("royalblue", 0x4169e1), ("saddlebrown", 0x8b4513), ("salmon", 0xfa8072),
    ("sandybrown", 0xf4a460), ("seagreen", 0x2e8b57), ("seashell", 0xfff5ee), ("sienna", 0xa0522d),
    ("silver", 0xc0c0c0), ("skyblue", 0x87ceeb), ("slateblue", 0x6a5acd), ("slategray", 0x708090),
    ("slategrey", 0x708090), ("snow", 0xfffafa), ("springgreen", 0x00ff7f), ("steelblue", 0x4682b4), ("tan", 0xd2b48c),
    ("teal", 0x008080), ("thistle", 0xd8bfd8), ("tomato", 0xff6347), ("turquoise", 0x40e0d0), ("violet", 0xee82ee),
    ("wheat", 0xf5deb3), ("white", 0xffffff), ("whitesmoke", 0xf5f5f5), ("yellow", 0xffff00), ("yellowgreen", 0x9acd32),
];

/// The system colors, in the order of the alphabet. The values are fixed, so
/// that a page learns nothing about the settings of the system. They follow the
/// controls that the browser draws on a light page.
/// https://www.w3.org/TR/css-color-4/#css-system-colors
const SYSTEM: [(&str, u32); 19] = [
    ("accentcolor", 0x1569b6), ("accentcolortext", 0xffffff), ("activetext", 0xff0000), ("buttonborder", 0x7c8b96),
    ("buttonface", 0xe3edf2), ("buttontext", INITIAL_COLOR), ("canvas", 0xffffff), ("canvastext", INITIAL_COLOR),
    ("field", 0xffffff), ("fieldtext", INITIAL_COLOR), ("graytext", 0x78858e), ("highlight", 0xb4d8fa),
    ("highlighttext", INITIAL_COLOR), ("linktext", 0x1569b6), ("mark", 0xffff00), ("marktext", 0x000000),
    ("selecteditem", 0x1569b6), ("selecteditemtext", 0xffffff), ("visitedtext", 0x551a8b),
];

/// Old system colors and the ones that replace them.
/// https://www.w3.org/TR/css-color-4/#deprecated-system-colors
const DEPRECATED: [(&str, &str); 23] = [
    ("activeborder", "buttonborder"), ("activecaption", "canvas"), ("appworkspace", "canvas"), ("background", "canvas"),
    ("buttonhighlight", "buttonface"), ("buttonshadow", "buttonface"), ("captiontext", "canvastext"),
    ("inactiveborder", "buttonborder"), ("inactivecaption", "canvas"), ("inactivecaptiontext", "graytext"),
    ("infobackground", "canvas"), ("infotext", "canvastext"), ("menu", "canvas"), ("menutext", "canvastext"),
    ("scrollbar", "canvas"), ("threeddarkshadow", "buttonborder"), ("threedface", "buttonface"),
    ("threedhighlight", "buttonborder"), ("threedlightshadow", "buttonborder"), ("threedshadow", "buttonborder"),
    ("window", "canvas"), ("windowframe", "buttonborder"), ("windowtext", "canvastext"),
];

fn find<T: Copy>(table: &[(&str, T)], name: &str) -> Option<T> {
    table.binary_search_by(|(known, _)| (*known).cmp(name)).ok().map(|at| table[at].1)
}

/// The color of a name in lower case.
pub(super) fn named(name: &str) -> Option<u32> {
    find(&NAMES, name).or_else(|| find(&SYSTEM, find(&DEPRECATED, name).unwrap_or(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_names_are_sorted_and_old_system_colors_have_a_replacement() {
        assert!(NAMES.is_sorted_by(|a, b| a.0 < b.0) && SYSTEM.is_sorted_by(|a, b| a.0 < b.0));
        assert!(DEPRECATED.is_sorted_by(|a, b| a.0 < b.0));
        for (name, replacement) in DEPRECATED {
            assert_eq!(named(name), named(replacement), "{name}");
            assert!(named(name).is_some(), "{name}");
        }
        for (name, color) in [
            ("aliceblue", 0xf0f8ff), ("crimson", 0xdc143c), ("forestgreen", 0x228b22), ("lightgoldenrodyellow", 0xfafad2),
            ("rebeccapurple", 0x663399), ("yellowgreen", 0x9acd32), ("aqua", 0x00ffff), ("cyan", 0x00ffff),
        ] {
            assert_eq!(named(name), Some(color), "{name}");
        }
        for (gray, grey) in NAMES.iter().filter(|(name, _)| name.contains("gray")).map(|(name, color)| (color, name.replace("gray", "grey"))) {
            assert_eq!(named(&grey), Some(*gray), "{grey}");
        }
        assert_eq!((named("Crimson"), named("transparent"), named("")), (None, None, None));
    }

    /// Text on its own background has a contrast of at least 4.5.
    #[test]
    fn system_colors_are_legible_in_pairs() {
        let light = |name: &str| {
            let color = named(name).unwrap();
            [(16, 0.2126), (8, 0.7152), (0, 0.0722)].iter().map(|(shift, share)| {
                let value = f64::from(color >> shift & 255) / 255.;
                share * if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
            }).sum::<f64>() + 0.05
        };
        for (back, front) in [
            ("canvas", "canvastext"), ("canvas", "linktext"), ("canvas", "visitedtext"), ("buttonface", "buttontext"),
            ("field", "fieldtext"), ("mark", "marktext"), ("highlight", "highlighttext"), ("selecteditem", "selecteditemtext"),
            ("accentcolor", "accentcolortext"),
        ] {
            assert!(light(back) / light(front) >= 4.5 || light(front) / light(back) >= 4.5, "{front} on {back}");
        }
    }
}
