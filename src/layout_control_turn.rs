//! Form controls in lines that run down or up. A control has its place and
//! size in the page. Its text is laid out, painted and edited in the level
//! box, as if its lines were horizontal, and that box is turned as a whole.
//! https://html.spec.whatwg.org/multipage/rendering.html#writing-mode
use super::*;
use std::borrow::Cow;

/// Whether the text of a control runs like the text of the page. Marks and
/// pictures stay as they are.
pub(super) fn follows_lines(kind: Kind) -> bool {
    !matches!(kind, Kind::Hidden | Kind::Checkbox | Kind::Radio | Kind::Image)
}

impl ControlBox {
    /// How the level box is turned, with this upper side of the control.
    pub(crate) fn turned_at(&self, y: i32) -> crate::paint::Quarters {
        crate::paint::Quarters::new(ClipRect::new(self.x, y, self.width, self.height), self.quarters)
    }

    /// The box before it is turned. It has the same upper left corner.
    pub(crate) fn level(&self) -> Cow<'_, Self> {
        if self.quarters == 0 { return Cow::Borrowed(self); }
        let mut level = self.clone();
        level.quarters = 0;
        if self.quarters % 2 == 1 { std::mem::swap(&mut level.width, &mut level.height); }
        level.padding = std::array::from_fn(|side| self.padding[(side + usize::from(self.quarters)) % 4]);
        Cow::Owned(level)
    }

    /// A pixel of the page in the level box.
    pub(crate) fn inside(&self, x: i32, y: i32) -> (i32, i32) {
        let pixel = self.turned_at(self.y).back(ClipRect::new(x, y, 1, 1));
        (pixel.left, pixel.top)
    }

    /// The arrow key that has the same way in the level box.
    pub(crate) fn arrow(&self, key: u32) -> u32 {
        // Left, up, right and down follow each other, as the quarters do.
        const LEFT: u32 = 0x25;
        const UP: u32 = 0x26;
        const DOWN: u32 = 0x28;
        if !(LEFT..=DOWN).contains(&key) { return key; }
        let key = LEFT + (key - LEFT + 4 - u32::from(self.quarters % 4)) % 4;
        match key { UP if self.mirrored => DOWN, DOWN if self.mirrored => UP, _ => key }
    }
}
