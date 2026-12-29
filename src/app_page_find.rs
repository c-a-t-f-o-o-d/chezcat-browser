//! Search over one completed view's exact text runs. Coordinates refer to that
//! same run vector, including when the displayed document is Source or Resources.
use super::*;
use crate::text_breaks::SOFT_HYPHEN;

pub(in crate::app) fn matches(
    runs: &[layout::TextRun],
    needle: &str,
    signal: Option<&ExecutionInterrupt>,
) -> Result<Vec<Selection>, String> {
    let mut matches = Vec::new();
    if needle.is_empty() {
        return Ok(matches);
    }
    let mut text = String::new();
    let mut spans = Vec::new();
    for (i, run) in runs.iter().enumerate() {
        if i % 64 == 0 && signal.is_some_and(ExecutionInterrupt::is_cancelled) {
            return Err("Find cancelled.".into());
        }
        if i > 0 && !run.separator_before.is_empty() {
            text.push(' ');
        }
        let start = text.len();
        // Soft hyphens are no part of the words that a page shows.
        if run.text.contains(SOFT_HYPHEN) { text.extend(run.text.chars().filter(|&character| character != SOFT_HYPHEN)); } else { text.push_str(&run.text); }
        spans.push((start, text.len(), i));
        if text.len() > 2 * 1024 * 1024 {
            break;
        }
    }
    let lower = text.to_ascii_lowercase();
    for (start, value) in lower.match_indices(needle).take(2000) {
        let end = start + value.len();
        let a = spans.partition_point(|(_, b, _)| *b <= start);
        let b = spans
            .partition_point(|(a, _, _)| *a < end)
            .saturating_sub(1);
        if a >= spans.len() || b < a {
            continue;
        }
        let (as_, ae, arun) = spans[a];
        let (bs, be, brun) = spans[b];
        let aoffset = offset(&runs[arun].text, text[as_..start.clamp(as_, ae)].chars().count(), true);
        let boffset = offset(&runs[brun].text, text[bs..end.clamp(bs, be)].chars().count(), false);
        matches.push(Selection {
            start: TextPoint {
                run: arun,
                offset: aoffset,
            },
            end: TextPoint {
                run: brun,
                offset: boffset,
            },
        });
    }
    Ok(matches)
}

/// The place in a text that has this many characters without soft hyphens
/// before it. Before a match it is behind the soft hyphens there.
fn offset(text: &str, seen: usize, begins: bool) -> usize {
    if !text.contains(SOFT_HYPHEN) { return seen; }
    let mut left = seen;
    text.chars().position(|character| {
        let hidden = character == SOFT_HYPHEN;
        if left == 0 && !(begins && hidden) { return true; }
        left -= usize::from(!hidden);
        false
    }).unwrap_or_else(|| text.chars().count())
}

pub(super) struct FindRequest {
    needle: String,
    index: usize,
    reveal_pending: std::cell::Cell<bool>,
}

#[cfg(test)]
crate::wire::wire!(struct FindRequest { needle, index, reveal_pending });

impl FindRequest {
    pub(super) fn from_app(app: &App) -> Self {
        Self {
            needle: if app.find_open {
                app.find.text().to_ascii_lowercase()
            } else {
                String::new()
            },
            index: app.match_index,
            reveal_pending: std::cell::Cell::new(app.native_page.find_reveal),
        }
    }
    pub(super) fn resolve(
        &self,
        viewport: &layout::ViewportLayout,
        height: i32,
        scroll: i32,
        signal: &ExecutionInterrupt,
    ) -> Result<(Vec<Selection>, usize, i32), String> {
        let matches = matches(&viewport.runs, &self.needle, Some(signal))?;
        let index = self.index.min(matches.len().saturating_sub(1));
        let max = (viewport.height - height).max(0);
        let scroll = if self.reveal_pending.replace(false) {
            matches
                .get(index)
                .filter(|found| !viewport.run_is_fixed(found.start.run))
                .and_then(|found| viewport.runs.get(found.start.run))
                .map_or(scroll, |run| if run.lies() { run.area(matches[index].start.offset, matches[index].start.offset + 1).top } else { run.y } - height / 3)
        } else {
            scroll
        }
        .clamp(0, max);
        Ok((matches, index, scroll))
    }
}

impl App {
    pub(in crate::app) fn native_find_update(&mut self, reveal: bool, reset: bool) {
        if reset {
            self.matches.clear();
            self.match_index = 0;
        }
        self.native_page.find_reveal = reveal;
        self.request_visual_update();
    }

    pub(in crate::app) fn adopt_native_find(&mut self) {
        let Some(frame) = self.native_page_frame() else {
            return;
        };
        let (matches, index, scroll, scroll_x, document_scroll) = (frame.find_matches.clone(), frame.find_index, frame.scroll, frame.scroll_x, frame.alternate_document_scroll);
        self.matches = matches;
        self.match_index = index;
        self.scroll = scroll;
        self.scroll_x = scroll_x;
        if let Some(document_scroll) = document_scroll { self.page_scroll = document_scroll; }
        self.native_page.find_reveal = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_hyphens_do_not_hide_a_word() {
        let doc = crate::html::parse("<!doctype html><body style='margin:0;font-size:16px'><div style='width:60px'>a&shy;b in&shy;<b>ter</b>&shy;na</div>");
        let layout = layout::build_viewport(&doc, 800, 600, 1.0, &std::collections::HashMap::new(), &std::collections::HashMap::new());
        let found = |needle: &str| matches(&layout.runs, needle, None).unwrap().iter().map(|found| {
            let part = |run: usize, from: usize, to: usize| layout.runs[run].text.chars().skip(from).take(to - from).collect::<String>();
            if found.start.run == found.end.run { return part(found.start.run, found.start.offset, found.end.offset); }
            let mut all = part(found.start.run, found.start.offset, usize::MAX);
            for run in found.start.run + 1..found.end.run { all += &part(run, 0, usize::MAX); }
            all + &part(found.end.run, 0, found.end.offset)
        }).collect::<Vec<_>>();
        assert_eq!(found("interna"), ["in\u{ad}ter\u{ad}na"]);
        assert_eq!(found("ab"), ["a\u{ad}b"]);
        assert_eq!(found("b"), ["b"]);
        assert_eq!(found("na"), ["na"]);
        assert_eq!(found("in"), ["in"]);
        assert!(found("in-").is_empty());
    }

    #[test]
    fn places_pass_the_soft_hyphens_before_a_match() {
        assert_eq!([offset("a\u{ad}b", 1, true), offset("a\u{ad}b", 1, false), offset("a\u{ad}b", 2, false), offset("a\u{ad}", 1, true), offset("ab", 1, true)], [2, 1, 3, 2, 1]);
    }
}
