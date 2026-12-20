use super::*;

fn canvas(width: usize, height: usize, color: u32) -> Canvas {
    let mut canvas = Canvas::new(width, height);
    canvas.fill_rect(0, 0, width as i32, height as i32, color);
    canvas
}

#[test]
fn rounded_border_canvas_equal_material_is_invariant_across_alpha_and_collapsed_interiors() {
    let (destination, material) = (0xc86432, 0x1464dc);
    let mut reference = canvas(24, 20, destination);
    reference.fill_rounded_rect_alpha(2, 2, 20, 16, 8.0, material, 255);
    assert!(reference.pixels.iter().any(|pixel| *pixel != destination && *pixel != material),
        "The independent material invariant must include partial edge coverage");
    for width in [0, 1, 8, 40] { for alpha in [0, 128, 255] {
        let mut actual = canvas(24, 20, destination);
        actual.fill_rounded_border_rect(2, 2, 20, 16, 8.0, material,
            UniformBorder { width, color: material, alpha });
        assert_eq!(actual.pixels, reference.pixels,
            "Equal border/background RGB cannot change any boundary material: width={width}, alpha={alpha}");
    }}
}

#[test]
fn rounded_border_canvas_nonwhite_boundary_and_square_zero_match_independent_controls() {
    let mut actual = canvas(84, 44, 0xc86432);
    actual.fill_rounded_border_rect(2, 2, 80, 40, 8.0, 0x64c832,
        UniformBorder { width: 4, color: 0, alpha: 51 });
    assert_eq!(actual.pixels[2 * 84 + 2], 0xc86432);
    assert_eq!(actual.pixels[2 * 84 + 42], 0x50a028);
    assert_eq!(actual.pixels[22 * 84 + 42], 0x64c832);
    // Circle center(8,8), pixel center(2.5,2.5) gives outer coverage184/255;
    // inner coverage0. Border-over-background material is(80,160,40), then
    // that material covers184/255 of the actual backdrop(200,100,50).
    assert_eq!(actual.pixels[4 * 84 + 4], 0x718f2b);
    let mut square = canvas(84, 44, 0xc86432);
    let mut previous = canvas(84, 44, 0xc86432);
    square.fill_rounded_border_rect(2, 2, 80, 40, 0.0, 0x64c832,
        UniformBorder { width: 4, color: 0, alpha: 51 });
    previous.fill_rect(2, 2, 80, 40, 0x64c832);
    for (x, y, w, h) in border_segments(2, 2, 80, 40, [4; 4], [51; 4]) {
        previous.fill_rect_alpha(x, y, w, h, 0, 51);
    }
    assert_eq!(square.pixels, previous.pixels, "Zero radius preserves the existing rectangular result");
}

#[test]
fn rounded_border_canvas_square_inner_corner_zero_interior_overlap_and_clip() {
    let mut thick = canvas(20, 16, 0xc86432);
    thick.fill_rounded_border_rect(0, 0, 20, 16, 2.0, 0x64c832,
        UniformBorder { width: 3, color: 0, alpha: 51 });
    assert_eq!(thick.pixels[3 * 20 + 3], 0x64c832, "Width>=radius gives a square inner corner");
    assert_eq!(thick.pixels[3 * 20 + 2], 0x50a028);
    let mut exhausted = canvas(20, 16, 0xc86432);
    let mut reduced = canvas(20, 16, 0xc86432);
    let border = UniformBorder { width: 8, color: 0, alpha: 51 };
    exhausted.fill_rounded_border_rect(0, 0, 20, 16, 1000.0, 0x64c832, border);
    reduced.fill_rounded_border_rect(0, 0, 20, 16, 8.0, 0x64c832, border);
    assert_eq!(exhausted.pixels, reduced.pixels, "Normalize the outer radius before deriving the inner one");
    assert_eq!(exhausted.pixels[8 * 20 + 10], 0x50a028, "A collapsed inner box has no invented interior coverage");

    let mut clipped = canvas(16, 16, 0xc86432);
    let clip = ClipRect::new(3, 2, 8, 7);
    clipped.set_clip(Some(clip));
    clipped.fill_rounded_border_rect(1, 1, 12, 12, 6.0, 0x64c832,
        UniformBorder { width: 2, color: 0, alpha: 51 });
    assert_eq!(clipped.clip(), clip);
    for y in 0..16 { for x in 0..16 {
        if !clip.contains(x, y) { assert_eq!(clipped.pixels[y as usize * 16 + x as usize], 0xc86432); }
    }}
    let before = clipped.pixels.clone();
    for (x, y, w, h, radius) in [(i32::MIN, i32::MIN, 20, 20, 8.0),
        (i32::MAX, i32::MAX, i32::MAX, i32::MAX, 8.0), (0, 0, 12, 12, f32::NAN)] {
        clipped.fill_rounded_border_rect(x, y, w, h, radius, 0x64c832, border);
    }
    assert_eq!(clipped.pixels, before);
}

#[test]
fn rounded_border_opaque_span_canvas_equal_material_clipped_fractional_and_exhausted() {
    let mut cases = 0;
    for (width, height) in [(1, 1), (17, 9), (64, 48), (137, 33)] {
        for radius in [0.0, 0.25, 1.5, 8.0, 31.25, 1000.0] {
            for edge in [1, 3, 18, 80] { for alpha in [1, 51, 128, 255] {
                for clip in [ClipRect::new(0, 0, 160, 64), ClipRect::new(9, 6, 81, 35)] {
                    let mut actual = canvas(160, 64, 0xc86432);
                    let mut reference = canvas(160, 64, 0xc86432);
                    actual.set_clip(Some(clip)); reference.set_clip(Some(clip));
                    actual.fill_rounded_border_rect(-3, 2, width, height, radius, 0x1464dc,
                        UniformBorder { width: edge, color: 0x1464dc, alpha });
                    reference.fill_rounded_rect_alpha(-3, 2, width, height, radius, 0x1464dc, 255);
                    assert_eq!(actual.pixels, reference.pixels,
                        "Independent equal-material fill: {width}x{height}, r={radius}, edge={edge}, alpha={alpha}, clip={clip:?}");
                    assert_eq!(actual.clip(), clip);
                    cases += 1;
                }
            }}
        }
    }
    assert_eq!(cases, 768);
}

#[test]
fn rounded_border_opaque_span_canvas_different_material_pixel_signature() {
    let mut hash = 0xcbf29ce484222325u64;
    for (x, y, width, height, radius, edge) in [
        (-4, -3, 137, 61, 0.25, 1), (2, 3, 133, 49, 8.5, 3),
        (7, 5, 123, 53, 31.25, 4), (5, 4, 127, 51, 1000.0, 2),
        (3, 2, 129, 55, 2.0, 8), (1, 1, 17, 9, 8.0, 8),
        (i32::MIN, 0, i32::MAX, 60, 12.0, 4),
        (i32::MAX, 0, i32::MAX, 60, 12.0, 4),
    ] {
        for alpha in [1, 51, 128, 255] {
            let mut actual = canvas(160, 64, 0xc86432);
            let clip = ClipRect::new(9, 6, 113, 43);
            actual.set_clip(Some(clip));
            actual.fill_rounded_border_rect(x, y, width, height, radius, 0x64c832,
                UniformBorder { width: edge, color: 0x17395b, alpha });
            assert_eq!(actual.clip(), clip);
            for py in 0..64 { for px in 0..160 {
                if !clip.contains(px, py) { assert_eq!(actual.pixels[py as usize * 160 + px as usize], 0xc86432); }
            }}
            for pixel in actual.pixels {
                for byte in pixel.to_le_bytes() { hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3); }
            }
        }
    }
    println!("rounded opaque native: pixel_hash={hash:016x}");
}

#[test]
fn transparent_rounded_border_preserves_backdrop_and_straight_alpha_for_every_alpha() {
    let patterned=|| {
        let mut c=canvas(24,20,0);
        for(i,p)in c.pixels.iter_mut().enumerate(){*p=(i as u32).wrapping_mul(0x010307)&0xffffff;}
        c
    };
    for alpha in 0..=255 {
        let mut actual=patterned();let original=actual.pixels.clone();
        actual.fill_color_box(2,2,20,16,8.0,0,0,[0;4],Some(UniformBorder{width:4,color:0x1464dc,alpha}));
        let mut other=patterned();
        other.fill_color_box(2,2,20,16,8.0,0xffffff,0,[0;4],Some(UniformBorder{width:4,color:0x1464dc,alpha}));
        assert_eq!(actual.pixels,other.pixels,"An absent color material cannot affect any pixel: alpha={alpha}");
        for y in 7..13 {for x in 9..15 {
            assert_eq!(actual.pixels[y*24+x],original[y*24+x],"Transparent interior: alpha={alpha},x={x},y={y}");
        }}
        assert_eq!(actual.pixels[2*24+2],original[2*24+2],"Excluded outer corner");
        let mut straight=patterned();straight.fill_rect_alpha(12,2,1,1,0x1464dc,alpha);
        assert_eq!(actual.pixels[2*24+12],straight.pixels[2*24+12],"Full stroke coverage uses ordinary source-over: alpha={alpha}");
        if alpha==0{assert_eq!(actual.pixels,original,"Invisible border must leave every destination pixel intact");}
    }
    let mut partial=canvas(24,20,0xc86432);
    partial.fill_color_box(2,2,20,16,8.0,0xffffff,0,[0;4],Some(UniformBorder{width:4,color:0x1464dc,alpha:128}));
    // At local (2.5,2.5), the admitted R8 outer coverage is184/255,
    // with no inner coverage. Half-alpha blue over (200,100,50) is (135,100,112).
    assert_eq!(partial.pixels[4*24+4],0x876470);
}

#[test]
fn transparent_rounded_border_collapsed_ring_matches_existing_outer_coverage() {
    // The older outer primitive quantizes coverage-times-alpha first.
    // Exact shape equality uses alpha endpoints; partial-alpha source-over
    // is independently checked by the all-alpha/known-pixel test above.
    for width in [8,40] {for radius in [0.0,3.5,1000.0] {for alpha in [0,255] {
        let mut actual=canvas(24,20,0xc86432);let mut reference=canvas(24,20,0xc86432);
        let clip=ClipRect::new(3,1,17,16);actual.set_clip(Some(clip));reference.set_clip(Some(clip));
        actual.fill_color_box(2,2,20,16,radius,0xabcdef,0,[0;4],Some(UniformBorder{width,color:0x1464dc,alpha}));
        reference.fill_rounded_rect_alpha(2,2,20,16,radius,0x1464dc,alpha);
        assert_eq!(actual.pixels,reference.pixels,"Exhausted inner box is the existing outer shape: width={width},radius={radius},alpha={alpha}");
        assert_eq!(actual.clip(),clip);
    }}}
}

#[test]
fn transparent_rounded_border_square_and_invalid_geometry_keep_existing_contracts() {
    for width in [0,1,4,8] {for alpha in [0,1,127,128,254,255] {
        let mut actual=canvas(24,20,0xc86432);let mut square=canvas(24,20,0xc86432);
        actual.fill_color_box(2,2,20,16,0.0,0xffffff,0,[0;4],Some(UniformBorder{width,color:0x1464dc,alpha}));
        for(x,y,w,h)in border_segments(2,2,20,16,[width;4],[alpha;4]){square.fill_rect_alpha(x,y,w,h,0x1464dc,alpha);}
        assert_eq!(actual.pixels,square.pixels,"Zero radius is the existing disjoint square stroke: width={width},alpha={alpha}");
    }}
    let mut actual=canvas(16,16,0xc86432);let before=actual.pixels.clone();
    for(x,y,w,h,radius)in[(0,0,0,16,8.0),(0,0,16,-1,8.0),(0,0,16,16,f32::NAN),
        (i32::MIN,i32::MIN,16,16,8.0),(i32::MAX,i32::MAX,16,16,8.0)] {
        actual.fill_color_box(x,y,w,h,radius,0,0,[0;4],Some(UniformBorder{width:4,color:0,alpha:128}));
    }
    assert_eq!(actual.pixels,before);
}

#[test]
fn transparent_border_admission_preserves_opaque_color_compositing() {
    for radius in [0.0,2.5,8.0,1000.0] {for width in [0,1,4,20] {for alpha in [0,128,255] {
        let mut actual=canvas(24,20,0xc86432);let mut previous=canvas(24,20,0xc86432);
        let border=UniformBorder{width,color:0x1464dc,alpha};
        actual.fill_color_box(2,2,20,16,radius,0x32a050,255,[0;4],Some(border));
        previous.fill_rounded_border_rect(2,2,20,16,radius,0x32a050,border);
        assert_eq!(actual.pixels,previous.pixels,"Existing opaque material remains exact: radius={radius},width={width},alpha={alpha}");
    }}}
}

#[test]
fn transparent_ring_matches_unchanged_opaque_material_over_patterned_clips() {
    // With an opaque backing color equal to the original destination at each
    // pixel, the existing opaque primitive is an independent material oracle:
    // its backing and destination weights combine to the transparent result.
    // Keep that primitive unchanged while omitting transparent interior work.
    for alpha in [0,1,127,128,254,255] {for radius in [0.0,0.5,3.5,8.0,1000.0] {
        for width in [0,1,4,12] {for (x,y) in [(3,2),(-3,-2)] {
            for insets in [[0;4],[1;4],[3,1,2,4]] {for clip in [
                ClipRect::new(0,0,28,24),ClipRect::new(5,4,13,11),
            ] {
                let mut actual=canvas(28,24,0);
                for(i,p)in actual.pixels.iter_mut().enumerate(){
                    *p=(i as u32).wrapping_mul(0x010307)&0xffffff;
                }
                let original=actual.pixels.clone();
                let mut reference=canvas(28,24,0);reference.pixels.clone_from(&original);
                actual.set_clip(Some(clip));let admitted_clip=actual.clip();
                let border=UniformBorder{width,color:0x1464dc,alpha};
                actual.fill_color_box(x,y,20,16,radius,0xabcdef,0,insets,Some(border));
                for row in 0..24 {for col in 0..28 {
                    reference.set_clip(Some(ClipRect::new(col,row,1,1).intersect(admitted_clip)));
                    reference.fill_rounded_border_rect(x,y,20,16,radius,
                        original[row as usize*28+col as usize],border);
                }}
                assert_eq!(actual.pixels,reference.pixels,
                    "Patterned material: alpha={alpha},radius={radius},width={width},origin=({x},{y}),insets={insets:?},clip={clip:?}");
                assert_eq!(actual.clip(),admitted_clip);
            }}
        }}
    }}
}
