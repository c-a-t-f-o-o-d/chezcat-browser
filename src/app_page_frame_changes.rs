//! What a new frame of a page changes. A page process and its window both
//! keep the last frame that crossed, so rows of pixels that stay or move with
//! the page, and texts and targets that are the same, are only named.
use super::*;
use super::shown_page::{Part, Region, Text};
use crate::app::page_worker::{PageView, Presentation};
use crate::drawing_targets::Targets;
use crate::wire::{Broken, Input, Output, Wire};

/// A message whose line keeps what the one before it had.
pub(crate) trait Follows: Wire + Sized {
    type Last: Default + Send + 'static;
    fn write_after(self, last: &mut Self::Last, out: &mut Output);
    fn read_after(last: &mut Self::Last, input: &mut Input<'_>) -> Result<Self, Broken>;
}

/// The parts of the last frame that a new one can name.
#[derive(Default)]
pub(crate) struct LastFrame {
    pixels: Pixels,
    texts: Arc<Vec<Text>>,
    parts: Arc<Vec<Part>>,
    regions: Arc<Vec<Region>>,
    links: Arc<Vec<(usize, String)>>,
    drawings: HashMap<usize, Arc<Targets>>,
    pictures: Images,
}

#[derive(Default)]
struct Pixels { width: usize, height: usize, scroll: i32, rows: Vec<u32> }

/// Rows that differ from the rows of the last frame between two columns only.
/// `moved` says that these rows stood elsewhere before the page was scrolled.
#[derive(Clone, Copy, PartialEq)]
struct Rows { moved: bool, from: usize, to: usize }
crate::wire::wire!(struct Rows { moved, from, to });

impl Pixels {
    /// The row that a row shows after the page was scrolled this far.
    fn row(&self, y: usize, by: i32) -> Option<&[u32]> {
        let y = usize::try_from(i64::try_from(y).ok()? + i64::from(by)).ok().filter(|y| *y < self.height)?;
        self.rows.get(y * self.width..(y + 1) * self.width)
    }

    /// The least that has to cross for a row.
    fn rows(&self, y: usize, by: i32, now: &[u32]) -> Rows {
        let new = |moved: bool, row: &[u32]| {
            let from = row.iter().zip(now).position(|(old, new)| old != new).unwrap_or(0);
            let to = row.iter().zip(now).rposition(|(old, new)| old != new).map_or(0, |last| last + 1);
            Rows { moved, from, to }
        };
        let stays = self.row(y, 0).map_or(Rows { moved: false, from: 0, to: now.len() }, |row| new(false, row));
        if by == 0 || stays.from == stays.to { return stays; }
        self.row(y, by).map(|row| new(true, row)).filter(|moved| moved.to - moved.from < stays.to - stays.from).unwrap_or(stays)
    }

    fn write_after(&mut self, now: Pixels, out: &mut Output) {
        let same = (self.width, self.height) == (now.width, now.height) && now.width > 0;
        (now.width, now.height, now.scroll).write(out);
        same.write(out);
        if same {
            let by = now.scroll.saturating_sub(self.scroll);
            let lines: Vec<&[u32]> = now.rows.chunks_exact(now.width).collect();
            let kinds: Vec<Rows> = lines.iter().enumerate().map(|(y, line)| self.rows(y, by, line)).collect();
            let mut y = 0;
            for run in kinds.chunk_by(|one, other| one == other) {
                (run.len(), run[0]).write(out);
                for line in &lines[y..y + run.len()] { u32::write_list(&line[run[0].from..run[0].to], out); }
                y += run.len();
            }
        } else {
            now.rows.write(out);
        }
        *self = now;
    }

    fn read_after(&mut self, input: &mut Input<'_>) -> Result<Canvas, Broken> {
        let (width, height, scroll) = <(usize, usize, i32)>::read(input)?;
        let rows = if bool::read(input)? {
            // The size is that of a frame which has crossed whole.
            if (self.width, self.height) != (width, height) || width == 0 { return Err(Broken::Value); }
            let by = scroll.saturating_sub(self.scroll);
            let mut rows = Vec::with_capacity(self.rows.len());
            let mut y = 0;
            while y < height {
                let (count, Rows { moved, from, to }) = <(usize, Rows)>::read(input)?;
                if count == 0 || count > height - y || from > to || to > width { return Err(Broken::Value); }
                for y in y..y + count {
                    let old = self.row(y, if moved { by } else { 0 }).ok_or(Broken::Value)?;
                    rows.extend_from_slice(&old[..from]);
                    rows.extend(u32::read_list(to - from, input)?);
                    rows.extend_from_slice(&old[to..]);
                }
                y += count;
            }
            rows
        } else {
            Vec::<u32>::read(input)?
        };
        if width.checked_mul(height) != Some(rows.len()) { return Err(Broken::Value); }
        let mut canvas = Canvas::new(width, height);
        if canvas.pixels.len() != rows.len() { return Err(Broken::Value); }
        canvas.pixels.copy_from_slice(&rows);
        *self = Self { width, height, scroll, rows };
        Ok(canvas)
    }
}

/// A list is written without what it begins and ends with like the last one.
fn write_list_after<T: Wire + PartialEq>(last: &mut Arc<Vec<T>>, now: Arc<Vec<T>>, out: &mut Output) {
    // A layout that is shown again has the same lists.
    if Arc::ptr_eq(last, &now) { return (now.len(), 0usize, 0usize).write(out); }
    let begins = last.iter().zip(now.iter()).take_while(|(old, new)| old == new).count();
    let most = last.len().min(now.len()) - begins;
    let ends = last.iter().rev().zip(now.iter().rev()).take(most).take_while(|(old, new)| old == new).count();
    (begins, ends, now.len() - begins - ends).write(out);
    T::write_list(&now[begins..now.len() - ends], out);
    *last = now;
}

fn read_list_after<T: Wire + Clone>(last: &mut Arc<Vec<T>>, input: &mut Input<'_>) -> Result<Arc<Vec<T>>, Broken> {
    let (begins, ends, new) = <(usize, usize, usize)>::read(input)?;
    // Each entry has a byte at least.
    if begins.checked_add(ends).is_none_or(|kept| kept > last.len()) || new > input.left() { return Err(Broken::Value); }
    if new > 0 || begins + ends < last.len() {
        let mut list = last[..begins].to_vec();
        list.extend(T::read_list(new, input)?);
        list.extend_from_slice(&last[last.len() - ends..]);
        *last = Arc::new(list);
    }
    Ok(last.clone())
}

/// The values of elements. A changed one is another value, so the same one is
/// only named.
fn write_map_after<T: Wire>(last: &mut HashMap<usize, Arc<T>>, now: HashMap<usize, Arc<T>>, out: &mut Output) {
    now.len().write(out);
    for (node, value) in &now {
        let known = last.get(node).is_some_and(|old| Arc::ptr_eq(old, value));
        (*node, known).write(out);
        if !known { value.write(out); }
    }
    *last = now;
}

fn read_map_after<T: Wire>(last: &mut HashMap<usize, Arc<T>>, input: &mut Input<'_>) -> Result<HashMap<usize, Arc<T>>, Broken> {
    let mut now = HashMap::new();
    for _ in 0..usize::read(input)? {
        let (node, known) = <(usize, bool)>::read(input)?;
        let value = if known { last.get(&node).ok_or(Broken::Value)?.clone() } else { Wire::read(input)? };
        if now.insert(node, value).is_some() { return Err(Broken::Value); }
    }
    last.clone_from(&now);
    Ok(now)
}

impl Follows for NativePageFrame {
    type Last = LastFrame;

    fn write_after(mut self, last: &mut LastFrame, out: &mut Output) {
        assert!(self.canvas.ui_font_spec(1).is_none(), "the font of the browser is not for a page");
        let canvas = std::mem::replace(&mut self.canvas, Canvas::new(0, 0));
        let pictures = std::mem::take(&mut self.inline_images);
        let shown = &mut self.shown;
        let (texts, parts) = (std::mem::take(&mut shown.texts), std::mem::take(&mut shown.parts));
        let (regions, links) = (std::mem::take(&mut shown.aims.regions), std::mem::take(&mut shown.aims.links));
        let drawings = std::mem::take(&mut shown.aims.drawings);
        self.write(out);
        last.pixels.write_after(Pixels { width: canvas.width, height: canvas.height, scroll: self.scroll, rows: canvas.pixels }, out);
        write_list_after(&mut last.texts, texts, out);
        write_list_after(&mut last.parts, parts, out);
        write_list_after(&mut last.regions, regions, out);
        write_list_after(&mut last.links, links, out);
        write_map_after(&mut last.drawings, drawings, out);
        write_map_after(&mut last.pictures, pictures, out);
    }

    fn read_after(last: &mut LastFrame, input: &mut Input<'_>) -> Result<Self, Broken> {
        let mut frame = Self::read(input)?;
        frame.canvas = last.pixels.read_after(input)?;
        let shown = &mut frame.shown;
        shown.texts = read_list_after(&mut last.texts, input)?;
        shown.parts = read_list_after(&mut last.parts, input)?;
        shown.aims.regions = read_list_after(&mut last.regions, input)?;
        shown.aims.links = read_list_after(&mut last.links, input)?;
        shown.aims.drawings = read_map_after(&mut last.drawings, input)?;
        frame.inline_images = read_map_after(&mut last.pictures, input)?;
        Ok(frame)
    }
}

impl<P: Follows> Follows for Presentation<PageView<P>> {
    type Last = P::Last;
    fn write_after(self, last: &mut P::Last, out: &mut Output) {
        let Self { ticket, value: PageView { page, base, history } } = self;
        ticket.write(out);
        base.write(out);
        history.write(out);
        page.write_after(last, out);
    }
    fn read_after(last: &mut P::Last, input: &mut Input<'_>) -> Result<Self, Broken> {
        #[cfg(test)]
        let (side, size) = (input.side(), input.left());
        let (ticket, base, history) = (Wire::read(input)?, Wire::read(input)?, Wire::read(input)?);
        let page = P::read_after(last, input)?;
        #[cfg(test)]
        if let Some(side) = side { SIZES.lock().unwrap().entry(side).or_default().push(size - input.left()); }
        Ok(Self { ticket, value: PageView { page, base, history } })
    }
}

/// How many bytes the frames of a page took on their way to the window.
#[cfg(test)]
pub(in crate::app) static SIZES: std::sync::Mutex<std::collections::BTreeMap<crate::loader::numbered::Side, Vec<usize>>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(test)]
    use crate::wire::Pick;

    fn cross(page: &mut Pixels, window: &mut Pixels, now: Pixels) -> (usize, Canvas) {
        let mut bytes = Output::new();
        page.write_after(now, &mut bytes);
        let mut input = Input::new(&bytes);
        let canvas = window.read_after(&mut input).unwrap();
        input.end().unwrap();
        (bytes.len(), canvas)
    }

    #[test]
    fn frames_with_named_rows_are_the_frames_that_were_painted() {
        let mut pick = Pick::default();
        for _ in 0..100 {
            let (mut page, mut window) = (Pixels::default(), Pixels::default());
            let (mut width, mut height, mut scroll) = (12, 20, 0i32);
            // The page is higher than the window, and changes at times.
            let mut whole: Vec<u32> = (0..12 * 200).map(|_| pick.number() as u32).collect();
            for _ in 0..12 {
                match pick.below(6) {
                    0 => (width, height) = (1 + pick.below(12), 1 + pick.below(20)),
                    1 | 2 => scroll = pick.below(170) as i32,
                    3 => for _ in 0..pick.below(30) { let at = pick.below(whole.len()); whole[at] = pick.number() as u32; },
                    // A line that does not scroll with the page.
                    4 => scroll = scroll.saturating_sub(3).max(0),
                    _ => {}
                }
                let mut rows: Vec<u32> = (0..height).flat_map(|y| whole[(y + scroll as usize) * 12..][..width].to_vec()).collect();
                if let Some(last) = rows.last_mut() { *last = 7; }
                let (_, canvas) = cross(&mut page, &mut window, Pixels { width, height, scroll, rows: rows.clone() });
                assert_eq!((canvas.width, canvas.height, canvas.pixels), (width, height, rows));
            }
        }
    }

    #[test]
    fn only_new_pixels_cross() {
        let (mut page, mut window) = (Pixels::default(), Pixels::default());
        let paint = |scroll: i32, dot: u32| {
            let mut rows: Vec<u32> = (0..1000 * 760u32).map(|at| (at + scroll as u32 * 1000) * 7).collect();
            rows[300 * 1000 + 500] = dot;
            // The bar on the right side does not move with the page.
            for row in rows.chunks_exact_mut(1000) { row[988..].fill(3); }
            Pixels { width: 1000, height: 760, scroll, rows }
        };
        let mut size = |now| cross(&mut page, &mut window, now).0;
        assert!(size(paint(0, 1)) > 3_000_000);
        assert!(size(paint(0, 1)) < 100);
        assert!(size(paint(0, 2)) < 200);
        // The new rows, and the row of the dot in its old and its new place.
        assert!(size(paint(40, 2)) < 41 * 4000 + 5000);
        assert!(size(paint(10, 2)) < 31 * 4000 + 5000);
    }

    #[test]
    fn rows_that_no_frame_has_are_refused() {
        let start = || Pixels { width: 2, height: 3, scroll: 5, rows: vec![1; 6] };
        let refused = |size: (usize, usize, i32), rows: &[(usize, Rows)]| {
            let mut bytes = Output::new();
            size.write(&mut bytes);
            true.write(&mut bytes);
            for row in rows { row.write(&mut bytes); }
            bytes.extend_from_slice(&[0; 64]);
            start().read_after(&mut Input::new(&bytes)).err() == Some(Broken::Value)
        };
        let same = Rows { moved: false, from: 0, to: 0 };
        assert!(!refused((2, 3, 5), &[(3, same)]));
        assert!(refused((3, 2, 5), &[(2, same)]) && refused((2, 3, 5), &[(4, same)]) && refused((2, 3, 5), &[(0, same)]));
        assert!(refused((2, 3, 5), &[(3, Rows { to: 3, ..same })]) && refused((2, 3, 5), &[(3, Rows { from: 2, to: 1, ..same })]));
        // Columns that only the size of the message has.
        assert!(refused((3, 2, 5), &[(2, Rows { from: 3, to: 3, ..same })]));
        // The rows under the last frame are not known.
        assert!(!refused((2, 3, 6), &[(2, Rows { moved: true, ..same }), (1, same)]) && refused((2, 3, 6), &[(3, Rows { moved: true, ..same })]));
        assert!(refused((2, 3, i32::MIN), &[(3, Rows { moved: true, ..same })]));
    }

    #[test]
    fn values_of_elements_cross_once() {
        let (mut page, mut window) = (HashMap::new(), HashMap::new());
        let value = |byte: u8| Arc::new(vec![byte; 5000]);
        let mut size = |now: &[(usize, &Arc<Vec<u8>>)]| {
            let now: HashMap<_, _> = now.iter().map(|(node, value)| (*node, (*value).clone())).collect();
            let mut bytes = Output::new();
            write_map_after(&mut page, now.clone(), &mut bytes);
            let mut input = Input::new(&bytes);
            assert_eq!(read_map_after(&mut window, &mut input).unwrap(), now);
            input.end().unwrap();
            assert_eq!(window, now, "the window lets go what the page let go");
            bytes.len()
        };
        let (one, two, other) = (value(1), value(2), value(3));
        assert!(size(&[(4, &one), (5, &two)]) > 10_000 && size(&[(4, &one), (5, &two)]) < 50);
        assert!(size(&[(4, &one), (5, &other)]) < 5100 && size(&[(4, &one)]) < 50);
        // It has gone meanwhile, so it comes whole.
        assert!(size(&[(4, &one), (5, &other)]) > 5000 && size(&[(4, &other), (5, &one)]) > 10_000);
        let refused = |entries: &[(usize, bool)]| {
            let mut bytes = Output::new();
            entries.to_vec().write(&mut bytes);
            read_map_after(&mut HashMap::from([(4, value(1))]), &mut Input::new(&bytes)).is_err()
        };
        assert!(!refused(&[(4, true)]) && refused(&[(5, true)]) && refused(&[(4, true), (4, true)]));
    }

    #[test]
    fn a_list_crosses_with_its_new_entries_only() {
        let mut pick = Pick::default();
        let (mut page, mut window) = (Arc::new(Vec::<u32>::new()), Arc::new(Vec::<u32>::new()));
        for _ in 0..500 {
            let mut now = page.to_vec();
            for _ in 0..pick.below(3) {
                let at = pick.below(now.len() + 1);
                if pick.below(2) == 0 || at == now.len() { now.insert(at, pick.below(3) as u32); } else { now.remove(at); }
            }
            let mut bytes = Output::new();
            write_list_after(&mut page, Arc::new(now.clone()), &mut bytes);
            let mut input = Input::new(&bytes);
            assert_eq!(*read_list_after(&mut window, &mut input).unwrap(), now);
            input.end().unwrap();
        }
        let mut long = (0..10_000).collect::<Vec<u32>>();
        write_list_after(&mut page, Arc::new(long.clone()), &mut Output::new());
        long[4000] = 1;
        let mut bytes = Output::new();
        write_list_after(&mut page, Arc::new(long), &mut bytes);
        assert_eq!(bytes.len(), 3 * 8 + 4);
        let refused = |kept: (usize, usize, usize)| {
            let mut bytes = Output::new();
            kept.write(&mut bytes);
            read_list_after(&mut Arc::new(vec![1u32, 2, 3]), &mut Input::new(&bytes)).is_err()
        };
        assert!(!refused((1, 2, 0)) && refused((2, 2, 0)) && refused((usize::MAX, 1, 0)) && refused((0, 0, usize::MAX)));
    }
}
