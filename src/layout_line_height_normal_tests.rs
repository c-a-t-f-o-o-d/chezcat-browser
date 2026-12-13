//! Original normal-keyword first-font metrics and fallback witnesses.
use super::*;
fn page(leading:&str,size:f32,zoom:f32,fonts:&Book)->Layout {let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:{size}px Geometry;white-space:pre;{leading}}}</style><body>Ao\nAo</body>"));build_viewport_with_fonts(&d,600,480,zoom,&HashMap::new(),&HashMap::new(),None,fonts)}
fn step(p:&Layout)->i32 {assert_eq!(p.runs.len(),2);p.runs[1].y-p.runs[0].y}
#[test]
fn line_height_normal_keyword_native_uses_first_font_metrics_and_scales_once() {
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for size in[16.0,23.0]{for zoom in[1.0,2.0]{let f=FontSpec::new(&fonts,&["Geometry".into()],400,false,size*zoom).unwrap();let expected=f.line_height();for leading in["","line-height:normal","--h:normal;line-height:var(--h)"]{assert_eq!(step(&page(leading,size,zoom,&fonts)),expected,"{leading}/{size}/{zoom}");}let numeric=step(&page("line-height:1.5",size,zoom,&fonts));assert_eq!(numeric,((size*zoom*1.5).round()as i32).max(expected));assert_ne!(numeric,expected);}}
}
#[test]
fn line_height_normal_keyword_bitmap_fallback_and_number_recovery_stay_separate() {
 let fonts=Book::empty();let expected=(GLYPH_HEIGHT+3)*2;assert_eq!(step(&page("line-height:normal",16.0,1.0,&fonts)),expected);assert_eq!(step(&page("line-height:24",16.0,1.0,&fonts)),384);assert_eq!(step(&page("line-height:normal",16.0,1.0,&fonts)),expected);
}
