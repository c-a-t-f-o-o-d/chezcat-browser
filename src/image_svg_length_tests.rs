//! Lengths with expressions, font units and window units in image files.
use super::*;
#[path = "image_svg_length_cases.rs"]
mod cases;

fn check(cases: &[cases::Case]) {
    let mut wrong = Vec::new();
    for (body, points) in cases {
        let source = format!("<svg xmlns='http://www.w3.org/2000/svg' width='40' height='20' font-size='10'>{body}</svg>");
        match decode(source.as_bytes(), &|| Ok(())) {
            Err(error) => wrong.push(format!("refused: {body}\n      {error}")),
            Ok(image) => for &(x, y, color) in points.iter() {
                let found = image.pixels[y * image.width + x];
                if found != color { wrong.push(format!("{found:08x}, not {color:08x}, at {x},{y}: {body}")); }
            },
        }
    }
    assert!(wrong.is_empty(), "{} of {} cases\n{}", wrong.len(), cases.len(), wrong.join("\n"));
}

#[test]
fn svg_length_expressions_and_font_units() {
    check(cases::LENGTHS);
}

#[test]
fn svg_length_window_units_of_an_image_file() {
    check(cases::WINDOW);
}
