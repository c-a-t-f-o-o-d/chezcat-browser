//! Scripts beside a base, and accents and limits above and below it.
use super::font::Constant::*;
use super::row::Role;
use super::{Formula, Frame, Stretch};

type Pair = (Option<usize>, Option<usize>);

impl Formula<'_> {
    pub(super) fn attached(&mut self, node: usize, stretch: Stretch) -> Frame {
        let children = self.children(node);
        let (mut after, mut before) = (Vec::new(), Vec::new());
        let valid = match (self.tag(node), &children[..]) {
            ("msub", [_, sub]) => { after.push((Some(*sub), None)); true }
            ("msup", [_, sup]) => { after.push((None, Some(*sup))); true }
            ("msubsup", [_, sub, sup]) => { after.push((Some(*sub), Some(*sup))); true }
            ("mmultiscripts", [base, rest @ ..]) if self.tag(*base) != "mprescripts" => {
                let split = rest.iter().position(|&child| self.tag(child) == "mprescripts");
                let (post, pre) = split.map_or((rest, &rest[..0]), |at| (&rest[..at], &rest[at + 1..]));
                for (list, pairs) in [(post, &mut after), (pre, &mut before)] {
                    pairs.extend(list.chunks_exact(2).map(|pair| (Some(pair[0]), Some(pair[1]))));
                }
                post.len() % 2 == 0 && pre.len() % 2 == 0 && !pre.iter().any(|&child| self.tag(child) == "mprescripts")
            }
            _ => false,
        };
        if !valid { return self.row(node, &children, stretch); }
        self.assign(&children, Role::Scripts);
        self.scripts(node, children[0], &after, &before, stretch)
    }

    /// Scripts after and before a base. All pairs share their two baselines.
    fn scripts(&mut self, node: usize, base: usize, after: &[Pair], before: &[Pair], stretch: Stretch) -> Frame {
        let large = self.large(base);
        let base = self.frame(base, stretch);
        let style = self.style(node);
        let metrics = self.metrics(style);
        let (large_italic, italic) = if large { (base.italic, 0.0) } else { (0.0, base.italic) };
        let mut frames = |pairs: &[Pair]| -> Vec<(Option<Frame>, Option<Frame>)> {
            pairs.iter().map(|&(sub, sup)| (sub.map(|node| self.frame(node, Stretch::None)), sup.map(|node| self.frame(node, Stretch::None)))).collect()
        };
        let (after, before) = (frames(after), frames(before));
        let (mut down, mut up) = (0.0f64, 0.0f64);
        let rise = metrics.px(if style.math.cramped { SuperscriptShiftUpCramped } else { SuperscriptShiftUp });
        for (sub, sup) in after.iter().chain(&before) {
            let mut low = sub.as_ref().map_or(0.0, |sub| metrics.px(SubscriptShiftDown)
                .max(sub.above() - metrics.px(SubscriptTopMax)).max(metrics.px(SubscriptBaselineDropMin) + base.below()));
            let mut high = sup.as_ref().map_or(0.0, |sup| rise.max(metrics.px(SuperscriptBottomMin) + sup.below())
                .max(base.above() - metrics.px(SuperscriptBaselineDropMax)));
            if let (Some(sub), Some(sup)) = (sub, sup) {
                let mut missing = metrics.px(SubSuperscriptGapMin) - (low - sub.above()) - (high - sup.below());
                if missing > 0.0 {
                    // Raise the superscript first, but not above its limit.
                    let raise = (metrics.px(SuperscriptBottomMaxWithSubscript) - (high - sup.below())).clamp(0.0, missing);
                    high += raise;
                    missing -= raise;
                    low += missing;
                }
            }
            down = down.max(low);
            up = up.max(high);
        }
        let space = metrics.px(SpaceAfterScript);
        let wide = |frame: &Option<Frame>| frame.as_ref().map_or(0.0, |frame| frame.width);
        let mut items = Vec::new();
        let mut pen = 0.0;
        for (sub, sup) in before {
            pen += space;
            let width = wide(&sub).max(wide(&sup));
            for (frame, y) in [(sub, down), (sup, -up)] {
                if let Some(frame) = frame { let x = pen + width - frame.width; items.push((frame, x, y)); }
            }
            pen += width;
        }
        let start = pen;
        pen += base.width;
        let mut width = pen;
        items.push((base, start, 0.0));
        for (sub, sup) in after {
            let pair = wide(&sub).max(wide(&sup));
            for (frame, x, y) in [(sub, pen - large_italic, down), (sup, pen + italic, -up)] {
                if let Some(frame) = frame { width = width.max(x + frame.width + space); items.push((frame, x, y)); }
            }
            pen += pair + space;
        }
        Frame::compose(items, width, self.rtl(node))
    }

    pub(super) fn stacked(&mut self, node: usize, stretch: Stretch) -> Frame {
        let children = self.children(node);
        let (under, over) = match (self.tag(node), &children[..]) {
            ("munder", [_, under]) => (Some(*under), None),
            ("mover", [_, over]) => (None, Some(*over)),
            ("munderover", [_, under, over]) => (Some(*under), Some(*over)),
            _ => return self.row(node, &children, stretch),
        };
        self.assign(&children, Role::Scripts);
        let base = children[0];
        let core = self.core(base);
        if self.style(node).math.compact && core.is_some_and(|core| self.known(core).entry.movable) {
            return self.scripts(node, base, &[(under, over)], &[], stretch);
        }
        // A letter below an accent has no dot.
        let accent = over.filter(|_| self.truth(node, "accent") == Some(true));
        if let Some(letter) = accent.and_then(|_| self.sole(base)) { self.forms.insert(letter, *b"dtls"); }
        // Boxes that do not stretch give the width of those that do.
        let mut frames: Vec<Option<Frame>> = children.iter().map(|_| None).collect();
        if stretch != Stretch::None { frames[0] = Some(self.frame(base, stretch)); }
        let mut later = Vec::new();
        for (index, &child) in children.iter().enumerate() {
            // Accents above tall letters are flat.
            if let (Some(Some(tall)), Some(sign)) = (frames.first(), accent.filter(|&accent| accent == child)) {
                let metrics = self.metrics(self.style(node));
                let limit = metrics.face.as_ref().and_then(|face| super::MathFont::new(&face.font).stored(FlattenedAccentBaseHeight));
                if !self.large(base) && limit.is_some_and(|limit| tall.above() > limit * metrics.size) {
                    if let Some(sign) = self.sole(sign) { self.forms.insert(sign, *b"flac"); }
                }
            }
            if frames[index].is_some() { continue; }
            if self.stretchy(child, true) { later.push(index); } else { frames[index] = Some(self.frame(child, Stretch::None)); }
        }
        if later.len() == children.len() {
            for &index in &later { frames[index] = Some(self.frame(children[index], Stretch::Inline(0.0))); }
        }
        let target = frames.iter().flatten().fold(0.0f64, |width, frame| width.max(frame.width)).min(super::MAX_SIDE);
        for index in later { frames[index] = Some(self.frame(children[index], Stretch::Inline(target))); }
        let mut frames = frames.into_iter().flatten();
        let Some(base_frame) = frames.next() else { return Frame::default() };
        let (under, over) = (under.and_then(|_| frames.next()), over.and_then(|_| frames.next()));

        let metrics = self.metrics(self.style(node));
        let large = self.large(base);
        let long = self.stretchy(base, true);
        let lean = if large { base_frame.italic / 2.0 } else { 0.0 };
        let half = base_frame.width / 2.0;
        let (mut left, mut right) = (-half, half);
        let mut placed = Vec::new();
        let mut extra = [0.0f64; 2];
        if let Some(under) = under {
            let accent = self.truth(node, "accentunder") == Some(true);
            let shift = if large {
                metrics.px(LowerLimitBaselineDropMin).max(metrics.px(LowerLimitGapMin) + under.above())
            } else if long {
                metrics.px(StretchStackBottomShiftDown).max(metrics.px(StretchStackGapAboveMin) + under.above())
            } else {
                extra[1] = metrics.px(UnderbarExtraDescender);
                under.above() + if accent { 0.0 } else { metrics.px(UnderbarVerticalGap) }
            };
            placed.push((-under.width / 2.0 - lean, base_frame.below() + shift, under));
        }
        if let Some(over) = over {
            let accent = self.truth(node, "accent") == Some(true);
            let line = metrics.px(AccentBaseHeight);
            let rise = if large {
                base_frame.above() + metrics.px(UpperLimitBaselineRiseMin).max(metrics.px(UpperLimitGapMin) + over.below())
            } else if long {
                base_frame.above() + metrics.px(StretchStackTopShiftUp).max(metrics.px(StretchStackGapBelowMin) + over.below())
            } else {
                extra[0] = metrics.px(OverbarExtraAscender);
                if !accent { base_frame.above() + metrics.px(OverbarVerticalGap) + over.below() }
                // Accent characters already float at the height of a small letter.
                else if -over.below() >= 0.9 * line { (base_frame.above() - line).max(0.0) }
                else { base_frame.above().max(line) + over.below() }
            };
            // Center the accent over the slanted top of a single letter.
            let skew = if accent { base_frame.accent.map_or(0.0, |at| at - half) } else { 0.0 };
            placed.push((skew + lean - over.accent.unwrap_or(over.width / 2.0), -rise, over));
        }
        for (x, _, frame) in &placed { left = left.min(*x); right = right.max(x + frame.width); }
        let mut items = vec![(base_frame, -half - left, 0.0)];
        let mut edges = [f64::NEG_INFINITY; 2];
        for (x, y, frame) in placed {
            edges = if y < 0.0 { [frame.ascent - y + extra[0], edges[1]] } else { [edges[0], frame.descent + y + extra[1]] };
            items.push((frame, x - left, y));
        }
        let mut result = Frame::compose(items, right - left, self.rtl(node));
        result.ascent = result.ascent.max(edges[0]);
        result.descent = result.descent.max(edges[1]);
        result
    }
}
