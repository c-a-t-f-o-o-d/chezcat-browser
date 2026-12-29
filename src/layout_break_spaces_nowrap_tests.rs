//! Original preserved-space no-wrap witnesses.
use super::*;
fn page(body:&str,mode:&str,extra:&str,width:i32,zoom:f32)->(Document,Layout){let d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:24px;white-space:{mode};{extra}}}</style><body>{body}</body>"));let p=build_viewport(&d,width,480,zoom,&HashMap::new(),&HashMap::new());(d,p)}
fn geometry(p:&Layout)->Vec<(String,i32,i32,i32)>{p.runs.iter().map(|r|(r.text.clone(),r.x,r.y,r.width())).collect()}
#[test]
fn break_spaces_nowrap_preserves_spaces_tabs_forced_lines_and_overflow(){for zoom in[1.0,2.0]{for mode in["break-spaces nowrap","nowrap break-spaces","break-spaces none nowrap"]{let(_,p)=page("a  b\tc  \nd  ",mode,"",60,zoom);let(_,control)=page("a  b\tc  \nd  ","pre","",60,zoom);assert_eq!(geometry(&p),geometry(&control),"{mode}/{zoom}");let lines:std::collections::BTreeSet<_>=p.runs.iter().map(|r|r.y).collect();assert_eq!(lines.len(),2);assert!(p.runs.iter().any(|r|r.text.contains("  ")));assert!(p.runs.iter().any(|r|r.x+r.width()>60));let(_,wrapped)=page("a  b c  d","break-spaces","",60,zoom);assert!(wrapped.runs.last().unwrap().y>wrapped.runs[0].y);}}}
#[test]
fn break_spaces_nowrap_trailing_spaces_do_not_hang_during_alignment(){for zoom in[1.0,2.0]{let width=(100.0*zoom)as i32;for (align,divisor) in[("center",2),("right",1)]{let(_,p)=page("a   ","break-spaces nowrap",&format!("text-align:{align}"),width,zoom);assert_eq!(p.runs.len(),1);let r=&p.runs[0];assert_eq!(r.text,"a   ");assert_eq!(r.x,(width-r.width())/divisor);let(_,control)=page("a   ","pre",&format!("text-align:{align}"),width,zoom);assert_eq!(geometry(&p),geometry(&control));}}}
#[test]
fn break_spaces_nowrap_intrinsic_width_includes_terminal_spaces_across_fragments(){for zoom in[1.0,2.0]{for text in["aa  bb  \nc","aa  <span>bb  \nc</span>","aa\tbb  \nc"]{let body=format!("<span id=box style='display:inline-block'>{text}</span>");let(d,p)=page(&body,"break-spaces nowrap","",40,zoom);let(cd,cp)=page(&body,"pre","",40,zoom);let width=|d:&Document,p:&Layout|{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();p.border_rects[n].unwrap().width};let flat=text.replace("<span>","").replace("</span>","");let(fd,fp)=page(&format!("<span id=box style='display:inline-block'>{flat}</span>"),"pre","",40,zoom);let expected=width(&fd,&fp);assert_eq!(width(&d,&p),expected,"{text}/{zoom}");assert_eq!(width(&cd,&cp),expected,"pre/{text}/{zoom}");assert!(width(&d,&p)>40);assert_eq!(geometry(&p),geometry(&cp));}}}
#[test]
fn break_spaces_nowrap_atomic_children_stay_on_the_line_until_forced_break(){for zoom in[1.0,2.0]{let body="a<span style='display:inline-block;width:40px'> b </span><span style='display:inline-block;width:40px'> c </span>\nd";let(_,p)=page(body,"break-spaces nowrap","",60,zoom);let(_,cp)=page(body,"pre","",60,zoom);assert_eq!(geometry(&p),geometry(&cp));assert_eq!(p.runs.len(),4);assert_eq!(p.runs[0].y,p.runs[2].y);assert!(p.runs[3].y>p.runs[2].y);}}

fn box_width(d:&Document,p:&Layout)->i32{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();p.border_rects[n].unwrap().width}
#[test]
fn break_spaces_nowrap_inline_whitespace_does_not_disable_wrapping_flex_items(){
 let body="<div style='display:flex;width:50px'><div id=box style='display:flex;flex-wrap:wrap'><span style='flex:0 0 40px'>a</span><span style='flex:0 0 40px'>b</span></div></div>";
 for mode in["pre","nowrap","preserve-breaks nowrap","break-spaces nowrap"]{for zoom in[1.0,2.0]{let(d,p)=page(body,mode,"",300,zoom);assert_eq!(box_width(&d,&p),(50.0*zoom)as i32,"{mode}/{zoom}");assert_eq!(p.runs.len(),2);assert!(p.runs[1].y>p.runs[0].y,"items must wrap: {mode}/{zoom}");}}
}
#[test]
fn break_spaces_nowrap_inline_whitespace_does_not_replace_explicit_grid_minima(){
 let body="<div style='display:flex;width:50px'><div id=box style='display:grid;grid-template-columns:minmax(0px,1fr) minmax(0px,1fr)'><span style='width:40px'>a</span><span style='width:40px'>b</span></div></div>";
 for mode in["pre","nowrap","preserve-breaks nowrap","break-spaces nowrap"]{for zoom in[1.0,2.0]{let(d,p)=page(body,mode,"",300,zoom);assert_eq!(box_width(&d,&p),(50.0*zoom)as i32,"{mode}/{zoom}");assert_eq!(p.runs.len(),2);assert_eq!(p.runs[0].y,p.runs[1].y);}}
}
#[test]
fn break_spaces_nowrap_block_replaced_item_has_no_inline_floor_but_following_text_does(){
 for zoom in[1.0,2.0]{for(display,height)in[("block",2.0),("inline",24.0)]{let body=format!("<div id=box><img width=2 height=2 style='display:{display}'></div><span>a<br>b</span>");let(d,p)=page(&body,"break-spaces nowrap","",300,zoom);let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();assert_eq!(p.border_rects[n].unwrap().height,(height*zoom)as i32,"{display}/{zoom}");assert_eq!(p.runs.len(),2);assert_eq!(p.runs[0].y,((height+3.0)*zoom)as i32);assert_eq!(p.runs[1].y-p.runs[0].y,(24.0*zoom)as i32);}}
}
