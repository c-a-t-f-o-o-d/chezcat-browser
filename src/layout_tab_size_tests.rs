//! Original horizontal tab geometry with the in-house fallback metrics.
use super::*;
fn page(body:&str,rule:&str)->(Document,Layout) {
 let doc=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:20px;white-space:pre;{rule}}}</style><body>{body}</body>"));
 let layout=build_viewport(&doc,400,480,1.0,&HashMap::new(),&HashMap::new());(doc,layout)
}
fn run<'a>(layout:&'a Layout,text:&str)->&'a TextRun {layout.runs.iter().find(|r|r.text==text).unwrap_or_else(||panic!("missing {text:?}"))}
#[test]
fn tab_size_default_and_custom_stops_start_at_line_origin() {
 for (rule,interval) in [("",8*GLYPH_ADVANCE),("tab-size:4",4*GLYPH_ADVANCE),("tab-size:2.5",(2.5*GLYPH_ADVANCE as f32).round() as i32),("tab-size:19px",19)] {
  let (_,p)=page("a\tb\tcc\n\td",rule);let a=run(&p,"a");let b=run(&p,"b");let cc=run(&p,"cc");let d=run(&p,"d");
  assert_eq!(b.x-a.x,interval,"{rule}");assert_eq!(cc.x-a.x,2*interval,"{rule}");assert_eq!(d.x-a.x,interval,"{rule}");assert!(d.y>a.y);
 }
}
#[test]
fn tab_size_zero_removes_only_the_preserved_tab() {
 let (_,p)=page("a\t\tb","tab-size:0");let a=run(&p,"a");assert_eq!(run(&p,"b").x,a.x+a.width());
}
#[test]
fn tab_size_tabs_follow_inline_pixel_position_and_inherited_value() {
 let (_,p)=page("a<span style='padding-left:3px'>\tb</span>","tab-size:19px");assert_eq!(run(&p,"b").x-run(&p,"a").x,19);
 let (_,p)=page("a<span>\t</span><em>\tb</em>","tab-size:19px");assert_eq!(run(&p,"b").x-run(&p,"a").x,38);
}
#[test]
fn tab_size_collapsing_modes_ignore_custom_stops() {
 for mode in ["normal","nowrap","pre-line"] {
  let (_,p)=page("a\tb",&format!("white-space:{mode};tab-size:31px"));assert_eq!(run(&p,"b").x-run(&p,"a").x,2*GLYPH_ADVANCE);
 }
}
#[test]
fn tab_size_intrinsic_pre_width_uses_stops_instead_of_fixed_padding() {
 for (rule,interval) in [("",8*GLYPH_ADVANCE),("tab-size:19px",19),("tab-size:0",0)] {
  let (doc,p)=page("<span id=box style='display:inline-block'>a\tb</span>",rule);let n=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("box")).unwrap();
  assert_eq!(p.border_rects[n].unwrap().width,if interval==0 {2*GLYPH_ADVANCE}else{interval+GLYPH_ADVANCE},"{rule}");
 }
}
#[test]
fn tab_size_tab_only_lines_have_height_and_large_stops_do_not_expand_text() {
 let (_,p)=page("\t\na","tab-size:100000");assert_eq!(run(&p,"a").y,20);assert!(p.runs.len()<5);assert!(p.runs.iter().all(|r|r.text.len()<10));
}
