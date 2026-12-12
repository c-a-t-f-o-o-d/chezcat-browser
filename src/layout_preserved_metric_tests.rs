//! Original preserved intrinsic font-boundary controls.
use super::*;
fn measure(text:&str,mode:&str,size:f32)->(i32,Layout,FontSpec) {
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,size).unwrap();
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:{size}px Geometry;white-space:{mode};tab-size:19px}}</style><body><span id=box style='display:inline-block'>{text}</span></body>"));let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();let p=build_viewport_with_fonts(&d,10000,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);(p.border_rects[n].unwrap().width,p,font)
}
#[test]
fn preserved_metric_continuous_spaces_match_placed_font_runs() {
 for mode in ["pre","pre-wrap","break-spaces"] {for size in [16.0,17.0,23.0] {for text in ["A A","A  o","AA A"," A A "] {let(w,p,f)=measure(text,mode,size);assert_eq!(w,f.measure(text),"{mode}/{size}/{text:?}");assert_eq!(p.runs.iter().map(|r|r.pixel_width).sum::<i32>(),w);}}}
}
#[test]
fn preserved_metric_forced_lines_restart_fractional_font_positions() {
 for mode in ["pre","pre-wrap","break-spaces"] {for text in ["AA\nAA","A A\nA A","AAAA\r\nAA"] {let(w,_,f)=measure(text,mode,17.0);let expected=text.split(['\r','\n']).map(|s|f.measure(s)).max().unwrap();assert_eq!(w,expected,"{mode}/{text:?}");}}
}
#[test]
fn preserved_metric_tabs_restart_the_following_font_pen() {
 for mode in ["pre","pre-wrap","break-spaces"] {for text in ["A\tAA","A A\tAA","AA\tA A"] {let(w,_,f)=measure(text,mode,17.0);let (before,after)=text.split_once('\t').unwrap();let offset=f.measure(before);let expected=(offset/19+1)*19+f.measure(after);assert_eq!(w,expected,"{mode}/{text:?}");}}
}
#[test]
fn preserved_metric_middle_and_boundary_lines_compose_with_adjacent_inlines() {
 for mode in ["pre","pre-wrap","break-spaces"] {let(w,_,f)=measure("o<span>A A\nAAAA\nA A</span>o",mode,17.0);assert_eq!(w,f.measure("AAAA").max(f.measure("o")+f.measure("A A")),"{mode}");}
}
#[test]
fn preserved_metric_bounded_runs_restart_at_the_placement_boundary() {
 let text="A".repeat(4_097);for mode in ["pre","pre-wrap","break-spaces"] {let(w,p,f)=measure(&text,mode,17.0);let expected=f.measure(&text[..4_096])+f.measure("A");assert_eq!(w,expected.min(MAX_WIDTH),"{mode}");assert_eq!(p.runs.iter().map(|r|r.pixel_width).sum::<i32>(),expected);}
}
#[test]
fn preserved_metric_minimum_never_exceeds_corrected_preferred_in_narrow_consumers() {
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,17.0).unwrap();
 // Whole-node rounding across the newline previously estimated 93px for
 // the final word, while its independently placed line is only 92px.
 assert_eq!(font.measure("AAAAAAAA"),92);
 for mode in ["pre-wrap","break-spaces"] {for parent in ["width:1px","display:flex;width:1px","display:grid;grid-template-columns:auto;width:1px"] {
  let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:17px Geometry;white-space:{mode}}}</style><body><div style='{parent}'><span id=box style='display:inline-block'>AA\nAAAAAAAA</span></div></body>"));let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();let p=build_viewport_with_fonts(&d,600,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);assert_eq!(p.border_rects[n].unwrap().width,92,"{mode}/{parent}");
 }}
}
