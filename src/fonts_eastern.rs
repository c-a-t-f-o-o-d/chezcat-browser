//! Installed fonts for Chinese, Japanese and Korean. Their files are large:
//! only the character map of a font is read to find out what it has, and the
//! font itself once a text uses it.
use super::{Extent, Face, Origin, Search, Wanted};
use crate::font::{Font, Map};
use crate::text_language::Tag;
use std::sync::{Arc, OnceLock};

pub(super) struct Family {
    pub(super) name: &'static str,
    /// Its name in its own language.
    pub(super) own: &'static str,
    languages: &'static [Tag],
    /// The scripts that it draws best, for a text without one of the languages.
    scripts: &'static [[u8; 4]],
    /// Regular and bold.
    files: [&'static str; 2],
}

/// The first one draws Chinese characters of a text whose language is not
/// known, because it has the most of them.
#[cfg(windows)]
pub(super) const FAMILIES: &[Family] = &[
    Family { name: "Microsoft YaHei", own: "微软雅黑", languages: &[*b"ZHS "], scripts: &[*b"hani"], files: ["msyh.ttc", "msyhbd.ttc"] },
    Family { name: "Yu Gothic", own: "游ゴシック", languages: &[*b"JAN "], scripts: &[*b"hira", *b"kana"], files: ["YuGothR.ttc", "YuGothB.ttc"] },
    Family { name: "Microsoft JhengHei", own: "微軟正黑體", languages: &[*b"ZHT ", *b"ZHH "], scripts: &[*b"bopo"], files: ["msjh.ttc", "msjhbd.ttc"] },
    Family { name: "Malgun Gothic", own: "맑은 고딕", languages: &[*b"KOR "], scripts: &[*b"hang"], files: ["malgun.ttf", "malgunbd.ttf"] },
];
#[cfg(not(windows))]
pub(super) const FAMILIES: &[Family] = &[];

/// A family of these by one of its names.
fn named(name: &str) -> Option<usize> { FAMILIES.iter().position(|family| family.name.eq_ignore_ascii_case(name) || family.own == name) }

/// The order in which the families are asked for a character.
fn order(language: Option<Tag>, script: Option<[u8; 4]>) -> impl Iterator<Item = usize> {
    let of_language = language.and_then(|language| FAMILIES.iter().position(|family| family.languages.contains(&language)));
    let of_script = script.and_then(|script| FAMILIES.iter().position(|family| family.scripts.contains(&script)));
    let first = [of_language, of_script.filter(|_| of_language != of_script)];
    first.into_iter().flatten().chain((0..FAMILIES.len()).filter(move |family| !first.contains(&Some(*family))))
}

/// One font of a family. It has an origin when Windows has it.
#[derive(Clone, Debug, Default)]
pub(super) struct Sleeping {
    pub(super) origin: Option<Origin>,
    map: OnceLock<Option<Arc<Map>>>,
    face: OnceLock<Option<Arc<Face>>>,
}

fn style(bold: usize) -> (u16, bool) { (if bold == 1 { 700 } else { 400 }, false) }

/// The fonts of all families, regular and bold.
#[derive(Clone, Debug, Default)]
pub(super) struct Eastern(pub(super) Vec<[Sleeping; 2]>);

impl Eastern {
    /// Look where the fonts are, without reading them. One that stayed where it
    /// was keeps what is known about it.
    pub(super) fn find(search: &Search, before: Option<&Self>) -> Self {
        Self(FAMILIES.iter().enumerate().map(|(at, family)| std::array::from_fn(|bold| {
            let origin = search.origin(family.name, style(bold), family.files[bold]);
            let known = before.and_then(|before| before.0.get(at)).map(|known| &known[bold]).filter(|known| known.origin == origin);
            known.cloned().unwrap_or_else(|| Sleeping { origin, ..Sleeping::default() })
        })).collect())
    }

    pub(super) fn same(&self, other: &Self) -> bool {
        self.0.iter().flatten().map(|font| &font.origin).eq(other.0.iter().flatten().map(|font| &font.origin))
    }

    fn has(&self, family: usize, bold: usize, character: char) -> bool {
        let font = &self.0[family][bold];
        font.map.get_or_init(|| {
            font.origin.as_ref()?;
            Search::new(false).map(FAMILIES[family].name, style(bold), FAMILIES[family].files[bold]).map(Arc::new)
        }).as_ref().is_some_and(|map| map.has(character))
    }

    fn face(&self, family: usize, bold: usize) -> Option<Arc<Face>> {
        let font = &self.0[family][bold];
        font.face.get_or_init(|| {
            font.origin.as_ref()?;
            let (own, (weight, italic)) = (&FAMILIES[family], style(bold));
            let read = Search::new(false).font(own.name, (weight, italic), own.files[bold], None, |bytes, index| Font::parse_installed(bytes, index).ok().map(Arc::new))?.1;
            let extent = Extent::new(weight, italic);
            let mut face = Face::new(read, own.name.into(), extent, extent.nearest(&Wanted::new(weight, italic)));
            face.aliases = vec![own.own.into()];
            Some(Arc::new(face))
        }).clone()
    }

    /// The font of a family for a text, or for one character of it.
    fn best(&self, family: usize, wanted: &Wanted, character: Option<char>) -> Option<Arc<Face>> {
        let mut fonts = [0, 1];
        fonts.sort_by_key(|&bold| { let (weight, italic) = style(bold); Extent::new(weight, italic).rank(wanted) });
        fonts.into_iter().filter(|&bold| character.is_none_or(|character| self.has(family, bold, character)))
            .find_map(|bold| self.face(family, bold)).filter(|face| character.is_none_or(|character| face.supports(character)))
    }

    /// The font for a text that names a family.
    pub(super) fn named(&self, name: &str, wanted: &Wanted, character: Option<char>) -> Option<Arc<Face>> {
        if self.0.is_empty() { return None; }
        self.best(named(name)?, wanted, character)
    }

    /// Whether a family has a character, without reading its fonts.
    pub(super) fn draws(&self, name: &str, character: char) -> bool {
        !self.0.is_empty() && named(name).is_some_and(|family| (0..2).any(|bold| self.has(family, bold, character)))
    }

    /// The font for a character that no other font has.
    pub(super) fn other(&self, wanted: &Wanted, character: char, fit: &dyn Fn(&Face) -> bool) -> Option<Arc<Face>> {
        if self.0.is_empty() { return None; }
        order(wanted.language, script(character)).find_map(|family| self.best(family, wanted, Some(character)).filter(|face| fit(face)))
    }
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
mod tests;
