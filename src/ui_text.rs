//! Browser typography uses only the existing local font book and in-house
//! text engine. Document fonts and the original pixel fallback are separate.
use crate::editor::Editor;
use crate::fonts::Book;
use crate::paint::{Canvas, GLYPH_ADVANCE, GLYPH_HEIGHT};
use crate::profile::UiFont;
use crate::text::FontSpec;
use std::borrow::Cow;

/// Small captions remain readable; normal browser labels use sixteen pixels.
pub(crate) fn size(scale: i32) -> f32 {
    (scale.max(1) as f32 * 8.0).clamp(10.0, 512.0)
}

pub(crate) fn families(choice: UiFont) -> &'static [&'static str] {
    match choice {
        UiFont::System => &["system-ui", "sans-serif"],
        UiFont::Sans => &["Arial", "sans-serif"],
        UiFont::Serif => &["Georgia", "Times New Roman", "serif"],
        UiFont::Mono => &["Consolas", "Courier New", "monospace"],
        UiFont::Original => &[],
    }
}

pub(crate) fn font(book: &Book, choice: UiFont, scale: i32) -> Option<FontSpec> {
    if choice == UiFont::Original {
        return None;
    }
    let families: Vec<String> = families(choice).iter().map(|family| (*family).into()).collect();
    FontSpec::new(book, &families, 400, false, size(scale))
}

fn line_text(text: &str) -> Cow<'_, str> {
    if !text.contains(['\r', '\t']) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.replace('\r', "").replace('\t', "    "))
}

pub(crate) fn measure(text: &str, scale: i32, font: Option<&FontSpec>) -> i32 {
    text.split('\n')
        .map(|line| {
            let line = line_text(line);
            font.map_or_else(
                || {
                    (line.chars().count() as i64)
                        .saturating_mul(i64::from(GLYPH_ADVANCE) * i64::from(scale.max(0)))
                        .min(i64::from(i32::MAX)) as i32
                },
                |font| font.line(&line, Some(false)).width(),
            )
        })
        .max()
        .unwrap_or(0)
}

pub(crate) fn fit(text: &str, pixels: i32, scale: i32, font: Option<&FontSpec>) -> String {
    // A label is one row even when an untrusted page title contains a newline.
    let label = line_text(text);
    let label = if label.contains('\n') {
        Cow::Owned(label.replace('\n', " "))
    } else {
        label
    };
    if let Some(font) = font {
        return font.fit(&label, pixels.max(0));
    }
    let advance = GLYPH_ADVANCE.saturating_mul(scale.max(1));
    let count = (pixels.max(0) / advance) as usize;
    let mut chars = label.chars();
    let mut result: String = chars.by_ref().take(count).collect();
    if chars.next().is_some() && count >= 3 {
        result = result.chars().take(count - 3).chain("...".chars()).collect();
    }
    result
}

pub(crate) fn draw(
    canvas: &mut Canvas,
    font: &FontSpec,
    x: i32,
    y: i32,
    text: &str,
    scale: i32,
    color: u32,
) {
    let mut top = y;
    let line_height = font.line_height().max((GLYPH_HEIGHT + 2).saturating_mul(scale));
    for line in text.split('\n') {
        // Addresses keep their order when a name in them is from right to left.
        let shape = font.line(&line_text(line), Some(false));
        // Existing control coordinates describe a seven-pixel scaled line box.
        // Keep their vertical center while allowing the selected face's ascent
        // and descent to determine actual ink placement.
        let offset = GLYPH_HEIGHT.saturating_mul(scale).saturating_sub(shape.height()) / 2;
        shape.draw(canvas, x, top.saturating_add(offset), color);
        top = top.saturating_add(line_height);
    }
}

/// Keep the caret in the actual pixel viewport. The visible substring is
/// shaped independently so a hidden character cannot kern the first glyph.
pub(crate) fn ensure_visible(editor: &mut Editor, pixels: i32, font: Option<&FontSpec>) {
    let Some(font) = font else {
        editor.ensure_visible((pixels.max(0) / (GLYPH_ADVANCE * 2)).max(1) as usize);
        return;
    };
    let available = pixels.max(0);
    let full = font.line(&editor.text(), Some(false));
    let length = editor.chars.len();
    let cursor = editor.cursor.min(length);
    let end_start = (0..=length)
        .find(|&index| full.width().saturating_sub(full.along(index)) <= available)
        .unwrap_or(length);
    editor.offset = editor.offset.min(end_start).min(cursor);
    while editor.offset < cursor {
        let visible: String = editor.chars[editor.offset..].iter().collect();
        let shape = font.line(&visible, Some(false));
        let caret = cursor - editor.offset;
        let caret_x = shape.x(caret);
        if caret_x <= available {
            break;
        }
        let shift = (1..=caret)
            .find(|&index| caret_x.saturating_sub(shape.along(index)) <= available)
            .unwrap_or(caret);
        editor.offset += shift;
        // Recheck the newly shaped substring. Rebasing fractional advances
        // can change a rounded pixel boundary even for an unchanged face.
    }
    // The text that is shown starts with a whole character.
    if crate::text_graphemes::floor(&editor.chars, editor.offset) != editor.offset {
        editor.offset = crate::text_graphemes::after(&editor.chars, editor.offset).min(cursor);
    }
}

/// The character that is drawn at a place of a field.
pub(crate) fn under(editor: &Editor, offset: usize, pixels: i32, font: Option<&FontSpec>) -> usize {
    let offset = offset.min(editor.chars.len());
    let Some(font) = font else {
        let place = offset + (pixels.max(0) / (GLYPH_ADVANCE * 2)) as usize;
        return crate::text_graphemes::floor(&editor.chars, place);
    };
    let text: String = editor.chars[offset..].iter().collect();
    offset.saturating_add(font.line(&text, Some(false)).under(pixels.max(0))).min(editor.chars.len())
}

pub(crate) fn hit(editor: &Editor, offset: usize, pixels: i32, font: Option<&FontSpec>) -> usize {
    let offset = offset.min(editor.chars.len());
    let index = if let Some(font) = font {
        let text: String = editor.chars[offset..].iter().collect();
        font.line(&text, Some(false)).hit(pixels.max(0))
    } else {
        crate::text_graphemes::nearest(&editor.chars[offset..], GLYPH_ADVANCE * 2, pixels)
    };
    offset.saturating_add(index).min(editor.chars.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn fixture() -> FontSpec {
        let mut book = Book::empty();
        book.add(
            "system-ui".into(),
            400,
            false,
            Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap()),
        ).unwrap();
        font(&book, UiFont::System, 2).unwrap()
    }

    #[test]
    fn original_and_missing_fonts_preserve_bitmap_text_and_fields() {
        let book = Book::empty();
        assert!(font(&book, UiFont::System, 2).is_none());
        assert!(font(&book, UiFont::Original, 2).is_none());
        let canvas = Canvas::new(100, 40);
        assert_eq!(canvas.text_width("AV o", 2), 48);
        assert_eq!(canvas.fit_text("abcdef", 48, 2), "a...");
        let mut editor = Editor::default();
        editor.set("abcdef");
        ensure_visible(&mut editor, 48, None);
        assert_eq!(editor.offset, 2);
        // The nearest edge counts, as in a field with a font.
        assert_eq!([17, 18, 23, 24].map(|pixels| hit(&editor, editor.offset, pixels, None)), [3, 4, 4, 4]);
        assert_eq!([0, 11, 12, 23, 24].map(|pixels| under(&editor, editor.offset, pixels, None)), [2, 2, 3, 3, 4]);
        editor.select_all();
        editor.insert("a", 32_768);
        ensure_visible(&mut editor, 48, None);
        assert_eq!(editor.offset, 0);
    }

    #[test]
    fn fields_and_labels_show_whole_characters() {
        let font = fixture();
        let flags = "\u{1f1e9}\u{1f1ea}\u{1f1eb}\u{1f1f7}\u{1f1ee}\u{1f1f9}";
        let mut editor = Editor::default();
        editor.set(flags);
        for pixels in 0..font.measure(flags) {
            editor.offset = 0;
            ensure_visible(&mut editor, pixels, Some(&font));
            assert_eq!(editor.offset % 2, 0, "{pixels}");
            let label = font.fit(flags, pixels);
            assert_eq!(label.trim_end_matches('.').chars().count() % 2, 0, "{pixels} {label}");
            assert!(font.measure(&label) <= pixels);
        }
    }

    #[test]
    fn proportional_labels_share_measurement_fitting_and_clipped_paint() {
        let font = fixture();
        let mut canvas = Canvas::new(100, 40);
        canvas.fill_rect(0, 0, 100, 40, 0xffffff);
        canvas.set_ui_font(Some(font.clone()));
        assert_eq!(canvas.text_width("AV o", 2), font.measure("AV o"));
        assert_ne!(canvas.text_width("AV o", 2), 48);
        for pixels in 0..80 {
            let label = canvas.fit_text("AV o AV o AV", pixels, 2);
            assert!(canvas.text_width(&label, 2) <= pixels);
        }
        let clip = crate::paint::ClipRect::new(10, 6, 23, 19);
        canvas.set_clip(Some(clip));
        canvas.text(5, 7, "AV o AV o", 2, 0);
        assert!(canvas.pixels.iter().any(|&pixel| pixel != 0xffffff && pixel != 0));
        for (index, &pixel) in canvas.pixels.iter().enumerate() {
            if !clip.contains((index % canvas.width) as i32, (index / canvas.width) as i32) {
                assert_eq!(pixel, 0xffffff);
            }
        }
        assert_eq!(canvas.clip(), clip);
    }

    #[test]
    fn browser_selection_does_not_change_page_fallback_and_preview_restores() {
        let mut original = Canvas::new(80, 30);
        let mut selected = Canvas::new(80, 30);
        selected.set_ui_font(Some(fixture()));
        original.styled_text(2, 3, "AV o", 2, 0xffffff, false);
        selected.styled_text(2, 3, "AV o", 2, 0xffffff, false);
        assert_eq!(selected.pixels, original.pixels);
        let previous = selected.set_ui_font(None);
        assert_eq!(selected.text_width("AV o", 2), 48);
        selected.set_ui_font(previous);
        assert_eq!(selected.text_width("AV o", 2), fixture().measure("AV o"));
    }

    #[test]
    fn proportional_editor_hit_scroll_and_replacement_follow_visible_glyphs() {
        let font = fixture();
        let mut editor = Editor::default();
        editor.set("AAV o AV o AV o");
        for offset in 0..editor.chars.len() {
            let text: String = editor.chars[offset..].iter().collect();
            let shape = font.shape(&text);
            for index in 0..=shape.len() {
                assert_eq!(hit(&editor, offset, shape.x(index), Some(&font)), offset + index);
            }
        }
        ensure_visible(&mut editor, 34, Some(&font));
        assert!(editor.offset > 0);
        let visible: String = editor.chars[editor.offset..].iter().collect();
        assert!(font.shape(&visible).x(editor.cursor - editor.offset) <= 34);
        for pixels in 0..80 {
            for cursor in 0..=editor.chars.len() {
                editor.move_to(cursor, false);
                ensure_visible(&mut editor, pixels, Some(&font));
                let text: String = editor.chars[editor.offset..].iter().collect();
                assert!(font.shape(&text).x(cursor - editor.offset) <= pixels);
            }
        }
        ensure_visible(&mut editor, 1000, Some(&font));
        assert_eq!(editor.offset, 0);
        ensure_visible(&mut editor, 34, Some(&font));
        editor.select_all();
        editor.insert("A", 32_768);
        ensure_visible(&mut editor, 34, Some(&font));
        assert_eq!(editor.offset, 0);
        assert_eq!(hit(&editor, usize::MAX, i32::MAX, Some(&font)), 1);
    }
}
