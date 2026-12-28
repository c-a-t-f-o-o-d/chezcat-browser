//! Original rounded bitmap comparisons against existing color coverage and
//! rectangular image phase. Native controls keep the rectangular entry.
use super::*;
use crate::css::{BackgroundSize, ImageRendering};
use crate::image::Bitmap;

fn style() -> BackgroundPresentation {
    BackgroundPresentation { size: BackgroundSize::Auto, repeat: [true; 2],
        position: [(0.0, 0.0); 2], scale: 1.0, rendering: ImageRendering::CrispEdges }
}

#[test]
fn rounded_bitmap_solid_coverage_matches_color_at_sizes_clips_and_translations() {
    let bitmap = Bitmap { width: 1, height: 1, pixels: vec![0xff228844] };
    for (x,y,w,h) in [(2,3,30,20),(-4,-3,23,17),(1,2,7,4)] {
        for radius in [0.0, 3.0, 8.0, 1000.0] {
            for clip in [None, Some(ClipRect::new(5,4,15,13))] {
                let mut image=Canvas::new(40,30); image.pixels.fill(0xbbaadd); image.set_clip(clip);
                let mut color=Canvas::new(40,30); color.pixels.fill(0xbbaadd); color.set_clip(clip);
                let rect=ClipRect::new(x,y,w,h);
                image.rounded_background_image(rect,rect,&bitmap,style(),radius);
                color.fill_rounded_rect_alpha(x,y,w,h,radius,0x228844,255);
                assert_eq!(image.pixels,color.pixels,"{x}/{y}/{w}/{h}/{radius}/{clip:?}");
                assert_eq!(image.clip(),color.clip());
            }
        }
    }
}

#[test]
fn rounded_bitmap_preserves_scaled_repeat_phase_and_square_output() {
    let bitmap=Bitmap {width:2,height:2,pixels:vec![0x80228844,0xff3366cc,0x00ff0000,0xffffffff]};
    let rect=ClipRect::new(2,2,30,24);let origin=ClipRect::new(-3,-2,27,19);
    for rendering in [ImageRendering::Auto,ImageRendering::Pixelated,ImageRendering::CrispEdges] {
        for repeat in [[false,false],[true,false],[false,true],[true,true]] {
            for size in [BackgroundSize::Auto,BackgroundSize::Contain,BackgroundSize::Cover] {
                let mut p=style();p.rendering=rendering;p.repeat=repeat;p.size=size.clone();p.position=[(0.5,-2.0),(1.0,3.0)];
                let mut square=Canvas::new(36,30);square.pixels.fill(0x971ad3);
                let mut zero=Canvas::new(36,30);zero.pixels.fill(0x971ad3);
                let mut rounded=Canvas::new(36,30);rounded.pixels.fill(0x971ad3);
                square.background_image(rect,origin,&bitmap,p.clone());
                zero.rounded_background_image(rect,origin,&bitmap,p.clone(),0.0);
                rounded.rounded_background_image(rect,origin,&bitmap,p,8.0);
                assert_eq!(square.pixels,zero.pixels,"zero radius must preserve every byte");
                for y in 0..30 {for x in 0..36 {
                    if !rect.contains(x,y) || [(2,2),(31,2),(2,25),(31,25)].contains(&(x,y)) {
                        assert_eq!(rounded.pixels[y as usize*36+x as usize],0x971ad3);
                    } else if (10..24).contains(&x) || (10..18).contains(&y) {
                        assert_eq!(rounded.pixels[y as usize*36+x as usize],square.pixels[y as usize*36+x as usize],"phase/{rendering:?}/{repeat:?}/{size:?}/{x}/{y}");
                    }
                }}
            }
        }
    }
}

#[test]
fn rounded_bitmap_partial_alpha_is_composited_once_and_refusals_preserve_destination() {
    let mut canvas=Canvas::new(30,20);canvas.pixels.fill(0xffffff);
    let bitmap=Bitmap{width:1,height:1,pixels:vec![0x80000000]};let rect=ClipRect::new(0,0,30,20);
    canvas.rounded_background_image(rect,rect,&bitmap,style(),8.0);
    assert_eq!(canvas.pixels[10*30+15],0x7f7f7f);
    assert_eq!(canvas.pixels[0],0xffffff);
    assert!(canvas.pixels.iter().all(|&p|p&255>=127),"coverage must not compound alpha");
    let before=canvas.pixels.clone();
    for r in [f32::NAN,f32::INFINITY] {canvas.rounded_background_image(rect,rect,&bitmap,style(),r);}
    for rect in [ClipRect::new(i32::MIN,i32::MIN,10,10),ClipRect::new(i32::MAX,i32::MAX,10,10),ClipRect::new(1,1,0,0)] {
        canvas.rounded_background_image(rect,rect,&bitmap,style(),8.0);
    }
    let malformed=Bitmap{width:16_385,height:1,pixels:vec![0xffffffff]};
    canvas.rounded_background_image(rect,rect,&malformed,style(),8.0);
    assert_eq!(canvas.pixels,before);
}

#[test]
fn colored_bitmap_single_coverage_matches_flat_material_and_missing_color() {
    for (x,y,w,h) in [(2,3,30,20),(-4,-3,23,17),(1,2,7,4)] {
        for radius in [0.0,3.0,8.0,1000.0] {for clip in [None,Some(ClipRect::new(5,4,15,13))] {
            let rect=ClipRect::new(x,y,w,h);
            for (pixel,material) in [(0xff228844,0x228844),(0x00228844,0x3366cc),(0x80000000,0x193366)] {
                let bitmap=Bitmap{width:1,height:1,pixels:vec![pixel]};
                let mut joint=Canvas::new(40,30);joint.pixels.fill(0xbbaadd);joint.set_clip(clip);
                let mut expected=Canvas::new(40,30);expected.pixels.fill(0xbbaadd);expected.set_clip(clip);
                joint.colored_background_image(rect,rect,Some(&bitmap),style(),radius,0x3366cc);
                expected.fill_rounded_rect_alpha(x,y,w,h,radius,material,255);
                // Alpha128 over blue has sub-byte material precision; one final
                // rounding can differ from pre-rounded opaque material by one.
                if pixel>>24==128 {
                    for(a,b)in joint.pixels.iter().zip(&expected.pixels){for shift in [0,8,16]{
                        assert!((((a>>shift)&255)as i32-((b>>shift)&255)as i32).abs()<=1);
                    }}
                } else {assert_eq!(joint.pixels,expected.pixels,"{x}/{y}/{radius}/{pixel:x}");}
                assert_eq!(joint.clip(),clip.unwrap_or(ClipRect::new(0,0,40,30)));
            }
            for bitmap in [None,Some(Bitmap{width:0,height:1,pixels:vec![]}),Some(Bitmap{width:2,height:2,pixels:vec![0xffffffff]})] {
                let mut joint=Canvas::new(40,30);joint.pixels.fill(0xbbaadd);joint.set_clip(clip);
                let mut expected=Canvas::new(40,30);expected.pixels.fill(0xbbaadd);expected.set_clip(clip);
                joint.colored_background_image(rect,rect,bitmap.as_ref(),style(),radius,0x3366cc);
                expected.fill_rounded_rect_alpha(x,y,w,h,radius,0x3366cc,255);
                assert_eq!(joint.pixels,expected.pixels,"missing/invalid bitmap must retain color");
            }
        }}
    }
}

#[test]
fn colored_bitmap_fractional_sampling_and_no_repeat_gaps_preserve_phase() {
    let bitmap=Bitmap{width:2,height:2,pixels:vec![0x80228844,0xff3366cc,0x00ff0000,0xffffffff]};
    let rect=ClipRect::new(2,2,30,24);let origin=ClipRect::new(-3,-2,27,19);
    for rendering in [ImageRendering::Auto,ImageRendering::Pixelated,ImageRendering::CrispEdges] {
        for repeat in [[false,false],[true,false],[false,true],[true,true]] {
            for size in [BackgroundSize::Auto,BackgroundSize::Contain,BackgroundSize::Cover] {
                let mut p=style();p.rendering=rendering;p.repeat=repeat;p.size=size.clone();p.position=[(0.5,-2.0),(1.0,3.0)];
                let mut square=Canvas::new(36,30);square.pixels.fill(0x971ad3);
                square.fill_rect(2,2,30,24,0x3366cc);square.background_image(rect,origin,&bitmap,p.clone());
                let mut joint=Canvas::new(36,30);joint.pixels.fill(0x971ad3);
                joint.colored_background_image(rect,origin,Some(&bitmap),p,8.0,0x3366cc);
                for y in 0..30 {for x in 0..36 {
                    let index=y as usize*36+x as usize;
                    if !rect.contains(x,y)||[(2,2),(31,2),(2,25),(31,25)].contains(&(x,y)) {
                        assert_eq!(joint.pixels[index],0x971ad3);
                    } else if (10..24).contains(&x)||(10..18).contains(&y) {
                        assert_eq!(joint.pixels[index],square.pixels[index],"{rendering:?}/{repeat:?}/{size:?}/{x}/{y}");
                    }
                }}
            }
        }
    }
    // Independent exact integer oracle for a fractional premultiplied sample.
    let samples=[0x80000000,0xff00ff00,0x00ff0000,0xff0000ff];
    for coverage in [0u32,1,64,128,254,255] {
        let weights: [u32;4]=[(256-73)*(256-149),73*(256-149),(256-73)*149,73*149];
        let mut expected=0;
        for shift in [0,8,16] {
            let mut material=0u64;
            for(pixel,weight)in samples.into_iter().zip(weights){
                let a=u64::from(pixel>>24);
                material+=(u64::from((pixel>>shift)&255)*a+u64::from((0x3366ccu32>>shift)&255)*(255-a))*u64::from(weight);
            }
            let den=255u64*255*65536;
            let n=material*u64::from(coverage)+u64::from((0x971ad3u32>>shift)&255)*(255-u64::from(coverage))*255*65536;
            expected|=(((n+den/2)/den)as u32)<<shift;
        }
        assert_eq!(image_mix_coverage(samples,73,149,0x971ad3,coverage,Some(0x3366cc)),expected);
    }
}

#[test]
fn uniform_bitmap_material_full_frames_preserve_coverage_phase_and_alpha() {
    let mut fingerprint=0xcbf29ce484222325u64;
    let mut cases=0;
    for (x,y,w,h) in [(2,3,30,20),(-4,-3,23,17),(1,2,7,4)] {
        let rect=ClipRect::new(x,y,w,h);
        let origin=ClipRect::new(x-3,y-2,w+7,h+5);
        for radius in [0.0,3.0,8.0,1000.0] {
            for clip in [None,Some(ClipRect::new(5,4,15,13))] {
                for repeat in [[false,false],[true,false],[false,true],[true,true]] {
                    for position in [[(0.0,0.0);2],[(1.0,-3.0);2],[(0.5,2.0),(0.5,-2.0)]] {
                        for size in [BackgroundSize::Auto,BackgroundSize::Contain,BackgroundSize::Cover] {
                            for alpha in [0u32,128,255] {for backing in [None,Some(0x3366cc)] {
                                let bitmap=Bitmap{width:1,height:1,pixels:vec![(alpha<<24)|0x228844]};
                                let mut p=style();p.scale=1.25;p.repeat=repeat;p.position=position;p.size=size.clone();
                                let mut canvas=Canvas::new(40,30);canvas.pixels.fill(0xbbaadd);canvas.set_clip(clip);
                                if let Some(color)=backing {
                                    canvas.colored_background_image(rect,origin,Some(&bitmap),p,radius,color);
                                } else {canvas.rounded_background_image(rect,origin,&bitmap,p,radius);}
                                for pixel in canvas.pixels {for byte in pixel.to_le_bytes(){
                                    fingerprint^=u64::from(byte);fingerprint=fingerprint.wrapping_mul(0x100000001b3);
                                }}
                                cases+=1;
                            }}
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases,5184);
    println!("uniform bitmap surfaces: cases={cases} fingerprint={fingerprint:016x}");
}

// Frozen original weighted sampler, retained as a pixel oracle for all alpha values.
fn original_weighted_image_mix(samples: [u32; 4], x: u32, y: u32, background: u32) -> u32 {
    if x == 0 && y == 0 {
        return image_source_over(samples[0], background);
    }
    let weights = [(256 - x) * (256 - y), x * (256 - y), (256 - x) * y, x * y];
    if samples.iter().all(|pixel| pixel >> 24 == 255) {
        let mut output = 0;
        for shift in [0, 8, 16] {
            let mixed: u32 = samples
                .iter()
                .zip(weights)
                .map(|(pixel, weight)| ((pixel >> shift) & 255) * weight)
                .sum();
            output |= ((mixed + 32_768) >> 16) << shift;
        }
        return output;
    }
    let alpha: u64 = samples
        .iter()
        .zip(weights)
        .map(|(pixel, weight)| u64::from(pixel >> 24) * u64::from(weight))
        .sum();
    if alpha == 0 {
        return background;
    }
    let denominator = 255u64 * 65_536;
    let remaining = denominator - alpha;
    let mut output = 0;
    for shift in [0, 8, 16] {
        let premultiplied: u64 = samples
            .iter()
            .zip(weights)
            .map(|(pixel, weight)| {
                u64::from((pixel >> shift) & 255) * u64::from(pixel >> 24) * u64::from(weight)
            })
            .sum();
        let channel =
            (premultiplied + u64::from((background >> shift) & 255) * remaining + denominator / 2)
                / denominator;
        output |= (channel as u32) << shift;
    }
    output
}


#[test]
fn identical_samples_match_original_weighted_pixels_and_nonuniform_controls() {
    let fractions=[0,1,31,73,127,128,149,255,256];
    let backgrounds=[0,0xffffff,0x971ad3,0x010203];
    let mut cases=0u64;let mut fingerprint=0xcbf29ce484222325u64;
    for alpha in 0..=255u32 { for rgb in [0,0xffffff,0x228844,0x010203] {
        let pixel=(alpha<<24)|rgb;
        for x in fractions {for y in fractions {for background in backgrounds {
            for samples in [[pixel;4],[pixel,pixel^0x010001,pixel,pixel],
                [pixel,pixel,pixel^0x01000000,pixel],[pixel,pixel,pixel,pixel^0x000100]] {
                let expected=original_weighted_image_mix(samples,x,y,background);
                assert_eq!(image_mix(samples,x,y,background),expected,"samples={samples:x?} x={x} y={y} background={background:x}");
                fingerprint^=u64::from(expected);fingerprint=fingerprint.wrapping_mul(0x100000001b3);cases+=1;
            }
        }}}
    }}
    println!("original weighted image comparisons: cases={cases} fingerprint={fingerprint:016x}");
}
