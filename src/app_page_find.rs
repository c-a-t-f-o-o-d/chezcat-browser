//! Search over one completed view's exact text runs. Coordinates refer to that
//! same run vector, including when the displayed document is Source or Resources.
use super::*;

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
        text.push_str(&run.text);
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
        let aoffset = text[as_..start.clamp(as_, ae)].chars().count();
        let boffset = text[bs..end.clamp(bs, be)].chars().count();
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

pub(super) struct FindRequest {
    needle: String,
    index: usize,
    reveal_pending: std::cell::Cell<bool>,
}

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
                .map_or(scroll, |run| run.y - height / 3)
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
