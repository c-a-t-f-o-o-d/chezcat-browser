//! Original surviving collapsed-space metric and intrinsic ownership fixtures.
use super::*;
fn page(body:&str,mode:&str,width:i32)->(Document,Layout){
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:20px;white-space:{mode};width:{width}px}}</style><body>{body}</body>"));
 let p=build_viewport(&d,400,480,1.0,&HashMap::new(),&HashMap::new());(d,p)
}
fn run<'a>(p:&'a Layout,text:&str)->&'a TextRun{p.runs.iter().find(|r|r.text==text).unwrap_or_else(||panic!("missing {text:?}"))}
fn rect(d:&Document,p:&Layout,id:&str)->BorderRect{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap();p.border_rects[n].unwrap()}
fn plain(p:&Layout)->String{p.runs.iter().map(|r|format!("{}{}",r.separator_before,r.text)).collect()}
#[test]
fn collapsed_space_metric_surviving_space_uses_its_font_not_following_word(){
 for mode in ["normal","pre-line","nowrap"] {for (first,last) in [(32,8),(8,32)]{
 let(_,p)=page(&format!("<span style='font-size:{first}px'>a </span><span style='font-size:{last}px'>b</span>"),mode,400);let a=run(&p,"a");let b=run(&p,"b");assert_eq!(b.x-a.x,2*a.width(),"{mode}/{first}/{last}");assert_eq!(plain(&p),"a b");
 }}
}
#[test]
fn collapsed_space_metric_later_spaces_do_not_replace_first_owner_across_wrappers(){
 for body in ["<span style='font-size:32px'>a </span><span style='font-size:8px'> <em> </em>b</span>","<span style='font-size:32px'>a<span> </span></span><span></span><span style='font-size:8px'>\t b</span>"] {
 let(_,p)=page(body,"normal",400);assert_eq!(run(&p,"b").x-run(&p,"a").x,2*run(&p,"a").width());assert_eq!(plain(&p),"a b");
 }
}
#[test]
fn collapsed_space_metric_whitespace_only_leading_nested_fragment_carries_its_owner(){
 let(_,p)=page("a<span style='font-size:32px'><em> </em><span style='font-size:8px'>b</span></span>","normal",400);assert_eq!(run(&p,"b").x,36);assert_eq!(plain(&p),"a b");
}
#[test]
fn collapsed_space_metric_intrinsic_shrink_to_fit_matches_placement(){
 for inner in ["<span style='font-size:32px'>a </span><span style='font-size:8px'>b</span>","a<span style='font-size:32px'><em> </em><span style='font-size:8px'>b</span></span>","<span style='font-size:32px'>a </span><span style='font-size:8px'> <em> </em>b</span>"] {
 let(d,p)=page(&format!("<span id=box style='display:inline-block'>{inner}</span>"),"nowrap",400);let r=rect(&d,&p,"box");assert_eq!(r.width,run(&p,"b").x+run(&p,"b").width()-r.x,"{inner}");
 }
}
#[test]
fn collapsed_space_metric_correct_gap_drives_wrapping_and_is_trimmed_after_forced_break(){
 let(_,p)=page("<span style='font-size:32px'>a </span><span style='font-size:8px'>b</span>","normal",42);assert!(run(&p,"b").y>run(&p,"a").y);assert_eq!(run(&p,"b").x,0);
 let(_,p)=page("<span style='font-size:8px'>a </span><span style='font-size:32px'>b</span>","normal",36);assert_eq!(run(&p,"b").x,12);
 let(_,p)=page("<span style='font-size:32px'>a </span><br><span style='font-size:8px'>b</span>","pre-line",400);assert_eq!(run(&p,"b").x,0);
}
#[test]
fn collapsed_space_metric_atomic_inline_consumes_owner_gap_and_following_text_stays_distinct(){
 let(d,p)=page("<span style='font-size:32px'>a </span><span id=atom style='display:inline-block;width:5px;height:5px;font-size:8px'></span>b","nowrap",400);let r=rect(&d,&p,"atom");assert_eq!(r.x,48);assert_eq!(run(&p,"b").x,r.x+r.width);
}
#[test]
fn collapsed_space_metric_native_font_advance_preserves_link_geometry(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,32.0).unwrap();
 let d=crate::html::parse("<style>html,body{margin:0;padding:0}body{font:16px Geometry;white-space:nowrap}</style><body><span style='font-size:32px'>A </span><a href='space-destination' style='font-size:8px'>o</a></body>");let p=build_viewport_with_fonts(&d,400,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);let a=run(&p,"A");let b=run(&p,"o");assert_eq!(b.x-a.x-a.width(),font.measure(" "));assert_eq!(p.link_at(b.x+1,b.y+1),Some("space-destination"));assert_eq!(plain(&p),"A o");
}
