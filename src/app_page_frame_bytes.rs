//! The byte form of a finished frame. Its layout crosses by number: the page
//! has made it, and the window only reads it.
use super::*;
use crate::app::page_worker::PageView;
use crate::html::Namespace;
use crate::layout::{BorderRect, FragmentScroll, ViewportLayout};
use crate::wire::{by_number, check, wire, Broken, Input, Pick, Wire};

wire!(struct NativePageFrame {
    alternate_document_scroll, fragment_scroll, find_matches, find_index, media_controls, media_work, inline_images, inline_notice,
    motion_due, background_pending, svg_files, page_fonts, stylesheet_labels, inspection, script_report, document_epoch, revision,
    dom_generation, input_focus, native_focus, input_control, hand_controls, picker, visible_password_controls, password_fill_target,
    title, ready, script_errors, start_failure, last_console, viewport, canvas, paint_refused, scroll, scroll_x, inspected,
});
wire!(struct InspectedNode { node, namespace, child_count, border });
wire!(enum Namespace { None, Html, Svg, UnknownForeign, Other });
wire!(struct BorderRect { x, y, width, height, fixed });
wire!(enum FragmentScroll { Top, Position(offset), Stay, Missing });
by_number!(ViewportLayout, layout::build(&html::parse("<p>Text"), 100, 1.0, &HashMap::new(), &HashMap::new()).into_parts().0);

/// The pixels cross. The painter of a page leaves nothing else behind.
impl Wire for Canvas {
    fn write(&self, out: &mut Vec<u8>) {
        assert!(self.ui_font_spec(1).is_none(), "the font of the browser is not for a page");
        (self.width, self.height).write(out);
        self.pixels.write(out);
    }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
        let (width, height) = <(usize, usize)>::read(input)?;
        let pixels = Vec::<u32>::read(input)?;
        if width.checked_mul(height) != Some(pixels.len()) { return Err(Broken::Value); }
        let mut canvas = Self::new(width, height);
        if canvas.pixels.len() != pixels.len() { return Err(Broken::Value); }
        canvas.pixels = pixels;
        Ok(canvas)
    }
    fn any(pick: &mut Pick) -> Self {
        let mut canvas = Self::new(pick.below(4), pick.below(3));
        for pixel in &mut canvas.pixels { *pixel = pick.number() as u32; }
        canvas
    }
}

#[test]
fn a_finished_frame_survives_as_bytes() {
    let mut pick = Pick::default();
    for round in 0.. {
        if round >= 200 && pick.unseen().is_empty() { break; }
        assert!(round < 5_000, "never chosen: {:?}", pick.unseen());
        let view = PageView::<NativePageFrame>::any(&mut pick);
        check(&view, PageView::write, PageView::read);
    }
}

#[test]
fn the_pixels_of_a_frame_fit_its_size() {
    let mut canvas = Canvas::new(3, 2);
    canvas.pixels[4] = 0x123456;
    let sent = crate::wire::across(canvas);
    assert_eq!((sent.width, sent.height, sent.pixels[4]), (3, 2, 0x123456));
    let read = |size: (usize, usize), count: usize| {
        let mut bytes = Vec::new();
        size.write(&mut bytes);
        vec![7u32; count].write(&mut bytes);
        Canvas::read(&mut Input::new(&bytes)).err()
    };
    assert_eq!(read((3, 2), 6), None);
    for (size, count) in [((3, 2), 5), ((2, 2), 6), ((usize::MAX, 2), 6), ((0, 0), 1)] {
        assert_eq!(read(size, count), Some(Broken::Value), "{size:?} with {count} pixels");
    }
}
