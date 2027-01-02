//! The byte form of a finished frame. Test builds put the layout beside it,
//! which is no part of the message.
use super::*;
#[cfg(test)]
use crate::app::page_worker::PageView;
use crate::html::Namespace;
use crate::css::BackgroundImage;
use crate::mathml::action::{Hint, Hints};
use crate::layout::{BorderRect, FragmentScroll, LayoutLimit};
#[cfg(test)]
use crate::layout::ViewportLayout;
use super::shown_page::{Aims, ControlPlace, Edges, Inset, Part, PartKind, Region, ShownPage, Text};
use crate::wire::{wire, Broken, Input, Wire};
#[cfg(test)]
use crate::wire::{check, Pick};

wire!(struct NativePageFrame {
    frame_number, alternate_document_scroll, fragment_scroll, find_matches, find_index, media_controls, media_work, inline_images, inline_notice,
    motion_due, background_pending, svg_files, pictures, page_fonts, stylesheet_labels, inspection, script_report, notes, input_notes, next_turn, document_epoch, revision,
    dom_generation, input_focus, native_focus, input_control, hand_controls, picker, visible_password_controls, password_fill_target,
    title, ready, script_errors, start_failure, last_console, shown, #[cfg(test)] viewport, canvas, held, paint_refused, scroll, scroll_x, inspected,
});
wire!(struct ShownPage { height, scroll_width, from_right, held, fixed, root, limit, texts, parts, controls, summaries, hints, backgrounds, aims });
wire!(struct Hints { places, texts });
wire!(struct Hint { node, tip, status });
wire!(struct Text { node, x, y, width, height, text, separator, clip, edges, quarters });
wire!(struct Part { kind, area, clip });
wire!(enum PartKind { Text(index), Color(positioned), Image(node), Background(node), Control(node, icon) });
wire!(struct ControlPlace { node, x, y, width, height, scale, rtl, image });
wire!(struct BackgroundImage { url, stylesheet });
wire!(struct Aims { regions, links, drawings, formulas, insets });
wire!(struct Region { node, area, link, control, drawing, own });

/// Only places that the text has are read, because they are looked up later.
impl Wire for Edges {
    fn write(&self, out: &mut crate::wire::Output) {
        match self {
            Self::Even(advance) => (true, *advance).write(out),
            Self::Shaped { along, starts, rtl } => { false.write(out); along.write(out); starts.write(out); rtl.write(out); }
        }
    }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
        if bool::read(input)? {
            let advance = i32::read(input)?;
            return if advance > 0 { Ok(Self::Even(advance)) } else { Err(Broken::Value) };
        }
        let (along, starts, rtl) = (Vec::<i32>::read(input)?, Option::<Vec<usize>>::read(input)?, bool::read(input)?);
        let known = starts.as_ref().is_none_or(|starts| !starts.is_empty() && starts.iter().all(|start| *start < along.len()));
        if along.is_empty() || !known { return Err(Broken::Value); }
        Ok(Self::Shaped { along, starts, rtl })
    }
    #[cfg(test)]
    fn any(pick: &mut Pick) -> Self {
        if pick.variant::<Self>(2) == 0 { return Self::Even(1 + pick.below(60) as i32); }
        let along: Vec<i32> = (0..1 + pick.below(4)).map(|_| i32::any(pick)).collect();
        let starts = bool::any(pick).then(|| (0..1 + pick.below(3)).map(|_| pick.below(along.len())).collect());
        Self::Shaped { along, starts, rtl: bool::any(pick) }
    }
}

/// The content of a drawing can have drawings with content.
impl Wire for Inset {
    fn write(&self, out: &mut crate::wire::Output) {
        (self.node, self.corner).write(out);
        self.area.write(out);
        self.placed.write(out);
        self.aims.write(out);
    }
    fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
        let (node, corner) = Wire::read(input)?;
        Ok(Self { node, corner, area: Wire::read(input)?, placed: Wire::read(input)?, aims: input.nested(Aims::read)? })
    }
    #[cfg(test)]
    fn any(pick: &mut Pick) -> Self {
        let (node, corner) = Wire::any(pick);
        Self { node, corner, area: Wire::any(pick), placed: Wire::any(pick), aims: pick.nested(Aims::any) }
    }
}
wire!(enum LayoutLimit {
    Boxes, TextRuns, PaintItems, Height, Depth, PositionedBoxes, FlexItems, FlexWork, FlexRepeat, Controls, TableSize, Measurements, Grid,
});
wire!(struct InspectedNode { node, namespace, child_count, border });
wire!(enum Namespace { None, Html, Svg, UnknownForeign, Other });
wire!(struct BorderRect { x, y, width, height, fixed });
wire!(enum FragmentScroll { Top, Position(offset), Stay, Missing });
/// Tests find the layout of a frame here while somebody has it.
#[cfg(test)]
static LAYOUTS: std::sync::Mutex<Vec<std::sync::Weak<ViewportLayout>>> = std::sync::Mutex::new(Vec::new());
#[cfg(test)]
impl Wire for ViewportLayout {
    fn write(&self, _: &mut crate::wire::Output) { unreachable!("a layout has several owners") }
    fn read(_: &mut Input<'_>) -> Result<Self, Broken> { Err(Broken::Value) }
    #[cfg(test)]
    fn any(_: &mut Pick) -> Self { layout::build(&html::parse("<p>Text"), 100, 1.0, &HashMap::new(), &HashMap::new()).into_parts().0 }
    fn write_shared(value: &Arc<Self>, out: &mut crate::wire::Output) {
        // It stays in its process.
        if crate::loader::page_process::lines::to_window().is_some() { return 0usize.write(out); }
        let mut layouts = LAYOUTS.lock().unwrap();
        layouts.retain(|layout| layout.strong_count() > 0);
        layouts.push(Arc::downgrade(value));
        (Arc::as_ptr(value) as usize).write(out);
    }
    fn read_shared(input: &mut Input<'_>) -> Result<Arc<Self>, Broken> {
        let place = usize::read(input)?;
        if place == 0 { return Ok(Arc::new(layout::build(&html::parse(""), 1, 1.0, &HashMap::new(), &HashMap::new()).into_parts().0)); }
        LAYOUTS.lock().unwrap().iter().filter(|layout| layout.as_ptr() as usize == place).find_map(std::sync::Weak::upgrade).ok_or(Broken::Value)
    }
    #[cfg(test)]
    fn any_shared(pick: &mut Pick) -> Arc<Self> {
        // Nobody else keeps the layouts of a test.
        static SAMPLES: std::sync::OnceLock<[Arc<ViewportLayout>; 2]> = std::sync::OnceLock::new();
        SAMPLES.get_or_init(|| std::array::from_fn(|_| Arc::new(Self::any(&mut Pick::default()))))[pick.below(2)].clone()
    }
}

/// The pixels cross. The painter of a page leaves nothing else behind.
impl Wire for Canvas {
    fn write(&self, out: &mut crate::wire::Output) {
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
    #[cfg(test)]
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
        let mut bytes = crate::wire::Output::new();
        size.write(&mut bytes);
        vec![7u32; count].write(&mut bytes);
        Canvas::read(&mut Input::new(&bytes)).err()
    };
    assert_eq!(read((3, 2), 6), None);
    for (size, count) in [((3, 2), 5), ((2, 2), 6), ((usize::MAX, 2), 6), ((0, 0), 1)] {
        assert_eq!(read(size, count), Some(Broken::Value), "{size:?} with {count} pixels");
    }
}
