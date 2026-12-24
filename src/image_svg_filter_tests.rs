//! Filter effects inside SVG images.
//! Expected pixels follow from the authored geometry and the formulas of
//! https://www.w3.org/TR/filter-effects-1/
use super::*;

const RED: u32 = 0xffff0000;
const LIME: u32 = 0xff00ff00;
const BLUE: u32 = 0xff0000ff;
const BLACK: u32 = 0xff000000;

fn decode(body: &str) -> ImageResult<Bitmap> {
    super::decode(format!("<svg xmlns='http://www.w3.org/2000/svg' width='40' height='20'>{body}</svg>").as_bytes(), &|| Ok(()))
}
fn image(body: &str) -> Bitmap {
    decode(body).unwrap_or_else(|error| panic!("{error}: {body}"))
}
fn pixel(image: &Bitmap, x: usize, y: usize) -> u32 {
    image.pixels[y * image.width + x]
}
fn channels(color: u32) -> [f64; 4] {
    [16, 8, 0, 24].map(|shift| f64::from(color >> shift & 255))
}
/// Compare red, green, blue and alpha within a tolerance.
fn near(image: &Bitmap, (x, y): (usize, usize), expected: [f64; 4], tolerance: f64) {
    let found = channels(pixel(image, x, y));
    assert!(found.iter().zip(expected).all(|(a, b)| (a - b).abs() <= tolerance), "({x}, {y}): {found:?} is not {expected:?}");
}
/// A filter in user space over the complete image, computed in sRGB.
fn graph(primitives: &str, content: &str) -> Bitmap {
    image(&format!(
        "<filter id='f' filterUnits='userSpaceOnUse' x='0' y='0' width='40' height='20' color-interpolation-filters='sRGB'>{primitives}</filter><g filter='url(#f)'>{content}</g>"
    ))
}
const SQUARE: &str = "<rect x='10' y='5' width='10' height='10' fill='red'/>";

#[test]
fn svg_filter_region_defaults_to_a_tenth_around_the_box() {
    let flood = "<feFlood flood-color='lime'/>";
    let img = image(&format!("<filter id='f'>{flood}</filter><rect x='10' y='5' width='10' height='10' filter='url(#f)'/>"));
    for (x, y, color) in [(9, 4, LIME), (20, 15, LIME), (8, 10, 0), (21, 10, 0), (15, 3, 0), (15, 16, 0)] {
        assert_eq!(pixel(&img, x, y), color, "{x} {y}");
    }
    let img = image(&format!("<filter id='f' x='0' y='0' width='50%' height='1'>{flood}</filter><rect x='10' y='5' width='10' height='10' filter='url(#f)'/>"));
    assert_eq!([pixel(&img, 9, 10), pixel(&img, 10, 5), pixel(&img, 14, 14), pixel(&img, 15, 10)], [0, LIME, LIME, 0]);
    let img = image(&format!("<filter id='f' filterUnits='userSpaceOnUse' x='2' y='3' width='4' height='5'>{flood}</filter><rect x='10' y='5' width='10' height='10' filter='url(#f)'/>"));
    assert_eq!([pixel(&img, 1, 5), pixel(&img, 2, 3), pixel(&img, 5, 7), pixel(&img, 6, 5), pixel(&img, 15, 10)], [0, LIME, LIME, 0, 0]);
}

#[test]
fn svg_filter_subregions_and_object_units_place_primitives() {
    let img = image("<filter id='f' x='0' y='0' width='1' height='1' primitiveUnits='objectBoundingBox'><feFlood x='.5' width='.25' flood-color='blue'/></filter><rect x='10' width='20' height='20' filter='url(#f)'/>");
    assert_eq!([19, 20, 24, 25].map(|x| pixel(&img, x, 10)), [0, BLUE, BLUE, 0]);
    // A subregion never exceeds the filter region.
    let img = graph("<feFlood x='30' y='-50' width='500' height='60' flood-color='blue'/>", SQUARE);
    assert_eq!([pixel(&img, 29, 5), pixel(&img, 30, 0), pixel(&img, 39, 9), pixel(&img, 39, 10)], [0, BLUE, BLUE, 0]);
    // Later primitives inherit the joined subregions of their inputs.
    let img = graph("<feFlood x='2' width='6' flood-color='blue'/><feOffset dx='3'/>", SQUARE);
    assert_eq!([4, 5, 7, 8].map(|x| pixel(&img, x, 10)), [0, BLUE, BLUE, 0]);
    // Percentages refer to the viewport in user space.
    let img = graph("<feFlood x='25%' y='50%' width='25%' height='25%' flood-color='blue'/>", SQUARE);
    assert_eq!([pixel(&img, 9, 12), pixel(&img, 10, 10), pixel(&img, 19, 14), pixel(&img, 20, 12), pixel(&img, 12, 15)], [0, BLUE, BLUE, 0, 0]);
}

#[test]
fn svg_filter_references_that_do_not_apply() {
    for (filter, expected) in [
        ("", RED),
        // Filters without primitives or without an area hide the element.
        ("<filter id='f'/>", 0),
        ("<filter id='f' width='0'><feFlood/></filter>", 0),
        // The element that is referenced must be a filter.
        ("<mask id='f'/>", RED),
    ] {
        assert_eq!(pixel(&image(&format!("{filter}{}", SQUARE.replace("/>", " filter='url(#f)'/>"))), 15, 10), expected, "{filter}");
    }
    // A line has no box for the default units.
    let img = image("<filter id='f'><feFlood/></filter><path d='M0 10H40' stroke='red' stroke-width='8' filter='url(#f)'/>");
    assert!(img.pixels.iter().all(|&color| color == 0));
    // One missing filter disables the complete list.
    assert_eq!(pixel(&image(&SQUARE.replace("/>", " style='filter:invert(1) url(#none)'/>")), 15, 10), RED);
    assert!(decode("<rect width='9' height='9' filter='url(other.svg#f)'/>").is_err_and(|error| error.contains("local")));
}

#[test]
fn svg_filter_offsets_scale_with_the_element() {
    let img = graph("<feOffset dx='4' dy='-3'/>", SQUARE);
    assert_eq!([pixel(&img, 13, 5), pixel(&img, 14, 2), pixel(&img, 23, 11), pixel(&img, 24, 5), pixel(&img, 15, 12)], [0, RED, RED, 0, 0]);
    // Two units move by four pixels, and a half pixel splits the edge.
    let scaled = |dx: &str| image(&format!("<filter id='f' x='-1' width='3'><feOffset dx='{dx}'/></filter><rect transform='scale(2)' x='5' y='2' width='5' height='6' fill='red' filter='url(#f)'/>"));
    assert_eq!([13, 14, 23, 24].map(|x| pixel(&scaled("2"), x, 10)), [0, RED, RED, 0]);
    let img = scaled("2.25");
    near(&img, (14, 10), [255., 0., 0., 127.5], 1.);
    near(&img, (24, 10), [255., 0., 0., 127.5], 1.);
    assert_eq!(pixel(&img, 15, 10), RED);
}

#[test]
fn svg_filter_blur_matches_the_gaussian_integral() {
    // A half plane that ends at 20 blurs into the sum of the weights that
    // reach it: Gaussian ones, or the specified box sizes from two pixels.
    let weights = |sigma: f64, reach: i32| {
        let value = move |at: i32| (-f64::from(at * at) / (2. * sigma * sigma)).exp();
        let total: f64 = (-reach..=reach).map(value).sum();
        move |pixels: i32| (pixels..=reach).map(value).sum::<f64>() / total
    };
    // Boxes of 6 pixels to both sides of the center, then one of 7.
    let boxes = |pixels: i32| {
        let mut covered = 0;
        for a in -3..3 {
            for b in -2..4 {
                covered += (-3..4).filter(|c| a + b + c + pixels <= 0).count();
            }
        }
        covered as f64 / 252.
    };
    for sigma in [1.5, 3.] {
        let img = image(&format!("<filter id='f' filterUnits='userSpaceOnUse' x='-60' y='-60' width='200' height='200'><feGaussianBlur stdDeviation='{sigma} 0'/></filter><rect x='-60' y='-60' width='80' height='200' filter='url(#f)'/>"));
        let covered = weights(sigma, (sigma * 4.) as i32 + 1);
        for x in 14..27 {
            let covered = if sigma < 2. { covered(x - 19) } else { boxes(x - 19) };
            near(&img, (x as usize, 10), [0., 0., 0., 255. * covered], 1.);
        }
    }
    // The second deviation applies to the vertical axis only.
    let img = graph("<feGaussianBlur stdDeviation='0 1'/>", SQUARE);
    assert_eq!([pixel(&img, 9, 10), pixel(&img, 10, 10)], [0, RED]);
    assert!((1..255).contains(&(pixel(&img, 15, 4) >> 24)));
    // Zero and negative deviations pass the input through.
    for value in ["0", "-3", "x"] {
        let img = graph(&format!("<feGaussianBlur stdDeviation='{value}'/>"), SQUARE);
        assert_eq!([9, 10, 19, 20].map(|x| pixel(&img, x, 10)), [0, RED, RED, 0], "{value}");
    }
    // Duplicated edges keep a full region opaque. Transparent ones do not.
    let full = "<rect width='40' height='20' fill='red'/>";
    let edge = |mode: &str| pixel(&graph(&format!("<feGaussianBlur stdDeviation='2' edgeMode='{mode}'/>"), full), 0, 10);
    assert_eq!([edge("duplicate"), edge("wrap")], [RED; 2]);
    assert!(edge("none") >> 24 < 180);
}

#[test]
fn svg_filter_content_outside_the_image_still_contributes() {
    // The shadow of a shape beyond the left border falls into the image.
    let img = image("<filter id='f' filterUnits='userSpaceOnUse' x='-40' y='-40' width='120' height='120'><feOffset dx='30'/></filter><rect x='-20' width='10' height='20' fill='red' filter='url(#f)'/>");
    assert_eq!([9, 10, 19, 20].map(|x| pixel(&img, x, 10)), [0, RED, RED, 0]);
}

#[test]
fn svg_filter_color_space_defaults_to_linear_light() {
    // Half of linear white is sRGB 188. Half in sRGB is 128.
    let mix = |space: &str| {
        let img = image(&format!("<filter id='f' {space}><feColorMatrix values='.5 0 0 0 0 0 .5 0 0 0 0 0 .5 0 0 0 0 0 1 0'/></filter><rect width='40' height='20' fill='white' filter='url(#f)'/>"));
        channels(pixel(&img, 20, 10))[0]
    };
    for (space, expected) in [("", 188.), ("color-interpolation-filters='linearRGB'", 188.), ("color-interpolation-filters='sRGB'", 128.), ("style='color-interpolation-filters:srgb'", 128.)] {
        assert!((mix(space) - expected).abs() <= 1., "{space}: {}", mix(space));
    }
    // Colors survive a round trip through linear light.
    for color in ["#010203", "#336699", "#fefdfc", "#804020"] {
        let img = image(&format!("<filter id='f'><feOffset/></filter><rect width='40' height='20' fill='{color}' filter='url(#f)'/>"));
        assert_eq!(pixel(&img, 20, 10), 0xff00_0000 | u32::from_str_radix(&color[1..], 16).unwrap());
    }
}

#[test]
fn svg_filter_color_matrices_and_transfer_functions() {
    let fill = |primitive: &str, color: &str| pixel(&graph(primitive, &format!("<rect width='40' height='20' fill='{color}'/>")), 20, 10);
    let close = |name: &str, found: u32, expected: [f64; 4]| {
        assert!(channels(found).iter().zip(expected).all(|(a, b)| (a - b).abs() <= 1.), "{name}: {found:08x} is not {expected:?}");
    };
    // Red moves into green and alpha halves.
    close("matrix", fill("<feColorMatrix values='0 0 0 0 0  1 0 0 0 0  0 0 1 0 0  0 0 0 .5 0'/>", "red"), [0., 255., 0., 127.5]);
    close("identity", fill("<feColorMatrix values='1 2 3'/>", "red"), [255., 0., 0., 255.]);
    close("saturate", fill("<feColorMatrix type='saturate' values='0'/>", "red"), [54.3, 54.3, 54.3, 255.]);
    close("hue", fill("<feColorMatrix type='hueRotate' values='180'/>", "#808080"), [128., 128., 128., 255.]);
    close("luminance", fill("<feColorMatrix type='luminanceToAlpha'/>", "lime"), [0., 0., 0., 182.4]);
    let function = |attributes: &str, color: &str| fill(&format!("<feComponentTransfer><feFuncR {attributes}/></feComponentTransfer>"), color);
    // The input is 0.4 of full red.
    for (attributes, expected) in [
        ("type='linear' slope='2' intercept='.1'", 0.9),
        ("type='gamma' amplitude='2' exponent='2' offset='.1'", 0.42),
        ("type='table' tableValues='1 0 1'", 0.2),
        ("type='discrete' tableValues='0 1 .2'", 1.),
        ("type='discrete' tableValues=''", 0.4),
        ("type='identity'", 0.4),
    ] {
        close(attributes, function(attributes, "#660000"), [255. * expected, 0., 0., 255.]);
    }
    // The last function of a channel wins, and alpha changes on its own.
    close("alpha", fill("<feComponentTransfer><feFuncA type='linear' slope='0'/><feFuncA type='linear' slope='.2'/></feComponentTransfer>", "blue"), [0., 0., 255., 51.]);
}

#[test]
fn svg_filter_composites_blends_and_merges() {
    // Columns: source only, both, flood only, neither.
    let content = "<rect width='20' height='20' fill='red'/>";
    let flood = "<feFlood x='10' width='20' flood-color='blue' result='b'/>";
    let columns = |primitive: &str| {
        let img = graph(&format!("{flood}{primitive}"), content);
        [5, 15, 25, 35].map(|x| pixel(&img, x, 10))
    };
    let magenta = 0xffff00ff;
    for (operator, expected) in [
        ("over", [RED, RED, BLUE, 0]),
        ("in", [0, RED, 0, 0]),
        ("out", [RED, 0, 0, 0]),
        ("atop", [0, RED, BLUE, 0]),
        ("xor", [RED, 0, BLUE, 0]),
        ("lighter", [RED, magenta, BLUE, 0]),
        ("arithmetic' k2='1' k3='1", [RED, magenta, BLUE, 0]),
        ("arithmetic' k1='1", [0, BLACK, 0, 0]),
        ("arithmetic", [0; 4]),
    ] {
        assert_eq!(columns(&format!("<feComposite in='SourceGraphic' in2='b' operator='{operator}'/>")), expected, "{operator}");
    }
    assert_eq!(columns("<feBlend in='SourceGraphic' in2='b' mode='screen'/>"), [RED, magenta, BLUE, 0]);
    assert_eq!(columns("<feBlend in='SourceGraphic' in2='b' mode='multiply'/>"), [RED, BLACK, BLUE, 0]);
    assert_eq!(columns("<feBlend in='SourceGraphic' in2='b' mode='unknown'/>"), [RED, RED, BLUE, 0]);
    assert_eq!(columns("<feMerge><feMergeNode in='SourceGraphic'/><feMergeNode in='b'/></feMerge>"), [RED, BLUE, BLUE, 0]);
    assert_eq!(columns("<feMerge/>"), [0; 4]);
    // Source alpha is black. Unknown names use the previous result.
    assert_eq!(columns("<feOffset in='SourceAlpha'/>"), [BLACK, BLACK, 0, 0]);
    assert_eq!(columns("<feOffset in='missing'/>"), [0, BLUE, BLUE, 0]);
    assert_eq!(columns("<feOffset in='BackgroundImage'/>"), [0; 4]);
}

#[test]
fn svg_filter_morphology_grows_and_shrinks() {
    let spans = |attributes: &str| {
        let img = graph(&format!("<feMorphology {attributes}/>"), SQUARE);
        let row = (0..40).filter(|&x| pixel(&img, x, 10) == RED).count();
        let column = (0..20).filter(|&y| pixel(&img, 15, y) == RED).count();
        (row, column)
    };
    assert_eq!(spans("operator='dilate' radius='2'"), (14, 14));
    assert_eq!(spans("operator='dilate' radius='3 1'"), (16, 12));
    assert_eq!(spans("radius='2'"), (6, 6));
    assert_eq!(spans("radius='0 4'"), (10, 2));
    assert_eq!(spans("radius='5'"), (0, 0));
    assert_eq!(spans("radius='0'"), (10, 10));
    assert_eq!(spans("operator='dilate' radius='-1'"), (10, 10));
}

#[test]
fn svg_filter_tiles_repeat_their_input_region() {
    let img = graph("<feFlood width='2' height='20' flood-color='red'/><feOffset width='5'/><feTile/>", SQUARE);
    for x in 0..40 {
        assert_eq!(pixel(&img, x, 10), if x % 5 < 2 { RED } else { 0 }, "{x}");
    }
}

#[test]
fn svg_filter_convolution_rotates_its_kernel() {
    // A single weight at the left end reads the pixel to the right.
    let img = graph("<feConvolveMatrix order='3 1' kernelMatrix='1 0 0'/>", SQUARE);
    assert_eq!([8, 9, 18, 19].map(|x| pixel(&img, x, 10)), [0, RED, RED, 0]);
    // The divisor defaults to the sum of the kernel.
    let img = graph("<feConvolveMatrix kernelMatrix='1 1 1 1 1 1 1 1 1'/>", SQUARE);
    near(&img, (9, 10), [255., 0., 0., 85.], 1.);
    near(&img, (9, 4), [255., 0., 0., 28.3], 1.);
    assert_eq!(pixel(&img, 15, 10), RED);
    // Preserved alpha changes colors only.
    let img = graph("<feConvolveMatrix order='1' kernelMatrix='1' divisor='2' preserveAlpha='true'/>", SQUARE);
    near(&img, (15, 10), [127.5, 0., 0., 255.], 1.);
    // A kernel of another length gives transparent black.
    assert_eq!(pixel(&graph("<feConvolveMatrix order='3' kernelMatrix='1 1'/>", SQUARE), 15, 10), 0);
}

#[test]
fn svg_filter_displacement_follows_the_map() {
    // A full red channel reads half the scale to the right.
    let img = graph("<feFlood flood-color='red' result='m'/><feDisplacementMap in='SourceGraphic' in2='m' scale='8' xChannelSelector='R' yChannelSelector='G'/>", SQUARE);
    // Green is zero, so rows are read from four pixels above.
    assert_eq!([5, 6, 15, 16].map(|x| pixel(&img, x, 12)), [0, RED, RED, 0]);
    assert_eq!([8, 9, 18, 19].map(|y| pixel(&img, 10, y)), [0, RED, RED, 0]);
}

#[test]
fn svg_filter_turbulence_is_reproducible_noise() {
    let noise = |attributes: &str| graph(&format!("<feTurbulence {attributes}/>"), SQUARE).pixels;
    let base = noise("type='fractalNoise' baseFrequency='.2'");
    assert_eq!(base, noise("type='fractalNoise' baseFrequency='.2' seed='0'"));
    assert_ne!(base, noise("type='fractalNoise' baseFrequency='.2' seed='7'"));
    assert_ne!(base, noise("type='fractalNoise' baseFrequency='.2' numOctaves='3'"));
    // Noise averages to one half and stays smooth between neighbors.
    let alpha: Vec<f64> = base.iter().map(|&color| f64::from(color >> 24)).collect();
    let mean = alpha.iter().sum::<f64>() / alpha.len() as f64;
    assert!((mean - 127.5).abs() < 20., "{mean}");
    assert!(alpha.chunks(40).all(|row| row.windows(2).all(|pair| (pair[0] - pair[1]).abs() < 80.)));
    // Without a frequency every lattice value is zero.
    assert!(noise("baseFrequency='0'").iter().all(|&color| color == 0));
    let flat = graph("<feTurbulence type='fractalNoise' baseFrequency='0'/>", SQUARE);
    near(&flat, (3, 3), [127.5, 127.5, 127.5, 127.5], 1.);
    // A stitched tile continues at its opposite edge.
    let img = graph("<feTurbulence type='fractalNoise' baseFrequency='.13' stitchTiles='stitch' width='20'/><feTile width='40'/>", SQUARE);
    for y in 0..20 {
        let step = channels(pixel(&img, 19, y))[3] - channels(pixel(&img, 20, y))[3];
        assert!(step.abs() < 45., "{y}: {step}");
    }
}

#[test]
fn svg_filter_lighting_shades_flat_and_sloped_surfaces() {
    let full = "<rect width='40' height='20'/>";
    // A flat surface reflects the sine of the elevation.
    let img = graph("<feDiffuseLighting lighting-color='red' diffuseConstant='.8'><feDistantLight elevation='30'/></feDiffuseLighting>", full);
    near(&img, (20, 10), [102., 0., 0., 255.], 1.);
    // The half vector is 30 degrees from the normal: cos(30)^4 = 9/16.
    let img = graph("<feSpecularLighting lighting-color='white' specularExponent='4'><feDistantLight elevation='30'/></feSpecularLighting>", full);
    near(&img, (20, 10), [255., 255., 255., 143.4], 1.);
    // Light from the right brightens the side that faces it.
    let img = graph("<feDiffuseLighting surfaceScale='2'><feDistantLight elevation='45'/></feDiffuseLighting>", SQUARE);
    let red = |x| channels(pixel(&img, x, 10))[0];
    assert!(red(19) > red(15) && red(15) > red(10), "{} {} {}", red(10), red(15), red(19));
    // A point light above one pixel gives its brightest spot.
    let img = graph("<feDiffuseLighting><fePointLight x='20.5' y='10.5' z='11'/></feDiffuseLighting>", full);
    near(&img, (20, 10), [255., 255., 255., 255.], 1.);
    // Ten pixels away at a height of ten the cosine is the root of a half.
    near(&img, (30, 10), [180.3, 180.3, 180.3, 255.], 1.);
    // A cone of 45 degrees ends ten pixels from its center.
    let img = graph("<feDiffuseLighting><feSpotLight x='20.5' y='10.5' z='11' pointsAtX='20.5' pointsAtY='10.5' limitingConeAngle='44'/></feDiffuseLighting>", full);
    assert!(channels(pixel(&img, 29, 10))[0] > 100.);
    assert_eq!(pixel(&img, 31, 10), BLACK);
    assert_eq!(pixel(&graph("<feDiffuseLighting/>", full), 20, 10), 0);
}

#[test]
fn svg_filter_drop_shadows_sit_below_their_source() {
    let img = graph("<feDropShadow dx='12' dy='0' stdDeviation='0' flood-color='blue' flood-opacity='.5'/>", SQUARE);
    assert_eq!([pixel(&img, 10, 10), pixel(&img, 19, 10), pixel(&img, 20, 10), pixel(&img, 32, 10)], [RED, RED, 0, 0]);
    near(&img, (25, 10), [0., 0., 255., 127.5], 1.);
    // The graph that design tools export draws the same picture.
    let exported = graph("<feFlood flood-opacity='0' result='BackgroundImageFix'/><feColorMatrix in='SourceAlpha' values='0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 127 0' result='hardAlpha'/><feOffset dx='12'/><feGaussianBlur stdDeviation='0'/><feColorMatrix values='0 0 0 0 0 0 0 0 0 0 0 0 0 0 1 0 0 0 0.5 0'/><feBlend in2='BackgroundImageFix' result='effect1'/><feBlend in='SourceGraphic' in2='effect1' result='shape'/>", SQUARE);
    assert_eq!(exported.pixels, img.pixels);
    // currentColor of the primitive element.
    let img = graph("<feDropShadow dx='12' dy='0' stdDeviation='0' color='lime' flood-color='currentColor'/>", SQUARE);
    assert_eq!(pixel(&img, 25, 10), LIME);
}

#[test]
fn svg_filter_functions_apply_in_order() {
    let apply = |filter: &str, fill: &str| pixel(&image(&format!("<rect width='40' height='20' fill='{fill}' style='filter:{filter}'/>")), 20, 10);
    for (filter, fill, expected) in [
        ("invert()", "red", [0., 255., 255., 255.]),
        ("invert(25%)", "red", [191.25, 63.75, 63.75, 255.]),
        ("brightness(.5)", "#c86432", [100., 50., 25., 255.]),
        ("brightness(200%)", "#c86432", [255., 200., 100., 255.]),
        ("contrast(0)", "red", [127.5, 127.5, 127.5, 255.]),
        ("grayscale(1)", "red", [54.3, 54.3, 54.3, 255.]),
        ("saturate(0)", "lime", [182.3, 182.3, 182.3, 255.]),
        ("sepia(1)", "red", [100.2, 89., 69.4, 255.]),
        ("hue-rotate(0deg)", "#c86432", [200., 100., 50., 255.]),
        ("opacity(40%)", "red", [255., 0., 0., 102.]),
        ("opacity(5)", "red", [255., 0., 0., 255.]),
        ("invert(1) brightness(.5)", "red", [0., 127.5, 127.5, 255.]),
        ("brightness(.5) invert(1)", "red", [127.5, 255., 255., 255.]),
        ("none", "red", [255., 0., 0., 255.]),
        // Invalid values leave the element unfiltered.
        ("invert(-1)", "red", [255., 0., 0., 255.]),
        ("blur(-2px)", "red", [255., 0., 0., 255.]),
        ("invert(1), blur(1px)", "red", [255., 0., 0., 255.]),
        ("sharpen(2)", "red", [255., 0., 0., 255.]),
    ] {
        let found = channels(apply(filter, fill));
        assert!(found.iter().zip(expected).all(|(a, b)| (a - b).abs() <= 1.), "{filter}: {found:?} is not {expected:?}");
    }
    let shadow = |value: &str| image(&SQUARE.replace("/>", &format!(" color='lime' style='filter:drop-shadow({value})'/>")));
    assert_eq!([9, 19, 25, 32].map(|x| pixel(&shadow("12px 0 blue"), x, 10)), [0, RED, BLUE, 0]);
    assert_eq!(pixel(&shadow("rgb(0 0 255) 12px 0 0"), 25, 10), BLUE);
    assert_eq!(pixel(&shadow("12px 0"), 25, 10), LIME);
    // Functions have no region: a blur reaches past the box.
    let img = image(&SQUARE.replace("/>", " filter='blur(3px)'/>"));
    assert!(pixel(&img, 5, 10) >> 24 > 0);
    // References and functions mix.
    let img = image(&format!("<filter id='f' color-interpolation-filters='sRGB'><feFlood flood-color='red'/></filter>{}", SQUARE.replace("/>", " style='filter:url(#f) invert(1)'/>")));
    assert_eq!(pixel(&img, 15, 10), 0xff00ffff);
}

#[test]
fn svg_filter_runs_before_clip_mask_and_opacity() {
    let filter = "<filter id='f' x='-1' y='-1' width='3' height='3'><feFlood flood-color='lime'/></filter>";
    let img = image(&format!("{filter}<clipPath id='c'><rect x='12' width='4' height='20'/></clipPath><g clip-path='url(#c)' opacity='.5' filter='url(#f)'>{SQUARE}</g>"));
    assert_eq!([pixel(&img, 11, 10), pixel(&img, 16, 10)], [0; 2]);
    near(&img, (12, 1), [0., 255., 0., 127.5], 1.);
    // A sheet can set the property, and it does not inherit.
    let img = image(&format!("<style>.s{{filter:url(#f)}}</style>{filter}<g class='s'>{SQUARE}<rect x='0' y='0' width='1' height='1'/></g>"));
    assert_eq!(pixel(&img, 30, 3), LIME);
}

#[test]
fn svg_filter_turns_with_its_element() {
    // A quarter turn maps the user x axis to the vertical.
    let img = image("<filter id='f' x='-1' y='-1' width='4' height='4' color-interpolation-filters='sRGB'><feOffset dx='6'/></filter><g transform='rotate(90 20 10)'><rect x='12' y='6' width='6' height='8' fill='red' filter='url(#f)'/></g>");
    // Unfiltered the shape covers rows 2 to 8. The offset adds six rows.
    assert_eq!([7, 8, 13, 14].map(|y| pixel(&img, 20, y)), [0, RED, RED, 0]);
    assert_eq!([15, 16, 23, 24].map(|x| pixel(&img, x, 10)), [0, RED, RED, 0]);
    // A skewed shape keeps its interior.
    let img = image("<filter id='f'><feOffset/></filter><g transform='skewX(30)'><rect width='20' height='20' fill='blue' filter='url(#f)'/></g>");
    assert_eq!([pixel(&img, 15, 10), pixel(&img, 1, 18)], [BLUE, 0]);
}

#[test]
fn svg_filter_work_stays_bounded() {
    let many = "<feGaussianBlur stdDeviation='3'/>".repeat(300);
    assert!(decode(&format!("<filter id='f'>{many}</filter><rect width='9' height='9' filter='url(#f)'/>")).is_err_and(|error| error.contains("limit")));
    // Very large deviations and offsets finish.
    for primitive in ["<feGaussianBlur stdDeviation='9e6'/>", "<feOffset dx='9e6'/>", "<feMorphology operator='dilate' radius='9e6'/>", "<feTurbulence baseFrequency='9e6' numOctaves='9e6' seed='-9e6'/>", "<feDisplacementMap in2='SourceGraphic' scale='9e6'/>"] {
        graph(primitive, SQUARE);
    }
    // Chained results are released: a long graph fits the layer budget.
    let chain = "<feOffset dx='.5'/>".repeat(200);
    super::decode(format!("<svg xmlns='http://www.w3.org/2000/svg' width='400' height='200'><filter id='f'>{chain}</filter><rect width='300' height='100' filter='url(#f)'/></svg>").as_bytes(), &|| Ok(())).unwrap();
    // A page-wide picture with several exported shadows fits every budget.
    let shadow = "<feFlood flood-opacity='0' result='b'/><feColorMatrix in='SourceAlpha' values='0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 127 0' result='h'/><feOffset dy='4'/><feGaussianBlur stdDeviation='8'/><feComposite in2='h' operator='out'/><feColorMatrix values='0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 .25 0'/><feBlend in2='b' result='e'/><feBlend in='SourceGraphic' in2='e'/>";
    let cards = "<g filter='url(#f)'><rect x='20' y='20' width='1400' height='760' fill='red'/></g>".repeat(2);
    let img = super::decode(format!("<svg xmlns='http://www.w3.org/2000/svg' width='1440' height='800'><filter id='f' color-interpolation-filters='sRGB' filterUnits='userSpaceOnUse' x='0' y='0' width='1440' height='800'>{shadow}</filter>{cards}</svg>").as_bytes(), &|| Ok(())).unwrap();
    assert_eq!(pixel(&img, 700, 400), RED);
    assert!(pixel(&img, 700, 785) >> 24 > 0);
    // A missing picture is transparent.
    let img = image(&format!("<filter id='f'><feImage href='#x'/></filter>{}", SQUARE.replace("/>", " filter='url(#f)'/>")));
    assert!(img.pixels.iter().all(|&color| color == 0));
}
