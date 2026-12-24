//! One small drawing for each rule about values that are wrong, missing or
//! unusual. The green square must survive in all of them.
#[path = "image_svg_paint_recovery_cases.rs"]
mod cases;
use cases::*;

const G: u32 = 0xff00ff00;

fn check(cases: &[Case]) {
    let mut wrong = Vec::new();
    for (body, points) in cases {
        let source = format!("<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' width='40' height='20'>{body}\
            <rect x='30' width='10' height='20' fill='#0f0'/></svg>");
        match super::decode(source.as_bytes(), &|| Ok(())) {
            Err(error) => wrong.push(format!("refused: {body}\n      {error}")),
            Ok(image) => for &(x, y, color) in points.iter().chain(&[(35, 10, G)]) {
                let found = image.pixels[y * image.width + x];
                if found != color { wrong.push(format!("{found:08x}, not {color:08x}, at {x},{y}: {body}")); }
            },
        }
    }
    assert!(wrong.is_empty(), "{} of {} cases\n{}", wrong.len(), cases.len(), wrong.join("\n"));
}

#[test]
fn svg_recovery_paint_values() {
    check(PAINT_VALUES);
}

#[test]
fn svg_recovery_painting_properties() {
    check(PAINTING_PROPERTIES);
}

#[test]
fn svg_recovery_shapes_and_lengths() {
    check(SHAPES_AND_LENGTHS);
}

#[test]
fn svg_recovery_gradients() {
    check(GRADIENTS);
}

#[test]
fn svg_recovery_patterns_markers_and_clips() {
    check(PATTERNS_MARKERS_AND_CLIPS);
}

#[test]
fn svg_recovery_style_sheets() {
    check(STYLE_SHEETS);
}
