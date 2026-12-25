//! Shapes of clip-path and layers of masks in image files.
use super::*;

#[path = "image_svg_clip_cases.rs"]
mod cases;

fn image(body: &str) -> Bitmap {
    let source = format!("<svg width='40' height='20'>{body}</svg>");
    super::decode(source.as_bytes(), &|| Ok(())).unwrap_or_else(|error| panic!("{error}: {body}"))
}
fn pixel(image: &Bitmap, x: usize, y: usize) -> u32 { image.pixels[y * image.width + x] }

#[test]
fn svg_clip_shapes_and_mask_layers_show_the_right_parts() {
    let mut wrong = Vec::new();
    for (body, points) in cases::all() {
        let source = format!("<svg width='40' height='20' style='font-size:10px' xmlns='http://www.w3.org/2000/svg'>{body}</svg>");
        let image = match super::decode(source.as_bytes(), &|| Ok(())) {
            Ok(image) => image,
            Err(error) => { wrong.push(format!("{error}: {body}")); continue }
        };
        for &(x, y, color) in points {
            let found = pixel(&image, x, y);
            if found != color { wrong.push(format!("{found:08x}, not {color:08x}, at {x},{y}: {body}")); }
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn svg_clip_shape_of_the_root_uses_its_box_in_page_pixels() {
    for (clip, points) in [("inset(0 10px 0 0)", [(28, true), (32, false)]), ("circle(5px)", [(22, true), (28, false)]), ("inset(0 50% 0 0) view-box", [(18, true), (22, false)])] {
        for view in ["", "viewBox='0 0 4 2'", "viewBox='-1 -1 8 4'"] {
            let source = format!("<svg width='40' height='20' {view} clip-path='{clip}' xmlns='http://www.w3.org/2000/svg'><rect x='-50' y='-50' width='100' height='100' fill='red'/></svg>");
            let image = super::decode(source.as_bytes(), &|| Ok(())).unwrap();
            for (x, shown) in points { assert_eq!(pixel(&image, x, 10) >> 24 != 0, shown, "{clip} {view} {x}"); }
        }
    }
}

#[test]
fn svg_clip_shapes_have_smooth_edges_and_follow_the_scale() {
    // Half of a pixel is inside, and a filter works on the clipped element.
    let half = image("<rect width='20' height='20' fill='red' clip-path='inset(0 9.5px 0 0)'/>");
    assert_eq!(pixel(&half, 10, 10) >> 24, 128);
    let filtered = image("<filter id='f' x='0' y='0' width='1' height='1'><feOffset dx='5'/></filter><rect width='30' height='20' fill='red' filter='url(#f)' clip-path='inset(0 20px 0 0)'/>");
    assert_eq!([2, 7, 12].map(|x| pixel(&filtered, x, 10) >> 24), [0, 255, 0]);
}

#[test]
fn svg_mask_images_and_unknown_units_stay_explicit() {
    for attrs in ["style='mask:linear-gradient(red,blue)'", "style='mask-image:url(#a),radial-gradient(red,blue)'", "clip-path='circle(1lh)'"] {
        let source = format!("<svg width='4' height='4' xmlns='http://www.w3.org/2000/svg'><rect width='4' height='4' {attrs}/></svg>");
        let error = super::decode(source.as_bytes(), &|| Ok(())).unwrap_err();
        assert!(error.contains("not implemented"), "{attrs}: {error}");
    }
}
