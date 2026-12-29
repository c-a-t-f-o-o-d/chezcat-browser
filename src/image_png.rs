//! Original PNG decoder: all standard sample depths/color types and Adam7.
//! Samples are scaled to straight-alpha RGBA8. APNG frames are composited with
//! bounded disposal/blending and timing metadata. Color management is separate;
//! ancillary metadata never causes requests or code.
//! Format reference: https://www.w3.org/TR/png-3/

use super::source_over as over;
use super::{
    be32, dimensions, pixel, reserved, Animation, Bitmap, DecodedImage, ImageFrame, ImageResult,
    MAX_ANIMATION_FRAMES, MAX_ANIMATION_PIXELS, MAX_INPUT_BYTES,
};
use crate::compression::{self, crc32_checked};
use std::sync::Arc;

// Keep this decoder's existing 32 MiB raw-data allowance. RGBA16 and Adam7 count all
// sample/filter bytes against it before allocation; the result is RGBA8.
const MAX_RAW_BYTES: usize = 32 * 1024 * 1024;
const ADAM7: [(usize, usize, usize, usize); 7] = [
    (0, 0, 8, 8),
    (4, 0, 8, 8),
    (0, 4, 4, 8),
    (2, 0, 4, 4),
    (0, 2, 2, 4),
    (1, 0, 2, 2),
    (0, 1, 1, 2),
];

#[derive(Clone, Copy)]
struct Info {
    width: usize,
    height: usize,
    color: u8,
    depth: usize,
    channels: usize,
    interlaced: bool,
}

impl Info {
    fn passes(self) -> &'static [(usize, usize, usize, usize)] {
        if self.interlaced {
            &ADAM7
        } else {
            &[(0, 0, 1, 1)]
        }
    }

    fn maximum(self) -> u16 {
        ((1u32 << self.depth) - 1) as u16
    }

    fn row_bytes(self, width: usize) -> ImageResult<usize> {
        width
            .checked_mul(self.channels)
            .and_then(|n| n.checked_mul(self.depth))
            .and_then(|n| n.checked_add(7))
            .map(|n| n / 8)
            .ok_or_else(|| "PNG row is too large.".into())
    }
}

fn pass_size(size: usize, start: usize, step: usize) -> usize {
    if size <= start {
        0
    } else {
        (size - start).div_ceil(step)
    }
}

pub(super) fn decode(data: &[u8], check: &dyn Fn() -> ImageResult<()>) -> ImageResult<Bitmap> {
    let (bitmap, orientation) = decode_raw(data, check)?;
    super::metadata::orient_bitmap(bitmap, orientation, check)
}

fn decode_raw(data: &[u8], check: &dyn Fn() -> ImageResult<()>) -> ImageResult<(Bitmap, u8)> {
    check()?;
    if data.len() > MAX_INPUT_BYTES || !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("Invalid PNG signature or input size.".into());
    }
    let mut position = 8usize;
    let mut header: Option<Info> = None;
    let mut palette: Vec<[u8; 4]> = Vec::new();
    let mut transparency: Option<Vec<u8>> = None;
    let mut compressed = Vec::new();
    let mut seen_data = false;
    let mut data_finished = false;
    let mut seen_end = false;
    let mut exif_seen = false;
    let mut orientation = None;

    while position < data.len() {
        check()?;
        // Every chunk consumes at least 12 source bytes. The input-byte bound,
        // checked extents and cancellation bound this scan without a count cap.
        if data.len() - position < 12 {
            return Err("PNG chunk list is truncated.".into());
        }
        let length = be32(&data[position..]) as usize;
        if length > 0x7fff_ffff {
            return Err("Invalid PNG chunk length.".into());
        }
        let end = position
            .checked_add(12)
            .and_then(|n| n.checked_add(length))
            .filter(|&n| n <= data.len())
            .ok_or("PNG chunk extends beyond the input.")?;
        let kind = &data[position + 4..position + 8];
        if !kind.iter().all(u8::is_ascii_alphabetic) || !kind[2].is_ascii_uppercase() {
            return Err("Invalid PNG chunk type.".into());
        }
        let contents = &data[position + 8..end - 4];
        if crc32_checked(&data[position + 4..end - 4], check)? != be32(&data[end - 4..end]) {
            return Err("PNG chunk checksum does not match.".into());
        }
        if header.is_none() && kind != b"IHDR" {
            return Err("PNG must begin with its image header.".into());
        }
        if seen_data && kind != b"IDAT" {
            data_finished = true;
        }
        match kind {
            b"eXIf" => {
                // Duplicate/invalid ancillary metadata is ignored rather than
                // turning an otherwise valid raster into a broken image.
                orientation = if exif_seen {
                    None
                } else {
                    super::metadata::tiff_orientation(contents)
                };
                exif_seen = true;
            }
            b"IHDR" => {
                if header.is_some() || position != 8 || length != 13 {
                    return Err("Invalid or duplicate PNG image header.".into());
                }
                let width = be32(contents) as usize;
                let height = be32(&contents[4..]) as usize;
                dimensions(width, height)?;
                let depth = contents[8] as usize;
                let channels = match (contents[9], depth) {
                    (0, 1 | 2 | 4 | 8 | 16) | (3, 1 | 2 | 4 | 8) => 1,
                    (2, 8 | 16) => 3,
                    (4, 8 | 16) => 2,
                    (6, 8 | 16) => 4,
                    _ => return Err("Invalid PNG sample depth/color type combination.".into()),
                };
                if contents[10] != 0 || contents[11] != 0 || contents[12] > 1 {
                    return Err("Unsupported PNG compression, filter, or interlace method.".into());
                }
                header = Some(Info {
                    width,
                    height,
                    color: contents[9],
                    depth,
                    channels,
                    interlaced: contents[12] == 1,
                });
            }
            b"PLTE" => {
                let info = header.ok_or("PNG header is missing.")?;
                if seen_data
                    || !palette.is_empty()
                    || transparency.is_some()
                    || matches!(info.color, 0 | 4)
                    || length == 0
                    || length > 768
                    || !length.is_multiple_of(3)
                    || (info.color == 3 && length / 3 > 1 << info.depth)
                {
                    return Err("Invalid PNG palette or palette ordering.".into());
                }
                for entry in contents.as_chunks::<3>().0 {
                    palette.push([entry[0], entry[1], entry[2], 255]);
                }
            }
            b"tRNS" => {
                let info = header.ok_or("PNG header is missing.")?;
                let valid = match info.color {
                    0 => length == 2,
                    2 => length == 6,
                    3 => !palette.is_empty() && length > 0 && length <= palette.len(),
                    _ => false,
                };
                if seen_data || transparency.is_some() || !valid {
                    return Err("Invalid PNG transparency chunk.".into());
                }
                if info.color == 3 {
                    for (index, &alpha) in contents.iter().enumerate() {
                        palette[index][3] = alpha;
                    }
                } else if contents
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .any(|key| u16::from_be_bytes(*key) > info.maximum())
                {
                    return Err("PNG transparency sample exceeds the declared depth.".into());
                }
                transparency = Some(contents.to_vec());
            }
            b"IDAT" => {
                let info = header.ok_or("PNG header is missing.")?;
                if data_finished || (info.color == 3 && palette.is_empty()) {
                    return Err("PNG image data is out of order or its palette is missing.".into());
                }
                compressed
                    .try_reserve(length)
                    .map_err(|_| "Not enough memory for PNG data.")?;
                compressed.extend_from_slice(contents);
                seen_data = true;
            }
            b"IEND" => {
                if length != 0 || !seen_data || end != data.len() {
                    return Err("Invalid PNG end chunk or trailing data.".into());
                }
                seen_end = true;
                break;
            }
            _ if kind[0].is_ascii_uppercase() => {
                return Err("PNG contains an unsupported critical chunk.".into())
            }
            _ => {}
        }
        position = end;
    }
    if !seen_end {
        return Err("PNG end chunk is missing.".into());
    }
    let info = header.ok_or("PNG header is missing.")?;
    Ok((
        raster(info, &palette, transparency.as_deref(), &compressed, check)?,
        orientation.unwrap_or(1),
    ))
}

fn raster(
    info: Info,
    palette: &[[u8; 4]],
    transparency: Option<&[u8]>,
    compressed: &[u8],
    check: &dyn Fn() -> ImageResult<()>,
) -> ImageResult<Bitmap> {
    let mut expected = 0usize;
    for &(x, y, dx, dy) in info.passes() {
        let width = pass_size(info.width, x, dx);
        let height = pass_size(info.height, y, dy);
        if width == 0 || height == 0 {
            continue;
        }
        expected = expected
            .checked_add(
                (info.row_bytes(width)? + 1)
                    .checked_mul(height)
                    .ok_or("PNG pass size overflow.")?,
            )
            .filter(|&n| n <= MAX_RAW_BYTES)
            .ok_or("PNG raster is too large.")?;
    }
    let mut raw = inflate(compressed, expected, check)?;
    let count = dimensions(info.width, info.height)?;
    let mut pixels = reserved(count)?;
    pixels.resize(count, 0);
    let mut pass_start = 0usize;
    let filter_distance = (info.channels * info.depth).div_ceil(8).max(1);
    let maximum = u32::from(info.maximum());
    let scaled = |value: u16| -> u8 { ((u32::from(value) * 255 + maximum / 2) / maximum) as u8 };
    for &(x, y, dx, dy) in info.passes() {
        let width = pass_size(info.width, x, dx);
        let height = pass_size(info.height, y, dy);
        if width == 0 || height == 0 {
            continue;
        }
        let stride = info.row_bytes(width)?;
        for row in 0..height {
            check()?;
            let filter_position = pass_start + row * (stride + 1);
            let filter = raw[filter_position];
            if filter > 4 {
                return Err("Unknown PNG row filter.".into());
            }
            let start = filter_position + 1;
            for column in 0..stride {
                let left = if column >= filter_distance {
                    raw[start + column - filter_distance]
                } else {
                    0
                };
                let above = if row > 0 {
                    raw[start + column - stride - 1]
                } else {
                    0
                };
                let corner = if row > 0 && column >= filter_distance {
                    raw[start + column - stride - 1 - filter_distance]
                } else {
                    0
                };
                let prediction = match filter {
                    0 => 0,
                    1 => left,
                    2 => above,
                    3 => ((u16::from(left) + u16::from(above)) / 2) as u8,
                    4 => paeth(left, above, corner),
                    _ => unreachable!(),
                };
                raw[start + column] = raw[start + column].wrapping_add(prediction);
            }
            let row_data = &raw[start..start + stride];
            for column in 0..width {
                let mut values = [0u16; 4];
                for (channel, value) in values.iter_mut().enumerate().take(info.channels) {
                    let sample = column * info.channels + channel;
                    *value = match info.depth {
                        16 => u16::from_be_bytes([row_data[sample * 2], row_data[sample * 2 + 1]]),
                        8 => u16::from(row_data[sample]),
                        depth => {
                            let bit = sample * depth;
                            u16::from(
                                (row_data[bit / 8] >> (8 - depth - bit % 8)) & ((1 << depth) - 1),
                            )
                        }
                    };
                }
                let rgba = match info.color {
                    0 => {
                        let alpha = if transparency
                            .as_ref()
                            .is_some_and(|key| u16::from_be_bytes([key[0], key[1]]) == values[0])
                        {
                            0
                        } else {
                            255
                        };
                        [
                            scaled(values[0]),
                            scaled(values[0]),
                            scaled(values[0]),
                            alpha,
                        ]
                    }
                    2 => {
                        let transparent = transparency.as_ref().is_some_and(|key| {
                            key.as_chunks::<2>()
                                .0
                                .iter()
                                .zip(values.iter())
                                .all(|(key, value)| u16::from_be_bytes(*key) == *value)
                        });
                        [
                            scaled(values[0]),
                            scaled(values[1]),
                            scaled(values[2]),
                            if transparent { 0 } else { 255 },
                        ]
                    }
                    3 => *palette
                        .get(values[0] as usize)
                        .ok_or("PNG palette index is out of range.")?,
                    4 => [
                        scaled(values[0]),
                        scaled(values[0]),
                        scaled(values[0]),
                        scaled(values[1]),
                    ],
                    6 => [
                        scaled(values[0]),
                        scaled(values[1]),
                        scaled(values[2]),
                        scaled(values[3]),
                    ],
                    _ => unreachable!(),
                };
                pixels[(y + row * dy) * info.width + x + column * dx] =
                    pixel(rgba[0], rgba[1], rgba[2], rgba[3]);
            }
        }
        pass_start += (stride + 1) * height;
    }
    Ok(Bitmap {
        width: info.width,
        height: info.height,
        pixels,
    })
}

#[derive(Clone, Copy)]
struct FrameControl {
    width: usize,
    height: usize,
    left: usize,
    top: usize,
    delay_ms: u32,
    disposal: u8,
    blend: u8,
    default_image: bool,
}

struct PngAnimation {
    declared: usize,
    processed: usize,
    sequence: u32,
    plays: Option<u32>,
    control: Option<FrameControl>,
    compressed: Vec<u8>,
    data_seen: bool,
    canvas: Vec<u32>,
    frames: Vec<ImageFrame>,
    retain: bool,
    notice: Option<String>,
    work: usize,
}

impl PngAnimation {
    fn spend(&mut self, amount: usize, check: &dyn Fn() -> ImageResult<()>) -> ImageResult<()> {
        self.work = self
            .work
            .checked_sub(amount)
            .ok_or("APNG decoding work limit reached (128 Mi units).")?;
        check()
    }

    fn sequence(&mut self, value: u32) -> ImageResult<()> {
        if value != self.sequence {
            return Err(
                "APNG sequence numbers must start at zero with no gaps or duplicates.".into(),
            );
        }
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or("APNG sequence number overflow.")?;
        Ok(())
    }

    fn begin(&mut self, contents: &[u8], info: Info, seen_idat: bool) -> ImageResult<()> {
        if contents.len() != 26 || self.control.is_some() || self.processed >= self.declared {
            return Err("Invalid APNG frame control or frame count.".into());
        }
        self.sequence(be32(contents))?;
        let width = be32(&contents[4..]) as usize;
        let height = be32(&contents[8..]) as usize;
        let left = be32(&contents[12..]) as usize;
        let top = be32(&contents[16..]) as usize;
        dimensions(width, height)?;
        if left.checked_add(width).is_none_or(|n| n > info.width)
            || top.checked_add(height).is_none_or(|n| n > info.height)
            || contents[24] > 2
            || contents[25] > 1
        {
            return Err("APNG frame rectangle, disposal or blend mode is invalid.".into());
        }
        let default_image = !seen_idat;
        if default_image
            && (self.processed != 0
                || left != 0
                || top != 0
                || width != info.width
                || height != info.height)
        {
            return Err("APNG default frame must cover the complete PNG canvas.".into());
        }
        if self.processed == 0 {
            let retained = info.width * info.height * (self.declared + usize::from(!default_image));
            if retained > MAX_ANIMATION_PIXELS {
                self.retain = false;
                self.notice = Some("APNG animation exceeds the retained-frame pixel limit; showing its default image after validating all frames.".into());
            }
        }
        let numerator = u32::from(u16::from_be_bytes([contents[20], contents[21]]));
        let denominator = u32::from(u16::from_be_bytes([contents[22], contents[23]]));
        let denominator = if denominator == 0 { 100 } else { denominator };
        self.control = Some(FrameControl {
            width,
            height,
            left,
            top,
            delay_ms: (numerator * 1000 + denominator / 2) / denominator,
            disposal: contents[24],
            blend: contents[25],
            default_image,
        });
        self.data_seen = false;
        Ok(())
    }

    fn finish(
        &mut self,
        info: Info,
        palette: &[[u8; 4]],
        transparency: Option<&[u8]>,
        poster: &Arc<Bitmap>,
        check: &dyn Fn() -> ImageResult<()>,
    ) -> ImageResult<()> {
        let Some(control) = self.control.take() else {
            return Ok(());
        };
        if !self.data_seen {
            return Err("APNG frame has no image data.".into());
        }
        let area = control.width * control.height;
        self.spend(area, check)?;
        let decoded;
        let frame = if control.default_image {
            poster.as_ref()
        } else {
            decoded = raster(
                Info {
                    width: control.width,
                    height: control.height,
                    ..info
                },
                palette,
                transparency,
                &self.compressed,
                check,
            )?;
            &decoded
        };
        self.compressed.clear();
        let count = info.width * info.height;
        if self.canvas.is_empty() {
            self.canvas = reserved(count)?;
            while self.canvas.len() < count {
                let amount = (count - self.canvas.len()).min(4096);
                self.spend(amount, check)?;
                self.canvas.resize(self.canvas.len() + amount, 0);
            }
        }
        let mut restore = Vec::new();
        if control.disposal == 2 && self.processed != 0 {
            restore = reserved(area)?;
            for row in 0..control.height {
                self.spend(control.width, check)?;
                let start = (control.top + row) * info.width + control.left;
                restore.extend_from_slice(&self.canvas[start..start + control.width]);
            }
        }
        for row in 0..control.height {
            self.spend(control.width, check)?;
            let start = (control.top + row) * info.width + control.left;
            let destination = &mut self.canvas[start..start + control.width];
            let source = &frame.pixels[row * control.width..(row + 1) * control.width];
            if control.blend == 0 {
                destination.copy_from_slice(source);
            } else {
                for (target, &source) in destination.iter_mut().zip(source) {
                    *target = over(source, *target);
                }
            }
        }
        if self.retain {
            let bitmap = if control.default_image {
                // At the first frame the canvas is transparent, so SOURCE and
                // OVER are visually identical to the default PNG. Share it.
                poster.clone()
            } else {
                let mut pixels = reserved(count)?;
                for start in (0..count).step_by(4096) {
                    let end = (start + 4096).min(count);
                    self.spend(end - start, check)?;
                    pixels.extend_from_slice(&self.canvas[start..end]);
                }
                Arc::new(Bitmap {
                    width: info.width,
                    height: info.height,
                    pixels,
                })
            };
            self.frames.push(ImageFrame {
                bitmap,
                delay_ms: control.delay_ms,
            });
        }
        if control.disposal != 0 {
            for row in 0..control.height {
                self.spend(control.width, check)?;
                let start = (control.top + row) * info.width + control.left;
                let destination = &mut self.canvas[start..start + control.width];
                if control.disposal == 1 || self.processed == 0 {
                    destination.fill(0);
                } else {
                    destination
                        .copy_from_slice(&restore[row * control.width..(row + 1) * control.width]);
                }
            }
        }
        self.processed += 1;
        Ok(())
    }
}

pub(super) fn decode_asset(
    data: &[u8],
    check: &dyn Fn() -> ImageResult<()>,
) -> ImageResult<DecodedImage> {
    // The static parser validates every chunk boundary, CRC, critical chunk and
    // palette ordering, and decodes the mandatory default image exactly once.
    let (poster, orientation) = decode_raw(data, check)?;
    let poster = Arc::new(poster);
    let channels = match data[25] {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => unreachable!(),
    };
    let info = Info {
        width: poster.width,
        height: poster.height,
        color: data[25],
        depth: data[24] as usize,
        channels,
        interlaced: data[28] == 1,
    };
    let mut palette = Vec::new();
    let mut transparency = None;
    let mut animation: Option<PngAnimation> = None;
    let mut seen_idat = false;
    let mut position = 8;
    while position < data.len() {
        check()?;
        // These slices were validated by decode() above; source is immutable.
        let length = be32(&data[position..]) as usize;
        let kind = &data[position + 4..position + 8];
        let contents = &data[position + 8..position + 8 + length];
        match kind {
            b"PLTE" => {
                palette = contents
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|c| [c[0], c[1], c[2], 255])
                    .collect()
            }
            b"tRNS" => {
                if info.color == 3 {
                    for (entry, &alpha) in palette.iter_mut().zip(contents) {
                        entry[3] = alpha;
                    }
                } else {
                    transparency = Some(contents);
                }
            }
            b"acTL" => {
                if seen_idat || animation.is_some() || length != 8 {
                    return Err(
                        "APNG animation control must occur once before PNG image data.".into(),
                    );
                }
                let declared = be32(contents) as usize;
                let plays = be32(&contents[4..]);
                if declared == 0 || declared > MAX_ANIMATION_FRAMES || plays > 0x7fff_ffff {
                    return Err(
                        "APNG animation frame count or play count exceeds its limit.".into(),
                    );
                }
                animation = Some(PngAnimation {
                    declared,
                    processed: 0,
                    sequence: 0,
                    plays: (plays != 0).then_some(plays),
                    control: None,
                    compressed: Vec::new(),
                    data_seen: false,
                    canvas: Vec::new(),
                    frames: Vec::new(),
                    retain: true,
                    notice: None,
                    work: 128 * 1024 * 1024,
                });
            }
            b"fcTL" => {
                let animation = animation
                    .as_mut()
                    .ok_or("APNG frame control has no preceding animation control.")?;
                animation.finish(info, &palette, transparency, &poster, check)?;
                animation.begin(contents, info, seen_idat)?;
            }
            b"IDAT" => {
                seen_idat = true;
                if let Some(animation) = &mut animation {
                    if let Some(control) = animation.control {
                        if !control.default_image {
                            return Err("PNG default data cannot encode a later APNG frame.".into());
                        }
                        animation.data_seen = true;
                    }
                }
            }
            b"fdAT" => {
                let animation = animation
                    .as_mut()
                    .ok_or("APNG frame data has no preceding animation control.")?;
                if length < 4 || !seen_idat {
                    return Err(
                        "APNG frame data is truncated or precedes the PNG default image.".into(),
                    );
                }
                animation.sequence(be32(contents))?;
                if animation.control.is_none_or(|c| c.default_image) {
                    return Err("APNG frame data has no matching frame control.".into());
                }
                animation
                    .compressed
                    .try_reserve(length - 4)
                    .map_err(|_| "Not enough memory for APNG compressed data.")?;
                animation.compressed.extend_from_slice(&contents[4..]);
                animation.data_seen = true;
            }
            b"IEND" => {
                if let Some(animation) = &mut animation {
                    animation.finish(info, &palette, transparency, &poster, check)?;
                    if animation.processed != animation.declared {
                        return Err("APNG declared frame count does not match its frames.".into());
                    }
                }
                break;
            }
            _ => {}
        }
        position += length + 12;
    }
    let decoded = if let Some(animation) = animation {
        DecodedImage {
            bitmap: poster,
            animation: animation.retain.then(|| {
                Arc::new(Animation {
                    film: None,
                    frames: animation.frames,
                    plays: animation.plays,
                })
            }),
            notice: animation.notice,
        }
    } else {
        DecodedImage {
            bitmap: poster,
            animation: None,
            notice: None,
        }
    };
    super::metadata::orient_asset(decoded, orientation, check)
}

fn paeth(left: u8, above: u8, corner: u8) -> u8 {
    let prediction = i32::from(left) + i32::from(above) - i32::from(corner);
    let a = (prediction - i32::from(left)).abs();
    let b = (prediction - i32::from(above)).abs();
    let c = (prediction - i32::from(corner)).abs();
    if a <= b && a <= c {
        left
    } else if b <= c {
        above
    } else {
        corner
    }
}

pub(super) fn inflate(
    data: &[u8],
    expected: usize,
    check: &dyn Fn() -> ImageResult<()>,
) -> ImageResult<Vec<u8>> {
    if expected > MAX_RAW_BYTES {
        return Err("PNG decompression exceeds its raster limit.".into());
    }
    let output = compression::zlib(data, expected, check)?;
    if output.len() != expected {
        return Err("PNG compressed data has an unexpected raster size.".into());
    }
    Ok(output)
}

#[cfg(test)]
mod animation_tests {
    use super::*;

    struct Frame {
        width: u32,
        left: u32,
        pixels: Vec<u32>,
        delay: (u16, u16),
        disposal: u8,
        blend: u8,
    }

    fn frame(left: u32, pixels: &[u32], disposal: u8, blend: u8) -> Frame {
        Frame {
            width: pixels.len() as u32,
            left,
            pixels: pixels.to_vec(),
            delay: (7, 100),
            disposal,
            blend,
        }
    }

    fn chunk(output: &mut Vec<u8>, kind: &[u8; 4], contents: &[u8]) {
        output.extend_from_slice(&(contents.len() as u32).to_be_bytes());
        let start = output.len();
        output.extend_from_slice(kind);
        output.extend_from_slice(contents);
        output.extend_from_slice(&compression::crc32(&output[start..]).to_be_bytes());
    }

    // Original stored-DEFLATE fixture writer, deliberately independent of the
    // PNG decoder and small enough that no compression library is needed.
    fn image_data(pixels: &[u32]) -> Vec<u8> {
        let mut raw = vec![0];
        for &p in pixels {
            raw.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8]);
        }
        let size = raw.len() as u16;
        let mut result = vec![0x78, 0x01, 0x01];
        result.extend_from_slice(&size.to_le_bytes());
        result.extend_from_slice(&(!size).to_le_bytes());
        result.extend_from_slice(&raw);
        result.extend_from_slice(&compression::adler32(&raw).to_be_bytes());
        result
    }

    fn fixture(width: u32, poster: Option<&[u32]>, frames: &[Frame], plays: u32) -> Vec<u8> {
        let mut output = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut header = width.to_be_bytes().to_vec();
        header.extend_from_slice(&1u32.to_be_bytes());
        header.extend_from_slice(&[8, 6, 0, 0, 0]);
        chunk(&mut output, b"IHDR", &header);
        let mut control = (frames.len() as u32).to_be_bytes().to_vec();
        control.extend_from_slice(&plays.to_be_bytes());
        chunk(&mut output, b"acTL", &control);
        if let Some(poster) = poster {
            chunk(&mut output, b"IDAT", &image_data(poster));
        }
        let mut sequence = 0u32;
        for (index, frame) in frames.iter().enumerate() {
            let mut control = sequence.to_be_bytes().to_vec();
            for value in [frame.width, 1, frame.left, 0] {
                control.extend_from_slice(&value.to_be_bytes());
            }
            control.extend_from_slice(&frame.delay.0.to_be_bytes());
            control.extend_from_slice(&frame.delay.1.to_be_bytes());
            control.extend_from_slice(&[frame.disposal, frame.blend]);
            chunk(&mut output, b"fcTL", &control);
            sequence += 1;
            let mut compressed = image_data(&frame.pixels);
            if index == 0 && poster.is_none() {
                chunk(&mut output, b"IDAT", &compressed);
            } else {
                let mut data = sequence.to_be_bytes().to_vec();
                data.append(&mut compressed);
                chunk(&mut output, b"fdAT", &data);
                sequence += 1;
            }
        }
        chunk(&mut output, b"IEND", &[]);
        output
    }

    fn with_ancillary_chunks(data: &[u8], count: usize) -> (Vec<u8>, usize) {
        // Insert original, empty private ancillary chunks after the IHDR.
        let header_end = 8 + 12 + 13;
        let mut output = data[..header_end].to_vec();
        for _ in 0..count {
            chunk(&mut output, b"caPa", &[]);
        }
        let end = output.len();
        output.extend_from_slice(&data[header_end..]);
        (output, end)
    }

    #[test]
    fn source_bounded_chunk_counts_preserve_png_and_apng_pixels() {
        let frames = [frame(0, &[0xff123456], 0, 0), frame(0, &[0xffabcdef], 0, 0)];
        let (data, _) = with_ancillary_chunks(&fixture(1, None, &frames, 2), 65_537);
        assert_eq!(decode(&data, &|| Ok(())).unwrap().pixels, [0xff123456]);
        let asset = crate::image::decode_asset_checked(&data, &|| Ok(())).unwrap();
        assert_eq!((asset.bitmap.width, asset.bitmap.height), (1, 1));
        assert_eq!(asset.bitmap.pixels, [0xff123456]);
        let animation = asset.animation.as_ref().unwrap();
        assert_eq!(animation.plays, Some(2));
        assert_eq!(animation.frames.len(), 2);
        assert_eq!(animation.frames[0].bitmap.pixels, [0xff123456]);
        assert_eq!(animation.frames[1].bitmap.pixels, [0xffabcdef]);
        assert_eq!(animation.frames[1].delay_ms, 70);
    }

    #[test]
    fn source_bounded_chunk_counts_preserve_late_validation() {
        let original = fixture(1, None, &[frame(0, &[0xff123456], 0, 0)], 1);
        let (data, end) = with_ancillary_chunks(&original, 65_537);
        let mut bad_crc = data.clone();
        bad_crc[end - 1] ^= 1;
        assert!(decode(&bad_crc, &|| Ok(()))
            .unwrap_err()
            .contains("checksum"));

        let mut truncated = data[..end].to_vec();
        truncated.extend_from_slice(&[0; 11]);
        assert!(decode(&truncated, &|| Ok(()))
            .unwrap_err()
            .contains("chunk list is truncated"));

        let mut critical = data[..end].to_vec();
        chunk(&mut critical, b"CaPa", &[]);
        critical.extend_from_slice(&data[end..]);
        assert!(decode(&critical, &|| Ok(()))
            .unwrap_err()
            .contains("unsupported critical chunk"));
    }

    #[test]
    fn source_bounded_chunk_scans_remain_cancelable() {
        let original = fixture(1, None, &[frame(0, &[0xff123456], 0, 0)], 1);
        let (data, _) = with_ancillary_chunks(&original, 100_000);
        let calls = std::cell::Cell::new(0usize);
        let check = || {
            calls.set(calls.get() + 1);
            if calls.get() >= 150_000 {
                Err("cancelled during PNG chunk scan".into())
            } else {
                Ok(())
            }
        };
        assert_eq!(
            decode(&data, &check).unwrap_err(),
            "cancelled during PNG chunk scan"
        );
    }

    #[test]
    fn alpha_source_over_preserves_straight_alpha_and_transparent_background() {
        assert_eq!(over(0x8064c832, 0x80c86400), 0xc085a721);
        assert_eq!(over(0x8000ff00, 0x80ff0000), 0xc055aa00);
        assert_eq!(over(0x00112233, 0x80445566), 0x80445566);
        assert_eq!(over(0x80778899, 0x00112233), 0x80778899);
        assert_eq!(over(0xffaabbcc, 0x80112233), 0xffaabbcc);
    }

    #[test]
    fn frame_compositing_restores_previous_clears_and_overwrites_transparency() {
        let frames = [
            frame(0, &[0x80ff0000, 0xff0000ff], 0, 0),
            frame(0, &[0x8000ff00], 2, 1),
            frame(1, &[0x00ffffff], 1, 0),
            frame(1, &[0xff00ff00], 0, 1),
        ];
        let data = fixture(2, None, &frames, 3);
        let asset = crate::image::decode_asset_checked(&data, &|| Ok(())).unwrap();
        let animation = asset.animation.as_ref().unwrap();
        assert_eq!(animation.plays, Some(3));
        assert_eq!(animation.frames.len(), 4);
        assert!(Arc::ptr_eq(&asset.bitmap, &animation.frames[0].bitmap));
        assert_eq!(animation.frames[0].bitmap.pixels, [0x80ff0000, 0xff0000ff]);
        assert_eq!(animation.frames[1].bitmap.pixels, [0xc055aa00, 0xff0000ff]);
        assert_eq!(animation.frames[2].bitmap.pixels, [0x80ff0000, 0x00ffffff]);
        assert_eq!(animation.frames[3].bitmap.pixels, [0x80ff0000, 0xff00ff00]);
        assert_eq!(animation.frames[1].delay_ms, 70);
        assert_eq!(asset.retained_bytes().unwrap(), 4 * 2 * 4);
        assert_eq!(
            decode(&data, &|| Ok(())).unwrap().pixels,
            asset.bitmap.pixels
        );
    }

    #[test]
    fn separate_poster_is_excluded_from_animation_and_first_previous_clears() {
        let poster = [0xff123456, 0xffaabbcc];
        let mut frames = [frame(1, &[0x80ff0000], 2, 1), frame(0, &[0xff00ff00], 0, 1)];
        frames[0].delay = (0, 0);
        frames[1].delay = (1, 3);
        let asset = decode_asset(&fixture(2, Some(&poster), &frames, 0), &|| Ok(())).unwrap();
        let animation = asset.animation.as_ref().unwrap();
        assert_eq!(asset.bitmap.pixels, poster);
        assert_eq!(animation.plays, None);
        assert_eq!(animation.frames[0].bitmap.pixels, [0, 0x80ff0000]);
        assert_eq!(animation.frames[1].bitmap.pixels, [0xff00ff00, 0]);
        assert_eq!(animation.frames[0].delay_ms, 0);
        assert_eq!(animation.frames[1].delay_ms, 333);
        assert_eq!(asset.retained_bytes().unwrap(), 3 * 2 * 4);
        let single = decode_asset(&fixture(2, Some(&poster), &frames[..1], 1), &|| Ok(())).unwrap();
        assert_eq!(single.animation.as_ref().unwrap().frames.len(), 1);
    }

    #[test]
    fn animation_errors_never_replace_the_static_png_default() {
        let mut invalid_frame = frame(0, &[0xff123456], 0, 0);
        invalid_frame.blend = 2;
        let invalid = fixture(1, None, &[invalid_frame], 0);
        assert_eq!(decode(&invalid, &|| Ok(())).unwrap().pixels, [0xff123456]);
        assert!(decode_asset(&invalid, &|| Ok(()))
            .unwrap_err()
            .contains("blend"));
        let valid = fixture(1, None, &[frame(0, &[0xff123456], 0, 0)], 1);
        for end in 0..valid.len() {
            assert!(
                decode_asset(&valid[..end], &|| Ok(())).is_err(),
                "accepted prefix {end}"
            );
        }
    }

    const CHECKSUM_ERROR: &str = "PNG chunk checksum does not match.";

    fn stored(raw: &[u8]) -> Vec<u8> {
        let size = raw.len() as u16;
        let mut result = vec![0x78, 0x01, 0x01];
        result.extend_from_slice(&size.to_le_bytes());
        result.extend_from_slice(&(!size).to_le_bytes());
        result.extend_from_slice(raw);
        result.extend_from_slice(&compression::adler32(raw).to_be_bytes());
        result
    }

    fn header(width: u32, height: u32, format: [u8; 3]) -> Vec<u8> {
        let mut contents = width.to_be_bytes().to_vec();
        contents.extend_from_slice(&height.to_be_bytes());
        contents.extend_from_slice(&[format[0], format[1], 0, 0, format[2]]);
        contents
    }

    fn file(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut output = b"\x89PNG\r\n\x1a\n".to_vec();
        for (kind, contents) in chunks {
            chunk(&mut output, kind, contents);
        }
        output
    }

    fn still(width: u32, height: u32, format: [u8; 3], raw: &[u8]) -> Vec<u8> {
        file(&[
            (b"IHDR", header(width, height, format)),
            (b"IDAT", stored(raw)),
            (b"IEND", Vec::new()),
        ])
    }

    fn grey(value: u8) -> u32 {
        0xff000000 | (u32::from(value) * 0x010101)
    }

    fn control(sequence: u32, width: u32) -> Vec<u8> {
        let mut contents = Vec::new();
        for value in [sequence, width, 1, 0, 0] {
            contents.extend_from_slice(&value.to_be_bytes());
        }
        contents.extend_from_slice(&[0, 7, 0, 100, 0, 0]);
        contents
    }

    fn frame_data(sequence: u32, compressed: &[u8]) -> Vec<u8> {
        [&sequence.to_be_bytes()[..], compressed].concat()
    }

    fn animated(width: u32, count: u32, chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut output = file(&[
            (b"IHDR", header(width, 1, [8, 6, 0])),
            (b"acTL", [count.to_be_bytes(), [0; 4]].concat()),
        ]);
        for (kind, contents) in chunks {
            chunk(&mut output, kind, contents);
        }
        chunk(&mut output, b"IEND", &[]);
        output
    }

    fn two_frames(numbers: [u32; 3]) -> Vec<u8> {
        animated(
            1,
            2,
            &[
                (b"fcTL", control(numbers[0], 1)),
                (b"IDAT", image_data(&[0xff123456])),
                (b"fcTL", control(numbers[1], 1)),
                (b"fdAT", frame_data(numbers[2], &image_data(&[0xffabcdef]))),
            ],
        )
    }

    #[test]
    fn first_frame_control_must_carry_sequence_number_zero() {
        let combined = |first: u32| {
            animated(
                1,
                1,
                &[
                    (b"fcTL", control(first, 1)),
                    (b"IDAT", image_data(&[0xff123456])),
                ],
            )
        };
        let separate = |first: u32| {
            animated(
                1,
                1,
                &[
                    (b"IDAT", image_data(&[0xff123456])),
                    (b"fcTL", control(first, 1)),
                    (
                        b"fdAT",
                        frame_data(first.wrapping_add(1), &image_data(&[0xffabcdef])),
                    ),
                ],
            )
        };
        let valid = decode_asset(&combined(0), &|| Ok(())).unwrap();
        assert_eq!(valid.animation.as_ref().unwrap().frames.len(), 1);
        let valid = decode_asset(&separate(0), &|| Ok(())).unwrap();
        assert_eq!(
            valid.animation.as_ref().unwrap().frames[0].bitmap.pixels,
            [0xffabcdef]
        );
        for first in [1, 2, 0x80000000, u32::MAX] {
            for data in [combined(first), separate(first)] {
                assert!(
                    decode_asset(&data, &|| Ok(()))
                        .unwrap_err()
                        .contains("sequence numbers"),
                    "accepted first number {first}"
                );
            }
        }
    }

    #[test]
    fn sequence_number_gaps_are_errors_in_frame_control_and_frame_data() {
        let valid = decode_asset(&two_frames([0, 1, 2]), &|| Ok(())).unwrap();
        let animation = valid.animation.as_ref().unwrap();
        assert_eq!(animation.frames.len(), 2);
        assert_eq!(animation.frames[1].bitmap.pixels, [0xffabcdef]);
        for numbers in [[0, 2, 3], [0, 3, 4], [0, 1, 3], [0, 1, 4], [0, 1, u32::MAX]] {
            assert!(
                decode_asset(&two_frames(numbers), &|| Ok(()))
                    .unwrap_err()
                    .contains("sequence numbers"),
                "accepted {numbers:?}"
            );
        }
    }

    #[test]
    fn duplicate_or_reordered_sequence_numbers_are_errors() {
        for numbers in [
            [0, 0, 1],
            [0, 0, 0],
            [0, 1, 1],
            [0, 1, 0],
            [0, 2, 1],
            [1, 0, 2],
            [2, 1, 0],
        ] {
            assert!(
                decode_asset(&two_frames(numbers), &|| Ok(()))
                    .unwrap_err()
                    .contains("sequence numbers"),
                "accepted {numbers:?}"
            );
        }
    }

    #[test]
    fn several_frame_data_chunks_of_one_frame_continue_the_sequence() {
        let second = image_data(&[0xffabcdef, 0x80102030]);
        let third = image_data(&[0x40fedcba, 0xff000001]);
        let build = |numbers: [u32; 6]| {
            animated(
                2,
                3,
                &[
                    (b"fcTL", control(0, 2)),
                    (b"IDAT", image_data(&[0xff123456, 0xff654321])),
                    (b"fcTL", control(1, 2)),
                    (b"fdAT", frame_data(numbers[0], &second[..5])),
                    (b"fdAT", frame_data(numbers[1], &second[5..])),
                    (b"fcTL", control(numbers[2], 2)),
                    (b"fdAT", frame_data(numbers[3], &third[..3])),
                    (b"fdAT", frame_data(numbers[4], &third[3..9])),
                    (b"fdAT", frame_data(numbers[5], &third[9..])),
                ],
            )
        };
        let asset = decode_asset(&build([2, 3, 4, 5, 6, 7]), &|| Ok(())).unwrap();
        let frames = &asset.animation.as_ref().unwrap().frames;
        assert_eq!(frames.len(), 3);
        assert_eq!(frames[0].bitmap.pixels, [0xff123456, 0xff654321]);
        assert_eq!(frames[1].bitmap.pixels, [0xffabcdef, 0x80102030]);
        assert_eq!(frames[2].bitmap.pixels, [0x40fedcba, 0xff000001]);
        for numbers in [
            [2, 2, 3, 4, 4, 4],
            [2, 2, 3, 4, 5, 6],
            [2, 4, 5, 6, 7, 8],
            [2, 3, 3, 4, 5, 6],
            [2, 3, 4, 5, 5, 6],
            [2, 3, 4, 5, 7, 8],
        ] {
            assert!(
                decode_asset(&build(numbers), &|| Ok(()))
                    .unwrap_err()
                    .contains("sequence numbers"),
                "accepted {numbers:?}"
            );
        }
    }

    #[test]
    fn background_disposal_clears_only_the_frame_rectangle_to_transparent_black() {
        let frames = [
            frame(0, &[0xffff0000, 0xff00ff00, 0xff0000ff, 0xffffffff], 0, 0),
            frame(1, &[0xff111111, 0x80222222], 1, 0),
            frame(0, &[0xffaaaaaa], 0, 0),
            frame(2, &[0x80445566], 0, 1),
        ];
        let asset = decode_asset(&fixture(4, None, &frames, 0), &|| Ok(())).unwrap();
        let animation = asset.animation.as_ref().unwrap();
        assert_eq!(animation.frames.len(), 4);
        assert_eq!(
            animation.frames[1].bitmap.pixels,
            [0xffff0000, 0xff111111, 0x80222222, 0xffffffff]
        );
        assert_eq!(
            animation.frames[2].bitmap.pixels,
            [0xffaaaaaa, 0x00000000, 0x00000000, 0xffffffff]
        );
        assert_eq!(
            animation.frames[3].bitmap.pixels,
            [0xffaaaaaa, 0x00000000, 0x80445566, 0xffffffff]
        );
    }

    #[test]
    fn background_disposal_of_the_first_frame_clears_its_whole_rectangle() {
        let frames = [
            frame(0, &[0xffff0000, 0xff00ff00], 1, 0),
            frame(1, &[0x80445566], 0, 1),
        ];
        let asset = decode_asset(&fixture(2, None, &frames, 0), &|| Ok(())).unwrap();
        let animation = asset.animation.as_ref().unwrap();
        assert_eq!(animation.frames[0].bitmap.pixels, [0xffff0000, 0xff00ff00]);
        assert_eq!(animation.frames[1].bitmap.pixels, [0x00000000, 0x80445566]);
    }

    #[test]
    fn invalid_disposal_values_are_errors_on_first_and_later_frames() {
        for disposal in 0..=2 {
            let frames = [
                frame(0, &[0xff123456], disposal, 0),
                frame(0, &[0xffabcdef], disposal, 0),
            ];
            assert!(
                decode_asset(&fixture(1, None, &frames, 0), &|| Ok(())).is_ok(),
                "refused disposal {disposal}"
            );
        }
        for disposal in [3, 4, 128, 255] {
            let first = [
                frame(0, &[0xff123456], disposal, 0),
                frame(0, &[0xffabcdef], 0, 0),
            ];
            let later = [
                frame(0, &[0xff123456], 0, 0),
                frame(0, &[0xffabcdef], disposal, 0),
            ];
            for frames in [first, later] {
                let data = fixture(1, None, &frames, 0);
                assert_eq!(decode(&data, &|| Ok(())).unwrap().pixels, [0xff123456]);
                assert!(
                    decode_asset(&data, &|| Ok(()))
                        .unwrap_err()
                        .contains("disposal"),
                    "accepted disposal {disposal}"
                );
            }
        }
    }

    #[test]
    fn average_filter_floors_odd_sums_and_adds_in_more_than_eight_bits() {
        let raw = [0, 200, 255, 101, 7, 3, 5, 10, 3, 0];
        let bitmap = decode(&still(4, 2, [8, 0, 0], &raw), &|| Ok(())).unwrap();
        assert_eq!(
            bitmap.pixels,
            [200, 255, 101, 7, 105, 190, 148, 77].map(grey)
        );
    }

    #[test]
    fn paeth_filter_picks_left_above_or_corner_exactly_and_breaks_ties_in_that_order() {
        let raw = [
            0, 22, 20, 90, 100, 107, 95, 240, 10, 60, 4, 28, 229, 246, 252, 27, 155, 11, 55, 140,
        ];
        let bitmap = decode(&still(9, 2, [8, 0, 0], &raw), &|| Ok(())).unwrap();
        assert_eq!(
            bitmap.pixels[..9],
            [22, 20, 90, 100, 107, 95, 240, 10, 60].map(grey)
        );
        assert_eq!(
            bitmap.pixels[9..],
            [50, 23, 80, 86, 113, 250, 5, 60, 200].map(grey)
        );
    }

    #[test]
    fn every_filter_reconstructs_bytes_modulo_256() {
        let raw = [
            1, 200, 100, 250, 2, 100, 250, 220, 3, 240, 250, 255, 4, 255, 250, 249,
        ];
        let bitmap = decode(&still(3, 4, [8, 0, 0], &raw), &|| Ok(())).unwrap();
        assert_eq!(
            bitmap.pixels,
            [200, 44, 38, 44, 38, 2, 6, 16, 8, 5, 10, 1].map(grey)
        );
    }

    #[test]
    fn packed_samples_filter_against_the_previous_byte() {
        let four = [1, 0x12, 0x34, 0x56, 3, 0x10, 0x21, 0x05];
        let bitmap = decode(&still(6, 2, [4, 0, 0], &four), &|| Ok(())).unwrap();
        assert_eq!(
            bitmap.pixels,
            [0x1, 0x2, 0x4, 0x6, 0x9, 0xc, 0x1, 0x9, 0x5, 0x0, 0x7, 0xb]
                .map(|value| grey(value * 17))
        );
        let two = [1, 0x1b, 0x9c, 4, 0x11, 0x22];
        let bitmap = decode(&still(8, 2, [2, 0, 0], &two), &|| Ok(())).unwrap();
        assert_eq!(
            bitmap.pixels,
            [0, 1, 2, 3, 2, 3, 1, 3, 0, 2, 3, 0, 3, 1, 2, 1].map(|value| grey(value * 85))
        );
        let one = [1, 0xa5, 0x0f];
        let bitmap = decode(&still(16, 1, [1, 0, 0], &one), &|| Ok(())).unwrap();
        assert_eq!(
            bitmap.pixels,
            [1, 0, 1, 0, 0, 1, 0, 1, 1, 0, 1, 1, 0, 1, 0, 0].map(|value| grey(value * 255))
        );
    }

    #[test]
    fn sixteen_bit_samples_filter_against_the_byte_one_whole_pixel_earlier() {
        let rgb = [
            1, 0x11, 0x11, 0x22, 0x22, 0x33, 0x33, 0x10, 0x10, 0x20, 0x20, 0x30, 0x30, 0xf0, 0xf0,
            0x01, 0x01, 0xa0, 0xa0, 3, 56, 56, 63, 63, 71, 71, 64, 64, 55, 55, 47, 47, 96, 96, 79,
            79, 119, 119,
        ];
        let bitmap = decode(&still(3, 2, [16, 2, 0], &rgb), &|| Ok(())).unwrap();
        assert_eq!(
            bitmap.pixels,
            [0xff112233, 0xff214263, 0xff114303, 0xff405060, 0xff708090, 0xffa0b0c0]
        );
        let grey_only = [1, 0x12, 0x12, 0x30, 0x30];
        let bitmap = decode(&still(2, 1, [16, 0, 0], &grey_only), &|| Ok(())).unwrap();
        assert_eq!(bitmap.pixels, [0xff121212, 0xff424242]);
        let grey_alpha = [1, 0x12, 0x12, 0x80, 0x80, 0x30, 0x30, 0x7f, 0x7f];
        let bitmap = decode(&still(2, 1, [16, 4, 0], &grey_alpha), &|| Ok(())).unwrap();
        assert_eq!(bitmap.pixels, [0x80121212, 0xff424242]);
        let rgba = [
            1, 0x11, 0x11, 0x22, 0x22, 0x33, 0x33, 0x44, 0x44, 0x10, 0x10, 0x20, 0x20, 0x30, 0x30,
            0x40, 0x40,
        ];
        let bitmap = decode(&still(2, 1, [16, 6, 0], &rgba), &|| Ok(())).unwrap();
        assert_eq!(bitmap.pixels, [0x44112233, 0x84214263]);
    }

    fn interlaced_square() -> Bitmap {
        let mut raw = Vec::new();
        for (pass, (columns, rows)) in [(1, 1), (1, 1), (2, 1), (2, 2), (4, 2), (4, 4), (8, 4)]
            .into_iter()
            .enumerate()
        {
            for row in 0..rows {
                raw.push(0);
                for column in 0..columns {
                    raw.push((((pass + 1) << 5) + row * columns + column) as u8);
                }
            }
        }
        let bitmap = decode(&still(8, 8, [8, 0, 1], &raw), &|| Ok(())).unwrap();
        assert_eq!((bitmap.width, bitmap.height), (8, 8));
        bitmap
    }

    #[test]
    fn adam7_second_pass_fills_column_four_of_row_zero() {
        let bitmap = interlaced_square();
        assert_eq!(bitmap.pixels[4], grey(0x40));
    }

    #[test]
    fn adam7_third_pass_fills_columns_zero_and_four_of_row_four() {
        let bitmap = interlaced_square();
        assert_eq!(bitmap.pixels[4 * 8], grey(0x60));
        assert_eq!(bitmap.pixels[4 * 8 + 4], grey(0x61));
    }

    #[test]
    fn adam7_fourth_pass_fills_columns_two_and_six_of_rows_zero_and_four() {
        let bitmap = interlaced_square();
        assert_eq!(bitmap.pixels[2], grey(0x80));
        assert_eq!(bitmap.pixels[6], grey(0x81));
        assert_eq!(bitmap.pixels[4 * 8 + 2], grey(0x82));
        assert_eq!(bitmap.pixels[4 * 8 + 6], grey(0x83));
    }

    #[test]
    fn adam7_fifth_pass_fills_even_columns_of_rows_two_and_six() {
        let bitmap = interlaced_square();
        assert_eq!(bitmap.pixels[2 * 8], grey(0xa0));
        assert_eq!(bitmap.pixels[2 * 8 + 2], grey(0xa1));
        assert_eq!(bitmap.pixels[2 * 8 + 4], grey(0xa2));
        assert_eq!(bitmap.pixels[2 * 8 + 6], grey(0xa3));
        assert_eq!(bitmap.pixels[6 * 8], grey(0xa4));
        assert_eq!(bitmap.pixels[6 * 8 + 2], grey(0xa5));
        assert_eq!(bitmap.pixels[6 * 8 + 4], grey(0xa6));
        assert_eq!(bitmap.pixels[6 * 8 + 6], grey(0xa7));
    }

    #[test]
    fn adam7_passes_together_fill_every_pixel_of_an_eight_pixel_square() {
        let expected = [
            0x20, 0xc0, 0x80, 0xc1, 0x40, 0xc2, 0x81, 0xc3, 0xe0, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5,
            0xe6, 0xe7, 0xa0, 0xc4, 0xa1, 0xc5, 0xa2, 0xc6, 0xa3, 0xc7, 0xe8, 0xe9, 0xea, 0xeb,
            0xec, 0xed, 0xee, 0xef, 0x60, 0xc8, 0x82, 0xc9, 0x61, 0xca, 0x83, 0xcb, 0xf0, 0xf1,
            0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xa4, 0xcc, 0xa5, 0xcd, 0xa6, 0xce, 0xa7, 0xcf,
            0xf8, 0xf9, 0xfa, 0xfb, 0xfc, 0xfd, 0xfe, 0xff,
        ];
        assert_eq!(interlaced_square().pixels, expected.map(grey));
    }

    #[test]
    fn four_bit_samples_are_read_from_the_high_nibble_first() {
        let plain = still(3, 1, [4, 0, 0], &[0, 0x1e, 0x70]);
        assert_eq!(
            decode(&plain, &|| Ok(())).unwrap().pixels,
            [0x11, 0xee, 0x77].map(grey)
        );
        let palette: Vec<u8> = (0..16)
            .flat_map(|entry| [entry, 16 + entry, 32 + entry])
            .collect();
        let indexed = file(&[
            (b"IHDR", header(4, 1, [4, 3, 0])),
            (b"PLTE", palette),
            (b"IDAT", stored(&[0, 0x2f, 0x90])),
            (b"IEND", Vec::new()),
        ]);
        assert_eq!(
            decode(&indexed, &|| Ok(())).unwrap().pixels,
            [0xff021222, 0xff0f1f2f, 0xff091929, 0xff001020]
        );
    }

    #[test]
    fn each_packed_scanline_starts_at_a_byte_boundary() {
        let one = still(
            3,
            3,
            [1, 0, 0],
            &[0, 0b10100000, 0, 0b01100000, 0, 0b11000000],
        );
        assert_eq!(
            decode(&one, &|| Ok(())).unwrap().pixels,
            [1, 0, 1, 0, 1, 1, 1, 1, 0].map(|value| grey(value * 255))
        );
        let two = still(3, 2, [2, 0, 0], &[0, 0b11011000, 0, 0b00100100]);
        assert_eq!(
            decode(&two, &|| Ok(())).unwrap().pixels,
            [3, 1, 2, 0, 2, 1].map(|value| grey(value * 85))
        );
        let four = still(3, 2, [4, 0, 0], &[0, 0x1e, 0x70, 0, 0xa3, 0x50]);
        assert_eq!(
            decode(&four, &|| Ok(())).unwrap().pixels,
            [0x1, 0xe, 0x7, 0xa, 0x3, 0x5].map(|value| grey(value * 17))
        );
    }

    #[test]
    fn unused_low_bits_of_the_last_byte_of_a_packed_scanline_are_ignored() {
        let one = still(3, 2, [1, 0, 0], &[0, 0b10111111, 0, 0b01011111]);
        assert_eq!(
            decode(&one, &|| Ok(())).unwrap().pixels,
            [1, 0, 1, 0, 1, 0].map(|value| grey(value * 255))
        );
        let two = still(3, 2, [2, 0, 0], &[0, 0b11011011, 0, 0b00100111]);
        assert_eq!(
            decode(&two, &|| Ok(())).unwrap().pixels,
            [3, 1, 2, 0, 2, 1].map(|value| grey(value * 85))
        );
        let four = still(3, 2, [4, 0, 0], &[0, 0x1e, 0x7f, 0, 0xa3, 0x5f]);
        assert_eq!(
            decode(&four, &|| Ok(())).unwrap().pixels,
            [0x1, 0xe, 0x7, 0xa, 0x3, 0x5].map(|value| grey(value * 17))
        );
        let indexed = file(&[
            (b"IHDR", header(1, 2, [2, 3, 0])),
            (b"PLTE", vec![10, 20, 30, 40, 50, 60]),
            (b"IDAT", stored(&[0, 0b01111111, 0, 0b00111111])),
            (b"IEND", Vec::new()),
        ]);
        assert_eq!(
            decode(&indexed, &|| Ok(())).unwrap().pixels,
            [0xff28323c, 0xff0a141e]
        );
    }

    fn sample(depth: usize, index: usize, channel: usize) -> u16 {
        let base = index * 37 + channel * 101 + 13;
        if depth == 16 {
            let high = (base % 256) as u16;
            (high << 8) | (high ^ 0x40)
        } else {
            (base % (1 << depth)) as u16
        }
    }

    fn level(depth: usize, index: usize, channel: usize) -> u32 {
        let value = u32::from(sample(depth, index, channel));
        match depth {
            1 => value * 255,
            2 => value * 85,
            4 => value * 17,
            8 => value,
            _ => value >> 8,
        }
    }

    fn expected_pixel(color: u8, depth: usize, index: usize) -> u32 {
        let [first, second, third, fourth] =
            [0, 1, 2, 3].map(|channel| level(depth, index, channel));
        match color {
            0 => 0xff000000 | (first * 0x010101),
            2 => 0xff000000 | (first << 16) | (second << 8) | third,
            3 => {
                let entry = u32::from(sample(depth, index, 0));
                0xff000000 | (((entry * 3 + 1) & 255) << 16) | ((255 - entry) << 8) | (entry ^ 0x5a)
            }
            4 => (second << 24) | (first * 0x010101),
            _ => (fourth << 24) | (first << 16) | (second << 8) | third,
        }
    }

    fn packed_row(samples: &[u16], depth: usize) -> Vec<u8> {
        let mut row = vec![0];
        if depth == 16 {
            for value in samples {
                row.extend_from_slice(&value.to_be_bytes());
            }
        } else {
            for group in samples.chunks(8 / depth) {
                let mut byte = 0u8;
                for (index, &value) in group.iter().enumerate() {
                    byte |= (value as u8) << (8 - depth * (index + 1));
                }
                row.push(byte);
            }
        }
        row
    }

    #[test]
    fn every_colour_type_depth_and_interlace_combination_extracts_exact_samples() {
        let passes = [
            (0, 0, 1, 1),
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ];
        let kinds: [(u8, usize, &[usize]); 5] = [
            (0, 1, &[1, 2, 4, 8, 16]),
            (2, 3, &[8, 16]),
            (3, 1, &[1, 2, 4, 8]),
            (4, 2, &[8, 16]),
            (6, 4, &[8, 16]),
        ];
        let mut failures = Vec::new();
        let mut combinations = 0;
        for (color, channels, depths) in kinds {
            for &depth in depths {
                let expected: Vec<u32> = (0..25)
                    .map(|index| expected_pixel(color, depth, index))
                    .collect();
                for interlace in [0u8, 1] {
                    let used = if interlace == 0 {
                        &passes[..1]
                    } else {
                        &passes[1..]
                    };
                    let mut raw = Vec::new();
                    for &(left, top, across, down) in used {
                        for y in (top..5).step_by(down) {
                            let mut samples = Vec::new();
                            for x in (left..5).step_by(across) {
                                for channel in 0..channels {
                                    samples.push(sample(depth, y * 5 + x, channel));
                                }
                            }
                            raw.extend(packed_row(&samples, depth));
                        }
                    }
                    let mut chunks: Vec<(&[u8; 4], Vec<u8>)> =
                        vec![(b"IHDR", header(5, 5, [depth as u8, color, interlace]))];
                    if color == 3 {
                        let palette = (0..1usize << depth)
                            .flat_map(|entry| {
                                [
                                    (entry * 3 + 1) as u8,
                                    (255 - entry) as u8,
                                    (entry ^ 0x5a) as u8,
                                ]
                            })
                            .collect();
                        chunks.push((b"PLTE", palette));
                    }
                    chunks.push((b"IDAT", stored(&raw)));
                    chunks.push((b"IEND", Vec::new()));
                    combinations += 1;
                    match decode(&file(&chunks), &|| Ok(())) {
                        Ok(bitmap)
                            if (bitmap.width, bitmap.height) == (5, 5)
                                && bitmap.pixels == expected => {}
                        other => failures.push(format!(
                            "colour type {color}, depth {depth}, interlace {interlace}: {other:x?}"
                        )),
                    }
                }
            }
        }
        assert_eq!(combinations, 30);
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[test]
    fn a_signature_with_any_changed_byte_is_refused() {
        let valid = still(1, 1, [8, 0, 0], &[0, 7]);
        assert_eq!(decode(&valid, &|| Ok(())).unwrap().pixels, [grey(7)]);
        let mut changed = Vec::new();
        for index in 0..8 {
            for mask in [0x01, 0x20, 0x80] {
                let mut data = valid.clone();
                data[index] ^= mask;
                changed.push(data);
            }
        }
        for signature in [
            *b"\x8aMNG\r\n\x1a\n",
            *b"\x89png\r\n\x1a\n",
            *b"\x89PNG\n\r\x1a\n",
            *b"\x89PNG\r\n\n\x1a",
        ] {
            let mut data = valid.clone();
            data[..8].copy_from_slice(&signature);
            changed.push(data);
        }
        for data in changed {
            let signature = &data[..8];
            assert!(
                decode(&data, &|| Ok(())).unwrap_err().contains("signature"),
                "accepted {signature:x?}"
            );
            assert!(
                decode_asset(&data, &|| Ok(()))
                    .unwrap_err()
                    .contains("signature"),
                "accepted {signature:x?}"
            );
            assert!(
                crate::image::decode(&data).is_err(),
                "accepted {signature:x?}"
            );
        }
    }

    fn with_declared_length(position: usize, length: u32) -> Vec<u8> {
        let mut data = file(&[
            (b"IHDR", header(1, 1, [8, 0, 0])),
            (b"teXt", vec![1, 2, 3]),
            (b"IDAT", stored(&[0, 7])),
            (b"IEND", Vec::new()),
        ]);
        data[position..position + 4].copy_from_slice(&length.to_be_bytes());
        data
    }

    #[test]
    fn invalid_chunk_lengths_are_reported_before_missing_chunk_bytes() {
        for position in [8, 33, 48] {
            for (length, expected) in [
                (0x7fff_ffff, "PNG chunk extends beyond the input."),
                (0x8000_0000, "Invalid PNG chunk length."),
                (u32::MAX, "Invalid PNG chunk length."),
            ] {
                let data = with_declared_length(position, length);
                assert_eq!(decode(&data, &|| Ok(())).err().as_deref(), Some(expected));
            }
        }
    }

    #[test]
    fn chunk_lengths_above_the_31_bit_maximum_are_refused() {
        assert_eq!(
            decode(&with_declared_length(8, 13), &|| Ok(()))
                .unwrap()
                .pixels,
            [grey(7)]
        );
        for position in [8, 33, 48] {
            for length in [0x80000000, 0x80000001, 0xfffffff3, 0xffffffff] {
                let data = with_declared_length(position, length);
                assert!(
                    decode(&data, &|| Ok(())).is_err(),
                    "accepted length {length:#x} at {position}"
                );
                assert!(
                    decode_asset(&data, &|| Ok(())).is_err(),
                    "accepted length {length:#x} at {position}"
                );
            }
        }
    }

    #[test]
    fn chunk_types_with_a_byte_that_is_not_an_ascii_letter_are_refused() {
        let build = |kind: [u8; 4]| {
            file(&[
                (b"IHDR", header(1, 1, [8, 0, 0])),
                (&kind, Vec::new()),
                (b"IDAT", stored(&[0, 7])),
                (b"IEND", Vec::new()),
            ])
        };
        assert_eq!(
            decode(&build(*b"teXt"), &|| Ok(())).unwrap().pixels,
            [grey(7)]
        );
        for position in 0..4 {
            for byte in [
                b'0', b'9', b' ', b'@', b'[', b'`', b'{', 0x00, 0x7f, 0xc1, 0xe9, 0xff,
            ] {
                let mut kind = *b"teXt";
                kind[position] = byte;
                assert!(
                    decode(&build(kind), &|| Ok(()))
                        .unwrap_err()
                        .contains("chunk type"),
                    "accepted byte {byte:#04x} at position {position}"
                );
            }
        }
    }

    #[test]
    fn chunk_types_are_compared_byte_for_byte_including_letter_case() {
        let renamed_data = file(&[
            (b"IHDR", header(1, 1, [8, 0, 0])),
            (b"iDAT", stored(&[0, 7])),
            (b"IEND", Vec::new()),
        ]);
        assert!(decode(&renamed_data, &|| Ok(()))
            .unwrap_err()
            .contains("Invalid PNG end chunk"));
        let renamed_header = file(&[
            (b"iHDR", header(1, 1, [8, 0, 0])),
            (b"IDAT", stored(&[0, 7])),
            (b"IEND", Vec::new()),
        ]);
        assert!(decode(&renamed_header, &|| Ok(()))
            .unwrap_err()
            .contains("must begin with its image header"));
        let renamed_end = file(&[
            (b"IHDR", header(1, 1, [8, 0, 0])),
            (b"IDAT", stored(&[0, 7])),
            (b"iEND", Vec::new()),
        ]);
        assert!(decode(&renamed_end, &|| Ok(()))
            .unwrap_err()
            .contains("end chunk is missing"));
        let unrelated = file(&[
            (b"IHDR", header(1, 1, [8, 0, 0])),
            (b"pLTE", vec![1, 2, 3, 4]),
            (b"iDAT", vec![0xff; 6]),
            (b"IDAT", stored(&[0, 7])),
            (b"iEND", vec![9]),
            (b"IEND", Vec::new()),
        ]);
        assert_eq!(decode(&unrelated, &|| Ok(())).unwrap().pixels, [grey(7)]);
    }

    #[test]
    fn resource_limit_refusals_leave_the_guard_and_earlier_results_usable() {
        let calls = std::cell::Cell::new(0usize);
        let check = || -> ImageResult<()> {
            calls.set(calls.get() + 1);
            Ok(())
        };
        let frames = [frame(0, &[0xff123456], 0, 0), frame(0, &[0xffabcdef], 0, 0)];
        let valid = fixture(1, None, &frames, 0);
        let earlier = crate::image::decode_asset_checked(&valid, &check).unwrap();
        let holders = Arc::strong_count(&earlier.bitmap);
        let refused = [
            (still(16_385, 1, [8, 6, 0], &[]), "dimension limit"),
            (still(4096, 1025, [8, 6, 0], &[]), "dimension limit"),
            (still(2048, 2048, [16, 6, 0], &[]), "raster is too large"),
            (
                file(&[
                    (b"IHDR", header(1, 1, [8, 6, 0])),
                    (b"acTL", [257u32.to_be_bytes(), [0; 4]].concat()),
                    (b"IDAT", image_data(&[0xff123456])),
                    (b"IEND", Vec::new()),
                ]),
                "exceeds its limit",
            ),
        ];
        for (data, message) in &refused {
            let before = calls.get();
            let error = crate::image::decode_asset_checked(data, &check).unwrap_err();
            assert!(error.contains(*message), "{error}");
            assert!(calls.get() > before);
            assert_eq!(Arc::strong_count(&earlier.bitmap), holders);
            assert_eq!(earlier.bitmap.pixels, [0xff123456]);
            let kept = &earlier.animation.as_ref().unwrap().frames;
            assert!(Arc::ptr_eq(&earlier.bitmap, &kept[0].bitmap));
            assert_eq!(kept[1].bitmap.pixels, [0xffabcdef]);
            let again = crate::image::decode_asset_checked(&valid, &check).unwrap();
            assert_eq!(again.bitmap.pixels, earlier.bitmap.pixels);
            assert_eq!(again.animation.as_ref().unwrap().frames.len(), 2);
        }
    }

    #[test]
    fn a_wrong_checksum_is_reported_before_invalid_chunk_contents() {
        let good = [
            (b"IHDR", header(1, 1, [8, 0, 0])),
            (b"IDAT", stored(&[0, 7])),
            (b"IEND", Vec::new()),
        ];
        assert_eq!(decode(&file(&good), &|| Ok(())).unwrap().pixels, [grey(7)]);
        let cases = [
            (0, true, b"IHDR", header(1, 1, [3, 0, 0]), "sample depth"),
            (0, true, b"IHDR", header(0, 1, [8, 0, 0]), "dimension limit"),
            (0, true, b"IHDR", vec![0; 12], "Invalid or duplicate"),
            (
                1,
                false,
                b"IHDR",
                header(1, 1, [8, 0, 0]),
                "Invalid or duplicate",
            ),
            (1, false, b"PLTE", vec![1, 2, 3, 4], "palette"),
            (1, false, b"tRNS", vec![7], "transparency chunk"),
            (1, false, b"CaPa", vec![1], "unsupported critical chunk"),
            (1, true, b"IDAT", vec![0xff; 6], "zlib compression header"),
            (2, true, b"IEND", vec![1], "end chunk"),
            (
                0,
                false,
                b"IDAT",
                stored(&[0, 7]),
                "must begin with its image header",
            ),
        ];
        for (index, replace, kind, contents, message) in cases {
            let mut chunks = good.to_vec();
            if replace {
                chunks[index] = (kind, contents);
            } else {
                chunks.insert(index, (kind, contents));
            }
            let intact = file(&chunks);
            let end = 8 + chunks[..=index]
                .iter()
                .map(|(_, body)| body.len() + 12)
                .sum::<usize>();
            let mut damaged = intact.clone();
            damaged[end - 1] ^= 1;
            let content_error = decode(&intact, &|| Ok(())).unwrap_err();
            assert!(content_error.contains(message), "{content_error}");
            assert_ne!(content_error, CHECKSUM_ERROR);
            assert_eq!(
                decode(&damaged, &|| Ok(())).unwrap_err(),
                CHECKSUM_ERROR,
                "{message}"
            );
            assert_eq!(
                decode_asset(&damaged, &|| Ok(())).unwrap_err(),
                CHECKSUM_ERROR,
                "{message}"
            );
        }
    }

    #[test]
    fn an_end_chunk_with_contents_is_refused() {
        for contents in [vec![0], vec![0; 4], b"IEND".to_vec()] {
            let data = file(&[
                (b"IHDR", header(1, 1, [8, 0, 0])),
                (b"IDAT", stored(&[0, 7])),
                (b"IEND", contents),
            ]);
            assert!(decode(&data, &|| Ok(())).unwrap_err().contains("end chunk"));
            assert!(decode_asset(&data, &|| Ok(()))
                .unwrap_err()
                .contains("end chunk"));
        }
    }

    #[test]
    fn an_end_chunk_before_any_image_data_is_refused() {
        let early = [
            file(&[(b"IHDR", header(1, 1, [8, 0, 0])), (b"IEND", Vec::new())]),
            file(&[
                (b"IHDR", header(1, 1, [8, 0, 0])),
                (b"teXt", vec![1]),
                (b"IEND", Vec::new()),
            ]),
            file(&[
                (b"IHDR", header(1, 1, [8, 0, 0])),
                (b"IEND", Vec::new()),
                (b"IDAT", stored(&[0, 7])),
                (b"IEND", Vec::new()),
            ]),
        ];
        for data in early {
            assert!(decode(&data, &|| Ok(())).unwrap_err().contains("end chunk"));
            assert!(decode_asset(&data, &|| Ok(()))
                .unwrap_err()
                .contains("end chunk"));
        }
    }

    #[test]
    fn a_second_end_chunk_or_anything_after_the_end_chunk_is_refused() {
        let valid = still(1, 1, [8, 0, 0], &[0, 7]);
        assert_eq!(decode(&valid, &|| Ok(())).unwrap().pixels, [grey(7)]);
        let mut followed = Vec::new();
        for (kind, contents) in [
            (b"IEND", Vec::new()),
            (b"teXt", vec![1]),
            (b"IDAT", stored(&[0, 7])),
            (b"IHDR", header(1, 1, [8, 0, 0])),
        ] {
            let mut data = valid.clone();
            chunk(&mut data, kind, &contents);
            followed.push(data);
        }
        for trailing in [&[0u8][..], &[0u8; 12][..], &valid[..]] {
            followed.push([&valid[..], trailing].concat());
        }
        for data in followed {
            let extra = data.len() - valid.len();
            assert!(
                decode(&data, &|| Ok(()))
                    .unwrap_err()
                    .contains("end chunk or trailing data"),
                "accepted {extra} bytes after the end chunk"
            );
            assert!(
                decode_asset(&data, &|| Ok(()))
                    .unwrap_err()
                    .contains("end chunk or trailing data"),
                "accepted {extra} bytes after the end chunk"
            );
        }
    }
}
