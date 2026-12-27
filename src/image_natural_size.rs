//! What a picture file says about its size. A drawing can have a shape and no
//! size, or sides that do not depend on each other.
//! https://www.w3.org/TR/css-images-3/#sizing

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Extent {
    /// Two sides, and so a shape.
    #[default]
    Whole,
    /// Only a shape, the width for a height of one.
    Shape(f32),
    /// No shape. The flags tell whether the file gives the width and the
    /// height. A side that it does not give is the usual one.
    Sides([bool; 2]),
}

/// Tables of natural sizes hold two sides, which are at most 32,768 pixels.
/// The bits above them say what the file has.
const SIDE: usize = (1 << 17) - 1;
const SHAPE: usize = 1 << 17;
const SIDES: usize = 1 << 18;
const GIVEN: [usize; 2] = [1 << 19, 1 << 20];

/// The entry of a picture in a table of natural sizes.
pub(crate) fn entry((width, height): (usize, usize), extent: Extent) -> (usize, usize) {
    if width == 0 || height == 0 || width > SIDE || height > SIDE { return (width, height); }
    match extent {
        Extent::Whole => (width, height),
        Extent::Shape(ratio) => (width | SHAPE, height | (u64::from(ratio.to_bits()) << 32) as usize),
        Extent::Sides(given) => (width | SIDES | GIVEN[0] * usize::from(given[0]) | GIVEN[1] * usize::from(given[1]), height),
    }
}

/// The sides of an entry, and what the file has.
pub(crate) fn natural((width, height): (usize, usize)) -> ((usize, usize), Extent) {
    let sides = (width & SIDE, height & SIDE);
    if width & SIDES != 0 { return (sides, Extent::Sides(GIVEN.map(|flag| width & flag != 0))); }
    if width & SHAPE == 0 { return ((width, height), Extent::Whole); }
    let ratio = f32::from_bits((height as u64 >> 32) as u32);
    let ratio = if ratio.is_finite() && ratio > 0.0 { ratio } else { sides.0 as f32 / sides.1 as f32 };
    (sides, Extent::Shape(ratio))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_keep_the_sides_and_what_the_file_has() {
        for sides in [(1, 1), (24, 7), (32_768, 32_768), (32_768, 1)] {
            for extent in [Extent::Whole, Extent::Shape(3.15625), Extent::Shape(0.0001), Extent::Sides([false; 2]), Extent::Sides([true, false]), Extent::Sides([false, true])] {
                assert_eq!(natural(entry(sides, extent)), (sides, extent));
            }
            assert_eq!(entry(sides, Extent::Whole), sides);
        }
        // Without pixels, and beyond the limit, there is nothing to say.
        for sides in [(0, 0), (0, 5), (200_000, 5)] { assert_eq!(entry(sides, Extent::Sides([false; 2])), sides); }
    }
}
