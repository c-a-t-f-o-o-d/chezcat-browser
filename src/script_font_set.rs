//! Synchronous readiness checks against the main document's initial font plan.
use super::*;

impl Page {
    pub(crate) fn set_page_fonts(&mut self, page_fonts: crate::fonts::PageFonts) {
        self.state.page_fonts = page_fonts;
    }

    /// Scripts measure text with the fonts that the page shows.
    pub(crate) fn update_fonts(&mut self, fonts: &crate::fonts::Book) {
        self.state.page_fonts = fonts.page_fonts.clone();
        if let Some(geometry) = &mut self.state.geometry { geometry.set_fonts(fonts); }
    }
}

// Validation runs after DOMString conversions, before the infallible host
// dispatch boundary, so malformed shorthand is a catchable syntax error.
pub(super) fn validate(args: &[Value]) -> Result<(), (&'static str, String)> {
    let Some(Value::String(font)) = args.first() else {
        return Err(("TypeError", "FontFaceSet.check requires a font.".into()));
    };
    if crate::css::font_check_query(font).is_none() {
        return Err(("SyntaxError", "Invalid or unsupported CSS font shorthand.".into()));
    }
    Ok(())
}

impl Bridge<'_> {
    pub(super) fn font_check(&mut self, args: &[Value]) -> Result<Value, String> {
        let Some(Value::String(font)) = args.first() else {
            return Err("Missing converted font shorthand.".into());
        };
        let text = match args.get(1) {
            Some(Value::String(text)) => text.as_str(),
            None | Some(Value::Undefined) => " ",
            _ => return Err("Missing converted font text.".into()),
        };
        self.state.work(font.len().saturating_mul(2))?;
        self.state.copies(font.len().saturating_mul(2))?;
        let (families, weight, italic) = crate::css::font_check_query(font)
            .ok_or("Missing validated font shorthand.")?;
        let fonts = self.state.page_fonts.clone();
        fonts.check(&families, weight, italic, text, |n| self.state.work(n)).map(Value::Bool)
    }
}

#[cfg(test)]
#[test]
fn document_fonts_check_queries_page_faces_without_probing_installed_fonts() {
    let mut book = crate::fonts::Book::empty();
    let faces = crate::css::font_faces(r#"
        @font-face { font-family: Sample; src: url(regular.ttf); unicode-range: U+0020 }
        @font-face { font-family: Sample; src: url(bold.ttf); font-weight: 700 }
        @font-face { font-family: Sample; src: url(italic.ttf); font-style: italic }
    "#);
    assert_eq!(faces.len(), 3);
    for face in faces {
        let loaded = face.weight == 700;
        book.record_page_face(face, loaded);
    }
    let mut combined = crate::fonts::Book::empty();
    combined.extend(&book);
    let mut doc = crate::html::parse("<html><body></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    page.set_page_fonts(combined.page_fonts);
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    page.runtime.execute(r#"
        var f = document.fonts;
        if (!('fonts' in document) || f !== document.fonts || !('check' in f) ||
            f.check.length !== 1 || f.load !== undefined) throw 'font set';
        if (!f.check('bold 12px Sample') || !f.check('600 12px "sample"')) throw 'loaded';
        if (f.check('12px Sample') || f.check('12px Sample', undefined)) throw 'default space';
        if (!f.check('12px Sample', 'A') || !f.check('12px Sample', '')) throw 'range';
        if (f.check('italic 12px Sample', 'A')) throw 'style';
        if (!f.check('12px NoSuchFamily') || f.check('12px NoSuchFamily, Sample')) throw 'family';
        var caught = '';
        try { f.check('invalid'); } catch (e) { caught = e.name; }
        if (caught !== 'SyntaxError') throw 'invalid font';
        try { f.check(); } catch (e) { caught = e.name; }
        if (caught !== 'TypeError') throw 'missing font';
    "#, &mut Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state }).unwrap();
}
