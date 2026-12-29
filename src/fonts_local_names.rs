//! The names by which `src: local()` finds one installed font. It is no family,
//! so the weight of the rule, generic names, other names of a family and names
//! in other languages lead to none.
//! https://www.w3.org/TR/css-fonts-4/#local-font-fallback
use super::{matching, on_use, Book, Extent, Face};
use std::sync::Arc;

/// The file of each font that pages can use, its full name in US English and
/// its PostScript name. Fonts that are read late stay unread by this.
#[cfg(windows)]
const NAMES: &[(&str, &str, &str)] = &[
    ("arial.ttf", "Arial", "ArialMT"),
    ("arialbd.ttf", "Arial Bold", "Arial-BoldMT"),
    ("arialbi.ttf", "Arial Bold Italic", "Arial-BoldItalicMT"),
    ("ariali.ttf", "Arial Italic", "Arial-ItalicMT"),
    ("ariblk.ttf", "Arial Black", "Arial-Black"),
    ("comic.ttf", "Comic Sans MS", "ComicSansMS"),
    ("comicbd.ttf", "Comic Sans MS Bold", "ComicSansMS-Bold"),
    ("comici.ttf", "Comic Sans MS Italic", "ComicSansMS-Italic"),
    ("comicz.ttf", "Comic Sans MS Bold Italic", "ComicSansMS-BoldItalic"),
    ("consola.ttf", "Consolas", "Consolas"),
    ("consolab.ttf", "Consolas Bold", "Consolas-Bold"),
    ("consolai.ttf", "Consolas Italic", "Consolas-Italic"),
    ("consolaz.ttf", "Consolas Bold Italic", "Consolas-BoldItalic"),
    ("cour.ttf", "Courier New", "CourierNewPSMT"),
    ("courbd.ttf", "Courier New Bold", "CourierNewPS-BoldMT"),
    ("courbi.ttf", "Courier New Bold Italic", "CourierNewPS-BoldItalicMT"),
    ("couri.ttf", "Courier New Italic", "CourierNewPS-ItalicMT"),
    ("georgia.ttf", "Georgia", "Georgia"),
    ("georgiab.ttf", "Georgia Bold", "Georgia-Bold"),
    ("georgiai.ttf", "Georgia Italic", "Georgia-Italic"),
    ("georgiaz.ttf", "Georgia Bold Italic", "Georgia-BoldItalic"),
    ("malgun.ttf", "Malgun Gothic", "MalgunGothic"),
    ("malgunbd.ttf", "Malgun Gothic Bold", "MalgunGothicBold"),
    ("malgunsl.ttf", "Malgun Gothic Semilight", "MalgunGothic-Semilight"),
    ("msjh.ttc", "Microsoft JhengHei", "MicrosoftJhengHeiRegular"),
    ("msjhbd.ttc", "Microsoft JhengHei Bold", "MicrosoftJhengHeiBold"),
    ("msjhl.ttc", "Microsoft JhengHei Light", "MicrosoftJhengHeiLight"),
    ("msyh.ttc", "Microsoft YaHei", "MicrosoftYaHei"),
    ("msyhbd.ttc", "Microsoft YaHei Bold", "MicrosoftYaHei-Bold"),
    ("msyhl.ttc", "Microsoft YaHei Light", "MicrosoftYaHeiLight"),
    ("segoeui.ttf", "Segoe UI", "SegoeUI"),
    ("segoeuib.ttf", "Segoe UI Bold", "SegoeUI-Bold"),
    ("segoeuii.ttf", "Segoe UI Italic", "SegoeUI-Italic"),
    ("segoeuil.ttf", "Segoe UI Light", "SegoeUI-Light"),
    ("segoeuisl.ttf", "Segoe UI Semilight", "SegoeUI-Semilight"),
    ("segoeuiz.ttf", "Segoe UI Bold Italic", "SegoeUI-BoldItalic"),
    ("seguibl.ttf", "Segoe UI Black", "SegoeUIBlack"),
    ("seguibli.ttf", "Segoe UI Black Italic", "SegoeUIBlack-Italic"),
    ("seguili.ttf", "Segoe UI Light Italic", "SegoeUI-LightItalic"),
    ("seguisb.ttf", "Segoe UI Semibold", "SegoeUI-Semibold"),
    ("seguisbi.ttf", "Segoe UI Semibold Italic", "SegoeUI-SemiboldItalic"),
    ("seguisli.ttf", "Segoe UI Semilight Italic", "SegoeUI-SemilightItalic"),
    ("tahoma.ttf", "Tahoma", "Tahoma"),
    ("tahomabd.ttf", "Tahoma Bold", "Tahoma-Bold"),
    ("times.ttf", "Times New Roman", "TimesNewRomanPSMT"),
    ("timesbd.ttf", "Times New Roman Bold", "TimesNewRomanPS-BoldMT"),
    ("timesbi.ttf", "Times New Roman Bold Italic", "TimesNewRomanPS-BoldItalicMT"),
    ("timesi.ttf", "Times New Roman Italic", "TimesNewRomanPS-ItalicMT"),
    ("trebuc.ttf", "Trebuchet MS", "TrebuchetMS"),
    ("trebucbd.ttf", "Trebuchet MS Bold", "TrebuchetMS-Bold"),
    ("trebucbi.ttf", "Trebuchet MS Bold Italic", "Trebuchet-BoldItalic"),
    ("trebucit.ttf", "Trebuchet MS Italic", "TrebuchetMS-Italic"),
    ("verdana.ttf", "Verdana", "Verdana"),
    ("verdanab.ttf", "Verdana Bold", "Verdana-Bold"),
    ("verdanai.ttf", "Verdana Italic", "Verdana-Italic"),
    ("verdanaz.ttf", "Verdana Bold Italic", "Verdana-BoldItalic"),
    ("YuGothB.ttc", "Yu Gothic Bold", "YuGothic-Bold"),
    ("YuGothL.ttc", "Yu Gothic Light", "YuGothic-Light"),
    ("YuGothM.ttc", "Yu Gothic Medium", "YuGothic-Medium"),
    ("YuGothR.ttc", "Yu Gothic Regular", "YuGothic-Regular"),
];
#[cfg(not(windows))]
const NAMES: &[(&str, &str, &str)] = &[
    ("DejaVuSans.ttf", "DejaVu Sans", "DejaVuSans"),
    ("DejaVuSans-Bold.ttf", "DejaVu Sans Bold", "DejaVuSans-Bold"),
    ("DejaVuSans-Oblique.ttf", "DejaVu Sans Oblique", "DejaVuSans-Oblique"),
    ("DejaVuSans-BoldOblique.ttf", "DejaVu Sans Bold Oblique", "DejaVuSans-BoldOblique"),
    ("DejaVuSerif.ttf", "DejaVu Serif", "DejaVuSerif"),
    ("DejaVuSerif-Bold.ttf", "DejaVu Serif Bold", "DejaVuSerif-Bold"),
    ("DejaVuSerif-Italic.ttf", "DejaVu Serif Italic", "DejaVuSerif-Italic"),
    ("DejaVuSerif-BoldItalic.ttf", "DejaVu Serif Bold Italic", "DejaVuSerif-BoldItalic"),
    ("DejaVuSansMono.ttf", "DejaVu Sans Mono", "DejaVuSansMono"),
    ("DejaVuSansMono-Bold.ttf", "DejaVu Sans Mono Bold", "DejaVuSansMono-Bold"),
    ("DejaVuSansMono-Oblique.ttf", "DejaVu Sans Mono Oblique", "DejaVuSansMono-Oblique"),
    ("DejaVuSansMono-BoldOblique.ttf", "DejaVu Sans Mono Bold Oblique", "DejaVuSansMono-BoldOblique"),
];

fn file(name: &str) -> Option<&'static str> {
    NAMES.iter().find(|(_, full, postscript)| [full, postscript].iter().any(|own| crate::font::same_name(own, name))).map(|known| known.0)
}

impl Book {
    /// The installed font with this full name or PostScript name.
    pub(crate) fn local(&self, name: &str) -> Option<Arc<Face>> {
        let file = file(name)?;
        for family in matching::SYSTEM {
            let Some(style) = family.files.iter().position(|own| *own == file) else { continue };
            let extent = Extent::new([400, 700][style % 2], style >= 2);
            return self.faces.iter().find(|face| !face.web && face.family == family.name && face.extent == extent).cloned();
        }
        let at = on_use::FONTS.iter().position(|own| own.file == file)?;
        self.system.as_ref()?.on_use.installed(at)
    }
}

#[cfg(test)]
#[path = "fonts_local_names_tests.rs"]
mod tests;
