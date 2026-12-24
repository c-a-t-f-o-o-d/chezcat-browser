//! Rows, operators, fractions, roots and adjusted boxes.
use super::font::Constant;
use super::operators::{lookup, stretches_inline, Form};
use super::{Formula, Frame, Ink, Mark, Measure, Operator, Stretch};
use crate::css::Style;

/// How a parent determines the default form of its operators.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Role { Row, Scripts, Other }

fn mirrored(character: char) -> char {
    const PAIRS: [(char, char); 14] = [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>'), ('«', '»'), ('≤', '≥'), ('⌈', '⌉'), ('⌊', '⌋'),
        ('⟨', '⟩'), ('⟦', '⟧'), ('⟪', '⟫'), ('⟮', '⟯'), ('∈', '∋'), ('⊂', '⊃')];
    PAIRS.iter().find_map(|&(a, b)| if a == character { Some(b) } else if b == character { Some(a) } else { None }).unwrap_or(character)
}

impl Formula<'_> {
    pub(super) fn rtl(&self, node: usize) -> bool { self.style(node).spacing_rtl }

    fn grouping(tag: &str) -> bool {
        !matches!(tag, "mi" | "mn" | "mo" | "ms" | "mtext" | "mspace" | "mfrac" | "msqrt" | "mroot" | "msub" | "msup" | "msubsup"
            | "mmultiscripts" | "munder" | "mover" | "munderover" | "mtable" | "mtr" | "mtd")
    }

    fn blank(&mut self, node: usize) -> bool {
        if let Some(&known) = self.blanks.get(&node) { return known; }
        // A cycle or a very deep tree counts as content.
        self.blanks.insert(node, false);
        let tag = self.tag(node);
        let blank = matches!(tag, "mtext" | "mspace")
            || Self::grouping(tag) && self.nested(|formula| formula.children(node).iter().all(|&child| formula.blank(child)));
        self.blanks.insert(node, blank);
        blank
    }

    fn nested(&mut self, test: impl FnOnce(&mut Self) -> bool) -> bool {
        if self.nesting >= super::MAX_NESTING { return false; }
        self.nesting += 1;
        let result = test(self);
        self.nesting -= 1;
        result
    }

    /// The mo element at the core of an embellished operator.
    pub(super) fn core(&mut self, node: usize) -> Option<usize> {
        if let Some(&known) = self.cores.get(&node) { return known; }
        self.cores.insert(node, None);
        let tag = self.tag(node);
        let mut core = None;
        if tag == "mo" { core = Some(node); } else if tag != "math" {
            self.nested(|formula| {
                let children = formula.children(node);
                if matches!(tag, "mfrac" | "msub" | "msup" | "msubsup" | "mmultiscripts" | "munder" | "mover" | "munderover") {
                    core = children.first().and_then(|&child| formula.core(child));
                } else if Self::grouping(tag) {
                    let mut content = children.iter().copied().filter(|&child| !formula.blank(child));
                    let only = content.next();
                    if content.next().is_none() { core = only.and_then(|child| formula.core(child)); }
                }
                true
            });
        }
        self.cores.insert(node, core);
        core
    }

    /// Determine the operators whose outermost embellished element is one of
    /// these children, before any of them is laid out.
    pub(super) fn assign(&mut self, children: &[usize], role: Role) {
        let content: Vec<usize> = if role == Role::Row { children.iter().copied().filter(|&child| !self.blank(child)).collect() } else { Vec::new() };
        for (index, &child) in children.iter().enumerate() {
            let Some(core) = self.core(child).filter(|core| !self.operators.contains_key(core)) else { continue };
            let form = match role {
                Role::Row if content.len() > 1 && content.first() == Some(&child) => Form::Prefix,
                Role::Row if content.len() > 1 && content.last() == Some(&child) => Form::Postfix,
                Role::Scripts if index > 0 => Form::Postfix,
                _ => Form::Infix,
            };
            let operator = self.properties(core, form);
            self.operators.insert(core, operator);
        }
    }

    fn properties(&self, core: usize, form: Form) -> Operator {
        let explicit = self.doc.attr(core, "form").and_then(|value| [("infix", Form::Infix), ("prefix", Form::Prefix), ("postfix", Form::Postfix)]
            .into_iter().find(|(name, _)| value.trim().eq_ignore_ascii_case(name)).map(|(_, form)| form));
        let mut entry = lookup(&self.text(core), explicit.unwrap_or(form), explicit.is_some());
        for (name, value) in [("stretchy", &mut entry.stretchy), ("symmetric", &mut entry.symmetric),
            ("largeop", &mut entry.large), ("movablelimits", &mut entry.movable)] {
            if let Some(set) = self.truth(core, name) { *value = set; }
        }
        let em = f64::from(self.style(core).font_size) * self.zoom;
        let space = |name, default: f64| self.attribute(core, name).map_or(default * em, |value| value.px(default * em));
        Operator { entry, space: [space("lspace", entry.lspace), space("rspace", entry.rspace)],
            minimum: self.attribute(core, "minsize").unwrap_or(Measure { px: 0.0, percent: Some(100.0) }), maximum: self.attribute(core, "maxsize") }
    }

    pub(super) fn known(&mut self, core: usize) -> Operator {
        if let Some(operator) = self.operators.get(&core) { return *operator; }
        let operator = self.properties(core, Form::Infix);
        self.operators.insert(core, operator);
        operator
    }

    /// The operator of an embellished element, if it stretches on this axis.
    pub(super) fn stretchy(&mut self, node: usize, inline: bool) -> bool {
        let Some(core) = self.core(node) else { return false };
        let text = self.text(core);
        let mut chars = text.chars();
        let axis = matches!((chars.next(), chars.next()), (Some(c), None) if stretches_inline(c));
        axis == inline && self.known(core).entry.stretchy
    }

    pub(super) fn large(&mut self, node: usize) -> bool {
        self.core(node).is_some_and(|core| self.known(core).entry.large)
    }

    pub(super) fn operator(&mut self, node: usize, stretch: Stretch) -> Frame {
        let style = self.style(node);
        let operator = self.known(node);
        let mut text = self.text(node).replace('-', "\u{2212}");
        if self.rtl(node) { text = text.chars().map(mirrored).collect(); }
        let mut chars = text.chars();
        if let (Some(character), None) = (chars.next(), chars.next()) {
            let inline = stretches_inline(character);
            let stretched = match stretch {
                Stretch::Inline(target) if operator.entry.stretchy && inline => self.stretched(character, style, false, target),
                Stretch::Block(above, below) if operator.entry.stretchy && !inline => self.fence(character, style, operator, [above, below]),
                _ => None,
            };
            if let Some(frame) = stretched { return frame; }
            if operator.entry.large && !style.math.compact {
                if let Some(frame) = self.display_form(character, style) { return frame; }
            }
        }
        self.line_of_text(&text, style, style.italic)
    }

    fn display_form(&mut self, character: char, style: &Style) -> Option<Frame> {
        let size = f64::from(style.font_size) * self.zoom;
        let own = self.face(style, style.italic, character)?;
        for face in std::iter::once(own).chain(self.fonts.math()) {
            let glyph = face.font.glyph_index(character);
            if glyph == 0 { continue; }
            if let Some(shape) = super::MathFont::new(&face.font).display(glyph) {
                return Some(self.shape(&face, &shape, size, true, self.color(style)));
            }
        }
        None
    }

    /// Stretch an operator vertically over the ink of its row.
    fn fence(&mut self, character: char, style: &Style, operator: Operator, target: [f64; 2]) -> Option<Frame> {
        let axis = self.metrics(style).axis();
        let [mut above, mut below] = target;
        if operator.entry.symmetric {
            let half = (above - axis).max(below + axis);
            (above, below) = (half + axis, half - axis);
        }
        let natural = self.stretched(character, style, true, 0.0)?;
        let height = natural.above() + natural.below();
        let minimum = operator.minimum.px(height).max(0.0);
        let maximum = operator.maximum.map_or(f64::INFINITY, |value| value.px(height)).max(minimum);
        let total = above + below;
        if total <= 0.0 {
            above = minimum / 2.0 + axis;
            below = minimum - above;
        } else if total < minimum || total > maximum {
            let limit = total.clamp(minimum, maximum);
            above = ((above - axis) * limit / total + axis).max(0.0);
            below = limit - above;
        }
        let mut frame = self.stretched(character, style, true, (above + below).min(super::MAX_SIDE))?;
        let shift = ((frame.ascent - frame.descent) - (above - below)) / 2.0;
        for mark in &mut frame.marks { mark.y += shift; }
        frame.ascent -= shift;
        frame.descent += shift;
        frame.ink = frame.ink.map(|ink| [ink[0] - shift, ink[1] + shift]);
        Some(frame)
    }

    pub(super) fn row(&mut self, node: usize, children: &[usize], stretch: Stretch) -> Frame {
        self.assign(children, Role::Row);
        let tag = self.tag(node);
        let spaced = !Self::grouping(tag) && tag != "mpadded" || self.core(node).is_none();
        let mut frames: Vec<Option<Frame>> = children.iter().map(|_| None).collect();
        let mut later = Vec::new();
        for (index, &child) in children.iter().enumerate() {
            let inner = if stretch != Stretch::None && self.core(child).is_some() { stretch } else { Stretch::None };
            if inner == Stretch::None && stretch == Stretch::None && self.stretchy(child, false) { later.push(index); continue; }
            frames[index] = Some(self.frame(child, inner));
        }
        let cover = |frames: &[Option<Frame>]| frames.iter().flatten().filter_map(|frame| frame.ink)
            .reduce(|a, b| [a[0].max(b[0]), a[1].max(b[1])]).unwrap_or([0.0; 2]);
        if later.len() == children.len() {
            for &index in &later { frames[index] = Some(self.frame(children[index], Stretch::Block(0.0, 0.0))); }
        }
        let [above, below] = cover(&frames);
        for index in later { frames[index] = Some(self.frame(children[index], Stretch::Block(above, below))); }
        let (mut pen, mut correction, mut carried) = (0.0, 0.0, 0.0);
        let mut items = Vec::with_capacity(children.len());
        for (&child, frame) in children.iter().zip(frames.into_iter().flatten()) {
            let core = self.core(child);
            let space = core.filter(|_| spaced).map_or([0.0; 2], |core| self.known(core).space);
            let slanted = core.is_none() && frame.italic != 0.0;
            if !slanted { pen += correction; }
            pen += space[0];
            let (width, italic) = (frame.width, frame.italic);
            items.push((frame, pen, 0.0));
            pen += width + space[1];
            correction = if slanted { italic } else { 0.0 };
            if core.is_some() { carried = italic; }
        }
        let mut frame = Frame::compose(items, pen + correction, self.rtl(node));
        // The width already holds the correction of a slanted end. Only the
        // operator that this row represents still needs it for its scripts.
        if self.core(node).is_some() { frame.italic = carried; }
        frame
    }

    pub(super) fn fraction(&mut self, node: usize, stretch: Stretch) -> Frame {
        let children = self.children(node);
        let [top, bottom] = children[..] else { return self.row(node, &children, stretch) };
        self.assign(&children, Role::Other);
        use Constant::*;
        let style = self.style(node);
        let metrics = self.metrics(style);
        let display = !style.math.compact;
        let pick = |normal, compact| metrics.px(if display { normal } else { compact });
        let default = metrics.px(FractionRuleThickness);
        let thickness = self.attribute(node, "linethickness").map_or(default, |value| value.px(default)).max(0.0);
        let top = self.frame(top, stretch);
        let bottom = self.frame(bottom, Stretch::None);
        let axis = metrics.axis();
        let (up, down) = if thickness > 0.0 {
            (pick(FractionNumeratorDisplayStyleShiftUp, FractionNumeratorShiftUp)
                .max(axis + thickness / 2.0 + pick(FractionNumDisplayStyleGapMin, FractionNumeratorGapMin) + top.below()),
             pick(FractionDenominatorDisplayStyleShiftDown, FractionDenominatorShiftDown)
                .max(thickness / 2.0 + pick(FractionDenomDisplayStyleGapMin, FractionDenominatorGapMin) + bottom.above() - axis))
        } else {
            let (up, down) = (pick(StackTopDisplayStyleShiftUp, StackTopShiftUp), pick(StackBottomDisplayStyleShiftDown, StackBottomShiftDown));
            let gap = (down - bottom.above()) + (up - top.below());
            let missing = (pick(StackDisplayStyleGapMin, StackGapMin) - gap).max(0.0) / 2.0;
            (up + missing, down + missing)
        };
        // The bar is as wide as the box.
        let width = self.fixed(style, false, top.width.max(bottom.width));
        let mut items = vec![];
        let color = self.color(style);
        if thickness > 0.0 { items.push((Frame::rule(width, thickness, -axis - thickness / 2.0, color), 0.0, 0.0)); self.marks += 1; }
        let place = |frame: Frame, y| { let x = (width - frame.width) / 2.0; (frame, x, y) };
        items.push(place(top, -up));
        items.push(place(bottom, down));
        let mut frame = Frame::compose(items, width, self.rtl(node));
        frame.descent = frame.descent.max(0.0);
        frame
    }

    pub(super) fn radical(&mut self, node: usize) -> Frame {
        let children = self.children(node);
        let indexed = self.tag(node) == "mroot";
        if indexed && children.len() != 2 { return self.row(node, &children, Stretch::None); }
        let rtl = self.rtl(node);
        let base = if indexed {
            self.assign(&children, Role::Other);
            self.frame(children[0], Stretch::None)
        } else { self.row(node, &children, Stretch::None) };
        use Constant::*;
        let style = self.style(node);
        let metrics = self.metrics(style);
        let thickness = metrics.px(RadicalRuleThickness).max(0.0);
        let gap = metrics.px(if style.math.compact { RadicalVerticalGap } else { RadicalDisplayStyleVerticalGap });
        let extra = metrics.px(RadicalExtraAscender);
        let target = (thickness + gap + base.above() + base.below()).min(super::MAX_SIDE);
        let mut surd = self.stretched('√', style, true, target).unwrap_or_default();
        let size = surd.ascent + surd.descent;
        let ascent = base.ascent.max(base.above() + gap + thickness + extra);
        let descent = base.descent.max(size + extra - ascent);
        let bar = extra - ascent;
        // The sign and its bar end on the same pixel row.
        let top = -surd.ascent;
        for mark in &mut surd.marks {
            if let Ink::Glyph { tie, .. } = &mut mark.ink { *tie = Some(top - mark.y); }
        }
        if rtl { surd.flip(); }
        let color = self.color(style);
        let (start, width) = (surd.width, base.width);
        let shift = bar + surd.ascent;
        let mut rule = Frame::rule(width, thickness, bar, color);
        // Overlap the sign so that no light seam shows between them.
        for mark in &mut rule.marks {
            if let Mark { ink: Ink::Rule { width, .. }, x, .. } = mark { *width += thickness / 2.0; if !rtl { *x -= thickness / 2.0; } }
        }
        self.marks += 1;
        let mut root = Frame::compose(vec![(surd, 0.0, shift), (rule, start, 0.0), (base, start, 0.0)], start + width, rtl);
        root.ascent = ascent;
        root.descent = descent;
        if !indexed { return root; }
        let index = self.frame(children[1], Stretch::None);
        let before = metrics.px(RadicalKernBeforeDegree).max(0.0);
        let after = metrics.px(RadicalKernAfterDegree).max(-index.width);
        let raise = metrics.degree_raise() * (ascent + descent);
        let offset = before + index.width + after;
        let total = offset + root.width;
        let y = descent - raise - index.descent;
        Frame::compose(vec![(index, before, y), (root, offset, 0.0)], total, rtl)
    }

    pub(super) fn padded(&mut self, node: usize, stretch: Stretch) -> Frame {
        let children = self.children(node);
        let mut inner = self.row(node, &children, stretch);
        let size = |name, default: f64| self.length(node, name).map_or(default, |value| value.max(0.0));
        let width = self.fixed(self.style(node), false, size("width", inner.width));
        let (ascent, descent) = (size("height", inner.ascent), size("depth", inner.descent));
        let (left, shift) = (size("lspace", 0.0), self.length(node, "voffset").unwrap_or(0.0));
        let from = if self.rtl(node) { width - left - inner.width } else { left };
        for mark in &mut inner.marks { mark.x += from; mark.y -= shift; }
        Frame { width, ascent, descent, ink: Some([ascent, descent]), italic: 0.0, accent: None, marks: inner.marks }
    }
}
