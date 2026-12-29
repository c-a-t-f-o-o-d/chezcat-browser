//! Pictures of SVG image elements: data URLs, and files that a page has loaded.
//! https://www.w3.org/TR/SVG2/embedded.html#ImageElement
use super::*;

/// The work of a decode that fails, which leaves no pixels to count.
const BROKEN: usize = 256 * 1024;
/// How many documents may embed each other.
pub(super) const MAX_EMBEDDED: usize = 4;
const MAX_CACHED: usize = 8 * 1024 * 1024;

/// A decoded resource. None could not be decoded and renders nothing.
pub(super) type Cached = Option<Source>;

#[derive(Clone)]
pub(super) enum Source {
    Pixels(Arc<Bitmap>),
    /// A picture file with several frames.
    Frames(Arc<super::super::Animation>),
    /// A vector document with its natural size, drawn again for each use.
    Document(Arc<Vec<u8>>, Point),
}

impl Source {
    /// Pixels or frames of a file that is not a document.
    fn file(data: &[u8], check: &dyn Fn() -> ImageResult<()>) -> ImageResult<Self> {
        if !lively(data) { return Ok(Self::Pixels(Arc::new(super::super::decode_checked(data, check)?))); }
        let image = super::super::decode_asset_checked(data, check)?;
        Ok(match image.animation {
            Some(animation) if animation.frames.len() > 1 => Self::Frames(animation),
            _ => Self::Pixels(image.bitmap),
        })
    }

    /// The pixels that it keeps.
    fn pixels(&self) -> usize {
        match self {
            Self::Pixels(bitmap) => bitmap.pixels.len(),
            Self::Frames(animation) => {
                let mut frames: Vec<&Arc<Bitmap>> = animation.frames.iter().map(|frame| &frame.bitmap).collect();
                frames.sort_unstable_by_key(|bitmap| Arc::as_ptr(bitmap));
                frames.dedup_by_key(|bitmap| Arc::as_ptr(bitmap));
                frames.iter().map(|bitmap| bitmap.pixels.len()).sum()
            }
            Self::Document(..) => 0,
        }
    }

    fn size(&self) -> Point {
        match self {
            Self::Pixels(bitmap) => (bitmap.width as f64, bitmap.height as f64),
            Self::Frames(animation) => (animation.frames[0].bitmap.width as f64, animation.frames[0].bitmap.height as f64),
            Self::Document(_, size) => *size,
        }
    }
}

mod bytes {
    use super::*;
    use crate::wire::{once, wire};
    wire!(enum Source { Pixels(bitmap), Frames(animation), Document(data, size) });
    once!(LoadedPicture { source, bytes });
}

/// Whether a file that is not a document can have several frames.
fn lively(data: &[u8]) -> bool {
    let has = |mark: &[u8]| data.windows(mark.len()).any(|part| part == mark);
    data.starts_with(b"GIF8") || data.starts_with(b"\x89PNG") && has(b"acTL") || data.starts_with(b"RIFF") && has(b"ANIM")
}

/// Whether the picture of a data URL can change over time.
pub(crate) fn data_moves(address: &str) -> bool {
    let still = |kind: &str| address.trim_start().get(5..).and_then(|rest| rest.get(..kind.len())).is_some_and(|start| start.eq_ignore_ascii_case(kind));
    if ["image/jpeg", "image/bmp", "image/x-"].into_iter().any(still) { return false; }
    let bytes = crate::image_data::prepare(address).and_then(|data| data.bytes(&|| Ok(())));
    bytes.is_ok_and(|bytes| if looks_like(&bytes) { animation::moving(&bytes) } else { lively(&bytes) })
}

/// A picture file that a page has loaded for its drawings.
pub(crate) struct LoadedPicture {
    source: Source,
    bytes: usize,
}

impl LoadedPicture {
    pub(crate) fn decode(data: &[u8], check: &dyn Fn() -> ImageResult<()>) -> ImageResult<Self> {
        if looks_like(data) {
            let size = document_size(data, &std::cell::Cell::new(MAX_WORK), check)?;
            return Ok(Self { source: Source::Document(Arc::new(data.to_vec()), size), bytes: data.len() });
        }
        let source = Source::file(data, check)?;
        let bytes = source.pixels() * std::mem::size_of::<u32>();
        Ok(Self { source, bytes })
    }

    /// Whether it changes over time.
    pub(crate) fn moves(&self) -> bool {
        match &self.source {
            Source::Pixels(_) => false,
            Source::Frames(_) => true,
            Source::Document(data, _) => animation::moving(data),
        }
    }

    /// The first frame alone, which needs less memory.
    pub(crate) fn still(&self) -> Option<Self> {
        let Source::Frames(animation) = &self.source else { return None };
        let source = Source::Pixels(animation.frames[0].bitmap.clone());
        Some(Self { bytes: source.pixels() * std::mem::size_of::<u32>(), source })
    }

    /// Whether a file of this size can give this picture, and whether its
    /// numbers belong to it.
    pub(crate) fn is_of(&self, file: usize) -> bool {
        let fits = |bitmap: &Bitmap| bitmap.width.max(bitmap.height) <= super::super::MAX_DIMENSION && !bitmap.pixels.is_empty();
        let kept = match &self.source {
            Source::Pixels(bitmap) if fits(bitmap) => self.source.pixels() * std::mem::size_of::<u32>(),
            Source::Frames(animation) if animation.frames.iter().all(|frame| fits(&frame.bitmap)) => self.source.pixels() * std::mem::size_of::<u32>(),
            Source::Document(data, (width, height)) if data.len() == file && width.is_finite() && height.is_finite() => file,
            _ => return false,
        };
        self.bytes == kept
    }

    /// The memory that the picture keeps.
    pub(crate) fn bytes(&self) -> usize {
        self.bytes
    }
}

impl std::fmt::Debug for LoadedPicture {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (width, height) = self.source.size();
        write!(out, "picture of {width} by {height}")
    }
}

/// Loaded pictures never change, so only the same one is equal.
impl PartialEq for LoadedPicture {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

/// A picture placed on the canvas.
pub(super) struct Picture {
    /// Device space to samples.
    inverse: Matrix,
    bitmap: Arc<Bitmap>,
    smooth: bool,
}

impl Picture {
    pub(super) fn new(inverse: Matrix, bitmap: Arc<Bitmap>, smooth: bool) -> Self { Self { inverse, bitmap, smooth } }

    pub(super) fn color(&self, point: Point) -> u32 {
        let point = self.inverse.point(point);
        let (columns, rows) = (self.bitmap.width, self.bitmap.height);
        let cell = |value: f64, count: usize| (value.max(0.) as usize).min(count - 1);
        let at = |x: usize, y: usize| self.bitmap.pixels[y * columns + x];
        if !self.smooth {
            // Rounding can land just below a sample border.
            return at(cell(point.0 + 1e-9, columns), cell(point.1 + 1e-9, rows));
        }
        let locate = |value: f64, count: usize| {
            let value = value - 0.5;
            let near = value.round();
            let value = if (value - near).abs() < 1e-6 { near } else { value };
            let low = value.floor();
            (cell(low, count), cell(low + 1., count), value - low)
        };
        let ((x0, x1, fx), (y0, y1, fy)) = (locate(point.0, columns), locate(point.1, rows));
        if fx == 0. && fy == 0. {
            return at(x0, y0);
        }
        average([
            (at(x0, y0), (1. - fx) * (1. - fy)),
            (at(x1, y0), fx * (1. - fy)),
            (at(x0, y1), (1. - fx) * fy),
            (at(x1, y1), fx * fy),
        ])
    }
}

/// The weighted average of straight colors. The weights add up to one.
fn average(samples: impl IntoIterator<Item = (u32, f64)>) -> u32 {
    let mut sum = [0.; 4];
    for (color, weight) in samples {
        add(&mut sum, color, weight);
    }
    color(sum)
}
fn add(sum: &mut [f64; 4], color: u32, weight: f64) {
    let weight = weight * f64::from(color >> 24);
    sum[3] += weight;
    for (channel, shift) in sum.iter_mut().zip([16, 8, 0]) {
        *channel += weight * f64::from(color >> shift & 255);
    }
}
fn color([r, g, b, alpha]: [f64; 4]) -> u32 {
    if alpha <= 0. {
        return 0;
    }
    let [r, g, b] = [r, g, b].map(|channel| (channel / alpha).round().clamp(0., 255.) as u8);
    super::pixel(r, g, b, alpha.round().clamp(0., 255.) as u8)
}

/// Shrink a picture by averaging the area that each sample covers.
pub(super) fn shrink(bitmap: &Bitmap, columns: usize, rows: usize, work: &mut Work<'_>) -> ImageResult<Bitmap> {
    let spans = |from: usize, to: usize| -> Vec<Vec<(usize, f64)>> {
        let step = from as f64 / to as f64;
        (0..to)
            .map(|at| {
                let (start, end) = (at as f64 * step, (at + 1) as f64 * step);
                (start as usize..(end.ceil() as usize).min(from))
                    .map(|cell| (cell, ((cell + 1) as f64).min(end) - (cell as f64).max(start)))
                    .filter(|(_, part)| *part > 1e-9)
                    .map(|(cell, part)| (cell, part / step))
                    .collect()
            })
            .collect()
    };
    let (across, down) = (spans(bitmap.width, columns), spans(bitmap.height, rows));
    let mut pixels = reserved(columns * rows)?;
    let mut line = vec![[0f64; 4]; columns];
    for span in &down {
        line.fill([0.; 4]);
        for &(y, vertical) in span {
            work.tick(bitmap.width / 4 + 1)?;
            let row = &bitmap.pixels[y * bitmap.width..][..bitmap.width];
            for (sum, cells) in line.iter_mut().zip(&across) {
                for &(x, horizontal) in cells {
                    add(sum, row[x], vertical * horizontal);
                }
            }
        }
        pixels.extend(line.iter().map(|&sum| color(sum)));
    }
    Ok(Bitmap { width: columns, height: rows, pixels })
}

impl Renderer<'_> {
    /// Decode the picture of an element once.
    fn source(&mut self, index: usize) -> ImageResult<Cached> {
        if let Some(found) = self.pictures.get(&index) {
            return Ok(found.clone());
        }
        // An image document never requests external images. A page supplies
        // those of its own drawings.
        let loaded = self.geometry.as_ref().and_then(|values| values[index]).and_then(|value| value.picture.as_ref());
        let key = if loaded.is_some() { 0 } else {
            let node = &self.nodes[index];
            let href = node.attr("href").or_else(|| node.attr("xlink:href")).unwrap_or("");
            self.work.tick(href.len() / 16 + 1)?;
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            std::hash::Hash::hash(href, &mut hash);
            std::hash::Hasher::finish(&hash)
        };
        let source = match (self.playhead.and_then(|playhead| playhead.picture(index, key)), loaded) {
            (Some(source), _) => source,
            (None, Some(picture)) => Some(picture.source.clone()),
            (None, None) => self.embedded(index)?,
        };
        if let Some(playhead) = self.playhead {
            let pixels = source.as_ref().filter(|_| loaded.is_none()).map_or(0, Source::pixels);
            if playhead.picture(index, key).is_none() { playhead.keep(index, key, &source, pixels); }
        }
        self.pictures.insert(index, source.clone());
        Ok(source)
    }

    fn embedded(&mut self, index: usize) -> ImageResult<Cached> {
        let node = &self.nodes[index];
        let href = node.attr("href").or_else(|| node.attr("xlink:href")).unwrap_or("");
        if !crate::image_data::is_data(href) {
            return Ok(None);
        }
        self.work.tick(href.len() / 16 + 1)?;
        let check = self.work.check;
        let work = std::cell::Cell::new(self.work.left);
        let decoded = (|| -> ImageResult<Source> {
            let bytes = crate::image_data::prepare(href)?.bytes(check)?;
            if looks_like(&bytes) {
                if self.depth + 1 >= MAX_EMBEDDED {
                    return Err("SVG embedded document limit reached.".into());
                }
                let size = document_size(&bytes, &work, check)?;
                return Ok(Source::Document(Arc::new(bytes), size));
            }
            // Only a drawing that moves needs all frames.
            if self.playhead.is_some() { return Source::file(&bytes, check); }
            Ok(Source::Pixels(Arc::new(super::super::decode_checked(&bytes, check)?)))
        })();
        // Broken pictures render nothing, but a cancelled decode still stops.
        check()?;
        self.work.left = work.get();
        let Ok(source) = decoded else {
            self.work.tick(BROKEN)?;
            return Ok(None);
        };
        // Too many frames leave the first one.
        let source = match source {
            Source::Frames(animation) if self.cached + Source::Frames(animation.clone()).pixels() > MAX_CACHED => Source::Pixels(animation.frames[0].bitmap.clone()),
            source => source,
        };
        self.cached += source.pixels();
        if self.cached > MAX_CACHED {
            return Err("SVG embedded picture limit reached (8 million pixels).".into());
        }
        Ok(Some(source))
    }

    /// The left, top, width and height that an image element positions.
    pub(super) fn picture_area(&mut self, index: usize, style: &Style) -> ImageResult<Option<[f64; 4]>> {
        let (width, height) = self.viewport;
        let read = |key, reference| geometry::resolve(style, key, reference);
        let (x, y) = (read("x", width)?.unwrap_or(0.), read("y", height)?.unwrap_or(0.));
        let size = match (read("width", width)?, read("height", height)?) {
            (Some(width), Some(height)) => (width, height),
            (width, height) => {
                let Some(natural) = self.source(index)?.map(|source| source.size()) else { return Ok(None) };
                match (width, height) {
                    (Some(width), _) => (width, width * natural.1 / natural.0),
                    (_, Some(height)) => (height * natural.0 / natural.1, height),
                    _ => natural,
                }
            }
        };
        Ok((size.0 > 0. && size.1 > 0.).then_some([x, y, size.0, size.1]))
    }

    pub(super) fn picture(&mut self, index: usize, style: &Style, matrix: Matrix, pixels: &mut [u32]) -> ImageResult<()> {
        if !style.visible {
            return Ok(());
        }
        let Some(area) = self.picture_area(index, style)? else { return Ok(()) };
        self.place_picture(index, style, area, matrix, pixels)
    }

    /// Fit a picture into an area and paint it.
    pub(super) fn place_picture(&mut self, index: usize, style: &Style, [x, y, width, height]: [f64; 4], matrix: Matrix, pixels: &mut [u32]) -> ImageResult<()> {
        let Some(source) = self.source(index)? else { return Ok(()) };
        let (w, h) = source.size();
        let (fit, _) = viewbox(&self.nodes[index], Some([0., 0., w, h]), width, height)?;
        let space = matrix.multiply(Matrix([1., 0., 0., 1., x, y]))?.multiply(fit)?;
        // Device pixels along each side of the picture.
        let [a, b, c, d, ..] = space.0;
        let side = |length: f64| if length.is_finite() { length.round().clamp(1., 4096.) as usize } else { 1 };
        let (columns, rows) = (side(w * a.hypot(b)), side(h * c.hypot(d)));
        let source = match source {
            Source::Frames(animation) => Source::Pixels(self.playhead.map_or_else(|| animation.frames[0].bitmap.clone(), |playhead| playhead.frame(&animation))),
            source => source,
        };
        let bitmap = match source {
            Source::Frames(_) => return Ok(()),
            Source::Pixels(bitmap) => {
                let (columns, rows) = (columns.min(bitmap.width), rows.min(bitmap.height));
                if (columns, rows) == (bitmap.width, bitmap.height) || !style.smooth {
                    bitmap
                } else {
                    Arc::new(shrink(&bitmap, columns, rows, &mut self.work)?)
                }
            }
            Source::Document(bytes, _) => {
                if columns * rows > super::super::MAX_PIXELS {
                    return Err("SVG embedded document is too large (4 million pixels).".into());
                }
                self.work.tick(columns * rows)?;
                let check = self.work.check;
                let work = std::cell::Cell::new(self.work.left);
                let target = Target { canvas: Some((columns, rows)), depth: self.depth + 1, work: Some(&work), ..Target::default() };
                let drawn = match self.playhead {
                    Some(playhead) => playhead.within(index, |playhead| rasterize(&bytes, Target { playhead: Some(playhead), ..target }, None, check)),
                    None => rasterize(&bytes, target, None, check),
                };
                check()?;
                self.work.left = work.get();
                match drawn {
                    Ok(SvgRaster::Painted(bitmap)) => Arc::new(bitmap),
                    _ => return Ok(()),
                }
            }
        };
        let samples = space.multiply(Matrix([w / bitmap.width as f64, 0., 0., h / bitmap.height as f64, 0., 0.]))?;
        let Some(inverse) = samples.inverse() else { return Ok(()) };
        // The part of the picture inside its area, in user space.
        let Matrix([sx, _, _, sy, left, top]) = fit;
        let (mut from, mut to) = ((x + left, y + top), (x + left + w * sx, y + top + h * sy));
        if !style.overflow_visible {
            (from, to) = ((from.0.max(x), from.1.max(y)), (to.0.min(x + width), to.1.min(y + height)));
        }
        if from.0 >= to.0 || from.1 >= to.1 {
            return Ok(());
        }
        let path = vec![Contour { points: vec![from, (to.0, from.1), to, (from.0, to.1)], closed: true }];
        for _ in 0..4 {
            self.work.segment()?;
        }
        let brush = Brush::Picture(Picture { inverse, bitmap, smooth: style.smooth });
        fill(&path, matrix, false, &brush, 1., self.width, pixels, &mut self.work)
    }
}

/// The natural size of an embedded document.
fn document_size(data: &[u8], work: &std::cell::Cell<usize>, check: &dyn Fn() -> ImageResult<()>) -> ImageResult<Point> {
    match rasterize(data, Target { measure: true, work: Some(work), ..Target::default() }, None, check)? {
        SvgRaster::Empty(width, height) if width > 0 && height > 0 => Ok((width as f64, height as f64)),
        _ => Err("SVG image dimensions must be positive.".into()),
    }
}
