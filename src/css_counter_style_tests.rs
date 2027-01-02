use super::*;

#[test]
fn numbers_in_the_predefined_styles() {
    use ListStyle::*;
    for (style, values) in [
        (Decimal, &[(0, "0"), (-12, "-12"), (i32::MAX, "2147483647"), (i32::MIN, "-2147483648")][..]),
        (DecimalLeadingZero, &[(0, "00"), (7, "07"), (10, "10"), (-5, "-5")]),
        (LowerAlpha, &[(1, "a"), (26, "z"), (27, "aa"), (702, "zz"), (703, "aaa"), (0, "0"), (-1, "-1")]),
        (UpperLatin, &[(28, "AB")]),
        (LowerRoman, &[(4, "iv"), (1994, "mcmxciv"), (3999, "mmmcmxcix"), (4000, "4000"), (0, "0")]),
        (UpperRoman, &[(49, "XLIX")]),
        (Disc, &[(3, "\u{2022}")]), (Circle, &[(3, "\u{25e6}")]), (Square, &[(3, "\u{25aa}")]), (None, &[(3, "")]),
    ] {
        for (value, wanted) in values { assert_eq!(representation(style, *value), *wanted, "{style:?} {value}"); }
    }
}
