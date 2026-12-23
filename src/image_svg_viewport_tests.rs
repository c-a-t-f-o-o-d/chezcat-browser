//! Nested SVG viewports: symbol and svg instances, fitting, clipping and
//! percentage bases. Expected pixels follow from the authored geometry.
use super::*;

fn image(source: &str) -> Bitmap {
    super::decode(source.as_bytes(), &|| Ok(())).unwrap_or_else(|error| panic!("{error}: {source}"))
}
fn pixel(image: &Bitmap, x: usize, y: usize) -> u32 {
    image.pixels[y * image.width + x]
}
const RED: u32 = 0xffff0000;
const BLUE: u32 = 0xff0000ff;

#[test]
fn svg_viewport_symbol_instance_fits_view_box_to_the_host_viewport() {
    let img = image(
        r##"<svg width="32" height="32"><symbol id="i" viewBox="0 0 8 8"><rect width="4" height="8" fill="red"/></symbol><use href="#i"/></svg>"##,
    );
    assert_eq!(pixel(&img, 1, 1), RED);
    assert_eq!(pixel(&img, 15, 31), RED);
    assert_eq!(pixel(&img, 16, 16), 0);
    // An unreferenced symbol never paints on its own.
    let img = image(r#"<svg width="8" height="8"><symbol><rect width="8" height="8"/></symbol></svg>"#);
    assert!(img.pixels.iter().all(|&p| p == 0));
}

#[test]
fn svg_viewport_use_size_and_position_override_the_symbol() {
    let img = image(
        r##"<svg width="40" height="20"><symbol id="i" viewBox="0 0 10 10" width="3" height="3"><rect width="10" height="10" fill="red"/></symbol><use href="#i" x="20" y="4" width="8" height="8"/><use xlink:href="#i"/></svg>"##,
    );
    assert_eq!(pixel(&img, 20, 4), RED);
    assert_eq!(pixel(&img, 27, 11), RED);
    for (x, y) in [(19, 4), (28, 4), (20, 3), (20, 12)] {
        assert_eq!(pixel(&img, x, y), 0, "{x},{y}");
    }
    // The second instance keeps the symbol's own size.
    assert_eq!(pixel(&img, 2, 2), RED);
    assert_eq!(pixel(&img, 3, 2), 0);
}

#[test]
fn svg_viewport_nested_svg_clips_and_honors_visible_overflow() {
    for (overflow, outside) in [("", 0), ("overflow='hidden'", 0), ("overflow='visible'", RED), ("style='overflow:visible'", RED), ("overflow='auto'", RED)] {
        let img = image(&format!(
            "<svg width='32' height='16'><svg x='4' y='4' width='8' height='8' {overflow}><rect x='-2' y='-2' width='20' height='20' fill='red'/></svg></svg>"
        ));
        assert_eq!(pixel(&img, 6, 6), RED, "{overflow}");
        for (x, y) in [(3, 6), (12, 6), (6, 3), (6, 12)] {
            assert_eq!(pixel(&img, x, y), outside, "{overflow} {x},{y}");
        }
    }
}

#[test]
fn svg_viewport_clip_follows_rotation_and_keeps_the_backdrop() {
    let img = image(
        r#"<svg width="32" height="32"><rect width="32" height="32" fill="blue"/><g transform="translate(16 2) rotate(45)"><svg width="14" height="14"><rect x="-40" y="-40" width="80" height="80" fill="red"/></svg></g></svg>"#,
    );
    assert_eq!(pixel(&img, 16, 11), RED);
    for (x, y) in [(8, 4), (24, 4), (8, 19), (24, 19), (0, 0)] {
        assert_eq!(pixel(&img, x, y), BLUE, "{x},{y}");
    }
}

#[test]
fn svg_viewport_overflow_clip_does_not_isolate_blending() {
    let img = image(
        r#"<svg width="16" height="16"><rect width="16" height="16" fill="blue"/><svg x="4" y="4" width="8" height="8"><rect width="20" height="20" fill="red" style="mix-blend-mode:multiply"/></svg></svg>"#,
    );
    assert_eq!(pixel(&img, 8, 8), 0xff000000);
    assert_eq!(pixel(&img, 13, 13), BLUE);
}

#[test]
fn svg_viewport_percentages_use_the_nearest_viewport_and_restore_it() {
    let img = image(
        r##"<svg width="40" height="20"><symbol id="i" viewBox="0 0 10 10"><rect width="50%" height="100%" fill="red"/></symbol><use href="#i" width="10" height="10"/><svg x="50%" width="50%" height="50%"><rect width="50%" height="50%" fill="blue"/></svg><rect x="75%" y="75%" width="25%" height="25%" fill="red"/></svg>"##,
    );
    assert_eq!(pixel(&img, 4, 9), RED);
    assert_eq!(pixel(&img, 5, 5), 0);
    assert_eq!(pixel(&img, 29, 4), BLUE);
    assert_eq!(pixel(&img, 30, 4), 0);
    assert_eq!(pixel(&img, 30, 15), RED);
    assert_eq!(pixel(&img, 29, 15), 0);
}

#[test]
fn svg_viewport_preserve_aspect_ratio_applies_to_instances() {
    let source = |policy: &str| {
        image(&format!(
            "<svg width='20' height='10'><symbol id='i' viewBox='0 0 10 10' preserveAspectRatio='{policy}'><rect width='10' height='10' fill='red'/></symbol><use href='#i'/></svg>"
        ))
    };
    for (policy, left, middle, right) in [
        ("xMidYMid meet", 0, RED, 0),
        ("xMinYMid meet", RED, RED, 0),
        ("xMaxYMid", 0, 0, RED),
        ("none", RED, RED, RED),
        ("xMidYMid slice", RED, RED, RED),
    ] {
        let img = source(policy);
        assert_eq!([pixel(&img, 1, 5), pixel(&img, 9, 5), pixel(&img, 18, 5)], [left, middle, right], "{policy}");
    }
}

#[test]
fn svg_viewport_empty_or_degenerate_viewports_disable_painting() {
    for nested in [
        "<svg width='0'><rect width='9' height='9'/></svg>",
        "<svg height='0' overflow='visible'><rect width='9' height='9'/></svg>",
        "<svg viewBox='0 0 0 5'><rect width='9' height='9'/></svg>",
        "<symbol id='s'><rect width='9' height='9'/></symbol><use href='#s' width='0'/>",
    ] {
        let img = image(&format!("<svg width='10' height='10'>{nested}<rect x='9' y='9' width='1' height='1' fill='red'/></svg>"));
        assert_eq!(pixel(&img, 4, 4), 0, "{nested}");
        assert_eq!(pixel(&img, 9, 9), RED, "{nested}");
    }
    // A negative size is invalid and falls back to the full viewport.
    let img = image("<svg width='10' height='10'><svg width='-4'><rect width='10' height='10' fill='red'/></svg></svg>");
    assert_eq!(pixel(&img, 9, 9), RED);
}

#[test]
fn svg_viewport_instances_inherit_from_the_use_host() {
    let img = image(
        r##"<svg width="30" height="10"><defs fill="blue"><symbol id="i"><rect width="10" height="10"/></symbol><symbol id="c" fill="currentColor"><rect width="10" height="10"/></symbol></defs><use href="#i" fill="red"/><use href="#c" x="10" color="red" fill="blue"/><use href="#i" x="20"/></svg>"##,
    );
    assert_eq!(pixel(&img, 5, 5), RED);
    assert_eq!(pixel(&img, 15, 5), RED);
    assert_eq!(pixel(&img, 25, 5), 0xff000000);
}

#[test]
fn svg_viewport_direct_symbol_instances_ignore_symbol_display() {
    let img = image(
        r##"<svg width="20" height="10"><symbol id="i" display="none"><rect width="10" height="10" fill="red"/></symbol><svg id="n" display="none"><rect width="10" height="10" fill="red"/></svg><use href="#i" width="10"/><use href="#n" x="10"/></svg>"##,
    );
    assert_eq!(pixel(&img, 5, 5), RED);
    assert_eq!(pixel(&img, 15, 5), 0);
}

#[test]
fn svg_viewport_missing_and_circular_use_targets_paint_nothing() {
    for reference in [
        "<use href='#missing'/>",
        "<use/>",
        "<use href='#'/>",
        "<g id='a'><use href='#a'/></g>",
        "<defs><g id='a'><use href='#b'/></g><g id='b'><use href='#a'/></g></defs><use href='#a'/>",
        "<symbol id='s'><use href='#s'/></symbol><use href='#s'/>",
        "<g id='o' opacity='.5'><g id='p' clip-path='url(#k)'><use href='#o'/></g></g><clipPath id='k' clipPathUnits='objectBoundingBox'><rect width='1' height='1'/></clipPath>",
    ] {
        let img = image(&format!("<svg width='10' height='10'>{reference}<rect width='10' height='10' fill='red'/></svg>"));
        assert!(img.pixels.iter().all(|&p| p == RED), "{reference}");
    }
    // Image documents never load external targets and draw the other content.
    let img = image("<svg width='4' height='4'><use href='https://unrequested.invalid/i.svg#a'/><rect width='2' height='4' fill='red'/></svg>");
    assert_eq!((img.pixels[1], img.pixels[2]), (RED, 0));
}

#[test]
fn svg_viewport_bounds_include_instance_geometry_for_clips_and_gradients() {
    // The object box of the use is the fitted symbol content, not the source units.
    let img = image(
        r##"<svg width="20" height="10"><clipPath id="k" clipPathUnits="objectBoundingBox"><rect width=".5" height="1"/></clipPath><symbol id="i" viewBox="0 0 2 2"><rect width="2" height="2" fill="red"/></symbol><use href="#i" x="10" width="10" height="10" clip-path="url(#k)"/></svg>"##,
    );
    assert_eq!(pixel(&img, 9, 5), 0);
    assert_eq!(pixel(&img, 11, 5), RED);
    assert_eq!(pixel(&img, 14, 5), RED);
    assert_eq!(pixel(&img, 15, 5), 0);
}

#[test]
fn svg_viewport_repeated_instances_release_their_layers() {
    // More clipped instances than the simultaneous layer budget could hold.
    let uses = (0..40).map(|i| format!("<use href='#i' x='{}' y='{}' width='32' height='32'/>", i % 8 * 64, i / 8 * 64)).collect::<String>();
    let img = image(&format!(
        "<svg width='512' height='512'><symbol id='i' viewBox='0 0 4 4'><rect width='4' height='4' fill='red'/></symbol>{uses}</svg>"
    ));
    assert_eq!(pixel(&img, 7 * 64 + 31, 4 * 64 + 31), RED);
    assert_eq!(pixel(&img, 7 * 64 + 33, 4 * 64 + 31), 0);
}
