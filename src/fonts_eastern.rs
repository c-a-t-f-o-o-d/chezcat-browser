//! The installed families for Chinese, Japanese and Korean, and which of them
//! draws a character that no other font has.
use super::on_use::OnUse;
use super::{Face, Wanted};
use crate::text_language::Tag;
use std::sync::Arc;

pub(super) struct Family {
    pub(super) name: &'static str,
    /// Its name in its own language.
    pub(super) own: &'static str,
    languages: &'static [Tag],
    /// The scripts that it draws best, for a text without one of the languages.
    scripts: &'static [[u8; 4]],
}

/// The first one draws Chinese characters of a text whose language is not
/// known, because it has the most of them.
#[cfg(windows)]
pub(super) const FAMILIES: &[Family] = &[
    Family { name: "Microsoft YaHei", own: "微软雅黑", languages: &[*b"ZHS "], scripts: &[*b"hani"] },
    Family { name: "Yu Gothic", own: "游ゴシック", languages: &[*b"JAN "], scripts: &[*b"hira", *b"kana"] },
    Family { name: "Microsoft JhengHei", own: "微軟正黑體", languages: &[*b"ZHT ", *b"ZHH "], scripts: &[*b"bopo"] },
    Family { name: "Malgun Gothic", own: "맑은 고딕", languages: &[*b"KOR "], scripts: &[*b"hang"] },
];
#[cfg(not(windows))]
pub(super) const FAMILIES: &[Family] = &[];

/// The order in which the families are asked for a character.
fn order(language: Option<Tag>, script: Option<[u8; 4]>) -> impl Iterator<Item = usize> {
    let of_language = language.and_then(|language| FAMILIES.iter().position(|family| family.languages.contains(&language)));
    let of_script = script.and_then(|script| FAMILIES.iter().position(|family| family.scripts.contains(&script)));
    let first = [of_language, of_script.filter(|_| of_language != of_script)];
    first.into_iter().flatten().chain((0..FAMILIES.len()).filter(move |family| !first.contains(&Some(*family))))
}

/// The font for a character that no other font has.
pub(super) fn other(fonts: &OnUse, wanted: &Wanted, character: char, fit: &dyn Fn(&Face) -> bool) -> Option<Arc<Face>> {
    order(wanted.language, script(character)).find_map(|family| fonts.best(FAMILIES[family].name, wanted, Some(character), None).filter(|face| fit(face)))
}

fn script(character: char) -> Option<[u8; 4]> { crate::font_shaping::script(character) }

/// Whether a character belongs to the writing of these languages, or a text in
/// one of them has it.
pub(super) fn belongs(character: char, wanted: &Wanted) -> bool {
    let sign = || crate::font_shaping::script_or_signs(character).is_some();
    script(character).map_or_else(sign, |script| FAMILIES.iter().any(|family| family.scripts.contains(&script)))
        || wanted.language.is_some_and(|language| FAMILIES.iter().any(|family| family.languages.contains(&language)))
}

#[cfg(all(test, windows))]
#[path = "fonts_eastern_tests.rs"]
pub(super) mod tests;
