//! Formulas that act: `maction` under a click, a key and the pointer.
use super::*;
use super::page_document::PageDocument;
use crate::scripting::Outcome;

/// The widest tip, and the most lines of it.
const TIP_WIDTH: i32 = 320;
const TIP_LINES: usize = 8;
const LINE: i32 = 16;

/// What the pointer shows at its place.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct PointerHint { pub(super) tip: Option<String>, pub(super) status: Option<String> }

/// Show the next child of a toggle, after a click that the page let pass.
pub(super) fn step(doc: &mut PageDocument, node: usize) -> Outcome {
    if let Some(page) = &mut doc.scripting { return page.step_formula(&mut doc.document, &mut doc.forms, node); }
    crate::mathml::action::step(&mut doc.document, node);
    Outcome { layout_changed: true, ..Outcome::default() }
}

/// Change the text of a part that the person types into. None means that it
/// stays as it is.
pub(super) fn type_text(doc: &mut PageDocument, node: usize, edit: crate::mathml::action::Edit, first: bool) -> Option<Outcome> {
    let (place, text) = crate::mathml::action::edited(&doc.document, node, edit, first)?;
    if let Some(page) = &mut doc.scripting {
        page.begin_job();
        return Some(page.type_formula(&mut doc.document, &mut doc.forms, place, text));
    }
    Some(match crate::mathml::action::write(&mut doc.document, place, text) {
        Ok(()) => Outcome { layout_changed: true, ..Outcome::default() },
        Err(_) => Outcome { errors: 1, ..Outcome::default() },
    })
}

impl App {
    /// The texts of a formula at the pointer. The status line names where
    /// its text comes from, since the browser speaks there itself.
    pub(super) fn pointer_hint(&self) -> PointerHint {
        let hint = || {
            let (x, y) = self.content_pointer()?;
            let (page, scroll) = self.displayed_pointer_layout(y)?;
            let (tip, status) = page.hints().of(page.element_node_at(x, y - self.content_top() + scroll)?);
            Some(PointerHint { tip: tip.map(str::to_owned), status: status.map(|text| format!("Formula: {text}")) })
        };
        hint().unwrap_or_default()
    }

    /// Keep the texts at the pointer. True if others are to be drawn.
    pub(super) fn note_pointer_hint(&mut self) -> bool {
        let hint = self.pointer_hint();
        std::mem::replace(&mut self.hint, hint.clone()) != hint || hint.tip.is_some()
    }

    /// A tip stays inside the page, so that it never covers the browser.
    pub(super) fn draw_formula_tip(&self, canvas: &mut Canvas) {
        let (Some(text), Some((x, y))) = (self.pointer_hint().tip, self.hover_point) else { return };
        let (top, bottom) = (self.content_top(), self.content_bottom());
        let widest = TIP_WIDTH.min(self.width - 48);
        let most = TIP_LINES.min(((bottom - top - 16) / LINE).max(0) as usize);
        if widest < 20 || most == 0 { return; }
        let lines = tip_lines(&text, most, |text| canvas.text_width(text, 1) <= widest);
        let width = lines.iter().map(|line| canvas.text_width(line, 1)).max().unwrap_or(0).min(widest) + 20;
        let height = lines.len() as i32 * LINE + 11;
        let left = (x - width / 2).clamp(8, (self.width - 20 - width).max(8));
        let below = y + 20;
        let y = if below + height <= bottom - 4 { below } else { (y - 8 - height).max(top + 4) };
        let palette = self.browser_palette();
        ui::rounded_rect(canvas, (left, y, width, height), 6.0, palette.chrome);
        ui::rounded_border(canvas, (left, y, width, height), 6.0, 1.0, palette.chrome_border);
        for (index, line) in lines.iter().enumerate() {
            let line = canvas.fit_text(line, width - 20, 1);
            canvas.text(left + 10, y + 10 + index as i32 * LINE, &line, 1, palette.chrome_text);
        }
    }
}

/// Break a text between words, and a long word anywhere. The last line says
/// that more follows.
pub(super) fn tip_lines(text: &str, most: usize, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split(' ') {
        let line = lines.last_mut().unwrap();
        let joined = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
        if fits(&joined) { *line = joined; continue; }
        if !line.is_empty() { lines.push(String::new()); }
        for letter in word.chars() {
            let line = lines.last_mut().unwrap();
            line.push(letter);
            if !fits(line) && line.chars().nth(1).is_some() { line.pop(); lines.push(letter.into()); }
        }
        if lines.len() > most { break; }
    }
    if lines.len() > most {
        lines.truncate(most);
        lines[most - 1].push_str(" \u{2026}");
    }
    lines
}
