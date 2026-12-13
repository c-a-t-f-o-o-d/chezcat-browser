//! Original containing-block line-height minimum witnesses.
use super::*;
fn page(content:&str,extra:&str,zoom:f32)->Layout {let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:40px}}span{{font-size:8px;line-height:10px}}{extra}</style><body>{content}</body>"));build_viewport(&d,600,480,zoom,&HashMap::new(),&HashMap::new())}
fn steps(p:&Layout)->Vec<i32>{p.runs.windows(2).map(|r|r[1].y-r[0].y).collect()}
#[test]
fn line_height_floor_container_minimum_survives_repeated_descendant_breaks(){for zoom in[1.0,2.0]{let p=page("<span>a<br>b<br>c</span>","",zoom);assert_eq!(p.runs.len(),3);assert_eq!(steps(&p),vec![(40.0*zoom)as i32;2]);}}
#[test]
fn line_height_floor_container_minimum_survives_soft_wrapping(){for zoom in[1.0,2.0]{let p=page("<span>aa aa aa</span>","body{width:13px}",zoom);assert_eq!(p.runs.len(),3);assert_eq!(steps(&p),vec![(40.0*zoom)as i32;2]);}}

#[test]
fn line_height_floor_forced_empty_lines_keep_container_minimum(){for zoom in[1.0,2.0]{let p=page("<span><br><br>a</span>","",zoom);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,(98.0*zoom)as i32);}}
#[test]
fn line_height_floor_phantom_empty_blocks_stay_empty(){for zoom in[1.0,2.0]{let p=page("<div></div><div>   <span></span> </div><span>a</span>","",zoom);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,(18.0*zoom)as i32);}}
#[test]
fn line_height_floor_nested_context_uses_its_own_minimum(){for zoom in[1.0,2.0]{let p=page("<div style='line-height:60px'><span>a<br>b</span></div><span>c</span>","",zoom);assert_eq!(p.runs.len(),3);assert_eq!(steps(&p),vec![(60.0*zoom)as i32,(50.0*zoom)as i32]);}}
#[test]
fn line_height_floor_larger_descendants_still_expand_lines(){for zoom in[1.0,2.0]{let p=page("<span style='line-height:80px'>a<br>b</span>","",zoom);assert_eq!(p.runs.len(),2);assert_eq!(steps(&p),vec![(80.0*zoom)as i32]);}}


fn empty_leaf_page(content:&str, rules:&str, zoom:f32, fonts:&Book)->(Document,Layout) {
 let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:20px}}#leaf{{font-size:16px;line-height:80px}}{rules}</style><body>{content}</body>"));let p=build_viewport_with_fonts(&d,600,480,zoom,&HashMap::new(),&HashMap::new(),None,fonts);(d,p)
}
fn empty_leaf_height(d:&Document,p:&Layout,id:&str)->i32 {let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap();p.border_rects[n].unwrap().height}
#[test]
fn empty_leaf_strut_before_after_and_comment_only_enlarges_occupied_line(){
 for zoom in [1.0,2.0] {for text in ["<span id=leaf></span>a","a<span id=leaf></span>","a<span id=leaf><!--empty--></span>","<em><span id=leaf></span></em>a"] {
  let(d,p)=empty_leaf_page(&format!("<div id=box>{text}</div>b"),"",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z);assert_eq!(p.runs.len(),2);assert_eq!((p.runs[0].y,p.runs[1].y),(31*z,81*z));assert_eq!(p.runs[0].text,"a");assert_eq!(p.runs[0].width(),12*z);
 }}
}
#[test]
fn empty_leaf_strut_forced_empty_line_uses_metrics_and_resets(){
 for zoom in [1.0,2.0] {let(_,p)=empty_leaf_page("<span id=leaf></span><br>a<br>b","",zoom,&Book::empty());let z=zoom as i32;assert_eq!(p.runs.len(),2);assert_eq!((p.runs[0].y,p.runs[1].y),(81*z,101*z));}
}
#[test]
fn empty_leaf_strut_phantom_block_and_hidden_or_out_of_flow_do_not_expand(){
 for content in ["<div><span id=leaf></span></div>a","<span id=leaf style='display:none'></span>a","<span id=leaf style='position:absolute'></span>a"] {
  let(_,p)=empty_leaf_page(content,"",1.0,&Book::empty());assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,1);
 }
}
#[test]
fn empty_leaf_strut_soft_wrap_belongs_only_to_its_line(){
 let(d,p)=empty_leaf_page("<div id=box>a<span id=leaf></span> b c</div>","#box{width:13px}",1.0,&Book::empty());assert_eq!(p.runs.iter().map(|r|r.text.as_str()).collect::<Vec<_>>(),vec!["a","b","c"]);assert_eq!(p.runs.iter().map(|r|r.y).collect::<Vec<_>>(),vec![31,81,101]);assert_eq!(empty_leaf_height(&d,&p,"box"),120);
}
#[test]
fn empty_leaf_strut_zero_and_odd_signed_leading_retains_root_floor(){
 for value in ["0","1px","19px","21px","81px"] {let height=match value {"0"=>0,"1px"=>1,"19px"=>19,"21px"=>21,_=>81};let a=14+(height-18i32).div_euclid(2);let d=height-a;let above=a.max(15);let below=d.max(5);let(doc,p)=empty_leaf_page("<div id=box><span id=leaf></span>a</div>",&format!("#leaf{{line-height:{value}}}"),1.0,&Book::empty());assert_eq!(empty_leaf_height(&doc,&p,"box"),above+below,"{value}");assert_eq!(p.runs[0].y,above-14);}
}
#[test]
fn empty_leaf_strut_native_font_baseline_and_link_remain_real(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {let(d,p)=empty_leaf_page("<div id=box><span id=leaf></span><a href='empty-leaf-destination'>Ao</a></div>","",zoom,&fonts);let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0*zoom).unwrap();let(a,b)=font.metrics();let used=(80.0*zoom)as i32;let above=a+(used-a-b).div_euclid(2);assert_eq!(empty_leaf_height(&d,&p,"box"),used);assert_eq!(p.runs.len(),1);let run=&p.runs[0];assert_eq!(run.y+run.ascent(),above);assert_eq!(run.width(),font.shape("Ao").width());assert_eq!(p.link_at(run.x+1,run.y+1),Some("empty-leaf-destination"));}
}
