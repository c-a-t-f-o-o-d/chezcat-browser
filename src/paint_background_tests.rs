use super::*;
use crate::css::{BackgroundSize, ImageRendering};
use crate::image::Bitmap;

fn presentation() -> BackgroundPresentation {
    BackgroundPresentation {
        size: BackgroundSize::Auto,
        repeat: [true, true],
        position: [(0.0, 0.0); 2],
        scale: 1.0,
        rendering: ImageRendering::CrispEdges,
    }
}

fn corners() -> Bitmap {
    Bitmap {
        width: 2,
        height: 2,
        pixels: vec![0xffff0000, 0xff00ff00, 0xff0000ff, 0xffffffff],
    }
}

#[test]
fn native_background_spans_match_independent_repeat_clip_and_alpha_reference() {
    let mut bitmaps = vec![corners(), Bitmap {
        width: 16,
        height: 16,
        pixels: (0..256).map(|alpha| (alpha << 24) | 0x23ac79).collect(),
    }];
    for alpha in [0, 128, 255] {
        bitmaps.push(Bitmap { width: 1, height: 1, pixels: vec![(alpha << 24) | 0x23ac79] });
    }
    for bitmap in &bitmaps {
        for rendering in [ImageRendering::Auto, ImageRendering::Smooth, ImageRendering::HighQuality,
            ImageRendering::CrispEdges, ImageRendering::Pixelated] {
            for repeat in [[false, false], [false, true], [true, false], [true, true]] {
                for (ox, oy) in [(0, 0), (-5, -7), (3, 4)] {
                    for clip in [None, Some(ClipRect::new(4, 5, 11, 9))] {
                        let mut canvas = Canvas::new(21, 22);
                        canvas.pixels.fill(0x971ad3);
                        canvas.set_clip(clip);
                        let rect = ClipRect::new(0, 0, 21, 22);
                        let mut style = presentation();
                        style.rendering = rendering;
                        style.repeat = repeat;
                        style.position = [(0.0, ox as f32), (0.0, oy as f32)];
                        canvas.background_image(rect, rect, bitmap, style);
                        assert_eq!(canvas.clip(), clip.unwrap_or(rect));
                        for py in 0..22 {
                            for px in 0..21 {
                                let (sx, sy) = (px as i32 - ox, py as i32 - oy);
                                let inside = (repeat[0] || (0..bitmap.width as i32).contains(&sx))
                                    && (repeat[1] || (0..bitmap.height as i32).contains(&sy))
                                    && clip.is_none_or(|c| c.contains(px as i32, py as i32));
                                let mut expected = 0x971ad3;
                                if inside {
                                    let sx = sx.rem_euclid(bitmap.width as i32) as usize;
                                    let sy = sy.rem_euclid(bitmap.height as i32) as usize;
                                    let pixel = bitmap.pixels[sy * bitmap.width + sx];
                                    let alpha = pixel >> 24;
                                    expected = 0;
                                    for shift in [0, 8, 16] {
                                        let source = (pixel >> shift) & 255;
                                        let destination = (0x971ad3 >> shift) & 255;
                                        expected |= ((source * alpha + destination * (255 - alpha) + 127) / 255) << shift;
                                    }
                                }
                                assert_eq!(canvas.pixels[py * 21 + px], expected,
                                    "{rendering:?}/{repeat:?}/{ox},{oy}/{px},{py}");
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn background_repeats_original_pixels_and_negative_offsets_wrap_euclidean() {
    let bitmap = corners();
    for offset in [0.0, -1.0, -5.0] {
        let mut canvas = Canvas::new(7, 5);
        let mut style = presentation();
        style.position = [(0.0, offset); 2];
        canvas.background_image(
            ClipRect::new(0, 0, 7, 5),
            ClipRect::new(0, 0, 7, 5),
            &bitmap,
            style,
        );
        for y in 0..5 {
            for x in 0..7 {
                let sx = (x as i32 - offset as i32).rem_euclid(2) as usize;
                let sy = (y as i32 - offset as i32).rem_euclid(2) as usize;
                assert_eq!(
                    canvas.pixels[y * 7 + x],
                    bitmap.pixels[sy * 2 + sx] & 0xffffff,
                    "{offset}/{x}/{y}"
                );
            }
        }
    }
}

#[test]
fn background_axis_repetition_does_not_fill_the_nonrepeating_axis() {
    let bitmap = corners();
    for repeat in [[false, false], [true, false], [false, true]] {
        let mut canvas = Canvas::new(6, 5);
        canvas.pixels.fill(0x123456);
        let mut style = presentation();
        style.repeat = repeat;
        canvas.background_image(
            ClipRect::new(0, 0, 6, 5),
            ClipRect::new(1, 1, 4, 3),
            &bitmap,
            style,
        );
        for y in 0..5 {
            for x in 0..6 {
                let inside =
                    (repeat[0] || (1..3).contains(&x)) && (repeat[1] || (1..3).contains(&y));
                let expected = if inside {
                    bitmap.pixels[(y as i32 - 1).rem_euclid(2) as usize * 2
                        + (x as i32 - 1).rem_euclid(2) as usize]
                        & 0xffffff
                } else {
                    0x123456
                };
                assert_eq!(canvas.pixels[y * 6 + x], expected, "{repeat:?}/{x}/{y}");
            }
        }
    }
}

#[test]
fn background_uses_padding_origin_border_clip_and_preserves_existing_canvas_clip() {
    let bitmap = corners();
    let mut canvas = Canvas::new(8, 8);
    canvas.pixels.fill(0x123456);
    let clip = ClipRect::new(3, 1, 3, 4);
    canvas.set_clip(Some(clip));
    let mut style = presentation();
    style.repeat = [false, false];
    canvas.background_image(
        ClipRect::new(1, 1, 5, 5),
        ClipRect::new(2, 2, 3, 3),
        &bitmap,
        style,
    );
    assert_eq!(canvas.clip(), clip);
    for y in 0..8 {
        for x in 0..8 {
            let expected = match (x, y) {
                (3, 2) => 0x00ff00,
                (3, 3) => 0xffffff,
                _ => 0x123456,
            };
            assert_eq!(canvas.pixels[y * 8 + x], expected, "{x}/{y}");
        }
    }
}

#[test]
fn background_alpha_blends_over_color_without_transparent_rgb_leak() {
    let bitmap = Bitmap {
        width: 2,
        height: 1,
        pixels: vec![0x80ff0000, 0x0000ff00],
    };
    let mut canvas = Canvas::new(2, 1);
    canvas.pixels.fill(0x0000ff);
    let mut style = presentation();
    style.rendering = ImageRendering::Auto;
    canvas.background_image(
        ClipRect::new(0, 0, 2, 1),
        ClipRect::new(0, 0, 2, 1),
        &bitmap,
        style,
    );
    assert_eq!(canvas.pixels, [0x80007f, 0x0000ff]);
}

#[test]
fn background_contain_cover_and_auto_zoom_use_the_positioning_area() {
    let bitmap = Bitmap {
        width: 2,
        height: 1,
        pixels: vec![0xffff0000, 0xff00ff00],
    };
    for (size, rows) in [
        (BackgroundSize::Contain, 1..3),
        (BackgroundSize::Cover, 0..4),
    ] {
        let mut canvas = Canvas::new(4, 4);
        canvas.pixels.fill(0x123456);
        let mut style = presentation();
        style.size = size.clone();
        style.repeat = [false, false];
        style.position = [(0.5, 0.0); 2];
        canvas.background_image(
            ClipRect::new(0, 0, 4, 4),
            ClipRect::new(0, 0, 4, 4),
            &bitmap,
            style,
        );
        for y in 0..4 {
            for x in 0..4 {
                let expected = if rows.contains(&y) {
                    if x < 2 {
                        0xff0000
                    } else {
                        0x00ff00
                    }
                } else {
                    0x123456
                };
                assert_eq!(canvas.pixels[y * 4 + x], expected, "{size:?}/{x}/{y}");
            }
        }
    }
    let mut canvas = Canvas::new(6, 3);
    canvas.pixels.fill(0x123456);
    let mut style = presentation();
    style.repeat = [false, false];
    style.scale = 2.0;
    canvas.background_image(
        ClipRect::new(0, 0, 6, 3),
        ClipRect::new(0, 0, 6, 3),
        &bitmap,
        style,
    );
    assert_eq!(
        canvas.pixels,
        [
            0xff0000, 0xff0000, 0x00ff00, 0x00ff00, 0x123456, 0x123456, 0xff0000, 0xff0000,
            0x00ff00, 0x00ff00, 0x123456, 0x123456, 0x123456, 0x123456, 0x123456, 0x123456,
            0x123456, 0x123456,
        ]
    );
}

#[test]
fn background_rejects_invalid_extents_and_nonfinite_geometry_without_mutation() {
    let mut canvas = Canvas::new(3, 3);
    canvas.pixels.fill(0x123456);
    for bitmap in [
        Bitmap {
            width: 2,
            height: 2,
            pixels: vec![0xffffffff],
        },
        Bitmap {
            width: 0,
            height: 1,
            pixels: vec![],
        },
        Bitmap {
            width: usize::MAX,
            height: 2,
            pixels: vec![0xffffffff],
        },
        Bitmap {
            width: 16_385,
            height: 1,
            pixels: vec![0xffffffff],
        },
    ] {
        canvas.background_image(
            ClipRect::new(0, 0, 3, 3),
            ClipRect::new(0, 0, 3, 3),
            &bitmap,
            presentation(),
        );
    }
    for (scale, position) in [
        (f32::NAN, 0.0),
        (f32::INFINITY, 0.0),
        (0.0, 0.0),
        (1.0, f32::NAN),
        (1.0, f32::MAX),
        (f32::MAX, 0.0),
    ] {
        let mut style = presentation();
        style.scale = scale;
        style.position[0].1 = position;
        canvas.background_image(
            ClipRect::new(0, 0, 3, 3),
            ClipRect::new(0, 0, 3, 3),
            &corners(),
            style,
        );
    }
    assert!(canvas.pixels.iter().all(|pixel| *pixel == 0x123456));
}

#[test]
fn background_extreme_clip_only_visits_the_small_surface() {
    let mut canvas = Canvas::new(2, 2);
    canvas.background_image(
        ClipRect {
            left: i32::MIN,
            top: i32::MIN,
            right: i32::MAX,
            bottom: i32::MAX,
        },
        ClipRect::new(0, 0, 2, 2),
        &corners(),
        presentation(),
    );
    assert_eq!(canvas.pixels, [0xff0000, 0x00ff00, 0x0000ff, 0xffffff]);
}

#[test]
fn explicit_background_dimensions_resolve_auto_percent_zoom_repeat_position_and_clip() {
    use crate::css::Length::{Auto, Percent, Px};
    let bitmap = Bitmap {width:2,height:1,pixels:vec![0xffff0000,0xff00ff00]};
    // Independent destination geometry. Source is nearest-neighbor 2:1.
    for (dimensions,scale,width,height) in [
        ([Percent(100.0),Percent(100.0)],1.0,8i32,6i32),
        ([Percent(50.0),Auto],1.0,4,2),
        ([Auto,Px(2.0)],1.0,4,2),
        ([Px(2.0),Px(1.0)],2.0,4,2),
        ([Percent(50.0),Auto],2.0,4,2),
        ([Px(0.0),Auto],1.0,0,0),
        ([Px(4.0),Px(0.0)],1.0,4,0),
    ] {
        for repeat in [[false,false],[true,false],[false,true],[true,true]] {
            let mut canvas=Canvas::new(12,10);canvas.pixels.fill(0x123456);
            let clip=ClipRect::new(3,2,7,6);canvas.set_clip(Some(clip));
            let mut style=presentation();style.size=BackgroundSize::Dimensions(dimensions.clone());
            style.scale=scale;style.repeat=repeat;style.position=[(1.0,-1.0),(0.5,0.0)];
            canvas.background_image(ClipRect::new(1,1,11,9),ClipRect::new(2,2,8,6),&bitmap,style);
            let start_x=2+(8-width)-1;let start_y=(2.0+(6-height) as f32*0.5).round() as i32;
            for y in 0..10i32 {for x in 0..12i32 {
                let mut expected=0x123456;
                if width>0 && height>0 && clip.contains(x,y) {
                    let (dx,dy)=(x-start_x,y-start_y);
                    if (repeat[0]||(0..width).contains(&dx)) && (repeat[1]||(0..height).contains(&dy)) {
                        let source=(dx.rem_euclid(width)*2/width) as usize;
                        expected=bitmap.pixels[source]&0xffffff;
                    }
                }
                assert_eq!(canvas.pixels[y as usize*12+x as usize],expected,"{dimensions:?}/{scale}/{repeat:?}/{x},{y}");
            }}
            assert_eq!(canvas.clip(),clip);
        }
    }
}

#[test]
fn scaled_single_texel_samples_preserve_all_alpha_values_repeat_phase_and_clip() {
    use crate::css::Length::Px;
    for alpha in 0..=255u32 {
        let bitmap = Bitmap { width: 3, height: 2, pixels: (0..6).map(|i|
            (alpha << 24) | [0x228844,0x446699,0xab1234,0x563299,0xcdefab,0x123456][i]).collect() };
        for rendering in [ImageRendering::CrispEdges,ImageRendering::Pixelated] {
            for repeat in [[false,false],[true,false],[false,true],[true,true]] {
                for (ox,oy) in [(-3,-2),(2,1)] {
                    let mut canvas = Canvas::new(13,11);
                    canvas.pixels.fill(0x971ad3);
                    let clip = ClipRect::new(1,2,10,7);
                    canvas.set_clip(Some(clip));
                    let mut style = presentation();
                    style.size = BackgroundSize::Dimensions([Px(6.0),Px(4.0)]);
                    style.rendering = rendering; style.repeat = repeat;
                    style.position = [(0.0,ox as f32),(0.0,oy as f32)];
                    canvas.background_image(ClipRect::new(0,0,13,11),ClipRect::new(0,0,13,11),&bitmap,style);
                    for y in 0..11i32 { for x in 0..13i32 {
                        let (dx,dy) = (x-ox,y-oy);
                        let mut expected = 0x971ad3;
                        if clip.contains(x,y) && (repeat[0]||(0..6).contains(&dx)) && (repeat[1]||(0..4).contains(&dy)) {
                            // Independent integer-expansion oracle: each original
                            // texel occupies a 2x2 destination square, then alpha
                            // composites over the unchanged destination color.
                            let pixel = bitmap.pixels[(dy.rem_euclid(4)/2*3+dx.rem_euclid(6)/2) as usize];
                            expected=0;
                            for shift in [0,8,16] {
                                expected |= ((((pixel>>shift)&255)*alpha+((0x971ad3>>shift)&255)*(255-alpha)+127)/255)<<shift;
                            }
                        }
                        assert_eq!(canvas.pixels[y as usize*13+x as usize],expected,"{alpha}/{rendering:?}/{repeat:?}/{ox},{oy}/{x},{y}");
                    }}
                    assert_eq!(canvas.clip(),clip);
                }
            }
        }
    }
}

#[test]
fn scaled_background_fractional_modes_have_stable_complete_surface_fingerprint() {
    use crate::css::Length::Px;
    let bitmap = Bitmap {width:3,height:2,pixels:vec![0x00228844,0x80446699,0xffab1234,0x40563299,0xc0cdefab,0xff123456]};
    let mut fingerprint = 0xcbf29ce484222325u64;
    for rendering in [ImageRendering::Auto,ImageRendering::Smooth,ImageRendering::HighQuality,ImageRendering::CrispEdges,ImageRendering::Pixelated] {
        for (width,height) in [(1,1),(6,4),(7,5),(2,3)] {
            for repeat in [[false,false],[true,false],[false,true],[true,true]] {
                let mut canvas=Canvas::new(17,13);canvas.pixels.fill(0x971ad3);
                let clip=ClipRect::new(1,2,14,9);canvas.set_clip(Some(clip));
                let mut style=presentation();style.size=BackgroundSize::Dimensions([Px(width as f32),Px(height as f32)]);
                style.rendering=rendering;style.repeat=repeat;style.position=[(0.5,-3.0),(1.0,2.0)];
                canvas.background_image(ClipRect::new(-1,-2,20,18),ClipRect::new(0,0,17,13),&bitmap,style);
                assert_eq!(canvas.clip(),clip);
                for &pixel in &canvas.pixels {fingerprint=(fingerprint^u64::from(pixel)).wrapping_mul(0x100000001b3);}
            }
        }
    }
    println!("scaled background fractional surfaces: fingerprint={fingerprint:016x}");
    assert_eq!(fingerprint,0xeab6540f916e21c5,"complete unchanged-source reference surfaces");
}
