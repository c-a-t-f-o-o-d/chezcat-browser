//! Original horizontal tab geometry with the in-house fallback metrics.
use super::*;
fn page(body:&str,rule:&str)->(Document,Layout) {
 let doc=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:20px;white-space:pre;{rule}}}</style><body>{body}</body>"));
 let layout=build_viewport(&doc,400,480,1.0,&HashMap::new(),&HashMap::new());(doc,layout)
}
fn run<'a>(layout:&'a Layout,text:&str)->&'a TextRun {layout.runs.iter().find(|r|r.text==text).unwrap_or_else(||panic!("missing {text:?}"))}
#[test]
fn tab_size_default_and_custom_stops_start_at_line_origin() {
 for (rule,factor) in [("",8.0),("tab-size:4",4.0),("tab-size:2.5",2.5),("tab-size:19px",0.0)] {
  let (_,p)=page("a\tb\tcc\n\td",rule);let a=run(&p,"a");let b=run(&p,"b");let cc=run(&p,"cc");let d=run(&p,"d");let interval=if factor==0.0 {19}else{(factor*a.width() as f32).round() as i32};
  assert_eq!(b.x-a.x,interval,"{rule}");assert_eq!(cc.x-a.x,2*interval,"{rule}");assert_eq!(d.x-a.x,interval,"{rule}");assert!(d.y>a.y);
 }
}
#[test]
fn tab_size_zero_removes_only_the_preserved_tab() {
 let (_,p)=page("a\t\tb","tab-size:0");let a=run(&p,"a");assert_eq!(run(&p,"b").x,a.x+a.width());
}
#[test]
fn tab_size_tabs_follow_inline_pixel_position_and_inherited_value() {
 let (_,p)=page("a<span style='padding-left:1px'>\tb</span>","tab-size:19px");assert_eq!(run(&p,"b").x-run(&p,"a").x,19);
 let (_,p)=page("a<span>\t</span><em>\tb</em>","tab-size:19px");assert_eq!(run(&p,"b").x-run(&p,"a").x,38);
}
#[test]
fn tab_size_collapsing_modes_ignore_custom_stops() {
 for mode in ["normal","nowrap","pre-line"] {
  let (_,p)=page("a\tb",&format!("white-space:{mode};tab-size:31px"));assert_eq!(run(&p,"b").x-run(&p,"a").x,2*run(&p,"a").width());
 }
}
#[test]
fn tab_size_intrinsic_pre_width_uses_stops_instead_of_fixed_padding() {
 for (rule,factor) in [("",8),("tab-size:19px",-1),("tab-size:0",0)] {
  let (doc,p)=page("<span id=box style='display:inline-block'>a\tb</span>",rule);let n=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("box")).unwrap();
  let advance=run(&p,"a").width();let interval=if factor<0 {19}else{factor*advance};
  assert_eq!(p.border_rects[n].unwrap().width,if interval==0 {2*advance}else{interval+advance},"{rule}");
 }
}
#[test]
fn tab_size_tab_only_lines_have_height_and_large_stops_do_not_expand_text() {
 let (_,p)=page("\t\na","tab-size:100000");assert_eq!(run(&p,"a").y,21);assert!(p.runs.len()<5);assert!(p.runs.iter().all(|r|r.text.len()<10));
}

#[test]
fn tab_size_near_stop_skips_to_subsequent_stop_and_retains_plaintext() {
 let (_,p)=page("a<span style='padding-left:5px'>\tb</span>","tab-size:19px");assert_eq!(run(&p,"b").x-run(&p,"a").x,38);
 let (_,p)=page("a\t\tb", "tab-size:19px");let text:String=p.runs.iter().map(|r|format!("{}{}",r.separator_before,r.text)).collect();assert_eq!(text.trim_start_matches('\n'),"a\t\tb");
}

#[test]
fn tab_size_plaintext_keeps_leading_trailing_and_line_tabs() {
 let (_,p)=page("\ta\t\n\tb\t", "tab-size:19px");let text:String=p.runs.iter().map(|r|format!("{}{}",r.separator_before,r.text)).collect();assert_eq!(text,"\ta\t\n\tb\t");
}
#[test]
fn tab_size_refused_blank_run_does_not_modify_previous_text_atom() {
 let runs=1_000;limits::BUDGET.set(limits::Budget{runs,..limits::BUDGET_OF_A_PAGE});
 let body=format!("z<span>{}</span>", "a\t".repeat(runs/2));let (_,p)=page(&body,"tab-size:19px");limits::BUDGET.set(limits::BUDGET_OF_A_PAGE);assert_eq!(p.runs.len(),runs);
 let a=p.runs.last().unwrap();assert_eq!(a.text,"a");assert_eq!(a.width(),run(&p,"z").width());
}

#[test]
fn tab_size_atomic_inline_preserves_logical_tab_and_selection_offsets() {
 let (_,p)=page("x<span style='display:inline-block'>\ta</span>","tab-size:19px");let text:String=p.runs.iter().map(|r|format!("{}{}",r.separator_before,r.text)).collect();assert_eq!(text,"x\ta");
 let tab=run(&p,"\t");assert_eq!(tab.character_x(0),0);assert_eq!(tab.character_x(1),tab.width());assert_eq!(tab.character_at(0),0);assert_eq!(tab.character_at(tab.width()),1);
}

#[test]
fn tab_size_length_math_places_tabs_with_the_existing_pixel_interval() {
 for source in ["calc(1em + 3px)","calc(38px / 2)","calc(2 * 9.5px)"] {let(_,p)=page("a\tb\tcc",&format!("tab-size:{source}"));assert_eq!(run(&p,"b").x-run(&p,"a").x,19,"{source}");assert_eq!(run(&p,"cc").x-run(&p,"a").x,38);}
 let(_,p)=page("a\t\tb","tab-size:calc(-3px)");assert_eq!(run(&p,"b").x,run(&p,"a").x+run(&p,"a").width());
}
#[test]
fn tab_size_viewport_intervals_follow_actual_viewport_and_zoom() {
 for (width,zoom) in [(400,1.0),(800,1.0),(800,2.0)] {let d=crate::html::parse("<style>html,body{margin:0;padding:0}body{font-size:16px;white-space:pre;tab-size:5vw}</style><body>a\tb</body>");let p=build_viewport(&d,width,600,zoom,&HashMap::new(),&HashMap::new());assert_eq!(run(&p,"b").x-run(&p,"a").x,width/20,"{width}/{zoom}");}
}
#[test]
fn tab_size_length_math_intrinsic_and_inherited_intervals_match_placement() {
 for source in ["calc(1em + 3px)","calc(5vw - 1px)"] {let(d,p)=page("<span id=box style='display:inline-block'>a\tb</span>",&format!("tab-size:{source}"));let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();assert_eq!(p.border_rects[n].unwrap().width,19+run(&p,"b").width(),"{source}");}
 let(_,p)=page("a<span style='font-size:10px'>\tb</span>","font-size:20px;tab-size:calc(1em + 3px)");assert_eq!(run(&p,"b").x-run(&p,"a").x,23);
}

#[test]
fn tab_size_number_math_uses_space_counts_for_placement_and_plaintext() {
 for(source,literal)in[("calc(2 + 2)","4"),("calc(5 / 2)","2.5"),("calc(-2)","0")] {let(_,p)=page("a\tb\tcc",&format!("tab-size:{source}"));let(_,control)=page("a\tb\tcc",&format!("tab-size:{literal}"));for text in ["a","b","cc"]{assert_eq!((run(&p,text).x,run(&p,text).y),(run(&control,text).x,run(&control,text).y),"{source}/{text}");}let text:String=p.runs.iter().map(|r|format!("{}{}",r.separator_before,r.text)).collect();assert_eq!(text,"a\tb\tcc");}
}
#[test]
fn tab_size_number_math_intrinsic_and_inherited_counts_keep_font_context() {
 let(d,p)=page("<span id=box style='display:inline-block'>a\tb</span>","tab-size:calc(2 + 2)");let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();let a=run(&p,"a");assert_eq!(run(&p,"b").x-a.x,4*a.width());assert_eq!(p.border_rects[n].unwrap().width,4*a.width()+run(&p,"b").width());
 let body="a<span style='font-size:10px'>\tb</span>";let(_,p)=page(body,"font-size:20px;tab-size:calc(2 + 2)");let(_,control)=page(body,"font-size:20px;tab-size:4");assert_eq!(run(&p,"b").x,run(&control,"b").x);
}

#[test]
fn tab_size_numbers_use_block_space_metrics_across_inline_font_changes() {
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {
  for font in [8,32] {
   let(_,p)=page(&format!("<span style='font-size:{font}px'>a\tb</span>"),&format!("white-space:{mode};tab-size:4"));
   assert_eq!(run(&p,"b").x-run(&p,"a").x,48,"{mode}/{font}");
  }
 }
 let(_,p)=page("<span style='font-size:8px;tab-size:2.5'>a\tb</span>","tab-size:4");
 assert_eq!(run(&p,"b").x-run(&p,"a").x,30);
}
#[test]
fn tab_size_nearest_nested_and_atomic_block_metrics_match_intrinsic_widths() {
 let(_,p)=page("<div style='font-size:8px'><span style='font-size:16px'>a\tb</span></div>","tab-size:4");
 assert_eq!(run(&p,"b").x-run(&p,"a").x,24);
 let(d,p)=page("<span id=box style='display:inline-block;font-size:24px'><span style='font-size:8px'>a\tb</span></span>","tab-size:4");
 let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();
 assert_eq!(run(&p,"b").x-run(&p,"a").x,72);
 assert_eq!(p.border_rects[n].unwrap().width,78);
}
#[test]
fn tab_size_block_metrics_preserve_explicit_lengths_and_text_font_minimum_gap() {
 for font in [8,32] {
  let(_,p)=page(&format!("<span style='font-size:{font}px'>a\tb</span>"),"tab-size:37px");
  assert_eq!(run(&p,"b").x-run(&p,"a").x,37,"{font}");
 }
 // The block metric determines the 48px interval, but the tab text's
 // 42px glyph leaves less than its own half-ch before that stop.
 let(_,p)=page("<span style='font-size:56px'>a\tb</span>","tab-size:4");
 assert_eq!(run(&p,"b").x-run(&p,"a").x,96);
 let(_,p)=page("<span style='font-size:32px'>a\tb</span>","tab-size:0");
 assert_eq!(run(&p,"b").x-run(&p,"a").x,run(&p,"a").width());
}
#[test]
fn tab_size_mixed_font_block_stops_retain_plaintext_and_link_hits() {
 let(_,p)=page("<a href='tab-destination'><span style='font-size:8px'>a\tb</span></a>","tab-size:4");
 let b=run(&p,"b");assert_eq!(b.x-run(&p,"a").x,48);
 assert_eq!(p.link_at(b.x+1,b.y+1),Some("tab-destination"));
 let text:String=p.runs.iter().map(|r|format!("{}{}",r.separator_before,r.text)).collect();
 assert_eq!(text,"a\tb");assert_eq!(b.character_x(1),b.width());
}

#[test]
fn tab_size_blockified_flex_and_grid_item_intrinsics_match_placement() {
 for rule in ["display:flex","display:grid;grid-template-columns:max-content max-content"] {
  let(_,p)=page(&format!("<div style='{rule}'><span style='font-size:24px'><em style='font-size:8px'>a\tb</em></span><span>c</span></div>"),"tab-size:4");
  let a=run(&p,"a");assert_eq!(run(&p,"b").x-a.x,72,"{rule}");
  assert_eq!(run(&p,"c").x-a.x,78,"{rule} intrinsic allocation");
 }
}
#[test]
fn tab_size_positioned_inline_blockification_matches_shrink_to_fit() {
 for position in ["absolute","fixed"] {
  let(d,p)=page(&format!("<span id=box style='position:{position};left:0;top:0;font-size:24px'><em style='font-size:8px'>a\tb</em></span>"),"tab-size:4");
  let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();
  assert_eq!(run(&p,"b").x-run(&p,"a").x,72,"{position}");
  assert_eq!(p.border_rects[n].unwrap().width,78,"{position} intrinsic width");
 }
}
#[test]
fn tab_size_anonymous_flex_and_grid_text_keeps_container_font_metrics() {
 for rule in ["display:flex","display:grid;grid-template-columns:max-content"] {
  let(_,p)=page(&format!("<div style='{rule}'>a\tb</div>"),"tab-size:4");
  assert_eq!(run(&p,"b").x-run(&p,"a").x,48,"{rule}");
 }
}
