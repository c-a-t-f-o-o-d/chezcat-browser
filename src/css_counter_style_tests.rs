use super::*;

#[test]
fn numbers_in_the_predefined_styles() {
    use ListStyle::*;
    let styles = Styles::default();
    for (style, values) in [
        (Decimal, &[(0, "0"), (-12, "-12"), (i32::MAX, "2147483647"), (i32::MIN, "-2147483648")][..]),
        (DecimalLeadingZero, &[(0, "00"), (7, "07"), (10, "10"), (-5, "-5")]),
        (LowerAlpha, &[(1, "a"), (26, "z"), (27, "aa"), (702, "zz"), (703, "aaa"), (0, "0"), (-1, "-1")]),
        (UpperLatin, &[(28, "AB")]),
        (LowerRoman, &[(4, "iv"), (1994, "mcmxciv"), (3999, "mmmcmxcix"), (4000, "4000"), (0, "0")]),
        (UpperRoman, &[(49, "XLIX")]),
        (Disc, &[(3, "\u{2022}")]), (Circle, &[(3, "\u{25e6}")]), (Square, &[(3, "\u{25aa}")]), (None, &[(3, "")]),
    ] {
        for (value, wanted) in values { assert_eq!(styles.representation(&style, *value), *wanted, "{style:?} {value}"); }
    }
}

/// The marker of one number in a predefined style.
fn marker(name: &str, value: i32) -> String { Styles::default().marker(&list_style::kind(name).unwrap(), value).unwrap() }

/// Examples of the sections 6 and 7 of the standard, and the ends of ranges.
#[test]
fn numbers_in_the_scripts_of_the_world() {
    for (name, values) in [
        ("arabic-indic", &[(120, "\u{661}\u{662}\u{660}. ")][..]), ("persian", &[(45, "\u{6f4}\u{6f5}. ")]), ("thai", &[(-3, "-๓. ")]), ("tibetan", &[(10, "༡༠. ")]),
        ("cambodian", &[(7, "៧. ")]), ("khmer", &[(7, "៧. ")]), ("mongolian", &[(9, "᠙. ")]),
        ("cjk-decimal", &[(0, "〇、"), (10, "一〇、"), (-1, "-1、")]),
        ("lower-greek", &[(1, "α. "), (18, "σ. "), (24, "ω. "), (25, "αα. ")]),
        ("armenian", &[(1, "Ա. "), (9999, "ՔՋՂԹ. "), (10000, "10000. ")]), ("upper-armenian", &[(12, "ԺԲ. ")]), ("lower-armenian", &[(12, "ժբ. "), (0, "0. ")]),
        ("georgian", &[(1, "ა. "), (8, "ჱ. "), (10000, "ჵ. "), (19999, "ჵჰშჟთ. "), (20000, "20000. ")]),
        ("hebrew", &[(15, "טו. "), (16, "טז. "), (17, "יז. "), (115, "קטו. "), (999, "תתקצט. "), (1000, "א׳. "), (10999, "י׳תתקצט. "), (11000, "11000. ")]),
        ("hiragana", &[(1, "あ、"), (48, "ん、"), (49, "ああ、")]), ("hiragana-iroha", &[(47, "す、"), (48, "いい、")]), ("katakana", &[(2, "イ、")]), ("katakana-iroha", &[(3, "ハ、")]),
        ("cjk-earthly-branch", &[(1, "子、"), (12, "亥、"), (13, "13、"), (0, "0、")]), ("cjk-heavenly-stem", &[(10, "癸、"), (11, "11、")]),
        ("japanese-informal", &[(0, "〇、"), (1, "一、"), (10, "十、"), (111, "百十一、"), (1100, "千百、"), (-20, "マイナス二十、"), (10000, "一〇〇〇〇、")]),
        ("japanese-formal", &[(111, "壱百壱拾壱、"), (2345, "弐阡参百四拾伍、")]),
        ("korean-hangul-formal", &[(0, "영, "), (123, "일백이십삼, "), (-4, "마이너스 사, ")]), ("korean-hanja-informal", &[(119, "百十九, ")]), ("korean-hanja-formal", &[(119, "壹百壹拾九, ")]),
        ("simp-chinese-informal", &[(0, "零、"), (10, "十、"), (19, "十九、"), (110, "一百一十、"), (101, "一百零一、"), (1001, "一千零一、"), (1010, "一千零一十、"), (1100, "一千一百、"), (-6, "负六、"), (-10000, "-10000、")]),
        ("simp-chinese-formal", &[(10, "壹拾、"), (2034, "贰仟零叁拾肆、")]), ("trad-chinese-informal", &[(20, "二十、"), (-6, "負六、")]), ("trad-chinese-formal", &[(6, "陸、"), (10, "壹拾、")]),
        ("cjk-ideographic", &[(9999, "九千九百九十九、")]),
        ("ethiopic-numeric", &[(1, "፩/ "), (10, "፲/ "), (100, "፻/ "), (78010092, "፸፰፻፩፼፺፪/ "), (780100000, "፯፼፹፻፲፼/ "), (0, "0/ ")]),
        ("disclosure-open", &[(5, "▾ ")]), ("disclosure-closed", &[(5, "▸ ")]), ("disc", &[(5, "• ")]), ("decimal-leading-zero", &[(5, "05. "), (-5, "-5. ")]),
    ] {
        for (value, wanted) in values { assert_eq!(marker(name, *value), *wanted, "{name} {value}"); }
    }
    assert_eq!(marker("nothing-known", 3), "3. ", "plain numbers stand for an unknown style");
    assert_eq!(marker("UPPER-Roman", 4), "IV. ");
}

#[test]
fn a_style_without_a_name_has_its_symbols_in_the_value() {
    for (value, numbers) in [
        ("symbols('*' '\u{2020}')", &[(1, "* "), (2, "\u{2020} "), (3, "** "), (4, "\u{2020}\u{2020} "), (0, "0 ")][..]), ("SYMBOLS( cyclic '*' )", &[(1, "* "), (0, "* "), (-3, "* ")]),
        ("symbols(numeric 'a' 'b')", &[(5, "bab "), (-1, "-b ")]), ("symbols(alphabetic 'a' 'b')", &[(3, "aa ")]), ("symbols(fixed 'x' 'y')", &[(2, "y "), (3, "3 ")]), ("symbols(symbolic 'x')", &[(2, "xx ")]),
    ] {
        let kind = list_style::kind(value).expect(value);
        for (number, wanted) in numbers { assert_eq!(Styles::default().marker(&kind, *number).unwrap(), *wanted, "{value} {number}"); }
    }
    for value in ["symbols()", "symbols(cyclic)", "symbols(numeric 'a')", "symbols(alphabetic 'a')", "symbols(a)", "symbols('a' b)", "symbols(additive 'a')", "symbols('a', 'b')", "symbols('a' cyclic)", "symbols(1)", "symbols ('a')", "symbols('a') x", "other('a')", "symbols(url(a.png))"] {
        assert_eq!(list_style::kind(value), None, "{value}");
    }
    assert_eq!(list_style::kind("symbols( symbolic 'a'  \"b\")").unwrap().text(), "symbols(\"a\" \"b\")");
    assert_eq!(list_style::kind("symbols(fixed 'a')").unwrap().text(), "symbols(fixed \"a\")");
}

#[test]
fn a_very_long_number_comes_from_the_fallback() {
    let star = list_style::kind("symbols('*')").unwrap();
    assert_eq!(Styles::default().representation(&star, 250).len(), 250);
    assert_eq!(Styles::default().representation(&star, 251), "251");
    assert_eq!(Styles::default().representation(&star, i32::MAX), "2147483647");
}
