//! Installed fonts that are read once a text uses them: those with other
//! weights than regular and bold, and the large ones for Chinese, Japanese and
//! Korean. Before that only the character map of a font is read, to find out
//! what it has.
use super::{eastern, matching, sides, Extent, Face, Origin, Rank, Search, Wanted};
use crate::font::{Font, Map};
use std::sync::{Arc, OnceLock};

/// One font of a family.
pub(super) struct Own {
    pub(super) family: &'static str,
    /// The name that it has as a family of its own.
    pub(super) alone: &'static str,
    pub(super) style: (u16, bool),
    pub(super) file: &'static str,
}

const fn own(family: &'static str, alone: &'static str, style: (u16, bool), file: &'static str) -> Own { Own { family, alone, style, file } }

#[cfg(windows)]
pub(super) const FONTS: &[Own] = &[
    own("Arial", "Arial Black", (900, false), "ariblk.ttf"),
    own("Segoe UI", "Segoe UI Light", (300, false), "segoeuil.ttf"),
    own("Segoe UI", "Segoe UI Light", (300, true), "seguili.ttf"),
    own("Segoe UI", "Segoe UI Semilight", (350, false), "segoeuisl.ttf"),
    own("Segoe UI", "Segoe UI Semilight", (350, true), "seguisli.ttf"),
    own("Segoe UI", "Segoe UI Semibold", (600, false), "seguisb.ttf"),
    own("Segoe UI", "Segoe UI Semibold", (600, true), "seguisbi.ttf"),
    own("Segoe UI", "Segoe UI Black", (900, false), "seguibl.ttf"),
    own("Segoe UI", "Segoe UI Black", (900, true), "seguibli.ttf"),
    own("Microsoft YaHei", "", (400, false), "msyh.ttc"),
    own("Microsoft YaHei", "", (700, false), "msyhbd.ttc"),
    own("Microsoft YaHei", "Microsoft YaHei Light", (290, false), "msyhl.ttc"),
    own("Yu Gothic", "", (400, false), "YuGothR.ttc"),
    own("Yu Gothic", "", (700, false), "YuGothB.ttc"),
    own("Yu Gothic", "Yu Gothic Light", (300, false), "YuGothL.ttc"),
    own("Yu Gothic", "Yu Gothic Medium", (500, false), "YuGothM.ttc"),
    own("Microsoft JhengHei", "", (400, false), "msjh.ttc"),
    own("Microsoft JhengHei", "", (700, false), "msjhbd.ttc"),
    own("Microsoft JhengHei", "Microsoft JhengHei Light", (290, false), "msjhl.ttc"),
    own("Malgun Gothic", "", (400, false), "malgun.ttf"),
    own("Malgun Gothic", "", (700, false), "malgunbd.ttf"),
    own("Malgun Gothic", "Malgun Gothic Semilight", (300, false), "malgunsl.ttf"),
];
#[cfg(not(windows))]
pub(super) const FONTS: &[Own] = &[];

impl Own {
    fn extent(&self) -> Extent { Extent::new(self.style.0, self.style.1) }
}

/// The main name of a family that a page names.
fn family(name: &str) -> &str {
    matching::SYSTEM.iter().find(|family| family.named(name)).map(|family| family.name)
        .or_else(|| eastern::FAMILIES.iter().find(|family| crate::font::same_name(family.own, name)).map(|family| family.name)).unwrap_or(name)
}

/// A font and what is known about it. It has an origin when Windows has it.
#[derive(Clone, Debug, Default)]
pub(super) struct Sleeping {
    pub(super) origin: Option<Origin>,
    map: OnceLock<Option<Arc<Map>>>,
    pub(super) face: OnceLock<Option<Arc<Face>>>,
}

impl Sleeping {
    /// A font of which only the place is known.
    pub(super) fn at(origin: Option<Origin>) -> Self { Self { origin, ..Self::default() } }
}

/// The fonts of the list, in its order.
#[derive(Clone, Debug, Default)]
pub(super) struct OnUse(pub(super) Vec<Sleeping>);

impl OnUse {
    /// Look where the fonts are, without reading them. One that stayed where it
    /// was keeps what is known about it.
    pub(super) fn find(search: &Search, before: Option<&Self>) -> Self {
        Self(FONTS.iter().enumerate().map(|(at, own)| {
            let origin = search.origin(own.family, own.style, own.file);
            let known = before.and_then(|before| before.0.get(at)).filter(|known| known.origin == origin);
            known.cloned().unwrap_or_else(|| Sleeping::at(origin))
        }).collect())
    }

    pub(super) fn same(&self, other: &Self) -> bool { self.0.iter().map(|font| &font.origin).eq(other.0.iter().map(|font| &font.origin)) }

    /// The same fonts for another thread. One that it had before stays.
    pub(super) fn opened(&self, before: Option<&Self>) -> Self {
        Self(self.0.iter().enumerate().map(|(at, font)| {
            let known = before.and_then(|before| before.0.get(at)).filter(|known| known.origin == font.origin);
            known.cloned().unwrap_or_else(|| Sleeping::at(font.origin.clone()))
        }).collect())
    }

    fn has(&self, at: usize, character: char) -> bool {
        let (font, own) = (&self.0[at], &FONTS[at]);
        font.map.get_or_init(|| {
            sides::map_once((own.family, own.style, own.file), font.origin.as_ref(), || Search::new(false).map(own.family, own.style, own.file))
        }).as_ref().is_some_and(|map| map.has(character))
    }

    pub(super) fn face(&self, at: usize) -> Option<Arc<Face>> {
        let (font, own) = (&self.0[at], &FONTS[at]);
        font.face.get_or_init(|| sides::face_once((own.family, own.style, own.file), font.origin.as_ref(), || {
            let read = Search::new(false).font(own.family, own.style, own.file, None, |bytes, index| Font::parse_installed(bytes, index).ok().map(Arc::new))?.1;
            let extent = own.extent();
            Some(Face::new(read, own.family.into(), extent, extent.nearest(&Wanted::new(own.style.0, own.style.1))))
        })).clone()
    }

    /// The same, if Windows has it.
    pub(super) fn installed(&self, at: usize) -> Option<Arc<Face>> { self.0[at].origin.as_ref().and_then(|_| self.face(at)) }

    /// The fonts that a name leads to.
    fn named<'n>(&'n self, name: &'n str) -> impl Iterator<Item = usize> + 'n {
        let family = family(name);
        (0..self.0.len()).filter(move |&at| [FONTS[at].family, FONTS[at].alone].iter().any(|own| !own.is_empty() && crate::font::same_name(own, family)))
    }

    /// The best font of a family for a text, or for one character of it, if it
    /// is better than this rank.
    pub(super) fn best(&self, name: &str, wanted: &Wanted, character: Option<char>, than: Option<[Rank; 3]>) -> Option<Arc<Face>> {
        let mut fonts: Vec<_> = self.named(name).filter(|&at| self.0[at].origin.is_some()).map(|at| (FONTS[at].extent().rank(wanted), at))
            .filter(|(rank, _)| than.is_none_or(|than| *rank < than)).collect();
        fonts.sort_unstable();
        fonts.into_iter().filter(|(_, at)| character.is_none_or(|character| self.has(*at, character)))
            .find_map(|(_, at)| self.face(at).filter(|face| character.is_none_or(|character| face.supports(character))))
    }

    /// Whether a family has a character, without reading its fonts.
    pub(super) fn draws(&self, name: &str, character: char) -> bool { self.named(name).any(|at| self.has(at, character)) }
}

#[cfg(all(test, windows))]
#[path = "fonts_on_use_tests.rs"]
mod tests;
