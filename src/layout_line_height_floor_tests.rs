//! Original containing-block line-height minimum witnesses.
use super::*;
// The levels that these tests let layout place.
const LEVELS:usize=128;
fn page(content:&str,extra:&str,zoom:f32)->Layout {let d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:40px}}span{{font-size:8px;line-height:10px}}{extra}</style><body>{content}</body>"));build_viewport(&d,600,480,zoom,&HashMap::new(),&HashMap::new())}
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
 let d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:20px}}#leaf{{font-size:16px;line-height:80px}}{rules}</style><body>{content}</body>"));let p=build_viewport_with_fonts(&d,600,480,zoom,&HashMap::new(),&HashMap::new(),None,fonts);(d,p)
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


#[test]
fn empty_leaf_edges_horizontal_padding_border_and_margins_activate_lines(){
 for zoom in [1.0,2.0] {for edges in ["padding-left:6px","padding-right:6px","border-left:2px solid red","border-right:2px solid red","margin-left:4px","margin-right:-4px","margin-left:4px;margin-right:-4px"] {
  let(d,p)=empty_leaf_page("<div id=box><span id=leaf></span></div>b",&format!("#leaf{{{edges}}}"),zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z,"{edges}/{zoom}");assert_eq!(p.runs.len(),2);assert!(p.runs[0].text.is_empty());assert_eq!(p.runs[0].width(),0);assert_eq!(p.runs[1].y,81*z);
 }}
}
#[test]
fn empty_leaf_edges_background_and_vertical_only_stay_phantom(){
 for edges in ["background:red","padding-top:6px;padding-bottom:6px;background:red","border-top:2px solid red;border-bottom:2px solid red","margin-top:10px;margin-bottom:10px"] {
  let(d,p)=empty_leaf_page("<div id=box><span id=leaf></span></div>b",&format!("#leaf{{{edges}}}"),1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),0,"{edges}");assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,1);assert!(!p.items.iter().any(|item|matches!(item,PaintItem::Rect{color:0xff0000,..})));
 }
}
#[test]
fn empty_leaf_edges_background_border_fragment_and_padding_link_hits(){
 for zoom in [1.0,2.0] {
  let(d,p)=empty_leaf_page("<div id=box><a id=leaf href='empty-edges-destination'></a></div>","#leaf{padding:3px 6px;border:2px solid red;background:blue}",zoom,&Book::empty());let z=zoom as i32;let leaf=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("leaf")).unwrap();assert_eq!(empty_leaf_height(&d,&p,"box"),80*z);assert_eq!(p.runs.len(),1);assert!(p.runs[0].text.is_empty());assert_eq!((p.runs[0].x,p.runs[0].y,p.runs[0].width()),(8*z,31*z,0));assert!(p.items.iter().any(|item|matches!(item,PaintItem::Rect{node,x,y,width,height,color,..}if *node==leaf&&*x==0&&*y==26*z&&*width==16*z&&*height==28*z&&*color==0x0000ff)));assert_eq!(p.link_at(z,32*z),Some("empty-edges-destination"));assert_eq!(p.link_at(17*z,32*z),None);
 }
}
#[test]
fn empty_leaf_edges_neighbor_positions_and_baselines_keep_zero_advance(){
 let(d,p)=empty_leaf_page("<div id=box>a<span id=leaf></span>b</div>","#leaf{padding:0 6px}",1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),80);assert_eq!(p.runs.len(),3);assert_eq!(p.runs.iter().map(|r|r.x).collect::<Vec<_>>(),vec![0,18,24]);assert_eq!(p.runs.iter().map(|r|r.width()).collect::<Vec<_>>(),vec![12,0,12]);assert!(p.runs.iter().all(|r|r.y==31));
}
#[test]
fn empty_leaf_edges_forced_lines_do_not_duplicate_strut_spacing(){
 let(_,p)=empty_leaf_page("<span id=leaf></span><br>a<br>b","#leaf{padding-left:6px}",1.0,&Book::empty());assert_eq!(p.runs.len(),3);assert_eq!(p.runs.iter().map(|r|r.y).collect::<Vec<_>>(),vec![31,81,101]);assert!(p.runs[0].text.is_empty());
}
#[test]
fn empty_leaf_edges_native_font_zero_glyph_fragment_and_zoom(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {let(d,p)=empty_leaf_page("<div id=box><span id=leaf></span>Ao</div>","#leaf{padding:0 6px;background:red}",zoom,&fonts);assert_eq!(empty_leaf_height(&d,&p,"box"),(80.0*zoom)as i32);assert_eq!(p.runs.len(),2);assert!(p.runs[0].text.is_empty());assert_eq!(p.runs[0].width(),0);assert_eq!(p.runs[1].x,(12.0*zoom)as i32);assert_eq!(p.runs[0].y+p.runs[0].ascent(),p.runs[1].y+p.runs[1].ascent());}
}


#[test]
fn empty_leaf_edges_markers_preserve_continuous_ascii_overflow(){
 for mode in ["normal","pre-line"] {for content in ["a<span id=leaf></span>b","a<span id=leaf></span><span id=leaf></span>b"] {for edges in ["padding-left:1px","margin-left:4px;margin-right:-4px"] {
  let(_,p)=empty_leaf_page(&format!("<div id=box>{content}</div>"),&format!("body{{white-space:{mode}}}#box{{width:20px}}#leaf{{{edges}}}"),1.0,&Book::empty());let text=p.runs.iter().filter(|r|!r.text.is_empty()).collect::<Vec<_>>();assert_eq!(text.len(),2);assert_eq!(text[0].y,text[1].y,"{mode}/{content}/{edges}");assert!(text[1].x+text[1].width()>20);
 }}}
}
#[test]
fn empty_leaf_edges_marker_only_prefix_does_not_wrap_first_word(){
 for mode in ["normal","pre-line"] {for word in ["ab","é中","!?ab"] {
  let(_,p)=empty_leaf_page(&format!("<div id=box><span id=leaf></span>{word}</div>"),&format!("body{{white-space:{mode}}}#box{{width:20px}}#leaf{{padding-left:1px}}"),1.0,&Book::empty());let text=p.runs.iter().find(|r|!r.text.is_empty()).unwrap();assert_eq!(text.y,p.runs[0].y,"{mode}/{word}");assert_eq!(text.x,1);if word=="ab" {assert!(text.x+text.width()>20);}else{assert_eq!(text.width(),if word=="!?ab" {24}else{12});let parts=p.runs.iter().filter(|r|!r.text.is_empty()).collect::<Vec<_>>();assert!(parts.len()>1);assert!(parts[1].y>text.y);assert_eq!(parts.iter().map(|r|r.text.as_str()).collect::<String>(),word);}
 }}
}
#[test]
fn empty_leaf_edges_markers_keep_real_space_break_and_atomic_opportunities(){
 for (content,mode) in [("a<span id=leaf></span> b","normal"),("a <span id=leaf></span>b","pre-line"),("a<br><span id=leaf></span>b","normal"),("a<span style='display:inline-block'>q</span><span id=leaf></span>b","normal"),("a\t<span id=leaf style='white-space:normal'></span>b","pre-wrap")] {
  let(_,p)=empty_leaf_page(&format!("<div id=box>{content}</div>"),&format!("body{{white-space:{mode}}}#box{{width:20px}}#leaf{{padding-left:1px}}"),1.0,&Book::empty());let a=p.runs.iter().find(|r|r.text=="a").unwrap();let b=p.runs.iter().find(|r|r.text=="b").unwrap();assert!(b.y>a.y,"{mode}/{content}");
 }
}


#[test]
fn empty_leaf_edges_preserve_no_atom_strut_before_leading_space_overflow(){
 for mode in ["normal","pre-line"] {let(d,p)=empty_leaf_page("<div id=box><span id=leaf></span> ab</div>",&format!("body{{white-space:{mode}}}#box{{width:20px}}"),1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),80);assert_eq!(p.runs.len(),1);assert_eq!((p.runs[0].x,p.runs[0].y,p.runs[0].width()),(0,31,24));}
}

#[test]
fn empty_subtree_strut_parent_before_after_and_nested_empty_children(){
 for zoom in [1.0,2.0] {for text in ["<span id=leaf><i style='line-height:10px'></i></span>a","a<span id=leaf><i style='line-height:10px'></i></span>","<span id=leaf><em style='line-height:10px'><i></i></em><!--empty--></span>a"] {
  let(d,p)=empty_leaf_page(&format!("<div id=box>{text}</div>b"),"",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z);assert_eq!(p.runs.len(),2);assert_eq!((p.runs[0].y,p.runs[1].y),(31*z,81*z));assert_eq!(p.runs[0].width(),12*z);
 }}
}
#[test]
fn empty_subtree_strut_forced_empty_line_and_reset(){
 for zoom in [1.0,2.0] {let(_,p)=empty_leaf_page("<span id=leaf><i style='line-height:10px'></i></span><br>a<br>b","",zoom,&Book::empty());let z=zoom as i32;assert_eq!(p.runs.len(),2);assert_eq!((p.runs[0].y,p.runs[1].y),(81*z,101*z));}
}
#[test]
fn empty_subtree_strut_native_baseline_and_link(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {let(d,p)=empty_leaf_page("<div id=box><span id=leaf><i style='line-height:10px'></i></span><a href='empty-subtree-destination'>Ao</a></div>","",zoom,&fonts);let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0*zoom).unwrap();let(a,b)=font.metrics();let used=(80.0*zoom)as i32;let above=a+(used-a-b).div_euclid(2);assert_eq!(empty_leaf_height(&d,&p,"box"),used);assert_eq!(p.runs.len(),1);let run=&p.runs[0];assert_eq!(run.y+run.ascent(),above);assert_eq!(run.width(),font.shape("Ao").width());assert_eq!(p.link_at(run.x+1,run.y+1),Some("empty-subtree-destination"));}
}

#[test]
fn empty_subtree_strut_phantom_and_horizontal_edge_activation(){
 for zoom in [1.0,2.0] {for edges in ["","padding-top:6px","padding-left:6px"] {
  let(d,p)=empty_leaf_page("<div id=box><span id=leaf><i style='line-height:10px'></i></span></div>b",&format!("#leaf{{{edges}}}"),zoom,&Book::empty());let z=zoom as i32;
  if edges=="padding-left:6px" {assert_eq!(empty_leaf_height(&d,&p,"box"),80*z);assert_eq!(p.runs.len(),2);assert!(p.runs[0].text.is_empty());assert_eq!(p.runs[1].y,81*z);}
  else {assert_eq!(empty_leaf_height(&d,&p,"box"),0);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,z);}
 }}
}
#[test]
fn empty_subtree_strut_real_hidden_and_atomic_children_do_not_prove_empty(){
 for child in ["<i style='line-height:10px'>q</i>","<i style='display:none'></i>","<i style='display:inline-block;line-height:10px'></i>","<i hidden=until-found style='line-height:10px'>q</i>","<i hidden=until-found style='line-height:10px'></i>","<details style='display:inline;line-height:10px'><summary style='line-height:10px;list-style:none'></summary>q</details>"] {
  let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf><em style='line-height:10px'></em>{child}</span>a</div>"),"",1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),if child=="<i style='line-height:10px'>q</i>" || child.contains("display:inline-block"){80}else{20},"{child}");
 }
}
#[test]
fn empty_subtree_strut_refused_descendant_cannot_reuse_completed_sibling(){
 // Build a deep DOM from shallow parsed siblings so the HTML parser's own
 // nesting guard does not consume the trailing witness. The parent reaches
 // the last admitted layout depth, with its inline child refused.
 for refused in [false,true] {for child in ["<i></i>","<!--refused-->",""] {
 let mut d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:20px}}span,em,i{{line-height:10px}}#leaf{{line-height:80px}}</style><body><em></em>{}<span id=leaf>{child}</span>a</body>","<span></span>".repeat(LEVELS)));
 let body=(0..d.nodes.len()).find(|&n|matches!(&d.nodes[n].kind,NodeKind::Element{tag,..}if tag=="body")).unwrap();let children=d.nodes[body].children.clone();
 let mut stack=vec![(0,0)];let mut body_depth=None;
 while let Some((n,depth))=stack.pop(){if n==body{body_depth=Some(depth);break;}for &c in &d.nodes[n].children{stack.push((c,depth+1));}}
 let count=LEVELS-body_depth.unwrap()-if refused{1}else{2};
 let wrappers=&children[1..1+count];let leaf=children[1+LEVELS];
 assert_eq!(d.attr(leaf,"id"),Some("leaf"));
 if child.is_empty(){let n=d.nodes.len();d.nodes.push(crate::html::Node{kind:NodeKind::Text("".into()),namespace:crate::html::Namespace::None,children:Vec::new()});d.nodes[leaf].children.push(n);}
 for pair in wrappers.windows(2){d.nodes[pair[0]].children=vec![pair[1]];}
 d.nodes[*wrappers.last().unwrap()].children=vec![leaf];
 d.nodes[body].children=vec![children[0],wrappers[0],*children.last().unwrap()];
 let p=depth::tests::with_levels(LEVELS,||build_viewport(&d,600,480,1.0,&HashMap::new(),&HashMap::new()));assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].text,"a");assert_eq!(p.runs[0].y,if refused{1}else{31},"{refused}/{child}");
 }}}

#[test]
fn collapsed_inline_strut_spaces_tabs_and_nested_boxes(){
 for zoom in [1.0,2.0] {for mode in ["normal","nowrap","pre-line"] {for space in [" ","\t"," \t "] {for text in [format!("<span id=leaf>{space}</span>a"),format!("a<span id=leaf>{space}</span>"),format!("<span id=leaf><i style='line-height:10px'>{space}</i></span>a")] {
  let(d,p)=empty_leaf_page(&format!("<div id=box>{text}</div>b"),&format!("body{{white-space:{mode}}}"),zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z,"{mode}/{text}");assert_eq!(p.runs.len(),2);assert_eq!((p.runs[0].y,p.runs[1].y),(31*z,81*z));assert_eq!(p.runs[0].width(),12*z);
 }}}}
}
#[test]
fn collapsed_inline_strut_normal_segment_break_and_forced_reset(){
 for zoom in [1.0,2.0] {for space in ["\n","\r\n"," \n\t "] {let(_,p)=empty_leaf_page(&format!("<span id=leaf>{space}</span><br>a<br>b"),"",zoom,&Book::empty());let z=zoom as i32;assert_eq!(p.runs.len(),2);assert_eq!((p.runs[0].y,p.runs[1].y),(81*z,101*z));}}
}
#[test]
fn collapsed_inline_strut_native_baseline_and_link(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {let(d,p)=empty_leaf_page("<div id=box><span id=leaf> </span><a href='collapsed-strut-destination'>Ao</a></div>","",zoom,&fonts);let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0*zoom).unwrap();let(a,b)=font.metrics();let used=(80.0*zoom)as i32;let above=a+(used-a-b).div_euclid(2);assert_eq!(empty_leaf_height(&d,&p,"box"),used);assert_eq!(p.runs.len(),1);let run=&p.runs[0];assert_eq!(run.y+run.ascent(),above);assert_eq!(run.width(),font.shape("Ao").width());assert_eq!(p.link_at(run.x+1,run.y+1),Some("collapsed-strut-destination"));}
}

#[test]
fn collapsed_inline_strut_phantom_and_edge_activation(){
 for zoom in [1.0,2.0] {for nested in [false,true] {for edges in ["","padding-top:6px","padding-left:6px"] {
  let child=if nested{"<i style='line-height:10px'> \t </i>"}else{" \t "};
  let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf>{child}</span></div>b"),&format!("#leaf{{{edges}}}"),zoom,&Book::empty());let z=zoom as i32;
  if edges=="padding-left:6px" {assert_eq!(empty_leaf_height(&d,&p,"box"),80*z);assert_eq!(p.runs.len(),2);assert!(p.runs[0].text.is_empty());assert_eq!(p.runs[1].y,81*z);}
  else {assert_eq!(empty_leaf_height(&d,&p,"box"),0);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,z);}
 }}}
}
#[test]
fn collapsed_inline_strut_preserved_forced_real_and_suppressed_controls(){
 for child in ["<i style='white-space:pre;line-height:10px'> </i>","<i style='white-space:pre-wrap;line-height:10px'> </i>","<i style='white-space:break-spaces;line-height:10px'> </i>","<i style='white-space:pre-line;line-height:10px'>\n</i>","<i style='line-height:10px'>q</i>","<i style='display:none'> </i>","<i hidden=until-found style='line-height:10px'> </i>"] {
  let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf>{child}</span>a</div>"),"",1.0,&Book::empty());
  assert_eq!(empty_leaf_height(&d,&p,"box"),if child.contains("pre-line"){100}else if child.contains("white-space:") || child=="<i style='line-height:10px'>q</i>"{80}else{20},"{child}");
 }
}
#[test]
fn collapsed_inline_strut_refused_whitespace_cannot_reuse_sibling(){
 for refused in [false,true] {
 let mut d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:20px}}span,em,i{{line-height:10px}}#leaf{{line-height:80px}}</style><body><em> </em>{}<span id=leaf> </span>a</body>","<span></span>".repeat(LEVELS)));
 let body=(0..d.nodes.len()).find(|&n|matches!(&d.nodes[n].kind,NodeKind::Element{tag,..}if tag=="body")).unwrap();let children=d.nodes[body].children.clone();
 let mut stack=vec![(0,0)];let mut body_depth=None;
 while let Some((n,depth))=stack.pop(){if n==body{body_depth=Some(depth);break;}for &c in &d.nodes[n].children{stack.push((c,depth+1));}}
 let count=LEVELS-body_depth.unwrap()-if refused{1}else{2};let wrappers=&children[1..1+count];let leaf=children[1+LEVELS];assert_eq!(d.attr(leaf,"id"),Some("leaf"));
 for pair in wrappers.windows(2){d.nodes[pair[0]].children=vec![pair[1]];}
 d.nodes[*wrappers.last().unwrap()].children=vec![leaf];d.nodes[body].children=vec![children[0],wrappers[0],*children.last().unwrap()];
 let p=depth::tests::with_levels(LEVELS,||build_viewport(&d,600,480,1.0,&HashMap::new(),&HashMap::new()));assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].text,"a");assert_eq!(p.runs[0].y,if refused{1}else{31},"{refused}");
 }
}

#[test]
fn occupied_inline_strut_nested_glyphs_and_preserved_space(){
 for zoom in [1.0,2.0] {for child in ["<i style='line-height:10px'>q</i>","<em style='line-height:10px'><i>q</i></em>","<i style='white-space:pre;line-height:10px'> </i>","<i style='white-space:pre-wrap;line-height:10px'> </i>"] {
  let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf>{child}</span>a</div>b"),"",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z,"{child}");assert_eq!(p.runs.last().unwrap().y,81*z);assert_eq!(p.runs[0].y+p.runs[0].ascent(),p.runs[1].y+p.runs[1].ascent());
 }}
}
#[test]
fn occupied_inline_strut_nested_native_baseline_link(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {let(d,p)=empty_leaf_page("<div id=box><span id=leaf><a href='occupied-strut-destination' style='line-height:10px'>Ao</a></span></div>","",zoom,&fonts);let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0*zoom).unwrap();let(a,b)=font.metrics();let used=(80.0*zoom)as i32;let above=a+(used-a-b).div_euclid(2);assert_eq!(empty_leaf_height(&d,&p,"box"),used);assert_eq!(p.runs.len(),1);let run=&p.runs[0];assert_eq!(run.y+run.ascent(),above);assert_eq!(run.width(),font.shape("Ao").width());assert_eq!(p.link_at(run.x+1,run.y+1),Some("occupied-strut-destination"));}
}
#[test]
fn occupied_inline_strut_sibling_reset(){
 let(d,p)=empty_leaf_page("<div id=box><span id=leaf><i style='line-height:10px'>q</i></span></div>a<br>b","",1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),80);assert_eq!(p.runs.iter().map(|r|r.y).collect::<Vec<_>>(),vec![31,81,101]);
}

#[test]
fn occupied_inline_strut_forced_wrapped_and_zero_height_boundaries(){
 for (content,rules) in [("<i style='line-height:10px'>q<br>q</i>",""),("<i style='line-height:10px'>q q</i>","#box{width:12px}"),("<i style='line-height:10px'>q</i>","body{line-height:0}"),("<i style='white-space:pre-line;line-height:0'>\nq</i>","body{line-height:0}")] {
  let text=format!("<div id=box><span id=leaf>{content}</span></div>");let(d,p)=empty_leaf_page(&text,rules,1.0,&Book::empty());let(rd,rp)=empty_leaf_page(&text,&format!("{rules}#leaf{{line-height:10px}}"),1.0,&Book::empty());if content=="<i style='line-height:10px'>q</i>" && rules=="body{line-height:0}" {assert_eq!(empty_leaf_height(&d,&p,"box"),80);assert_eq!(p.runs[0].y,31);assert_eq!(empty_leaf_height(&rd,&rp,"box"),10);}else{assert_eq!(empty_leaf_height(&d,&p,"box"),160,"{content}/{rules}");assert_eq!(empty_leaf_height(&rd,&rp,"box"),if rules=="body{line-height:0}"{20}else{40});assert_eq!(p.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>(),rp.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>());if p.runs.len()==2{assert_eq!(p.runs[1].y-p.runs[0].y,80);}else{assert_eq!((p.runs[0].y,rp.runs[0].y),(111,6));}}
 }
}
#[test]
fn occupied_inline_strut_edges_do_not_add_empty_marker(){
 for zoom in [1.0,2.0] {for edges in ["padding-left:6px","border-left:6px solid red","margin-left:6px"] {
  let(d,p)=empty_leaf_page("<div id=box><span id=leaf><i style='line-height:10px'>q</i></span>a</div>",&format!("#leaf{{{edges}}}"),zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z);assert_eq!(p.runs.len(),2);assert!(p.runs.iter().all(|r|!r.text.is_empty()));assert_eq!(p.runs[0].x,6*z);assert_eq!(p.runs[0].y+p.runs[0].ascent(),p.runs[1].y+p.runs[1].ascent());
 }}
}
#[test]
fn occupied_inline_strut_hidden_output_and_parent_font_controls(){
 for child in ["<i style='display:none'>q</i>","<i hidden=until-found>q</i>","<i style='line-height:10px'></i>"] {
  let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf>{child}</span></div>a"),"",1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),0);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,1);
 }
 let(d,p)=empty_leaf_page("<div id=box><span id=leaf><i style='line-height:100px'>q</i></span></div>","",1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),100);
}

#[test]
fn zero_minimum_inline_strut_ordinary_nested_text(){
 for zoom in [1.0,2.0] {for mode in ["normal","nowrap","pre-line"] {for child in ["<i style='line-height:10px'>q</i>","<em style='line-height:10px'><i>q</i></em>","<i style='line-height:10px'> q </i>"] {
  let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf>{child}</span></div>"),&format!("body{{line-height:0;white-space:{mode}}}"),zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z,"{mode}/{child}");assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,31*z);
 }}}
}
#[test]
fn zero_minimum_inline_strut_native_baseline_link(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {let(d,p)=empty_leaf_page("<div id=box><span id=leaf><a href='zero-minimum-strut-destination' style='line-height:10px'>Ao</a></span></div>","body{line-height:0}",zoom,&fonts);let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0*zoom).unwrap();let(a,b)=font.metrics();let used=(80.0*zoom)as i32;let above=a+(used-a-b).div_euclid(2);assert_eq!(empty_leaf_height(&d,&p,"box"),used);assert_eq!(p.runs.len(),1);let run=&p.runs[0];assert_eq!(run.y+run.ascent(),above);assert_eq!(run.width(),font.shape("Ao").width());assert_eq!(p.link_at(run.x+1,run.y+1),Some("zero-minimum-strut-destination"));}
}
#[test]
fn zero_minimum_inline_strut_forced_sibling_reset(){
 for zoom in [1.0,2.0] {let(d,p)=empty_leaf_page("<div id=box><span id=leaf><i style='line-height:10px'>q</i></span><br><span style='line-height:20px'>a</span></div>","body{line-height:0}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),100*z);assert_eq!(p.runs.iter().map(|r|r.y).collect::<Vec<_>>(),vec![31*z,81*z]);}
}

#[test]
fn zero_minimum_inline_strut_zero_height_forced_breaks_retain_ancestor(){
 for child in ["<i style='white-space:pre-line;line-height:0'>\nq</i>","<i style='line-height:0'><br>q</i>","<em style='line-height:0'><i style='white-space:pre-line'>\r\nq</i></em>"] {
  let text=format!("<div id=box><span id=leaf>{child}</span></div>");let(d,p)=empty_leaf_page(&text,"body{line-height:0}",1.0,&Book::empty());let(rd,rp)=empty_leaf_page(&text,"body{line-height:0}#leaf{line-height:10px}",1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),160);assert_eq!(empty_leaf_height(&rd,&rp,"box"),20);assert_eq!(p.runs.len(),1);assert_eq!((p.runs[0].y,rp.runs[0].y),(111,6));assert_eq!((p.runs[0].x,p.runs[0].width(),p.runs[0].text.as_str()),(rp.runs[0].x,rp.runs[0].width(),rp.runs[0].text.as_str()));
 }
}
#[test]
fn zero_minimum_inline_strut_preserved_hidden_and_wrapped_boundaries(){
 for child in ["<i style='white-space:pre;line-height:10px'> </i>","<i style='white-space:pre-wrap;line-height:10px'>q</i>","<i style='white-space:break-spaces;line-height:10px'>q</i>","<i style='line-height:10px'>q</i><em hidden=until-found style='line-height:10px'>q</em>","<i style='line-height:10px'>q</i><em style='display:none'>q</em>","<i style='line-height:10px'>q q</i>"] {
  let text=format!("<div id=box><span id=leaf>{child}</span></div>");let rules=if child.contains("q q"){"body{line-height:0}#box{width:12px}"}else{"body{line-height:0}"};let(d,p)=empty_leaf_page(&text,rules,1.0,&Book::empty());let(rd,rp)=empty_leaf_page(&text,&format!("{rules}#leaf{{line-height:10px}}"),1.0,&Book::empty());if child.contains("white-space:") {assert_eq!(empty_leaf_height(&d,&p,"box"),80);assert!(p.runs.iter().all(|r|r.y==31));assert_eq!(empty_leaf_height(&rd,&rp,"box"),10);assert_eq!(p.runs.iter().map(|r|r.text.as_str()).collect::<String>(),rp.runs.iter().map(|r|r.text.as_str()).collect::<String>());}else{let wrapped=child.contains("q q");assert_eq!(empty_leaf_height(&d,&p,"box"),if wrapped{160}else{80});assert_eq!(empty_leaf_height(&rd,&rp,"box"),if wrapped{20}else{10});assert_eq!(p.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>(),rp.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>());assert_eq!(p.runs[0].y,31);if wrapped{assert_eq!(p.runs.last().unwrap().y,111);}}
 }
}
#[test]
fn zero_minimum_inline_strut_refused_text_cannot_reuse_completed_sibling(){
 for refused in [false,true] {
 let mut d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:0}}span,em,i{{line-height:10px}}#leaf{{line-height:80px}}</style><body><em style='line-height:0'> </em>{}<span id=leaf>q</span>a</body>","<span></span>".repeat(LEVELS)));
 let body=(0..d.nodes.len()).find(|&n|matches!(&d.nodes[n].kind,NodeKind::Element{tag,..}if tag=="body")).unwrap();let children=d.nodes[body].children.clone();let mut stack=vec![(0,0)];let mut body_depth=None;
 while let Some((n,depth))=stack.pop(){if n==body{body_depth=Some(depth);break;}for &c in &d.nodes[n].children{stack.push((c,depth+1));}}
 let count=LEVELS-body_depth.unwrap()-if refused{1}else{2};let wrappers=&children[1..1+count];let leaf=children[1+LEVELS];assert_eq!(d.attr(leaf,"id"),Some("leaf"));
 for pair in wrappers.windows(2){d.nodes[pair[0]].children=vec![pair[1]];}
 d.nodes[*wrappers.last().unwrap()].children=vec![leaf];d.nodes[body].children=vec![children[0],wrappers[0],*children.last().unwrap()];
 let p=depth::tests::with_levels(LEVELS,||build_viewport(&d,600,480,1.0,&HashMap::new(),&HashMap::new()));assert_eq!(p.runs.len(),if refused{1}else{2});assert_eq!(p.runs.last().unwrap().text,"a");assert_eq!(p.runs.last().unwrap().y,if refused{-9}else{31},"{refused}");
 }
}

#[test]
fn preserved_zero_inline_strut_spaces_tabs_and_nested_text(){
 for zoom in [1.0,2.0] {for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for text in ["q"," ","\t","q\tq"] {
  let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf><em style='line-height:10px'><i style='white-space:{mode}'>{text}</i></em></span></div>"),"body{line-height:0;tab-size:40px}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z,"{mode}/{text}");assert_eq!(p.runs.iter().map(|r|r.text.as_str()).collect::<String>(),text);assert!(p.runs.iter().all(|r|r.y==31*z));
 }}}
}
#[test]
fn preserved_zero_inline_strut_native_unicode_baseline_link(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf><a href='preserved-zero-strut-destination' style='line-height:10px;white-space:{mode}'>AVé\t😀o</a></span></div>"),"body{line-height:0;tab-size:40px}",zoom,&fonts);let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0*zoom).unwrap();let(a,b)=font.metrics();let used=(80.0*zoom)as i32;let above=a+(used-a-b).div_euclid(2);assert_eq!(empty_leaf_height(&d,&p,"box"),used);assert_eq!(p.runs.iter().map(|r|r.text.as_str()).collect::<String>(),"AVé\t😀o");assert!(p.runs.iter().all(|r|r.y+r.ascent()==above));let run=&p.runs[0];assert_eq!(run.width(),font.shape("AVé").width());assert_eq!(p.link_at(run.x+1,run.y+1),Some("preserved-zero-strut-destination"));}}
}
#[test]
fn preserved_zero_inline_strut_forced_sibling_reset(){
 for zoom in [1.0,2.0] {for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf><i style='line-height:10px;white-space:{mode}'>q\tq</i></span><br><span style='line-height:20px'>a</span></div>"),"body{line-height:0;tab-size:40px}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),100*z);assert_eq!(p.runs[0].y,31*z);assert_eq!(p.runs.last().unwrap().y,81*z);}}
}

#[test]
fn preserved_zero_inline_strut_zero_height_cr_lf_crlf_retain_ancestor(){
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {for newline in ["\n","\r","\r\n"] {
  let text=format!("<div id=box><span id=leaf><em style='line-height:0'><i style='white-space:{mode}'>{newline}q</i></em></span></div>");let(d,p)=empty_leaf_page(&text,"body{line-height:0}",1.0,&Book::empty());let(rd,rp)=empty_leaf_page(&text,"body{line-height:0}#leaf{line-height:10px}",1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),160);assert_eq!(empty_leaf_height(&rd,&rp,"box"),20);assert_eq!(p.runs.len(),1);assert_eq!((p.runs[0].y,rp.runs[0].y),(111,6));assert_eq!((p.runs[0].x,p.runs[0].width(),p.runs[0].text.as_str()),(rp.runs[0].x,rp.runs[0].width(),rp.runs[0].text.as_str()));
 }}
}
#[test]
fn preserved_zero_inline_strut_wrapped_hidden_and_zero_tab_controls(){
 for mode in ["pre-wrap","break-spaces"] {for text in ["q q","é é"] {
  let text=format!("<div id=box><span id=leaf><i style='white-space:{mode};line-height:10px'>{text}</i></span></div>");let rules="body{line-height:0}#box{width:12px}";let(d,p)=empty_leaf_page(&text,rules,1.0,&Book::empty());let(rd,rp)=empty_leaf_page(&text,&format!("{rules}#leaf{{line-height:10px}}"),1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),160,"{mode}/{text}");assert_eq!(empty_leaf_height(&rd,&rp,"box"),20);assert_eq!(p.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>(),rp.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>());assert!(p.runs.iter().all(|r|r.y==31||r.y==111));assert!(p.runs.iter().any(|r|r.y==111));
 }}
 // Two letters have no break opportunity between them, so they overflow one line.
 for mode in ["pre-wrap","break-spaces"] {
  let text=format!("<div id=box><span id=leaf><i style='white-space:{mode};line-height:10px'>éé</i></span></div>");let rules="body{line-height:0}#box{width:12px}";let(d,p)=empty_leaf_page(&text,rules,1.0,&Book::empty());let(rd,rp)=empty_leaf_page(&text,&format!("{rules}#leaf{{line-height:10px}}"),1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),80);assert_eq!(empty_leaf_height(&rd,&rp,"box"),10);assert_eq!(p.runs.iter().map(|r|r.text.as_str()).collect::<String>(),"éé");assert!(p.runs.iter().all(|r|r.y==31));
 }
 for child in ["<em hidden=until-found style='line-height:10px'>q</em>","<em style='display:none;line-height:10px'>q</em>"] {let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf><i style='white-space:pre;line-height:10px'>q</i>{child}</span></div>"),"body{line-height:0}",1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),80);}
 for mode in ["pre","pre-wrap","break-spaces","break-spaces nowrap"] {let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf><i style='white-space:{mode};line-height:10px'>\t</i></span></div>"),"body{line-height:0;tab-size:0}",1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),80);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].text,"\t");assert_eq!(p.runs[0].width(),0);}
}
#[test]
fn preserved_zero_inline_strut_refused_text_cannot_reuse_completed_sibling(){
 for refused in [false,true] {
 let mut d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:0}}span,em,i{{line-height:10px}}#leaf{{line-height:80px}}</style><body><em style='line-height:0'> </em>{}<span id=leaf><i style='white-space:pre;line-height:10px'>q</i></span>a</body>","<span></span>".repeat(LEVELS)));
 let body=(0..d.nodes.len()).find(|&n|matches!(&d.nodes[n].kind,NodeKind::Element{tag,..}if tag=="body")).unwrap();let children=d.nodes[body].children.clone();let mut stack=vec![(0,0)];let mut body_depth=None;
 while let Some((n,depth))=stack.pop(){if n==body{body_depth=Some(depth);break;}for &c in &d.nodes[n].children{stack.push((c,depth+1));}}
 let count=LEVELS-body_depth.unwrap()-if refused{2}else{3};let wrappers=&children[1..1+count];let leaf=children[1+LEVELS];assert_eq!(d.attr(leaf,"id"),Some("leaf"));
 for pair in wrappers.windows(2){d.nodes[pair[0]].children=vec![pair[1]];}
 d.nodes[*wrappers.last().unwrap()].children=vec![leaf];d.nodes[body].children=vec![children[0],wrappers[0],*children.last().unwrap()];
 let p=depth::tests::with_levels(LEVELS,||build_viewport(&d,600,480,1.0,&HashMap::new(),&HashMap::new()));assert_eq!(p.runs.len(),if refused{1}else{2});assert_eq!(p.runs.last().unwrap().text,"a");assert_eq!(p.runs.last().unwrap().y,if refused{-9}else{31},"{refused}");
 }
}

#[test]
fn atomic_zero_inline_strut_empty_nested_boxes(){
 for zoom in [1.0,2.0] {for nesting in [false,true] {for display in ["inline-block","inline-flex"] {
  let atom=format!("<i id=atom style='display:{display};width:10px;height:10px;line-height:10px'></i>");let child=if nesting{format!("<em style='line-height:10px'>{atom}</em>")}else{atom};
  let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf>{child}</span></div>a"),"body{line-height:0}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z,"{nesting}/{display}");assert_eq!(empty_leaf_height(&d,&p,"atom"),10*z);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,71*z);
 }}}
}
#[test]
fn atomic_zero_inline_strut_empty_edges_and_margins(){
 for zoom in [1.0,2.0] {for edges in ["padding:2px","border:2px solid red","margin:2px"] {
  let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf><i id=atom style='display:inline-block;width:10px;height:10px;line-height:10px;{edges}'></i></span></div>"),"body{line-height:0}",zoom,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),80*zoom as i32,"{edges}");assert!(p.runs.is_empty());assert!(empty_leaf_height(&d,&p,"atom")>=10*zoom as i32);
 }}
}
#[test]
fn atomic_zero_inline_strut_fresh_forced_sibling(){
 for zoom in [1.0,2.0] {let(d,p)=empty_leaf_page("<div id=box><span id=leaf><i style='display:inline-block;width:10px;height:10px;line-height:10px'></i></span><br><span style='line-height:20px'>a</span></div>","body{line-height:0}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),100*z);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,81*z);}
}

#[test]
fn atomic_zero_inline_strut_nonempty_and_suppressed_boundaries(){
 for child in ["<i style='display:inline-block;width:10px;height:10px;line-height:10px'>q</i>","<i style='display:inline-block;width:10px;height:10px;line-height:10px'><!--child--></i>","<i style='display:none;width:10px;height:10px'></i>","<i hidden=until-found style='display:inline-block;width:10px;height:10px;line-height:10px'></i>"] {
  let html=format!("<div id=box><span id=leaf>{child}</span></div>a");let(d,p)=empty_leaf_page(&html,"body{line-height:0}",1.0,&Book::empty());let(rd,rp)=empty_leaf_page(&html,"body{line-height:0}#leaf{line-height:10px}",1.0,&Book::empty());if child.contains("<!--child-->") || child.contains(">q</i>"){assert_eq!(empty_leaf_height(&d,&p,"box"),80);assert_eq!(empty_leaf_height(&rd,&rp,"box"),10);assert_eq!((p.runs.last().unwrap().y,rp.runs.last().unwrap().y),(71,1));}else{assert_eq!(empty_leaf_height(&d,&p,"box"),empty_leaf_height(&rd,&rp,"box"),"{child}");assert_eq!(p.runs.iter().map(|r|(r.x,r.y,r.text.as_str())).collect::<Vec<_>>(),rp.runs.iter().map(|r|(r.x,r.y,r.text.as_str())).collect::<Vec<_>>());}
 }
}
#[test]
fn atomic_zero_inline_strut_wrapped_and_forced_boundaries(){
 for child in ["<i style='line-height:10px'>q</i><i style='display:inline-block;width:10px;height:10px;line-height:10px'></i>","<em style='line-height:0'><br></em><i style='display:inline-block;width:10px;height:10px;line-height:10px'></i>"] {
  let html=format!("<div id=box><span id=leaf>{child}</span></div>a");let rules="body{line-height:0}#box{width:12px}";let(d,p)=empty_leaf_page(&html,rules,1.0,&Book::empty());let(rd,rp)=empty_leaf_page(&html,&format!("{rules}#leaf{{line-height:10px}}"),1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),160,"{child}");assert_eq!(empty_leaf_height(&rd,&rp,"box"),20);assert_eq!(p.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>(),rp.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>());assert_eq!(p.runs.last().unwrap().y-rp.runs.last().unwrap().y,140);
 }
}
#[test]
fn atomic_zero_inline_strut_refused_box_cannot_reuse_sibling(){
 for refused in [false,true] {
  let mut d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:0}}span,em,i{{line-height:10px}}#leaf{{line-height:80px}}</style><body><em style='line-height:0'> </em>{}<span id=leaf><i style='display:inline-block;width:10px;height:10px;line-height:10px'></i></span>a</body>","<span></span>".repeat(LEVELS)));
  let body=(0..d.nodes.len()).find(|&n|matches!(&d.nodes[n].kind,NodeKind::Element{tag,..}if tag=="body")).unwrap();let children=d.nodes[body].children.clone();let mut stack=vec![(0,0)];let mut body_depth=None;
  while let Some((n,depth))=stack.pop(){if n==body{body_depth=Some(depth);break;}for &c in &d.nodes[n].children{stack.push((c,depth+1));}}
  let count=LEVELS-body_depth.unwrap()-if refused{1}else{2};let wrappers=&children[1..1+count];let leaf=children[1+LEVELS];assert_eq!(d.attr(leaf,"id"),Some("leaf"));
  for pair in wrappers.windows(2){d.nodes[pair[0]].children=vec![pair[1]];}
  d.nodes[*wrappers.last().unwrap()].children=vec![leaf];d.nodes[body].children=vec![children[0],wrappers[0],*children.last().unwrap()];
  let p=depth::tests::with_levels(LEVELS,||build_viewport(&d,600,480,1.0,&HashMap::new(),&HashMap::new()));assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].text,"a");if refused{assert_eq!(p.runs[0].y,-9);}else{assert!(p.runs[0].y>0);}
 }
}

#[test]
fn image_zero_inline_strut_nested_dimensions_and_zoom(){
 for zoom in [1.0,2.0] {for nested in [false,true] {
  let image="<img id=image width=10 height=10>";let child=if nested{format!("<em style='line-height:10px'>{image}</em>")}else{image.into()};let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf>{child}</span></div>a"),"body{line-height:0}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z);assert_eq!(empty_leaf_height(&d,&p,"image"),10*z);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,71*z);
 }}
}
#[test]
fn image_zero_inline_strut_edges_margins_and_link(){
 for zoom in [1.0,2.0] {for edges in ["padding:2px","border:2px solid red","margin:2px"] {
  let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf><a href='image-strut-destination' style='line-height:10px'><img id=image width=10 height=10 style='{edges}'></a></span></div>"),"body{line-height:0}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z,"{edges}");assert!(p.runs.is_empty());let node=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("image")).unwrap();let item=p.items.iter().find_map(|item|match item{PaintItem::Image{node:n,x,y,width,height,..}if *n==node=>Some((*x,*y,*width,*height)),_=>None}).unwrap();assert_eq!((item.2,item.3),(10*z,10*z));assert_eq!(p.link_at(item.0+1,item.1+1),Some("image-strut-destination"));
 }}
}
#[test]
fn image_zero_inline_strut_fresh_forced_sibling(){
 for zoom in [1.0,2.0] {let(d,p)=empty_leaf_page("<div id=box><span id=leaf><img width=10 height=10></span><br><span style='line-height:20px'>a</span></div>","body{line-height:0}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),100*z);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,81*z);}
}

#[test]
fn image_zero_inline_strut_unadmitted_and_block_boundaries(){
 for child in ["<img width=0 height=10>","<img width=10 height=0>","<img width=10 height=10 style='display:none'>","<img width=10 height=10 hidden=until-found>","<img width=10 height=10 style='display:block'>"] {
  let html=format!("<div id=box><span id=leaf>{child}</span></div>a");let(d,p)=empty_leaf_page(&html,"body{line-height:0}",1.0,&Book::empty());let(rd,rp)=empty_leaf_page(&html,"body{line-height:0}#leaf{line-height:10px}",1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),empty_leaf_height(&rd,&rp,"box"),"{child}");assert_eq!(p.runs.iter().map(|r|(r.x,r.y,r.text.as_str())).collect::<Vec<_>>(),rp.runs.iter().map(|r|(r.x,r.y,r.text.as_str())).collect::<Vec<_>>());
 }
 let(d,p)=empty_leaf_page("<div id=box><span id=leaf><img width=10 height=100></span></div>","body{line-height:0}",1.0,&Book::empty());// Bitmap 16px font: ascent14 + descent4, with 62px leading; descent is 4+31=35.
 assert_eq!(empty_leaf_height(&d,&p,"box"),135);
}
#[test]
fn image_zero_inline_strut_wrapped_and_forced_boundaries(){
 for child in ["<i style='line-height:10px'>q</i><img width=10 height=10>","<em style='line-height:0'><br></em><img width=10 height=10>"] {
  let html=format!("<div id=box><span id=leaf>{child}</span></div>a");let rules="body{line-height:0}#box{width:12px}";let(d,p)=empty_leaf_page(&html,rules,1.0,&Book::empty());let(rd,rp)=empty_leaf_page(&html,&format!("{rules}#leaf{{line-height:10px}}"),1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),160,"{child}");assert_eq!(empty_leaf_height(&rd,&rp,"box"),20);assert_eq!(p.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>(),rp.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>());assert_eq!(p.runs.last().unwrap().y-rp.runs.last().unwrap().y,140);
 }
}
#[test]
fn image_zero_inline_strut_refused_image_cannot_reuse_sibling(){
 for refused in [false,true] {
  let mut d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:0}}span,em{{line-height:10px}}#leaf{{line-height:80px}}</style><body><em style='line-height:0'> </em>{}<span id=leaf><img width=10 height=10></span>a</body>","<span></span>".repeat(LEVELS)));
  let body=(0..d.nodes.len()).find(|&n|matches!(&d.nodes[n].kind,NodeKind::Element{tag,..}if tag=="body")).unwrap();let children=d.nodes[body].children.clone();let mut stack=vec![(0,0)];let mut body_depth=None;
  while let Some((n,depth))=stack.pop(){if n==body{body_depth=Some(depth);break;}for &c in &d.nodes[n].children{stack.push((c,depth+1));}}
  let count=LEVELS-body_depth.unwrap()-if refused{1}else{2};let wrappers=&children[1..1+count];let leaf=children[1+LEVELS];assert_eq!(d.attr(leaf,"id"),Some("leaf"));
  for pair in wrappers.windows(2){d.nodes[pair[0]].children=vec![pair[1]];}
  d.nodes[*wrappers.last().unwrap()].children=vec![leaf];d.nodes[body].children=vec![children[0],wrappers[0],*children.last().unwrap()];
  let p=depth::tests::with_levels(LEVELS,||build_viewport(&d,600,480,1.0,&HashMap::new(),&HashMap::new()));assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].text,"a");if refused{assert_eq!(p.runs[0].y,-9);}else{assert!(p.runs[0].y>0);}
 }
}

#[test]
fn control_zero_inline_strut_kinds_nested_and_zoom(){
 for zoom in [1.0,2.0] {for control in ["<input id=control>","<input id=control type=checkbox>","<input id=control type=radio>","<button id=control>go</button>","<select id=control><option>a</option></select>","<textarea id=control></textarea>"] {for nested in [false,true] {
  let child=if nested{format!("<em style='line-height:10px'>{control}</em>")}else{control.into()};let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf>{child}</span></div>a"),"body{line-height:0}#control{width:10px;height:10px;margin:0;padding:0;border:0;line-height:10px}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z,"{control}/{nested}");assert_eq!(p.controls.len(),1);assert_eq!((p.controls[0].width,p.controls[0].height),(10*z,10*z));assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,71*z);
 }}}
}
#[test]
fn control_zero_inline_strut_margins_and_hits(){
 for zoom in [1.0,2.0] {for margin in [0,2] {
  let(d,p)=empty_leaf_page("<div id=box><span id=leaf><input id=control></span></div>",&format!("body{{line-height:0}}#control{{width:10px;height:10px;margin:{margin}px;line-height:10px}}"),zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z);assert!(p.runs.is_empty());let control=&p.controls[0];assert_eq!((control.width,control.height),(10*z,10*z));assert_eq!(p.control_at(control.x+1,control.y+1),Some(control.node));
 }}
}
#[test]
fn control_zero_inline_strut_fresh_forced_sibling(){
 for zoom in [1.0,2.0] {let(d,p)=empty_leaf_page("<div id=box><span id=leaf><input style='width:10px;height:10px;margin:0;line-height:10px'></span><br><span style='line-height:20px'>a</span></div>","body{line-height:0}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),100*z);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,81*z);}
}

#[test]
fn control_zero_inline_strut_unadmitted_block_and_loaded_image_boundaries(){
 for child in ["<input style='width:0;height:10px'>","<input style='width:10px;height:0'>","<input type=hidden>","<input style='display:none;width:10px;height:10px'>","<input hidden=until-found style='width:10px;height:10px'>","<input style='display:block;width:10px;height:10px'>"] {
  let html=format!("<div id=box><span id=leaf>{child}</span></div>a");let(d,p)=empty_leaf_page(&html,"body{line-height:0}",1.0,&Book::empty());let(rd,rp)=empty_leaf_page(&html,"body{line-height:0}#leaf{line-height:10px}",1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),empty_leaf_height(&rd,&rp,"box"),"{child}");assert_eq!(p.runs.iter().map(|r|(r.x,r.y,r.text.as_str())).collect::<Vec<_>>(),rp.runs.iter().map(|r|(r.x,r.y,r.text.as_str())).collect::<Vec<_>>());
 }
 for line in [10,80] {
  let d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:0}}#leaf{{line-height:{line}px}}input{{width:10px;height:10px;padding:0;border:0;margin:0}}</style><body><div id=box><span id=leaf><input type=image></span></div>a</body>"));let node=(0..d.nodes.len()).find(|&n|forms::kind(&d,n)==Some(Kind::Image)).unwrap();let images=HashMap::from([(node,(10,10))]);let p=build_viewport(&d,600,480,1.0,&HashMap::new(),&images);assert_eq!(p.controls.len(),1);assert!(p.controls[0].image.is_some());assert_eq!(empty_leaf_height(&d,&p,"box"),line);
 }
 let(d,p)=empty_leaf_page("<div id=box><span id=leaf><input style='width:10px;height:100px;margin:0'></span></div>","body{line-height:0}",1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),135);
}
#[test]
fn control_zero_inline_strut_wrapped_and_forced_boundaries(){
 for child in ["<i style='line-height:10px'>q</i><input style='width:10px;height:10px;margin:0'>","<em style='line-height:0'><br></em><input style='width:10px;height:10px;margin:0'>"] {
  let html=format!("<div id=box><span id=leaf>{child}</span></div>a");let rules="body{line-height:0}#box{width:12px}";let(d,p)=empty_leaf_page(&html,rules,1.0,&Book::empty());let(rd,rp)=empty_leaf_page(&html,&format!("{rules}#leaf{{line-height:10px}}"),1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),160,"{child}");assert_eq!(empty_leaf_height(&rd,&rp,"box"),20);assert_eq!(p.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>(),rp.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>());assert_eq!(p.runs.last().unwrap().y-rp.runs.last().unwrap().y,140);
 }
}
#[test]
fn control_zero_inline_strut_refused_control_cannot_reuse_sibling(){
 for refused in [false,true] {
  let mut d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:0}}span,em{{line-height:10px}}#leaf{{line-height:80px}}</style><body><em style='line-height:0'> </em>{}<span id=leaf><input style='width:10px;height:10px;margin:0'></span>a</body>","<span></span>".repeat(LEVELS)));
  let body=(0..d.nodes.len()).find(|&n|matches!(&d.nodes[n].kind,NodeKind::Element{tag,..}if tag=="body")).unwrap();let children=d.nodes[body].children.clone();let mut stack=vec![(0,0)];let mut body_depth=None;
  while let Some((n,depth))=stack.pop(){if n==body{body_depth=Some(depth);break;}for &c in &d.nodes[n].children{stack.push((c,depth+1));}}
  let count=LEVELS-body_depth.unwrap()-if refused{1}else{2};let wrappers=&children[1..1+count];let leaf=children[1+LEVELS];assert_eq!(d.attr(leaf,"id"),Some("leaf"));
  for pair in wrappers.windows(2){d.nodes[pair[0]].children=vec![pair[1]];}
  d.nodes[*wrappers.last().unwrap()].children=vec![leaf];d.nodes[body].children=vec![children[0],wrappers[0],*children.last().unwrap()];
  let p=depth::tests::with_levels(LEVELS,||build_viewport(&d,600,480,1.0,&HashMap::new(),&HashMap::new()));assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].text,"a");if refused{assert_eq!(p.runs[0].y,-9);}else{assert!(p.runs[0].y>0);}
 }
}

fn loaded_image_strut_page(content:&str,rules:&str,zoom:f32,natural:Option<(usize,usize)>)->(Document,Layout){
 let d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:0}}#leaf{{font-size:16px;line-height:80px}}input{{width:10px;height:10px;padding:0;border:0;margin:0}}{rules}</style><body>{content}</body>"));let images=d.nodes.iter().enumerate().filter(|(n,_)|forms::kind(&d,*n)==Some(Kind::Image)).filter_map(|(n,_)|natural.map(|size|(n,size))).collect();let p=build_viewport(&d,600,480,zoom,&HashMap::new(),&images);(d,p)
}
#[test]
fn loaded_image_zero_inline_strut_nested_content_and_zoom(){
 for zoom in [1.0,2.0] {for natural in [(10,10),(40,20)] {for nested in [false,true] {
  let control="<input type=image>";let child=if nested{format!("<em style='line-height:10px'>{control}</em>")}else{control.into()};let(d,p)=loaded_image_strut_page(&format!("<div id=box><span id=leaf>{child}</span></div>a"),"",zoom,Some(natural));let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z);assert_eq!(p.controls.len(),1);let control=&p.controls[0];let image=control.image.as_ref().unwrap();assert_eq!((control.width,control.height,image.width,image.height),(10*z,10*z,10*z,10*z));assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,71*z);
 }}}
}
#[test]
fn loaded_image_zero_inline_strut_edges_margins_and_hits(){
 for zoom in [1.0,2.0] {for edges in ["padding:2px","border:2px solid red","margin:2px"] {
  let(d,p)=loaded_image_strut_page("<div id=box><span id=leaf><input type=image></span></div>",&format!("input{{{edges}}}"),zoom,Some((10,10)));let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z);assert!(p.runs.is_empty());let control=&p.controls[0];let image=control.image.as_ref().unwrap();assert_eq!((image.width,image.height),(10*z,10*z));assert_eq!(p.control_at(control.x+1,control.y+1),Some(control.node));
 }}
}
#[test]
fn loaded_image_zero_inline_strut_fresh_forced_sibling(){
 for zoom in [1.0,2.0] {let(d,p)=loaded_image_strut_page("<div id=box><span id=leaf><input type=image></span><br><span style='line-height:20px'>a</span></div>","",zoom,Some((10,10)));let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),100*z);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,81*z);}
}

#[test]
fn loaded_image_zero_inline_strut_unadmitted_block_and_fallback_boundaries(){
 for child in ["<input type=image style='width:0'>","<input type=image style='height:0'>","<input type=image style='display:none'>","<input type=image hidden=until-found>","<input type=image style='display:block'>"] {
  let html=format!("<div id=box><span id=leaf>{child}</span></div>a");let(d,p)=loaded_image_strut_page(&html,"",1.0,Some((10,10)));let(rd,rp)=loaded_image_strut_page(&html,"#leaf{line-height:10px}",1.0,Some((10,10)));assert_eq!(empty_leaf_height(&d,&p,"box"),empty_leaf_height(&rd,&rp,"box"),"{child}");assert_eq!(p.runs.iter().map(|r|(r.x,r.y,r.text.as_str())).collect::<Vec<_>>(),rp.runs.iter().map(|r|(r.x,r.y,r.text.as_str())).collect::<Vec<_>>());
 }
 let(d,p)=loaded_image_strut_page("<div id=box><span id=leaf><input type=image></span></div>","",1.0,None);assert_eq!(empty_leaf_height(&d,&p,"box"),80);assert_eq!(p.controls.len(),1);assert!(p.controls[0].image.is_none());
 let(d,p)=loaded_image_strut_page("<div id=box><span id=leaf><input type=image style='height:100px'></span></div>","",1.0,Some((10,10)));assert_eq!(empty_leaf_height(&d,&p,"box"),135);
}
#[test]
fn loaded_image_zero_inline_strut_wrapped_and_forced_boundaries(){
 for child in ["<i style='line-height:10px'>q</i><input type=image>","<em style='line-height:0'><br></em><input type=image>"] {
  let html=format!("<div id=box><span id=leaf>{child}</span></div>a");let rules="#box{width:12px}";let(d,p)=loaded_image_strut_page(&html,rules,1.0,Some((10,10)));let(rd,rp)=loaded_image_strut_page(&html,&format!("{rules}#leaf{{line-height:10px}}"),1.0,Some((10,10)));assert_eq!(empty_leaf_height(&d,&p,"box"),160,"{child}");assert_eq!(empty_leaf_height(&rd,&rp,"box"),20);assert_eq!(p.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>(),rp.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>());assert_eq!(p.runs.last().unwrap().y-rp.runs.last().unwrap().y,140);
 }
}
#[test]
fn loaded_image_zero_inline_strut_refused_control_cannot_reuse_sibling(){
 for refused in [false,true] {
  let mut d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:0}}span,em{{line-height:10px}}#leaf{{line-height:80px}}input{{width:10px;height:10px;margin:0;padding:0;border:0}}</style><body><em style='line-height:0'> </em>{}<span id=leaf><input type=image></span>a</body>","<span></span>".repeat(LEVELS)));
  let body=(0..d.nodes.len()).find(|&n|matches!(&d.nodes[n].kind,NodeKind::Element{tag,..}if tag=="body")).unwrap();let children=d.nodes[body].children.clone();let mut stack=vec![(0,0)];let mut body_depth=None;
  while let Some((n,depth))=stack.pop(){if n==body{body_depth=Some(depth);break;}for &c in &d.nodes[n].children{stack.push((c,depth+1));}}
  let count=LEVELS-body_depth.unwrap()-if refused{1}else{2};let wrappers=&children[1..1+count];let leaf=children[1+LEVELS];assert_eq!(d.attr(leaf,"id"),Some("leaf"));
  for pair in wrappers.windows(2){d.nodes[pair[0]].children=vec![pair[1]];}
  d.nodes[*wrappers.last().unwrap()].children=vec![leaf];d.nodes[body].children=vec![children[0],wrappers[0],*children.last().unwrap()];
  let node=(0..d.nodes.len()).find(|&n|forms::kind(&d,n)==Some(Kind::Image)).unwrap();let images=HashMap::from([(node,(10,10))]);let p=depth::tests::with_levels(LEVELS,||build_viewport(&d,600,480,1.0,&HashMap::new(),&images));assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].text,"a");assert_eq!(p.controls.len(),if refused{0}else{1});if refused{assert_eq!(p.runs[0].y,-9);}else{assert!(p.runs[0].y>0);}
 }
}

fn media_strut_page(content:&str,rules:&str,zoom:f32)->(Document,Layout){
 let mut d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:0}}#leaf{{font-size:16px;line-height:80px}}{rules}</style><body>{content}</body>"));d.scripting_enabled=true;let p=build_viewport(&d,600,480,zoom,&HashMap::new(),&HashMap::new());(d,p)
}
#[test]
fn media_box_zero_inline_strut_nested_dimensions_and_zoom(){
 for tag in ["canvas","video"] {for zoom in [1.0,2.0] {for nested in [false,true] {
  let image=format!("<{tag} id=image width=10 height=10></{tag}>");let child=if nested{format!("<em style='line-height:10px'>{image}</em>")}else{image};let(d,p)=media_strut_page(&format!("<div id=box><span id=leaf>{child}</span></div>a"),"body{line-height:0}",zoom);let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z);assert_eq!(empty_leaf_height(&d,&p,"image"),10*z);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,71*z);
 }}}
}
#[test]
fn media_box_zero_inline_strut_edges_margins_and_link(){
 for tag in ["canvas","video"] {for zoom in [1.0,2.0] {for edges in ["padding:2px","border:2px solid red","margin:2px"] {
  let(d,p)=media_strut_page(&format!("<div id=box><span id=leaf><a href='image-strut-destination' style='line-height:10px'><{tag} id=image width=10 height=10 style='{edges}'></{tag}></a></span></div>"),"body{line-height:0}",zoom);let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z,"{edges}");assert!(p.runs.is_empty());let node=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("image")).unwrap();let item=p.items.iter().find_map(|item|match item{PaintItem::Image{node:n,x,y,width,height,..}if *n==node=>Some((*x,*y,*width,*height)),_=>None}).unwrap();assert_eq!((item.2,item.3),(10*z,10*z));assert_eq!(p.link_at(item.0+1,item.1+1),Some("image-strut-destination"));
 }}}
}
#[test]
fn media_box_zero_inline_strut_fresh_forced_sibling(){
 for tag in ["canvas","video"] {for zoom in [1.0,2.0] {let(d,p)=media_strut_page(&format!("<div id=box><span id=leaf><{tag} width=10 height=10></{tag}></span><br><span style='line-height:20px'>a</span></div>"),"body{line-height:0}",zoom);let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),100*z);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,81*z);}}
}


#[test]
fn media_box_zero_inline_strut_suppressed_block_and_zero_dimensions(){
 for tag in ["canvas","video"] {for attrs in ["style='display:none'","hidden=until-found","style='display:block'","width=0","height=0"] {
  let html=format!("<div id=box><span id=leaf><{tag} width=10 height=10 {attrs}></{tag}></span></div>a");
  let rules=if attrs=="width=0"{"body{line-height:0}canvas,video{width:0}"}else if attrs=="height=0"{"body{line-height:0}canvas,video{height:0}"}else{"body{line-height:0}"};
  let(d,p)=media_strut_page(&html,rules,1.0);
  if tag=="canvas" && (attrs=="width=0"||attrs=="height=0") {assert_eq!(empty_leaf_height(&d,&p,"box"),80);}
  else {let(rd,rp)=media_strut_page(&html,&format!("{rules}#leaf{{line-height:10px}}"),1.0);assert_eq!(empty_leaf_height(&d,&p,"box"),empty_leaf_height(&rd,&rp,"box"),"{tag}/{attrs}");assert_eq!(p.runs.iter().map(|r|(r.x,r.y,r.text.as_str())).collect::<Vec<_>>(),rp.runs.iter().map(|r|(r.x,r.y,r.text.as_str())).collect::<Vec<_>>());}
 }}
 for tag in ["canvas","video"] {let(d,p)=media_strut_page(&format!("<div id=box><span id=leaf><{tag} width=10 height=100></{tag}></span></div>"),"",1.0);assert_eq!(empty_leaf_height(&d,&p,"box"),135);}
}
#[test]
fn media_box_zero_inline_strut_scripting_disabled_fallback_stays_ordinary(){
 for fallback in ["","<i style='line-height:10px'>q</i>"] {
  let html=format!("<div id=box><span id=leaf><canvas width=10 height=10>{fallback}</canvas></span></div>a");let(d,p)=empty_leaf_page(&html,"body{line-height:0}",1.0,&Book::empty());
  let canvas=(0..d.nodes.len()).find(|&n|matches!(&d.nodes[n].kind,NodeKind::Element{tag,..}if tag=="canvas")).unwrap();assert!(!p.items.iter().any(|i|matches!(i,PaintItem::Image{node,..}if *node==canvas)));assert_eq!(empty_leaf_height(&d,&p,"box"),if fallback.is_empty(){0}else{80});assert_eq!(p.runs.len(),if fallback.is_empty(){1}else{2});
 }
}
#[test]
fn media_box_zero_inline_strut_wrapped_and_forced_boundaries(){
 for tag in ["canvas","video"] {for child in ["<i style='line-height:10px'>q</i><{tag} width=10 height=10></{tag}>","<em style='line-height:0'><br></em><{tag} width=10 height=10></{tag}>"] {
  let child=child.replace("{tag}",tag);let html=format!("<div id=box><span id=leaf>{child}</span></div>a");let rules="body{line-height:0}#box{width:12px}";let(d,p)=media_strut_page(&html,rules,1.0);let(rd,rp)=media_strut_page(&html,&format!("{rules}#leaf{{line-height:10px}}"),1.0);assert_eq!(empty_leaf_height(&d,&p,"box"),160,"{child}");assert_eq!(empty_leaf_height(&rd,&rp,"box"),20);assert_eq!(p.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>(),rp.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>());assert_eq!(p.runs.last().unwrap().y-rp.runs.last().unwrap().y,140);
 }}
}
#[test]
fn media_box_zero_inline_strut_refused_box_cannot_reuse_sibling(){
 for tag in ["canvas","video"] {for refused in [false,true] {
  let mut d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:0}}span,em{{line-height:10px}}#leaf{{line-height:80px}}</style><body><em style='line-height:0'> </em>{}<span id=leaf><{tag} width=10 height=10></{tag}></span>a</body>","<span></span>".repeat(LEVELS)));
  let body=(0..d.nodes.len()).find(|&n|matches!(&d.nodes[n].kind,NodeKind::Element{tag,..}if tag=="body")).unwrap();let children=d.nodes[body].children.clone();let mut stack=vec![(0,0)];let mut body_depth=None;
  while let Some((n,depth))=stack.pop(){if n==body{body_depth=Some(depth);break;}for &c in &d.nodes[n].children{stack.push((c,depth+1));}}
  let count=LEVELS-body_depth.unwrap()-if refused{1}else{2};let wrappers=&children[1..1+count];let leaf=children[1+LEVELS];assert_eq!(d.attr(leaf,"id"),Some("leaf"));
  for pair in wrappers.windows(2){d.nodes[pair[0]].children=vec![pair[1]];}
  d.nodes[*wrappers.last().unwrap()].children=vec![leaf];d.nodes[body].children=vec![children[0],wrappers[0],*children.last().unwrap()];
  d.scripting_enabled=true;let p=depth::tests::with_levels(LEVELS,||build_viewport(&d,600,480,1.0,&HashMap::new(),&HashMap::new()));assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].text,"a");if refused{assert_eq!(p.runs[0].y,-9);}else{assert!(p.runs[0].y>0);}
 }}
}

#[test]
fn atomless_atomic_inline_strut_empty_nested_boxes(){
 for zoom in [1.0,2.0] {for nesting in [false,true] {for display in ["inline-block","inline-flex"] {
  let atom=format!("<i id=atom style='display:{display};width:10px;height:10px;line-height:10px'><!--inner--></i>");let child=if nesting{format!("<em style='line-height:10px'>{atom}</em>")}else{atom};
  let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf>{child}</span></div>a"),"body{line-height:0}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z,"{nesting}/{display}");assert_eq!(empty_leaf_height(&d,&p,"atom"),10*z);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,71*z);
 }}}
}
#[test]
fn atomless_atomic_inline_strut_empty_edges_and_margins(){
 for zoom in [1.0,2.0] {for edges in ["padding:2px","border:2px solid red","margin:2px"] {
  let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf><i id=atom style='display:inline-block;width:10px;height:10px;line-height:10px;{edges}'><!--inner--></i></span></div>"),"body{line-height:0}",zoom,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),80*zoom as i32,"{edges}");assert!(p.runs.is_empty());assert!(empty_leaf_height(&d,&p,"atom")>=10*zoom as i32);
 }}
}
#[test]
fn atomless_atomic_inline_strut_fresh_forced_sibling(){
 for zoom in [1.0,2.0] {let(d,p)=empty_leaf_page("<div id=box><span id=leaf><i style='display:inline-block;width:10px;height:10px;line-height:10px'><!--inner--></i></span><br><span style='line-height:20px'>a</span></div>","body{line-height:0}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),100*z);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,81*z);}
}


#[test]
fn atomless_atomic_inline_strut_inner_content_and_link(){
 for display in ["inline-block","inline-flex"] {for inner in ["<!--inner-->"," \t\n ","<b></b>","<b style='display:none'>q</b>"] {for zoom in [1.0,2.0] {
  let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf><a href='atomic-strut-target' style='line-height:10px'><i id=atom style='display:{display};width:10px;height:10px;line-height:10px'>{inner}</i></a></span></div>a"),"body{line-height:0}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z,"{display}/{inner}");assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].text,"a");let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("atom")).unwrap();let r=p.border_rects[n].unwrap();assert_eq!((r.width,r.height),(10*z,10*z));assert_eq!(p.link_at(r.x+1,r.y+1),Some("atomic-strut-target"));
 }}}
}
#[test]
fn atomless_atomic_inline_strut_occupied_and_suppressed_boundaries(){
 for child in ["<i style='display:inline-block;width:10px;height:10px;line-height:10px'>q</i>","<i style='display:none;width:10px;height:10px'><!--inner--></i>","<i hidden=until-found style='display:inline-block;width:10px;height:10px'><!--inner--></i>"] {
  let html=format!("<div id=box><span id=leaf>{child}</span></div>a");let(d,p)=empty_leaf_page(&html,"body{line-height:0}",1.0,&Book::empty());let(rd,rp)=empty_leaf_page(&html,"body{line-height:0}#leaf{line-height:10px}",1.0,&Book::empty());if child.contains(">q</i>"){assert_eq!(empty_leaf_height(&d,&p,"box"),80);assert_eq!(empty_leaf_height(&rd,&rp,"box"),10);assert_eq!((p.runs.last().unwrap().y,rp.runs.last().unwrap().y),(71,1));assert_eq!((&p.runs[0].text,p.runs[0].width()),(&rp.runs[0].text,rp.runs[0].width()));}else{assert_eq!(empty_leaf_height(&d,&p,"box"),empty_leaf_height(&rd,&rp,"box"));assert_eq!(p.runs.iter().map(|r|(r.x,r.y,r.text.as_str())).collect::<Vec<_>>(),rp.runs.iter().map(|r|(r.x,r.y,r.text.as_str())).collect::<Vec<_>>());}
 }
}
#[test]
fn atomless_atomic_inline_strut_wrapped_and_forced_boundaries(){
 for child in ["<i style='line-height:10px'>q</i><i style='display:inline-block;width:10px;height:10px;line-height:10px'><!--inner--></i>","<em style='line-height:0'><br></em><i style='display:inline-block;width:10px;height:10px;line-height:10px'><!--inner--></i>"] {
  let html=format!("<div id=box><span id=leaf>{child}</span></div>a");let rules="body{line-height:0}#box{width:12px}";let(d,p)=empty_leaf_page(&html,rules,1.0,&Book::empty());let(rd,rp)=empty_leaf_page(&html,&format!("{rules}#leaf{{line-height:10px}}"),1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),160,"{child}");assert_eq!(empty_leaf_height(&rd,&rp,"box"),20);assert_eq!(p.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>(),rp.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>());assert_eq!(p.runs.last().unwrap().y-rp.runs.last().unwrap().y,140);
 }
}
#[test]
fn atomless_atomic_inline_strut_refused_box_cannot_reuse_sibling(){
 for refused in [false,true] {
  let mut d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:0}}span,em,i{{line-height:10px}}#leaf{{line-height:80px}}</style><body><em style='line-height:0'> </em>{}<span id=leaf><i style='display:inline-block;width:10px;height:10px;line-height:10px'><!--inner--></i></span>a</body>","<span></span>".repeat(LEVELS)));
  let body=(0..d.nodes.len()).find(|&n|matches!(&d.nodes[n].kind,NodeKind::Element{tag,..}if tag=="body")).unwrap();let children=d.nodes[body].children.clone();let mut stack=vec![(0,0)];let mut body_depth=None;
  while let Some((n,depth))=stack.pop(){if n==body{body_depth=Some(depth);break;}for &c in &d.nodes[n].children{stack.push((c,depth+1));}}
  let count=LEVELS-body_depth.unwrap()-if refused{1}else{2};let wrappers=&children[1..1+count];let leaf=children[1+LEVELS];assert_eq!(d.attr(leaf,"id"),Some("leaf"));
  for pair in wrappers.windows(2){d.nodes[pair[0]].children=vec![pair[1]];}
  d.nodes[*wrappers.last().unwrap()].children=vec![leaf];d.nodes[body].children=vec![children[0],wrappers[0],*children.last().unwrap()];
  let p=depth::tests::with_levels(LEVELS,||build_viewport(&d,600,480,1.0,&HashMap::new(),&HashMap::new()));assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].text,"a");if refused{assert_eq!(p.runs[0].y,-9);}else{assert!(p.runs[0].y>0);}
 }
}

#[test]
fn occupied_atomic_outer_strut_empty_nested_boxes(){
 for zoom in [1.0,2.0] {for nesting in [false,true] {for display in ["inline-block","inline-flex"] {
  let atom=format!("<i id=atom style='display:{display};width:10px;height:10px;line-height:10px'>q</i>");let child=if nesting{format!("<em style='line-height:10px'>{atom}</em>")}else{atom};
  let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf>{child}</span></div>a"),"body{line-height:0}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z,"{nesting}/{display}");assert_eq!(empty_leaf_height(&d,&p,"atom"),10*z);assert_eq!(p.runs.len(),2);assert_eq!(p.runs.last().unwrap().y,71*z);
 }}}
}
#[test]
fn occupied_atomic_outer_strut_empty_edges_and_margins(){
 for zoom in [1.0,2.0] {for edges in ["padding:2px","border:2px solid red","margin:2px"] {
  let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf><i id=atom style='display:inline-block;width:10px;height:10px;line-height:10px;{edges}'>q</i></span></div>"),"body{line-height:0}",zoom,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),80*zoom as i32,"{edges}");assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].text,"q");assert!(empty_leaf_height(&d,&p,"atom")>=10*zoom as i32);
 }}
}
#[test]
fn occupied_atomic_outer_strut_fresh_forced_sibling(){
 for zoom in [1.0,2.0] {let(d,p)=empty_leaf_page("<div id=box><span id=leaf><i style='display:inline-block;width:10px;height:10px;line-height:10px'>q</i></span><br><span style='line-height:20px'>a</span></div>","body{line-height:0}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),100*z);assert_eq!(p.runs.len(),2);assert_eq!(p.runs.last().unwrap().y,81*z);}
}



#[test]
fn occupied_atomic_outer_strut_inner_lines_keep_geometry_and_link(){
 for display in ["inline-block","inline-flex"] {for inner in ["q","q<br>q","<b style='white-space:pre'>q\nq</b>","<b style='display:inline-block;line-height:10px'>q</b>"] {for zoom in [1.0,2.0] {
  let html=format!("<div id=box><span id=leaf><a href='outer-strut-target' style='line-height:10px'><i id=atom style='display:{display};width:20px;height:10px;line-height:10px'>{inner}</i></a></span></div>a");let(d,p)=empty_leaf_page(&html,"body{line-height:0}",zoom,&Book::empty());let(rd,rp)=empty_leaf_page(&html,"body{line-height:0}#leaf{line-height:10px}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),80*z,"{display}/{inner}");assert_eq!(p.runs.last().unwrap().y,71*z);assert_eq!(p.runs.len(),rp.runs.len());
  let n=p.runs.len()-1;for i in 0..n {assert_eq!((&p.runs[i].text,p.runs[i].width()),(&rp.runs[i].text,rp.runs[i].width()));if i>0{assert_eq!((p.runs[i].x-p.runs[0].x,p.runs[i].y-p.runs[0].y),(rp.runs[i].x-rp.runs[0].x,rp.runs[i].y-rp.runs[0].y));}}
  let node=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("atom")).unwrap();let rn=(0..rd.nodes.len()).find(|&n|rd.attr(n,"id")==Some("atom")).unwrap();let r=p.border_rects[node].unwrap();let rr=rp.border_rects[rn].unwrap();assert_eq!((r.width,r.height),(rr.width,rr.height));assert_eq!(p.link_at(r.x+1,r.y+1),Some("outer-strut-target"));
 }}}
}
#[test]
fn occupied_atomic_outer_strut_suppressed_boundaries(){
 for child in ["<i style='display:none;width:10px;height:10px'>q</i>","<i hidden=until-found style='display:inline-block;width:10px;height:10px'>q</i>"] {
  let html=format!("<div id=box><span id=leaf>{child}</span></div>a");let(d,p)=empty_leaf_page(&html,"body{line-height:0}",1.0,&Book::empty());let(rd,rp)=empty_leaf_page(&html,"body{line-height:0}#leaf{line-height:10px}",1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),empty_leaf_height(&rd,&rp,"box"));assert_eq!(p.runs.iter().map(|r|(r.x,r.y,r.text.as_str())).collect::<Vec<_>>(),rp.runs.iter().map(|r|(r.x,r.y,r.text.as_str())).collect::<Vec<_>>());
 }
}
#[test]
fn occupied_atomic_outer_strut_wrapped_and_forced_boundaries(){
 for child in ["<i style='line-height:10px'>q</i><i style='display:inline-block;width:10px;height:10px;line-height:10px'>q</i>","<em style='line-height:0'><br></em><i style='display:inline-block;width:10px;height:10px;line-height:10px'>q</i>"] {
  let html=format!("<div id=box><span id=leaf>{child}</span></div>a");let rules="body{line-height:0}#box{width:12px}";let(d,p)=empty_leaf_page(&html,rules,1.0,&Book::empty());let(rd,rp)=empty_leaf_page(&html,&format!("{rules}#leaf{{line-height:10px}}"),1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"box"),160,"{child}");assert_eq!(empty_leaf_height(&rd,&rp,"box"),20);assert_eq!(p.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>(),rp.runs.iter().map(|r|(r.x,r.width(),r.text.as_str())).collect::<Vec<_>>());assert_eq!(p.runs.last().unwrap().y-rp.runs.last().unwrap().y,140);
 }
}
#[test]
fn occupied_atomic_outer_strut_refused_box_cannot_reuse_sibling(){
 for refused in [false,true] {
  let mut d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:0}}span,em,i{{line-height:10px}}#leaf{{line-height:80px}}</style><body><em style='line-height:0'> </em>{}<span id=leaf><i style='display:inline-block;width:10px;height:10px;line-height:10px'>q</i></span>a</body>","<span></span>".repeat(LEVELS)));
  let body=(0..d.nodes.len()).find(|&n|matches!(&d.nodes[n].kind,NodeKind::Element{tag,..}if tag=="body")).unwrap();let children=d.nodes[body].children.clone();let mut stack=vec![(0,0)];let mut body_depth=None;
  while let Some((n,depth))=stack.pop(){if n==body{body_depth=Some(depth);break;}for &c in &d.nodes[n].children{stack.push((c,depth+1));}}
  let count=LEVELS-body_depth.unwrap()-if refused{1}else{2};let wrappers=&children[1..1+count];let leaf=children[1+LEVELS];assert_eq!(d.attr(leaf,"id"),Some("leaf"));
  for pair in wrappers.windows(2){d.nodes[pair[0]].children=vec![pair[1]];}
  d.nodes[*wrappers.last().unwrap()].children=vec![leaf];d.nodes[body].children=vec![children[0],wrappers[0],*children.last().unwrap()];
  let p=depth::tests::with_levels(LEVELS,||build_viewport(&d,600,480,1.0,&HashMap::new(),&HashMap::new()));assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].text,"a");if refused{assert_eq!(p.runs[0].y,-9);}else{assert!(p.runs[0].y>0);}
 }
}

#[test]
fn multiline_admitted_inline_strut_forced_descendant_lines(){
 for zoom in [1.0,2.0] {for nested in [false,true] {
  let text="<i style='line-height:10px'>q<br>q</i>";let child=if nested{format!("<em style='line-height:20px'>{text}</em>")}else{text.into()};let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf>{child}</span></div>"),"body{line-height:0}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(p.runs.len(),2);assert_eq!(empty_leaf_height(&d,&p,"box"),160*z);assert_eq!(p.runs[1].y-p.runs[0].y,80*z);
 }}
}
#[test]
fn multiline_admitted_inline_strut_preserved_descendant_lines(){
 for zoom in [1.0,2.0] {for mode in ["pre","pre-wrap","break-spaces"] {
  let(d,p)=empty_leaf_page(&format!("<div id=box><span id=leaf><i style='white-space:{mode};line-height:10px'>q\nq</i></span></div>"),"body{line-height:0}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(p.runs.len(),2);assert_eq!(empty_leaf_height(&d,&p,"box"),160*z);assert_eq!(p.runs[1].y-p.runs[0].y,80*z);
 }}
}
#[test]
fn multiline_admitted_inline_strut_wrapped_descendant_lines(){
 for zoom in [1.0,2.0] {
  let(d,p)=empty_leaf_page("<div id=box><span id=leaf><i style='line-height:10px'>q q q</i></span></div>","body{line-height:0}#box{width:13px}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(p.runs.len(),3);assert_eq!(empty_leaf_height(&d,&p,"box"),240*z);assert!(p.runs.windows(2).all(|r|r[1].y-r[0].y==80*z));
 }
}

#[test]
fn multiline_admitted_inline_strut_first_child_wrap_does_not_enlarge_prefix(){
 for zoom in [1.0,2.0] {let html="<div id=box>q<span id=leaf><i style='display:inline-block;width:10px;height:10px;line-height:10px'></i></span></div>";let rules="body{line-height:10px}#box{width:13px}";let(d,p)=empty_leaf_page(html,rules,zoom,&Book::empty());let(rd,rp)=empty_leaf_page(html,&format!("{rules}#leaf{{line-height:10px}}"),zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),90*z);assert_eq!(empty_leaf_height(&rd,&rp,"box"),20*z);assert_eq!(p.runs.len(),1);assert_eq!((p.runs[0].x,p.runs[0].y,p.runs[0].width()),(rp.runs[0].x,rp.runs[0].y,rp.runs[0].width()));}
}
#[test]
fn multiline_admitted_inline_strut_phantom_and_closed_ancestor_restoration(){
 for zoom in [1.0,2.0] {
  let(d,p)=empty_leaf_page("<div id=box><span id=leaf> \t<!--empty--><em></em></span></div>a","body{line-height:0}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),0);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,-9*z);
  let(d,p)=empty_leaf_page("<div id=box><span id=leaf><i style='line-height:10px'>q<br>q</i></span><br>a<br>b</div>","body{line-height:10px}",zoom,&Book::empty());assert_eq!(p.runs.len(),4);assert_eq!(empty_leaf_height(&d,&p,"box"),180*z);assert_eq!(steps(&p),vec![80*z,45*z,10*z]);
 }
}
#[test]
fn multiline_admitted_inline_strut_replaced_and_control_forced_lines(){
 for zoom in [1.0,2.0] {for child in ["<img width=10 height=10>","<input>","<input type=image>","<i style='display:inline-block;width:10px;height:10px;line-height:10px'>q</i>"] {
  let(d,p)=loaded_image_strut_page(&format!("<div id=box><span id=leaf><em style='line-height:10px'>{child}<br>{child}</em></span></div>"),"",zoom,Some((10,10)));let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),160*z,"{child}");if child.starts_with("<input"){assert_eq!(p.controls.len(),2);for c in &p.controls{assert_eq!((c.width,c.height),(10*z,10*z));assert_eq!(p.control_at(c.x+1,c.y+1),Some(c.node));}}
 }}
}
#[test]
fn multiline_admitted_inline_strut_zero_height_forced_lines_remain_real(){
 for zoom in [1.0,2.0] {let(d,p)=empty_leaf_page("<div id=box><span id=leaf><i style='line-height:0'><br><br>q</i></span></div>","body{line-height:0}",zoom,&Book::empty());let z=zoom as i32;assert_eq!(empty_leaf_height(&d,&p,"box"),240*z);assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].y,191*z);}
}


fn scroll_baseline_page(content:&str, rules:&str, zoom:f32, fonts:&Book)->(Document,Layout) {
 let d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:20px}}#atomic{{display:inline-block;width:80px;height:50px}}{rules}</style><body><a id=atomic href=baseline-target>{content}</a>o</body>"));
 let p=build_viewport_with_fonts(&d,600,480,zoom,&HashMap::new(),&HashMap::new(),None,fonts);(d,p)
}
fn scroll_baseline_edge(d:&Document,p:&Layout,margin:i32) {
 let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("atomic")).unwrap();let r=p.border_rects[n].unwrap();let run=p.runs.iter().find(|r|r.text=="o").unwrap();assert_eq!(r.y+(r.height+margin).clamp(0,r.height),run.y+run.ascent());
}
#[test]
fn inline_block_scroll_baseline_hidden_auto_scroll_uses_margin_edge(){
 for zoom in [1.0,2.0] {for overflow in ["hidden","auto","scroll"] {let(d,p)=scroll_baseline_page("q",&format!("#atomic{{overflow:{overflow}}}"),zoom,&Book::empty());scroll_baseline_edge(&d,&p,0);}}
}
#[test]
fn inline_block_scroll_baseline_edges_and_signed_margin(){
 for zoom in [1.0,2.0] {for margin in [-100,-5,0,7] {let(d,p)=scroll_baseline_page("q",&format!("#atomic{{overflow:hidden;margin:3px 0 {margin}px;padding:4px;border:2px solid red}}"),zoom,&Book::empty());scroll_baseline_edge(&d,&p,margin*zoom as i32);}}
}
#[test]
fn inline_block_scroll_baseline_inner_forced_wrapped_preserved_lines(){
 for zoom in [1.0,2.0] {for (content,extra) in [("q<br>q",""),("q q q","width:13px"),("q\nq","white-space:pre")] {let(d,p)=scroll_baseline_page(content,&format!("#atomic{{overflow:hidden;{extra}}}"),zoom,&Book::empty());scroll_baseline_edge(&d,&p,0);}}
}

#[test]
fn inline_block_scroll_baseline_visible_clip_keep_content_baseline(){
 for zoom in [1.0,2.0] {for overflow in ["visible","clip"] {let(_,p)=scroll_baseline_page("q",&format!("#atomic{{overflow:{overflow}}}"),zoom,&Book::empty());let q=p.runs.iter().find(|r|r.text=="q").unwrap();let o=p.runs.iter().find(|r|r.text=="o").unwrap();assert_eq!(q.y+q.ascent(),o.y+o.ascent());}}
}
#[test]
fn inline_block_scroll_baseline_computed_axis_promotion(){
 for zoom in [1.0,2.0] {for overflow in ["overflow-x:hidden;overflow-y:visible","overflow-y:scroll;overflow-x:clip","overflow-x:auto;overflow-y:clip"] {let(d,p)=scroll_baseline_page("q",&format!("#atomic{{{overflow}}}"),zoom,&Book::empty());scroll_baseline_edge(&d,&p,0);}}
}
#[test]
fn inline_block_scroll_baseline_native_font_and_link_geometry(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {let(d,p)=scroll_baseline_page("Ao","#atomic{overflow:hidden;padding:4px;border:2px solid blue}",zoom,&fonts);scroll_baseline_edge(&d,&p,0);let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("atomic")).unwrap();let r=p.border_rects[n].unwrap();assert_eq!((r.width,r.height),(92*zoom as i32,62*zoom as i32));assert_eq!(p.link_at(r.x+1,r.y+1),Some("baseline-target"));let run=p.runs.iter().find(|r|r.text=="Ao").unwrap();let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0*zoom).unwrap();assert_eq!(run.width(),font.shape("Ao").width());}
}
#[test]
fn inline_block_scroll_baseline_nested_empty_and_inline_flex_boundary(){
 for zoom in [1.0,2.0] {
  for content in ["", "<!--empty-->", "<div><em>q</em></div>","<i style='display:inline-block'>q</i>"] {let(d,p)=scroll_baseline_page(content,"#atomic{overflow:hidden;margin-bottom:-5px}",zoom,&Book::empty());scroll_baseline_edge(&d,&p,-5*zoom as i32);}
  let(_,p)=scroll_baseline_page("q","#atomic{display:inline-flex;overflow:hidden}",zoom,&Book::empty());let q=p.runs.iter().find(|r|r.text=="q").unwrap();let o=p.runs.iter().find(|r|r.text=="o").unwrap();assert_eq!(q.y+q.ascent(),o.y+o.ascent());
 }
}


fn empty_margin_baseline_edge(d:&Document,p:&Layout,margin:i32) {
 let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("atomic")).unwrap();let r=p.border_rects[n].unwrap();let run=p.runs.iter().find(|r|r.text=="o").unwrap();assert_eq!(r.y+r.height+margin,run.y+run.ascent());
}
#[test]
fn inline_block_empty_margin_baseline_visible_and_clip_signed_margins(){
 for zoom in [1.0,2.0] {for overflow in ["visible","clip"] {for margin in [-5,7] {let(d,p)=scroll_baseline_page("",&format!("#atomic{{overflow:{overflow};margin-bottom:{margin}px}}"),zoom,&Book::empty());empty_margin_baseline_edge(&d,&p,margin*zoom as i32);}}}
}
#[test]
fn inline_block_empty_margin_baseline_decorations(){
 for zoom in [1.0,2.0] {let(d,p)=scroll_baseline_page("","#atomic{margin:3px 0 7px;padding:4px;border:2px solid red}",zoom,&Book::empty());empty_margin_baseline_edge(&d,&p,7*zoom as i32);}
}
#[test]
fn inline_block_empty_margin_baseline_comment_and_nested_empty_content(){
 for zoom in [1.0,2.0] {for content in ["<!--empty-->","<em></em>","<em><!--empty--></em>"] {let(d,p)=scroll_baseline_page(content,"#atomic{margin-bottom:7px}",zoom,&Book::empty());empty_margin_baseline_edge(&d,&p,7*zoom as i32);}}
}

#[test]
fn inline_block_empty_margin_baseline_zero_height_and_extreme_signed_margins(){
 for zoom in [1.0,2.0] {for height in [0,50] {for margin in [-100,-5,0,7,100] {let(d,p)=scroll_baseline_page("",&format!("#atomic{{height:{height}px;margin-bottom:{margin}px}}"),zoom,&Book::empty());empty_margin_baseline_edge(&d,&p,margin*zoom as i32);}}}
}
#[test]
fn inline_block_empty_margin_baseline_collapsed_and_suppressed_content(){
 for zoom in [1.0,2.0] {for content in [" \t<!--empty-->","<em style='display:none'>q</em>","<em><i hidden>q</i></em>"] {let(d,p)=scroll_baseline_page(content,"#atomic{margin-bottom:7px}",zoom,&Book::empty());assert_eq!(p.runs.len(),1);empty_margin_baseline_edge(&d,&p,7*zoom as i32);}}
}
#[test]
fn inline_block_empty_margin_baseline_content_scroll_and_inline_flex_controls(){
 for zoom in [1.0,2.0] {
  for overflow in ["visible","clip"] {for margin in [-5,7] {let(_,p)=scroll_baseline_page("q",&format!("#atomic{{overflow:{overflow};margin-bottom:{margin}px}}"),zoom,&Book::empty());let q=p.runs.iter().find(|r|r.text=="q").unwrap();let o=p.runs.iter().find(|r|r.text=="o").unwrap();assert_eq!(q.y+q.ascent(),o.y+o.ascent());}}
  for margin in [-100,-5,7] {let(d,p)=scroll_baseline_page("",&format!("#atomic{{overflow:hidden;margin-bottom:{margin}px}}"),zoom,&Book::empty());scroll_baseline_edge(&d,&p,margin*zoom as i32);}
  let(_,p)=scroll_baseline_page("q","#atomic{display:inline-flex;margin-bottom:7px}",zoom,&Book::empty());let q=p.runs.iter().find(|r|r.text=="q").unwrap();let o=p.runs.iter().find(|r|r.text=="o").unwrap();assert_eq!(q.y+q.ascent(),o.y+o.ascent());
 }
}
#[test]
fn inline_block_empty_margin_baseline_native_font_link_and_dimensions(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {let(d,p)=scroll_baseline_page("","#atomic{margin-bottom:7px;padding:4px;border:2px solid blue}",zoom,&fonts);empty_margin_baseline_edge(&d,&p,7*zoom as i32);let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("atomic")).unwrap();let r=p.border_rects[n].unwrap();assert_eq!((r.width,r.height),(92*zoom as i32,62*zoom as i32));assert_eq!(p.link_at(r.x+1,r.y+1),Some("baseline-target"));let run=p.runs.iter().find(|r|r.text=="o").unwrap();let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0*zoom).unwrap();assert_eq!(run.width(),font.shape("o").width());}
}

#[test]
fn inline_flex_empty_margin_baseline_visible_clip_signed_margins(){
 for zoom in [1.0,2.0] {for overflow in ["visible","clip"] {for margin in [-5,7] {let(d,p)=scroll_baseline_page("",&format!("#atomic{{display:inline-flex;overflow:{overflow};margin-bottom:{margin}px}}"),zoom,&Book::empty());empty_margin_baseline_edge(&d,&p,margin*zoom as i32);}}}
}
#[test]
fn inline_flex_empty_margin_baseline_decorated_orientations(){
 for zoom in [1.0,2.0] {for direction in ["row","row-reverse","column","column-reverse"] {let(d,p)=scroll_baseline_page("",&format!("#atomic{{display:inline-flex;flex-direction:{direction};margin:3px 0 7px;padding:4px;border:2px solid red}}"),zoom,&Book::empty());empty_margin_baseline_edge(&d,&p,7*zoom as i32);}}
}
#[test]
fn inline_flex_empty_margin_baseline_comments_and_suppressed_items(){
 for zoom in [1.0,2.0] {for content in ["<!--empty-->"," \t<!--empty-->","<em style='display:none'>q</em>"] {let(d,p)=scroll_baseline_page(content,"#atomic{display:inline-flex;margin-bottom:7px}",zoom,&Book::empty());assert_eq!(p.runs.len(),1);empty_margin_baseline_edge(&d,&p,7*zoom as i32);}}
}
#[test]
fn inline_flex_empty_margin_baseline_zero_height_extreme_signed_margins(){
 for zoom in [1.0,2.0] {for height in [0,50] {for margin in [-100,-5,0,7,100] {let(d,p)=scroll_baseline_page("",&format!("#atomic{{display:inline-flex;height:{height}px;margin-bottom:{margin}px}}"),zoom,&Book::empty());empty_margin_baseline_edge(&d,&p,margin*zoom as i32);}}}
}
#[test]
fn inline_flex_empty_margin_baseline_scroll_clamp_and_computed_axes(){
 for zoom in [1.0,2.0] {for overflow in ["overflow:hidden","overflow:auto","overflow:scroll","overflow-x:hidden;overflow-y:visible","overflow-x:auto;overflow-y:clip"] {for height in [0,50] {for margin in [-100,-5,7,100] {let(d,p)=scroll_baseline_page("",&format!("#atomic{{display:inline-flex;{overflow};height:{height}px;margin-bottom:{margin}px;padding:4px;border:2px solid blue}}"),zoom,&Book::empty());scroll_baseline_edge(&d,&p,margin*zoom as i32);}}}}
}
#[test]
fn inline_flex_empty_margin_baseline_occupied_flex_and_inline_block_controls(){
 for zoom in [1.0,2.0] {
  for overflow in ["visible","clip","hidden"] {for direction in ["row","column"] {for margin in [-5,7] {let(_,p)=scroll_baseline_page("q",&format!("#atomic{{display:inline-flex;flex-direction:{direction};overflow:{overflow};margin-bottom:{margin}px}}"),zoom,&Book::empty());let q=p.runs.iter().find(|r|r.text=="q").unwrap();let o=p.runs.iter().find(|r|r.text=="o").unwrap();assert_eq!(q.y+q.ascent(),o.y+o.ascent());}}}
  let(d,p)=scroll_baseline_page("","#atomic{margin-bottom:7px}",zoom,&Book::empty());empty_margin_baseline_edge(&d,&p,7*zoom as i32);
 }
}
#[test]
fn inline_flex_empty_margin_baseline_native_font_link_dimensions(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {let(d,p)=scroll_baseline_page("","#atomic{display:inline-flex;margin-bottom:7px;padding:4px;border:2px solid blue}",zoom,&fonts);empty_margin_baseline_edge(&d,&p,7*zoom as i32);let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("atomic")).unwrap();let r=p.border_rects[n].unwrap();assert_eq!((r.width,r.height),(92*zoom as i32,62*zoom as i32));assert_eq!(p.link_at(r.x+1,r.y+1),Some("baseline-target"));let run=p.runs.iter().find(|r|r.text=="o").unwrap();let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0*zoom).unwrap();assert_eq!(run.width(),font.shape("o").width());}
}

fn flex_first_item_baseline_edge(d:&Document,p:&Layout){
 let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("first")).unwrap();let r=p.border_rects[n].unwrap();let run=p.runs.iter().find(|r|r.text=="o").unwrap();assert_eq!(r.y+r.height,run.y+run.ascent());
}
#[test]
fn inline_flex_first_item_baseline_empty_before_text_row_directions(){
 for zoom in [1.0,2.0] {for direction in ["row","row-reverse"] {let(d,p)=scroll_baseline_page("<i id=first style='width:10px;height:30px'></i><em>q</em>",&format!("#atomic{{display:inline-flex;flex-direction:{direction};align-items:flex-start}}"),zoom,&Book::empty());flex_first_item_baseline_edge(&d,&p);}}
}
#[test]
fn inline_flex_first_item_baseline_decorated_empty_item(){
 for zoom in [1.0,2.0] {let(d,p)=scroll_baseline_page("<i id=first style='width:10px;height:20px;margin:3px 0 7px;padding:4px;border:2px solid red'></i><em>q</em>","#atomic{display:inline-flex;align-items:flex-end;padding:4px;border:2px solid blue}",zoom,&Book::empty());flex_first_item_baseline_edge(&d,&p);}
}
#[test]
fn inline_flex_first_item_baseline_order_before_dom_text(){
 for zoom in [1.0,2.0] {let(d,p)=scroll_baseline_page("<em>q</em><i id=first style='order:-1;width:10px;height:30px'></i>","#atomic{display:inline-flex;align-items:center}",zoom,&Book::empty());flex_first_item_baseline_edge(&d,&p);}
}
#[test]
fn inline_flex_first_item_baseline_zero_height_and_margins(){
 for zoom in [1.0,2.0] {for height in [0,10,30] {for margin in [-5,7] {let(d,p)=scroll_baseline_page(&format!("<i id=first style='width:10px;height:{height}px;margin-bottom:{margin}px'></i><em>q</em>"),"#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());flex_first_item_baseline_edge(&d,&p);}}}
}
#[test]
fn inline_flex_first_item_baseline_direction_wrap_and_scroll_controls(){
 for zoom in [1.0,2.0] {for direction in ["row","row-reverse","column","column-reverse"] {for extra in ["","flex-wrap:wrap;width:13px","overflow:hidden","padding-top:9px;padding-bottom:3px;border-top:2px solid red;border-bottom:4px solid red"] {let(d,p)=scroll_baseline_page("<i id=first style='width:10px;height:30px;flex-shrink:0'></i><em>q</em>",&format!("#atomic{{display:inline-flex;flex-direction:{direction};align-items:flex-start;{extra}}}"),zoom,&Book::empty());flex_first_item_baseline_edge(&d,&p);}}}
}
#[test]
fn inline_flex_first_item_baseline_occupied_and_suppressed_first_controls(){
 for zoom in [1.0,2.0] {for content in ["<em>q</em><i style='width:10px;height:30px'></i>","<i style='display:none;width:10px;height:30px'></i><em>q</em>","<!--empty--><em>q</em><strong>r</strong>"] {let(_,p)=scroll_baseline_page(content,"#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());let q=p.runs.iter().find(|r|r.text=="q").unwrap();let o=p.runs.iter().find(|r|r.text=="o").unwrap();assert_eq!(q.y+q.ascent(),o.y+o.ascent());}}
}
#[test]
fn inline_flex_first_item_baseline_native_font_link_geometry(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {let(d,p)=scroll_baseline_page("<i id=first style='width:20px;height:30px;padding:4px;border:2px solid red'></i><em>q</em>","#atomic{display:inline-flex;align-items:flex-start}",zoom,&fonts);flex_first_item_baseline_edge(&d,&p);let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("first")).unwrap();let r=p.border_rects[n].unwrap();assert_eq!((r.width,r.height),(32*zoom as i32,42*zoom as i32));assert_eq!(p.link_at(r.x+1,r.y+1),Some("baseline-target"));let run=p.runs.iter().find(|r|r.text=="o").unwrap();let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0*zoom).unwrap();assert_eq!(run.width(),font.shape("o").width());}
}

fn flex_html_image_baseline_edge(d:&Document,p:&Layout){
 let edge=p.items.iter().find_map(|item|match item {PaintItem::Image{node,y,height,..} if d.attr(*node,"id")==Some("image")=>Some(y+height),_=>None}).unwrap();let run=p.runs.iter().find(|r|r.text=="o").unwrap();assert_eq!(edge,run.y+run.ascent());
}
#[test]
fn inline_flex_html_image_baseline_first_item_fixed_height(){
 for zoom in [1.0,2.0] {let(d,p)=scroll_baseline_page("<div style='height:40px'><img id=image width=10 height=10></div>","#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());flex_html_image_baseline_edge(&d,&p);}
}
#[test]
fn inline_flex_html_image_baseline_first_line_before_larger_last_image(){
 for zoom in [1.0,2.0] {let(d,p)=scroll_baseline_page("<div><img id=image width=10 height=10><br><img width=10 height=30></div>","#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());flex_html_image_baseline_edge(&d,&p);}
}
#[test]
fn inline_flex_html_image_baseline_decorated_item_and_container(){
 for zoom in [1.0,2.0] {let(d,p)=scroll_baseline_page("<div style='height:30px;padding:4px;border:2px solid red'><img id=image width=10 height=10></div>","#atomic{display:inline-flex;align-items:flex-start;padding:4px;border:2px solid blue}",zoom,&Book::empty());flex_html_image_baseline_edge(&d,&p);}
}
#[test]
fn inline_flex_html_image_baseline_directions_and_order(){
 for zoom in [1.0,2.0] {for direction in ["row","row-reverse","column","column-reverse"] {let(d,p)=scroll_baseline_page("<em>q</em><div style='order:-1;height:30px'><img id=image width=10 height=10></div>",&format!("#atomic{{display:inline-flex;flex-direction:{direction};align-items:flex-start}}"),zoom,&Book::empty());flex_html_image_baseline_edge(&d,&p);}}
}
#[test]
fn inline_flex_html_image_baseline_first_line_and_mixed_text_controls(){
 for zoom in [1.0,2.0] {for content in ["<div><img id=image width=10 height=10><br>q</div>","<div><img id=image width=10 height=10>q</div>","<div>q<img id=image width=10 height=10></div>"] {let(d,p)=scroll_baseline_page(content,"#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());flex_html_image_baseline_edge(&d,&p);}}
}
#[test]
fn inline_flex_html_image_baseline_direct_block_and_other_producer_controls(){
 for zoom in [1.0,2.0] {for content in ["<img id=first width=10 height=10 style='padding:4px;border:2px solid red'>","<div id=first style='height:40px'><img width=10 height=10 style='display:block'></div>","<div id=first style='height:40px'><img width=0 height=0></div>","<div id=first style='height:40px'><canvas width=10 height=10></canvas></div>","<div id=first style='height:40px'><video width=10 height=10></video></div>"] {let(d,p)=scroll_baseline_page(content,"#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());flex_first_item_baseline_edge(&d,&p);}}
}
#[test]
fn inline_flex_html_image_baseline_native_font_and_link_geometry(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {let(d,p)=scroll_baseline_page("<div style='height:40px;padding:4px;border:2px solid red'><img id=image width=10 height=10></div>","#atomic{display:inline-flex;align-items:flex-start;padding:4px;border:2px solid blue}",zoom,&fonts);flex_html_image_baseline_edge(&d,&p);let(x,y,w,h)=p.items.iter().find_map(|item|match item{PaintItem::Image{node,x,y,width,height,..}if d.attr(*node,"id")==Some("image")=>Some((*x,*y,*width,*height)),_=>None}).unwrap();assert_eq!((w,h),(10*zoom as i32,10*zoom as i32));assert_eq!(p.link_at(x+1,y+1),Some("baseline-target"));let run=p.runs.iter().find(|r|r.text=="o").unwrap();let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0*zoom).unwrap();assert_eq!(run.width(),font.shape("o").width());}
}

fn flex_empty_first_line_baseline_edge(p:&Layout,line_height:i32){
 let q=p.runs.iter().find(|r|r.text=="q").unwrap();let o=p.runs.iter().find(|r|r.text=="o").unwrap();assert_eq!(q.y+q.ascent()-line_height,o.y+o.ascent());
}
#[test]
fn inline_flex_empty_first_line_baseline_direct_breaks(){
 for zoom in [1.0,2.0] {for count in [1,2] {let(_,p)=scroll_baseline_page(&format!("<div>{}q</div>","<br>".repeat(count)),"#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());flex_empty_first_line_baseline_edge(&p,count as i32*20*zoom as i32);}}
}
#[test]
fn inline_flex_empty_first_line_baseline_preserved_newlines(){
 for zoom in [1.0,2.0] {for content in ["\nq","\n\nq"] {let(_,p)=scroll_baseline_page(&format!("<div style='white-space:pre'>{content}</div>"),"#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());flex_empty_first_line_baseline_edge(&p,content.chars().filter(|&c|c=='\n').count() as i32*20*zoom as i32);}}
}
#[test]
fn inline_flex_empty_first_line_baseline_decorated_item(){
 for zoom in [1.0,2.0] {let(_,p)=scroll_baseline_page("<div style='padding:4px;border:2px solid red'><br>q</div>","#atomic{display:inline-flex;align-items:flex-start;padding-top:9px;padding-bottom:3px;border:2px solid blue}",zoom,&Book::empty());flex_empty_first_line_baseline_edge(&p,20*zoom as i32);}
}
#[test]
fn inline_flex_empty_first_line_baseline_directions_and_order(){
 for zoom in [1.0,2.0] {for direction in ["row","row-reverse","column","column-reverse"] {let(_,p)=scroll_baseline_page("<em>r</em><div style='order:-1'><br>q</div>",&format!("#atomic{{display:inline-flex;flex-direction:{direction};align-items:flex-start}}"),zoom,&Book::empty());flex_empty_first_line_baseline_edge(&p,20*zoom as i32);}}
}
#[test]
fn inline_flex_empty_first_line_baseline_native_font_ancestor_metrics_and_zero_height(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {for height in [0,20,80] {let(d,p)=scroll_baseline_page(&format!("<div><span style='line-height:{height}px'><br>q</span></div>"),&format!("body{{line-height:{height}px}}#atomic{{display:inline-flex;align-items:flex-start;margin-bottom:7px}}"),zoom,&fonts);flex_empty_first_line_baseline_edge(&p,height*zoom as i32);let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("atomic")).unwrap();let r=p.border_rects[n].unwrap();assert_eq!(p.link_at(r.x+1,r.y+1),Some("baseline-target"));let run=p.runs.iter().find(|r|r.text=="q").unwrap();let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0*zoom).unwrap();assert_eq!(run.width(),font.shape("q").width());}}
}
#[test]
fn inline_flex_empty_first_line_baseline_earlier_nested_flow_and_suppressed_guards(){
 for zoom in [1.0,2.0] {
  for content in ["<div><div>q</div><br>r</div>","<div><span>q</span><br>r</div>"] {let(_,p)=scroll_baseline_page(content,"#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());flex_empty_first_line_baseline_edge(&p,0);}
  for content in ["<div><div style='height:30px'></div><br>q</div>","<div><span style='display:none'>r<br></span><br>q</div>"] {let(_,p)=scroll_baseline_page(content,"#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());flex_empty_first_line_baseline_edge(&p,20*zoom as i32);}
 }
}
#[test]
fn inline_flex_empty_first_line_baseline_only_line_and_phantom_controls(){
 for zoom in [1.0,2.0] {
  let(d,p)=scroll_baseline_page("<div id=first style='height:40px'><br></div>","#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());let(rd,rp)=scroll_baseline_page("<div id=first style='height:40px'>q</div>","#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());let edge=|doc:&Document,page:&Layout|{let n=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("first")).unwrap();let r=page.border_rects[n].unwrap();let o=page.runs.iter().find(|r|r.text=="o").unwrap();o.y+o.ascent()-r.y};assert_eq!(edge(&d,&p),edge(&rd,&rp));
  for content in ["<div id=first style='height:40px'></div>","<div id=first style='height:40px'> \t</div>","<div id=first style='height:40px'><span style='display:none'><br></span></div>"] {let(d,p)=scroll_baseline_page(content,"#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());flex_first_item_baseline_edge(&d,&p);}
 }
}

fn inline_block_empty_last_line_baseline_edge(p:&Layout,delta:i32){
 let q=p.runs.iter().find(|r|r.text=="q").unwrap();let o=p.runs.iter().find(|r|r.text=="o").unwrap();assert_eq!(q.y+q.ascent()+delta,o.y+o.ascent());
}
#[test]
fn inline_block_empty_last_line_baseline_direct_breaks(){
 for zoom in [1.0,2.0] {for count in [2,3] {let(_,p)=scroll_baseline_page(&format!("q{}","<br>".repeat(count)),"",zoom,&Book::empty());inline_block_empty_last_line_baseline_edge(&p,(count as i32-1)*20*zoom as i32);}}
}
#[test]
fn inline_block_empty_last_line_baseline_preserved_newlines(){
 for zoom in [1.0,2.0] {for count in [2,3] {let(_,p)=scroll_baseline_page(&format!("q{}","\n".repeat(count)),"#atomic{white-space:pre}",zoom,&Book::empty());inline_block_empty_last_line_baseline_edge(&p,(count as i32-1)*20*zoom as i32);}}
}
#[test]
fn inline_block_empty_last_line_baseline_only_line(){
 for zoom in [1.0,2.0] {let(d,p)=scroll_baseline_page("<br>","#atomic{padding:4px;border:2px solid red}",zoom,&Book::empty());let(rd,rp)=scroll_baseline_page("q","#atomic{padding:4px;border:2px solid red}",zoom,&Book::empty());let offset=|doc:&Document,page:&Layout|{let n=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("atomic")).unwrap();let r=page.border_rects[n].unwrap();let o=page.runs.iter().find(|r|r.text=="o").unwrap();o.y+o.ascent()-r.y};assert_eq!(offset(&d,&p),offset(&rd,&rp));}
}

#[test]
fn inline_block_empty_last_line_baseline_decorations_and_margin(){
 for zoom in [1.0,2.0] {for margin in [-7,9] {let(_,p)=scroll_baseline_page("q<br><br>",&format!("#atomic{{height:70px;margin-top:3px;margin-bottom:{margin}px;padding:9px 3px 4px 6px;border:2px solid red}}"),zoom,&Book::empty());inline_block_empty_last_line_baseline_edge(&p,20*zoom as i32);}}
}
#[test]
fn inline_block_empty_last_line_baseline_later_content_and_phantoms(){
 for zoom in [1.0,2.0] {
  for content in ["q<br><br>r","q<br><br><div>r</div>"] {let(_,p)=scroll_baseline_page(content,"",zoom,&Book::empty());let r=p.runs.iter().find(|r|r.text=="r").unwrap();let o=p.runs.iter().find(|r|r.text=="o").unwrap();assert_eq!(r.y+r.ascent(),o.y+o.ascent());}
  for content in ["q<br><br> \t","q<br><br><span style='display:none'>r<br></span>","q<br><br><div style='height:7px'></div>"] {let(_,p)=scroll_baseline_page(content,"",zoom,&Book::empty());inline_block_empty_last_line_baseline_edge(&p,20*zoom as i32);}
 }
}
#[test]
fn inline_block_empty_last_line_baseline_scroll_and_flex_boundaries(){
 for zoom in [1.0,2.0] {
  for overflow in ["hidden","auto","scroll"] {let(d,p)=scroll_baseline_page("q<br><br>",&format!("#atomic{{overflow:{overflow};margin-bottom:-7px}}"),zoom,&Book::empty());scroll_baseline_edge(&d,&p,-7*zoom as i32);}
  let(_,p)=scroll_baseline_page("<div>q<br><br></div>","#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());inline_block_empty_last_line_baseline_edge(&p,0);
 }
}
#[test]
fn inline_block_empty_last_line_baseline_native_font_ancestor_and_zero_height(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {for height in [0,20,80] {let(d,p)=scroll_baseline_page(&format!("<span style='line-height:{height}px'>q<br><br></span>"),&format!("body{{line-height:{height}px}}#atomic{{height:70px}}"),zoom,&fonts);inline_block_empty_last_line_baseline_edge(&p,height*zoom as i32);let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("atomic")).unwrap();let r=p.border_rects[n].unwrap();assert_eq!(p.link_at(r.x+1,r.y+1),Some("baseline-target"));let run=p.runs.iter().find(|r|r.text=="q").unwrap();let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0*zoom).unwrap();assert_eq!(run.width(),font.shape("q").width());}}
}

#[test]
fn inline_block_nested_empty_last_baseline_direct_child_breaks(){
 for zoom in [1.0,2.0] {for count in [2,3] {let(_,p)=scroll_baseline_page(&format!("<div>q{}</div>","<br>".repeat(count)),"",zoom,&Book::empty());inline_block_empty_last_line_baseline_edge(&p,(count as i32-1)*20*zoom as i32);}}
}
#[test]
fn inline_block_nested_empty_last_baseline_preserved_newline_child(){
 for zoom in [1.0,2.0] {let(_,p)=scroll_baseline_page("<div style='white-space:pre'>q\n\n</div>","",zoom,&Book::empty());inline_block_empty_last_line_baseline_edge(&p,20*zoom as i32);}
}
#[test]
fn inline_block_nested_empty_last_baseline_only_empty_child(){
 for zoom in [1.0,2.0] {let(d,p)=scroll_baseline_page("<div style='height:40px'><br></div>","",zoom,&Book::empty());let(rd,rp)=scroll_baseline_page("<div style='height:40px'>q</div>","",zoom,&Book::empty());let offset=|doc:&Document,page:&Layout|{let n=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("atomic")).unwrap();let r=page.border_rects[n].unwrap();let o=page.runs.iter().find(|r|r.text=="o").unwrap();o.y+o.ascent()-r.y};assert_eq!(offset(&d,&p),offset(&rd,&rp));}
}

#[test]
fn inline_block_nested_empty_last_baseline_levels_siblings_and_decorations(){
 for zoom in [1.0,2.0] {
  for content in ["<div><div>q<br><br></div></div>","<div>q</div><div><br></div>","<div>q<br><br></div><div style='height:7px'></div>"] {let(_,p)=scroll_baseline_page(content,"",zoom,&Book::empty());inline_block_empty_last_line_baseline_edge(&p,20*zoom as i32);}
  let(_,p)=scroll_baseline_page("<div style='padding:9px 3px 4px 6px;border:2px solid red'><div style='padding:5px;border:3px solid blue'>q<br><br></div></div>","#atomic{padding:4px;border:2px solid green;margin-bottom:7px}",zoom,&Book::empty());inline_block_empty_last_line_baseline_edge(&p,20*zoom as i32);
 }
}
#[test]
fn inline_block_nested_empty_last_baseline_later_content_and_suppression(){
 for zoom in [1.0,2.0] {
  for content in ["<div>q<br><br></div>r","<div>q<br><br></div><div>r</div>","<div><div>q<br><br></div>r</div>"] {let(_,p)=scroll_baseline_page(content,"",zoom,&Book::empty());let r=p.runs.iter().find(|r|r.text=="r").unwrap();let o=p.runs.iter().find(|r|r.text=="o").unwrap();assert_eq!(r.y+r.ascent(),o.y+o.ascent());}
  for content in ["<div>q<br><br></div> \t","<div>q<br><br></div><div style='display:none'>r<br></div>","<div>q<br><br></div><span hidden>r</span>"] {let(_,p)=scroll_baseline_page(content,"",zoom,&Book::empty());inline_block_empty_last_line_baseline_edge(&p,20*zoom as i32);}
 }
}
#[test]
fn inline_block_nested_empty_last_baseline_scroll_flex_and_atomic_boundaries(){
 for zoom in [1.0,2.0] {
  for overflow in ["hidden","auto","scroll"] {let(d,p)=scroll_baseline_page("<div>q<br><br></div>",&format!("#atomic{{overflow:{overflow};margin-bottom:-7px}}"),zoom,&Book::empty());scroll_baseline_edge(&d,&p,-7*zoom as i32);}
  let(_,p)=scroll_baseline_page("<div>q<br><br></div>","#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());inline_block_empty_last_line_baseline_edge(&p,0);
  let(_,p)=scroll_baseline_page("<span style='display:inline-block'><div>q<br><br></div></span>","",zoom,&Book::empty());inline_block_empty_last_line_baseline_edge(&p,20*zoom as i32);
 }
}
#[test]
fn inline_block_nested_empty_last_baseline_native_font_ancestor_and_zero_height(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {for height in [0,20,80] {let(d,p)=scroll_baseline_page(&format!("<div><div><span style='line-height:{height}px'>q<br><br></span></div></div>"),&format!("body{{line-height:{height}px}}#atomic{{height:70px}}"),zoom,&fonts);inline_block_empty_last_line_baseline_edge(&p,height*zoom as i32);let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("atomic")).unwrap();let r=p.border_rects[n].unwrap();assert_eq!(p.link_at(r.x+1,r.y+1),Some("baseline-target"));let run=p.runs.iter().find(|r|r.text=="q").unwrap();let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0*zoom).unwrap();assert_eq!(run.width(),font.shape("q").width());}}
}

#[test]
fn inline_flex_nested_empty_first_baseline_direct_child_breaks(){
 for zoom in [1.0,2.0] {let(_,p)=scroll_baseline_page("<div><div><br>q</div></div>","#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());flex_empty_first_line_baseline_edge(&p,20*zoom as i32);}
}
#[test]
fn inline_flex_nested_empty_first_baseline_earlier_empty_child_priority(){
 for zoom in [1.0,2.0] {let(_,p)=scroll_baseline_page("<div><div><br></div><br>q</div>","#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());flex_empty_first_line_baseline_edge(&p,40*zoom as i32);}
}
#[test]
fn inline_flex_nested_empty_first_baseline_only_empty_child(){
 for zoom in [1.0,2.0] {let(d,p)=scroll_baseline_page("<div id=first style='height:40px'><div><br></div></div>","#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());let(rd,rp)=scroll_baseline_page("<div id=first style='height:40px'><div>q</div></div>","#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());let offset=|doc:&Document,page:&Layout|{let n=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("first")).unwrap();let r=page.border_rects[n].unwrap();let o=page.runs.iter().find(|r|r.text=="o").unwrap();o.y+o.ascent()-r.y};assert_eq!(offset(&d,&p),offset(&rd,&rp));}
}

#[test]
fn inline_flex_nested_empty_first_baseline_preserved_levels_and_decorations(){
 for zoom in [1.0,2.0] {
  for content in ["<div><div style='white-space:pre'>\nq</div></div>","<div><div><div><br>q</div></div></div>"] {let(_,p)=scroll_baseline_page(content,"#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());flex_empty_first_line_baseline_edge(&p,20*zoom as i32);}
  let(_,p)=scroll_baseline_page("<div style='padding:4px;border:2px solid red'><div style='padding:9px 3px 4px 6px;border:3px solid blue'><br>q</div></div>","#atomic{display:inline-flex;align-items:flex-start;padding-top:9px;padding-bottom:3px;border:2px solid green;margin-bottom:7px}",zoom,&Book::empty());flex_empty_first_line_baseline_edge(&p,20*zoom as i32);
 }
}
#[test]
fn inline_flex_nested_empty_first_baseline_directions_and_order(){
 for zoom in [1.0,2.0] {for direction in ["row","row-reverse","column","column-reverse"] {let(_,p)=scroll_baseline_page("<em>r</em><div style='order:-1'><div><br>q</div></div>",&format!("#atomic{{display:inline-flex;flex-direction:{direction};align-items:flex-start}}"),zoom,&Book::empty());flex_empty_first_line_baseline_edge(&p,20*zoom as i32);}}
}
#[test]
fn inline_flex_nested_empty_first_baseline_occupied_phantom_and_atomic_guards(){
 for zoom in [1.0,2.0] {
  for content in ["<div><div>q</div><div><br>r</div></div>","<div>q<div><br>r</div></div>","<div><span style='display:inline-block'><div><br>q</div></span>r</div>"] {let(_,p)=scroll_baseline_page(content,"#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());flex_empty_first_line_baseline_edge(&p,0);}
  for content in ["<div><div style='height:30px'></div><div><br>q</div></div>","<div><div style='display:none'>r<br></div><div><br>q</div></div>"] {let(_,p)=scroll_baseline_page(content,"#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());flex_empty_first_line_baseline_edge(&p,20*zoom as i32);}
 }
}
#[test]
fn inline_flex_nested_empty_first_baseline_native_font_ancestor_and_zero_height(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {for height in [0,20,80] {let(d,p)=scroll_baseline_page(&format!("<div><div><span style='line-height:{height}px'><br>q</span></div></div>"),&format!("body{{line-height:{height}px}}#atomic{{display:inline-flex;align-items:flex-start;height:70px}}"),zoom,&fonts);flex_empty_first_line_baseline_edge(&p,height*zoom as i32);let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("atomic")).unwrap();let r=p.border_rects[n].unwrap();assert_eq!(p.link_at(r.x+1,r.y+1),Some("baseline-target"));let run=p.runs.iter().find(|r|r.text=="q").unwrap();let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0*zoom).unwrap();assert_eq!(run.width(),font.shape("q").width());}}
}

fn flex_scroll_content_baseline_edge(d:&Document,p:&Layout,clamped:bool){
 let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("atomic")).unwrap();let r=p.border_rects[n].unwrap();
 let q=p.runs.iter().find(|r|r.text=="q").unwrap();let o=p.runs.iter().find(|r|r.text=="o").unwrap();
 let content=q.y+q.ascent()-r.y;let expected=if clamped {content.clamp(0,r.height)}else{content};
 assert_eq!(o.y+o.ascent()-r.y,expected,"content={content} height={} clamped={clamped}",r.height);
}
#[test]
fn inline_flex_scroll_content_baseline_occupied_below_border(){
 for zoom in [1.0,2.0] {for overflow in ["hidden","auto","scroll"] {let(d,p)=scroll_baseline_page("<div>q</div>",&format!("#atomic{{display:inline-flex;align-items:flex-start;height:5px;overflow:{overflow}}}"),zoom,&Book::empty());flex_scroll_content_baseline_edge(&d,&p,true);}}
}
#[test]
fn inline_flex_scroll_content_baseline_nested_below_border(){
 for zoom in [1.0,2.0] {let(d,p)=scroll_baseline_page("<div><div>q</div></div>","#atomic{display:inline-flex;align-items:flex-start;height:0;overflow:hidden}",zoom,&Book::empty());flex_scroll_content_baseline_edge(&d,&p,true);}
}
#[test]
fn inline_flex_scroll_content_baseline_decorated_below_border(){
 for zoom in [1.0,2.0] {let(d,p)=scroll_baseline_page("<div style='padding-top:20px;border:2px solid red'>q</div>","#atomic{display:inline-flex;align-items:flex-start;height:0;padding:4px;border:2px solid blue;overflow:hidden;margin-bottom:-7px}",zoom,&Book::empty());flex_scroll_content_baseline_edge(&d,&p,true);}
}

#[test]
fn inline_flex_scroll_content_baseline_above_border_and_in_range(){
 for zoom in [1.0,2.0] {for height in [5,50] {for align in ["flex-start","center","flex-end"] {let(d,p)=scroll_baseline_page("<div style='height:80px'>q</div>",&format!("#atomic{{display:inline-flex;align-items:{align};height:{height}px;overflow:hidden}}"),zoom,&Book::empty());flex_scroll_content_baseline_edge(&d,&p,true);}}}
}
#[test]
fn inline_flex_scroll_content_baseline_non_scroll_and_computed_axes(){
 for zoom in [1.0,2.0] {
  for overflow in ["visible","clip"] {let(d,p)=scroll_baseline_page("<div>q</div>",&format!("#atomic{{display:inline-flex;align-items:flex-start;height:5px;overflow:{overflow}}}"),zoom,&Book::empty());flex_scroll_content_baseline_edge(&d,&p,false);}
  for axes in ["overflow-x:hidden;overflow-y:visible","overflow-x:auto;overflow-y:clip","overflow-x:scroll;overflow-y:visible"] {let(d,p)=scroll_baseline_page("<div>q</div>",&format!("#atomic{{display:inline-flex;align-items:flex-start;height:5px;{axes}}}"),zoom,&Book::empty());flex_scroll_content_baseline_edge(&d,&p,true);}
 }
}
#[test]
fn inline_flex_scroll_content_baseline_directions_and_first_empty_line(){
 for zoom in [1.0,2.0] {for direction in ["row","row-reverse","column","column-reverse"] {for content in ["<em>r</em><div style='order:-1'>q</div>","<div><div><br>q</div></div>"] {let(d,p)=scroll_baseline_page(content,&format!("#atomic{{display:inline-flex;flex-direction:{direction};align-items:flex-start;height:5px;overflow:hidden}}"),zoom,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("atomic")).unwrap();let r=p.border_rects[n].unwrap();let o=p.runs.iter().find(|r|r.text=="o").unwrap();let q=p.runs.iter().find(|r|r.text=="q").unwrap();let selected=q.y+q.ascent()-if content.contains("<br>"){20*zoom as i32}else{0};assert_eq!(o.y+o.ascent()-r.y,(selected-r.y).clamp(0,r.height),"direction={direction} content={content}");}}}
}
#[test]
fn inline_flex_scroll_content_baseline_native_font_metrics_and_links(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {for height in [0,20,80] {let(d,p)=scroll_baseline_page("<div>q</div>",&format!("body{{line-height:{height}px}}#atomic{{display:inline-flex;align-items:flex-start;height:5px;overflow:hidden;margin-bottom:7px;padding:4px;border:2px solid red}}"),zoom,&fonts);flex_scroll_content_baseline_edge(&d,&p,true);let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("atomic")).unwrap();let r=p.border_rects[n].unwrap();assert_eq!(p.link_at(r.x+1,r.y+1),Some("baseline-target"));let run=p.runs.iter().find(|r|r.text=="q").unwrap();let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0*zoom).unwrap();assert_eq!(run.width(),font.shape("q").width());}}
}

fn flex_item_scroll_export_edge(d:&Document,p:&Layout,empty_line_height:i32,clamped:bool) {
 let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("first")).unwrap();let r=p.border_rects[n].unwrap();
 let q=p.runs.iter().find(|r|r.text=="q").unwrap();let o=p.runs.iter().find(|r|r.text=="o").unwrap();
 let selected=q.y+q.ascent()-empty_line_height;
 let expected=if clamped {(selected-r.y).clamp(0,r.height)}else{selected-r.y};
 assert_eq!(o.y+o.ascent()-r.y,expected,"selected={selected} border={r:?} empty_line_height={empty_line_height} clamped={clamped}");
}
#[test]
fn inline_flex_item_scroll_baseline_occupied_below_border() {
 for zoom in [1.0,2.0] {for overflow in ["hidden","auto","scroll"] {
  let(d,p)=scroll_baseline_page(&format!("<div id=first style='height:5px;overflow:{overflow}'>q</div>"),"#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());
  flex_item_scroll_export_edge(&d,&p,0,true);
 }}
}
#[test]
fn inline_flex_item_scroll_baseline_nested_below_border() {
 for zoom in [1.0,2.0] {
  let(d,p)=scroll_baseline_page("<div id=first style='height:0;overflow:hidden'><div>q</div></div>","#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());
  flex_item_scroll_export_edge(&d,&p,0,true);
 }
}
#[test]
fn inline_flex_item_scroll_baseline_first_empty_below_border() {
 for zoom in [1.0,2.0] {
  let(d,p)=scroll_baseline_page("<div id=first style='height:5px;overflow:hidden'><br>q</div>","#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());
  flex_item_scroll_export_edge(&d,&p,20*zoom as i32,true);
 }
}

#[test]
fn inline_flex_item_scroll_baseline_controls_and_computed_axes() {
 for zoom in [1.0,2.0] {
  for overflow in ["visible","clip"] {
   let(d,p)=scroll_baseline_page(&format!("<div id=first style='height:5px;overflow:{overflow}'>q</div>"),"#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());
   flex_item_scroll_export_edge(&d,&p,0,false);
  }
  for axes in ["overflow-x:hidden;overflow-y:visible","overflow-x:auto;overflow-y:clip","overflow-x:scroll;overflow-y:visible"] {
   let(d,p)=scroll_baseline_page(&format!("<div id=first style='height:5px;{axes}'>q</div>"),"#atomic{display:inline-flex;align-items:flex-start}",zoom,&Book::empty());
   flex_item_scroll_export_edge(&d,&p,0,true);
  }
 }
}
#[test]
fn inline_flex_item_scroll_baseline_decorations_range_and_negative_content() {
 for zoom in [1.0,2.0] {for height in [0,5,50] {for top in [-40,0,40] {
  let(d,p)=scroll_baseline_page(&format!("<div id=first style='height:{height}px;overflow:hidden;padding:4px;border:2px solid red'><div style='margin-top:{top}px'>q</div></div>"),"#atomic{display:inline-flex;align-items:flex-start;padding:3px;border:2px solid blue}",zoom,&Book::empty());
  flex_item_scroll_export_edge(&d,&p,0,true);
 }}}
}
#[test]
fn inline_flex_item_scroll_baseline_directions_order_and_empty_line() {
 for zoom in [1.0,2.0] {for direction in ["row","row-reverse","column","column-reverse"] {for empty in [false,true] {
  let content=if empty {"<div id=first style='order:-1;height:5px;overflow:hidden'><br>q</div>"}else{"<div id=first style='order:-1;height:5px;overflow:hidden'>q</div>"};
  let(d,p)=scroll_baseline_page(&format!("<em>r</em>{content}"),&format!("#atomic{{display:inline-flex;flex-direction:{direction};align-items:flex-start;height:70px}}"),zoom,&Book::empty());
  flex_item_scroll_export_edge(&d,&p,if empty {20*zoom as i32}else{0},true);
 }}}
}
#[test]
fn inline_flex_item_scroll_baseline_native_metrics_outer_scroll_and_links() {
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {for line_height in [0,20,80] {
  let(d,p)=scroll_baseline_page("<div id=first style='height:5px;overflow:hidden'>q</div>",&format!("body{{line-height:{line_height}px}}#atomic{{display:inline-flex;align-items:flex-start;height:70px;overflow:hidden;padding:4px;border:2px solid blue}}"),zoom,&fonts);
  flex_item_scroll_export_edge(&d,&p,0,true);
  let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("atomic")).unwrap();let r=p.border_rects[n].unwrap();assert_eq!(p.link_at(r.x+1,r.y+1),Some("baseline-target"));
  let q=p.runs.iter().find(|r|r.text=="q").unwrap();let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0*zoom).unwrap();assert_eq!(q.width(),font.shape("q").width());
 }}
}

#[test]
fn row_flex_shared_baseline_mixed_fonts() {
 for zoom in [1.0,2.0] {for direction in ["row","row-reverse"] {
  let p=page("<div id=flex><div style='font-size:8px;line-height:12px'>a</div><div style='font-size:24px;line-height:32px'>b</div></div>",&format!("#flex{{display:flex;flex-direction:{direction};align-items:baseline}}"),zoom);
  let a=p.runs.iter().find(|r|r.text=="a").unwrap();let b=p.runs.iter().find(|r|r.text=="b").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());
 }}
}
#[test]
fn row_flex_shared_baseline_line_cross_extent() {
 for zoom in [1.0,2.0] {
  let(d,p)=empty_leaf_page("<div id=flex><div style='line-height:20px;padding-bottom:30px'>a</div><div style='line-height:20px;padding-top:30px'>b</div></div>c","#flex{display:flex;align-items:baseline}",zoom,&Book::empty());
  let a=p.runs.iter().find(|r|r.text=="a").unwrap();let b=p.runs.iter().find(|r|r.text=="b").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());assert_eq!(empty_leaf_height(&d,&p,"flex"),80*zoom as i32);
 }
}

#[test]
fn row_flex_shared_baseline_self_and_variable_routes() {
 for value in ["baseline","var(--align)"] {
  let p=page("<div id=flex><div style='font-size:8px;line-height:12px;align-self:baseline'>a</div><div style='font-size:24px;line-height:32px;align-self:var(--align)'>b</div></div>",&format!("#flex{{--align:baseline;display:flex;align-items:{value}}}"),1.0);
  let a=p.runs.iter().find(|r|r.text=="a").unwrap();let b=p.runs.iter().find(|r|r.text=="b").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());
 }
}
#[test]
fn row_flex_shared_baseline_wrapped_lines_are_independent() {
 for direction in ["row","row-reverse"] {
  let p=page("<div id=flex><div style='font-size:8px'>a</div><div style='font-size:24px'>b</div><div style='font-size:20px'>c</div><div style='font-size:10px'>d</div></div>",&format!("#flex{{display:flex;width:100px;flex-wrap:wrap;flex-direction:{direction};align-items:baseline}}#flex>div{{flex:0 0 50px;line-height:normal}}"),1.0);
  let bases:Vec<_>=["a","b","c","d"].iter().map(|t|{let r=p.runs.iter().find(|r|r.text==*t).unwrap();r.y+r.ascent()}).collect();assert_eq!(bases[0],bases[1]);assert_eq!(bases[2],bases[3]);assert!(bases[2]>bases[0]);
 }
}
#[test]
fn row_flex_shared_baseline_auto_cross_margin_excludes_item() {
 for margin in ["margin-top:auto","margin-bottom:auto","margin-top:auto;margin-bottom:auto"] {
  let p=page(&format!("<div id=flex><div style='font-size:8px;line-height:12px;{margin}'>a</div><div style='font-size:24px;line-height:32px'>b</div><div style='font-size:12px;line-height:16px'>c</div></div>"),"#flex{display:flex;height:100px;align-items:baseline}",1.0);
  let a=p.runs.iter().find(|r|r.text=="a").unwrap();let b=p.runs.iter().find(|r|r.text=="b").unwrap();let c=p.runs.iter().find(|r|r.text=="c").unwrap();assert_eq!(b.y+b.ascent(),c.y+c.ascent());assert_ne!(a.y+a.ascent(),b.y+b.ascent());
 }
}
#[test]
fn row_flex_shared_baseline_inline_export_uses_later_participant() {
 for zoom in [1.0,2.0] {
  let(_,p)=scroll_baseline_page("<div style='align-self:flex-start;font-size:8px;line-height:12px'>a</div><div style='font-size:24px;line-height:32px'>q</div><div style='font-size:12px;line-height:16px'>b</div>","#atomic{display:inline-flex;align-items:baseline}",zoom,&Book::empty());
  let bases:Vec<_>=["q","b","o"].iter().map(|t|{let r=p.runs.iter().find(|r|r.text==*t).unwrap();r.y+r.ascent()}).collect();assert_eq!(bases[0],bases[1]);assert_eq!(bases[0],bases[2]);
 }
}
#[test]
fn row_flex_shared_baseline_first_empty_and_scroll_clamp() {
 for zoom in [1.0,2.0] {for scroll in [false,true] {
  let(_,p)=empty_leaf_page(&format!("<div id=flex><div style='height:5px;{}'><br>q</div><div>b</div></div>",if scroll{"overflow:hidden"}else{""}),"#flex{display:flex;align-items:baseline}",zoom,&Book::empty());
  let q=p.runs.iter().find(|r|r.text=="q").unwrap();let b=p.runs.iter().find(|r|r.text=="b").unwrap();let selected=q.y+q.ascent()-20*zoom as i32;assert_eq!(b.y+b.ascent(),selected-if scroll{10*zoom as i32}else{0});
 }}
}
#[test]
fn row_flex_shared_baseline_definite_nowrap_and_negative_margins() {
 let(d,p)=empty_leaf_page("<div id=flex><div style='padding-bottom:30px'>a</div><div style='padding-top:30px'>b</div></div>","#flex{display:flex;align-items:baseline;height:5px}",1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"flex"),5);let a=&p.runs[0];let b=&p.runs[1];assert_eq!(a.y+a.ascent(),b.y+b.ascent());
 let(d,p)=empty_leaf_page("<div id=flex><div>a</div><div>b</div></div>","#flex{display:flex;align-items:baseline}#flex>div{margin-top:-40px}",1.0,&Book::empty());assert_eq!(empty_leaf_height(&d,&p,"flex"),0);let a=&p.runs[0];let b=&p.runs[1];assert_eq!(a.y+a.ascent(),b.y+b.ascent());
}
#[test]
fn row_flex_shared_baseline_native_font_link_geometry() {
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {
  let(_,p)=empty_leaf_page("<div id=flex><div style='font-size:8px'><a href='baseline-target'>a</a></div><div style='font-size:24px'>b</div></div>","#flex{display:flex;align-items:baseline}#flex>div{line-height:normal}",zoom,&fonts);let a=p.runs.iter().find(|r|r.text=="a").unwrap();let b=p.runs.iter().find(|r|r.text=="b").unwrap();assert_eq!(a.y+a.ascent(),b.y+b.ascent());let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,8.0*zoom).unwrap();assert_eq!(a.width(),font.shape("a").width());assert_eq!(p.link_at(a.x+1,a.y+1),Some("baseline-target"));
 }
}

#[test]
fn nested_flex_shared_baseline_outer_row_uses_nested_participants() {
 for zoom in [1.0,2.0] {for direction in ["row","row-reverse"] {
  let(_,p)=empty_leaf_page("<div id=outer><div id=nested><div style='align-self:flex-start;font-size:8px;line-height:12px'>a</div><div style='font-size:24px;line-height:32px'>q</div></div><div>c</div></div>",&format!("#outer,#nested{{display:flex;align-items:baseline;flex-direction:{direction}}}"),zoom,&Book::empty());
  let q=p.runs.iter().find(|r|r.text=="q").unwrap();let c=p.runs.iter().find(|r|r.text=="c").unwrap();assert_eq!(q.y+q.ascent(),c.y+c.ascent());
 }}
}
#[test]
fn nested_flex_shared_baseline_inline_export_uses_nested_participants() {
 for zoom in [1.0,2.0] {
  let(_,p)=scroll_baseline_page("<div id=nested><div style='align-self:flex-start;font-size:8px;line-height:12px'>a</div><div style='font-size:24px;line-height:32px'>q</div></div>","#atomic{display:inline-flex;align-items:flex-start}#nested{display:flex;align-items:baseline}",zoom,&Book::empty());
  let q=p.runs.iter().find(|r|r.text=="q").unwrap();let o=p.runs.iter().find(|r|r.text=="o").unwrap();assert_eq!(q.y+q.ascent(),o.y+o.ascent());
 }
}

#[test]
fn nested_flex_shared_baseline_multiple_levels_and_order() {
 for levels in [1,3,8] {for reverse in [false,true] {
  let mut content=String::from("<div style='align-self:flex-start;font-size:8px;line-height:12px'>a</div><div style='font-size:24px;line-height:32px'>q</div>");
  for _ in 0..levels {content=format!("<div class=nest>{content}</div>");}
  let(_,p)=empty_leaf_page(&format!("<div id=outer>{content}<div style='order:-1'>c</div></div>"),&format!("#outer,.nest{{display:flex;align-items:baseline;flex-direction:{}}}",if reverse{"row-reverse"}else{"row"}),1.0,&Book::empty());let q=p.runs.iter().find(|r|r.text=="q").unwrap();let c=p.runs.iter().find(|r|r.text=="c").unwrap();assert_eq!(q.y+q.ascent(),c.y+c.ascent(),"levels={levels}");
 }}
}
#[test]
fn nested_flex_shared_baseline_scroll_decorations_and_constraints() {
 for zoom in [1.0,2.0] {for height in ["height:5px","min-height:80px","height:80px;max-height:5px"] {for overflow in ["visible","clip","hidden","auto"] {
  let(d,p)=empty_leaf_page(&format!("<div id=outer><div id=nested style='{height};overflow:{overflow};padding:4px;border:2px solid red'><div style='align-self:flex-start;font-size:8px;line-height:12px'>a</div><div style='font-size:24px;line-height:32px'>q</div></div><div>c</div></div>"),"#outer,#nested{display:flex;align-items:baseline}",zoom,&Book::empty());
  let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("nested")).unwrap();let b=p.border_rects[n].unwrap();let q=p.runs.iter().find(|r|r.text=="q").unwrap();let c=p.runs.iter().find(|r|r.text=="c").unwrap();let baseline=q.y+q.ascent();let expected=if matches!(overflow,"hidden"|"auto"){baseline.clamp(b.y,b.y+b.height)}else{baseline};assert_eq!(c.y+c.ascent(),expected,"height={height} overflow={overflow}");
 }}}
}
#[test]
fn nested_flex_shared_baseline_forced_empty_and_nonparticipant_first_item() {
 for zoom in [1.0,2.0] {
  let(_,p)=empty_leaf_page("<div id=outer><div id=nested><div style='align-self:flex-start;font-size:8px;line-height:12px'>a</div><div><br>q</div><div style='font-size:24px;line-height:32px'>b</div></div><div>c</div></div>","#outer,#nested{display:flex;align-items:baseline}",zoom,&Book::empty());
  let q=p.runs.iter().find(|r|r.text=="q").unwrap();let b=p.runs.iter().find(|r|r.text=="b").unwrap();let c=p.runs.iter().find(|r|r.text=="c").unwrap();assert_eq!(q.y+q.ascent()-20*zoom as i32,b.y+b.ascent());assert_eq!(b.y+b.ascent(),c.y+c.ascent());
 }
}
#[test]
fn nested_flex_shared_baseline_no_shared_and_empty_fallbacks() {
 let(_,p)=empty_leaf_page("<div id=outer><div id=nested><div style='font-size:8px;line-height:12px'>q</div><div style='font-size:24px;line-height:32px'>b</div></div><div>c</div></div>","#outer{display:flex;align-items:baseline}#nested{display:flex;align-items:flex-start}",1.0,&Book::empty());let q=p.runs.iter().find(|r|r.text=="q").unwrap();let c=p.runs.iter().find(|r|r.text=="c").unwrap();assert_eq!(q.y+q.ascent(),c.y+c.ascent());
 let(d,p)=empty_leaf_page("<div id=outer><div id=nested></div><div>c</div></div>","#outer{display:flex;align-items:baseline}#nested{display:flex;height:30px;padding:4px;border:2px solid red}",1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("nested")).unwrap();let b=p.border_rects[n].unwrap();let c=p.runs.iter().find(|r|r.text=="c").unwrap();assert_eq!(c.y+c.ascent(),b.y+b.height);
}
#[test]
fn nested_flex_shared_baseline_native_metrics_and_links() {
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {
  let(_,p)=empty_leaf_page("<div id=outer><div id=nested><div style='align-self:flex-start;font-size:8px'>a</div><div style='font-size:24px'><a href='nested-baseline-target'>q</a></div></div><div>c</div></div>","#outer,#nested{display:flex;align-items:baseline}#nested>div{line-height:normal}",zoom,&fonts);let q=p.runs.iter().find(|r|r.text=="q").unwrap();let c=p.runs.iter().find(|r|r.text=="c").unwrap();assert_eq!(q.y+q.ascent(),c.y+c.ascent());let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,24.0*zoom).unwrap();assert_eq!(q.width(),font.shape("q").width());assert_eq!(p.link_at(q.x+1,q.y+1),Some("nested-baseline-target"));
 }
}

#[test]
fn anonymous_flex_inheritance_wrapped_center_witness() {
 let(_,p)=empty_leaf_page("<div id=flex>aa a</div>","#flex{display:flex;width:30px;text-align:center}",1.0,&Book::empty());
 assert_eq!(p.runs.iter().map(|r|(r.text.as_str(),r.x,r.width())).collect::<Vec<_>>(),vec![("aa",3,24),("a",9,12)]);
}
#[test]
fn anonymous_flex_inheritance_wrapped_right_witness() {
 let(_,p)=empty_leaf_page("<div id=flex>aa a</div>","#flex{display:flex;width:30px;text-align:right}",1.0,&Book::empty());
 assert_eq!(p.runs.iter().map(|r|(r.text.as_str(),r.x,r.width())).collect::<Vec<_>>(),vec![("aa",6,24),("a",18,12)]);
}

#[test]
fn anonymous_flex_inheritance_alignment_direction_zoom_and_edges() {
 for zoom in [1.0,2.0] {for direction in ["row","row-reverse"] {for (align,x1,x2) in [("left",0,0),("center",3,9),("right",6,18)] {
  let z=zoom as i32;let(_,p)=empty_leaf_page("<div id=flex>aa a</div>",&format!("#flex{{display:flex;width:30px;padding:4px;border:2px solid red;flex-direction:{direction};text-align:{align}}}"),zoom,&Book::empty());
  assert_eq!(p.runs.iter().map(|r|(r.x,r.width())).collect::<Vec<_>>(),vec![((6+x1)*z,24*z),((6+x2)*z,12*z)],"{direction}/{align}/{zoom}");
 }}}
}
#[test]
fn anonymous_flex_inheritance_matches_block_text_metrics_and_whitespace() {
 for zoom in [1.0,2.0] {for (mode,text) in [("normal","aa a"),("pre-wrap","a\ta"),("pre-line","a\na")] {
  let rules=format!("#flex{{width:30px;text-align:right;line-height:32px;white-space:{mode};tab-size:16px}}");
  let(_,a)=empty_leaf_page(&format!("<div id=flex>{text}</div>"),&(rules.clone()+"#flex{display:flex}"),zoom,&Book::empty());
  // A pre-line anonymous item shrink-wraps to its 12px max-content width.
  let reference=if mode=="pre-line" {format!("{rules}#flex{{width:12px}}") } else {rules};
  let(_,b)=empty_leaf_page(&format!("<div id=flex>{text}</div>"),&reference,zoom,&Book::empty());
  assert_eq!(a.runs.iter().map(|r|(&r.text,r.x,r.y,r.width())).collect::<Vec<_>>(),b.runs.iter().map(|r|(&r.text,r.x,r.y,r.width())).collect::<Vec<_>>(),"{mode}/{zoom}");
 }}
}
#[test]
fn anonymous_flex_inheritance_keeps_noninherited_initials_and_whitespace_suppression() {
 let(_,p)=empty_leaf_page("<div id=flex>aa a</div>","#flex{display:flex;width:30px;text-align:right;margin-left:7px;padding:4px;border:2px solid red;gap:15px;order:9;flex-grow:5}",1.0,&Book::empty());
 assert_eq!(p.runs.iter().map(|r|(r.x,r.width())).collect::<Vec<_>>(),vec![(19,24),(31,12)]);
 let(_,p)=empty_leaf_page("<div id=flex> \t <div>a</div> \n </div>","#flex{display:flex;gap:15px;text-align:right}",1.0,&Book::empty());assert_eq!(p.runs.len(),1);assert_eq!(p.runs[0].text,"a");assert_eq!(p.runs[0].x,0);
}
#[test]
fn anonymous_flex_inheritance_native_font_link_geometry() {
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {
  let rules="#flex{width:30px;text-align:right;line-height:32px}";
  let(_,a)=empty_leaf_page("<a id=flex href='anonymous-target'>Ao Ao</a>",&format!("{rules}#flex{{display:flex}}"),zoom,&fonts);
  let(_,b)=empty_leaf_page("<a id=flex href='anonymous-target'>Ao Ao</a>",&format!("{rules}#flex{{display:block}}"),zoom,&fonts);
  assert_eq!(a.runs.iter().map(|r|(&r.text,r.x,r.y,r.width())).collect::<Vec<_>>(),b.runs.iter().map(|r|(&r.text,r.x,r.y,r.width())).collect::<Vec<_>>());
  for run in &a.runs {assert_eq!(a.link_at(run.x+1,run.y+1),Some("anonymous-target"));}
 }
}

#[test]
fn flex_wrap_reverse_two_lines_original_witness() {
 let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div><div id=b>b</div></div>","#flex{display:flex;flex-wrap:wrap-reverse;width:30px;height:100px;align-content:flex-start;align-items:flex-start}#flex>div{flex:none;width:30px;height:20px}",1.0,&Book::empty());
 let y=|id|{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap();p.border_rects[n].unwrap().y};assert_eq!((y("a"),y("b")),(80,60));
}
#[test]
fn flex_wrap_reverse_single_line_cross_start_original_witness() {
 let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>","#flex{display:flex;flex-wrap:wrap-reverse;width:30px;height:100px;align-content:stretch;align-items:flex-start}#a{flex:none;width:30px;height:20px}",1.0,&Book::empty());
 let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().y,80);
}

#[test]
fn flex_wrap_reverse_content_alignment_gaps_direction_and_zoom() {
 for zoom in [1.0,2.0] {for direction in ["row","row-reverse"] {for (align,a,b) in [("flex-start",80,50),("flex-end",30,0),("center",55,25),("start",30,0),("end",80,50)] {
  let z=zoom as i32;let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div><div id=b>b</div></div>",&format!("#flex{{display:flex;flex-flow:{direction} wrap-reverse;width:30px;height:100px;gap:10px;align-content:{align};align-items:flex-start}}#flex>div{{flex:none;width:30px;height:20px}}"),zoom,&Book::empty());let y=|id|{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap();p.border_rects[n].unwrap().y};assert_eq!((y("a"),y("b")),(a*z,b*z),"{direction}/{align}/{zoom}");
 }}}
}
#[test]
fn flex_wrap_reverse_item_alignment_distinguishes_logical_and_flex_edges() {
 for (align,a,b) in [("flex-start",80,30),("flex-end",50,0),("center",65,15),("start",50,0),("end",80,30)] {
  let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div><div id=b>b</div></div>",&format!("#flex{{display:flex;flex-wrap:wrap-reverse;width:30px;height:100px;align-items:{align}}}#flex>div{{flex:none;width:30px;height:20px}}"),1.0,&Book::empty());let y=|id|{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap();p.border_rects[n].unwrap().y};assert_eq!((y("a"),y("b")),(a,b),"{align}");
 }
}
#[test]
fn flex_wrap_reverse_auto_margins_and_stretch_preserve_physical_edges() {
 for (margin,y) in [("margin-top:auto",80),("margin-bottom:auto",0),("margin-top:auto;margin-bottom:auto",40)] {
  let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>",&format!("#flex{{display:flex;flex-wrap:wrap-reverse;width:30px;height:100px}}#a{{flex:none;width:30px;height:20px;{margin}}}"),1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().y,y,"{margin}");
 }
 let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div><div id=b>b</div></div>","#flex{display:flex;flex-wrap:wrap-reverse;width:30px;height:100px}#flex>div{flex:none;width:30px}",1.0,&Book::empty());for (id,y) in [("a",50),("b",0)] {let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap();let b=p.border_rects[n].unwrap();assert_eq!((b.y,b.height),(y,50));}
}
#[test]
fn flex_wrap_reverse_native_links_follow_reversed_paint_geometry() {
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {let(_,p)=empty_leaf_page("<div id=flex><a href='reverse-a'>Ao</a><a href='reverse-b'>Ao</a></div>","#flex{display:flex;flex-wrap:wrap-reverse;width:30px;height:100px;align-content:flex-start;align-items:flex-start}#flex>a{flex:none;width:30px;height:20px}",zoom,&fonts);assert_eq!(p.runs.len(),2);assert!(p.runs[0].y>p.runs[1].y);for (run,target) in p.runs.iter().zip(["reverse-a","reverse-b"]){assert_eq!(p.link_at(run.x+1,run.y+1),Some(target));}}
}

#[test]
fn flex_wrap_reverse_first_baseline_group_keeps_physical_self_start_with_extra_space() {
 for zoom in [1.0,2.0] {
  let content="<div id=flex><div style='font-size:8px;line-height:12px;margin-top:3px;height:20px'>a</div><div style='font-size:24px;line-height:32px;margin-bottom:4px;padding:2px;border:1px solid red'>b</div></div>";
  let rules="#flex{display:flex;width:100px;height:100px;align-items:baseline}#flex>div{flex:none;width:30px}";
  let(_,a)=empty_leaf_page(content,&format!("{rules}#flex{{flex-wrap:wrap}}"),zoom,&Book::empty());let(_,b)=empty_leaf_page(content,&format!("{rules}#flex{{flex-wrap:wrap-reverse}}"),zoom,&Book::empty());
  assert_eq!(a.runs.iter().map(|r|(&r.text,r.x,r.y,r.width())).collect::<Vec<_>>(),b.runs.iter().map(|r|(&r.text,r.x,r.y,r.width())).collect::<Vec<_>>());assert_eq!(b.runs[0].y+b.runs[0].ascent(),b.runs[1].y+b.runs[1].ascent());
 }
}
#[test]
fn flex_wrap_reverse_auto_height_and_overflow_line_progression() {
 for (height,a,b) in [("",30,0),("height:30px;",10,-20)] {
  let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div><div id=b>b</div></div>",&format!("#flex{{display:flex;flex-wrap:wrap-reverse;width:30px;{height}gap:10px;align-content:flex-start;align-items:flex-start}}#flex>div{{flex:none;width:30px;height:20px}}"),1.0,&Book::empty());let y=|id|{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap();p.border_rects[n].unwrap().y};assert_eq!((y("a"),y("b")),(a,b));
 }
}

#[test]
fn flex_wrap_reverse_shared_logical_end_preserves_grid_item_alignment() {
 for align in ["end","flex-end"] {
  let(d,p)=empty_leaf_page("<div id=grid><div id=a>a</div><div style='height:60px'>b</div></div>",&format!("#grid{{display:grid;grid-template-columns:30px 30px;align-items:{align}}}#a{{height:20px}}"),1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().y,40,"{align}");
 }
}

#[test]
fn flex_wrap_reverse_cumulative_large_line_offsets_do_not_overflow() {
 let content=format!("<div id=flex>{}</div>","<div></div>".repeat(2_048));
 let(_,p)=empty_leaf_page(&content,"#flex{display:flex;flex-wrap:wrap-reverse;width:1px;height:1000000px;align-content:flex-start;align-items:flex-start;row-gap:32768px}#flex>div{flex:none;width:1px;height:1000000px;margin-top:100000px;margin-bottom:100000px}",1.0,&Book::empty());
 assert!(p.border_rects.iter().flatten().all(|b|(-MAX_HEIGHT..=MAX_HEIGHT).contains(&b.y)));
}

#[test]
fn flex_safe_alignment_row_safe_center_overflow_original_witness() {
 let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>","#flex{display:flex;width:60px;height:20px;align-items:flex-end;align-items:safe center}#a{flex:none;width:20px;height:40px}",1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().y,0);
}
#[test]
fn flex_safe_alignment_column_unsafe_center_overflow_original_witness() {
 let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>","#flex{display:flex;flex-direction:column;width:20px;height:60px;align-items:flex-end;align-items:unsafe center}#a{flex:none;width:40px;height:20px}",1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().x,-10);
}

#[test]
fn flex_safe_alignment_overflow_positive_space_reversed_axes_and_zoom() {
 for zoom in [1.0,2.0] {for direction in ["row","row-reverse","column","column-reverse"] {for wrap in ["nowrap","wrap-reverse"] {for size in [20,40,80] {for mode in ["safe","unsafe"] {for position in ["center","flex-end","end","self-end"] {
  let row=direction.starts_with("row");let reverse=wrap=="wrap-reverse";let spare=if reverse{size.max(40)-40}else{size-40};
  let offset=if mode=="safe"&&spare<0{0}else if position=="center"{spare/2}else if reverse&&(position=="end"||position=="self-end"){0}else{spare};
  let expected=if reverse{size-40-offset}else{offset};
  let (width,height)=if row{(60,size)}else{(size,60)};let (iw,ih)=if row{(20,40)}else{(40,20)};
  let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>",&format!("#flex{{display:flex;flex-direction:{direction};flex-wrap:{wrap};width:{width}px;height:{height}px;align-items:{mode} {position}}}#a{{flex:none;width:{iw}px;height:{ih}px}}"),zoom,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();let b=p.border_rects[n].unwrap();assert_eq!(if row{b.y}else{b.x},expected*zoom as i32,"{direction}/{wrap}/{size}/{mode}/{position}/{zoom}");
 }}}}}}
}
#[test]
fn flex_safe_alignment_self_override_margin_box_and_auto_margin_precedence() {
 for (align,margin,y) in [("safe center","margin-top:5px;margin-bottom:5px",20),("unsafe center","margin-top:5px;margin-bottom:5px",20),("safe flex-end","margin-top:auto",40),("unsafe center","margin-bottom:auto",0)] {
  let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>",&format!("#flex{{display:flex;width:60px;height:60px;align-items:flex-start}}#a{{flex:none;width:20px;height:20px;align-self:{align};{margin}}}"),1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().y,y,"{align}/{margin}");
 }
 let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>","#flex{display:flex;width:60px;height:20px;align-items:unsafe center}#a{flex:none;width:20px;height:40px;align-self:safe center;margin-top:5px;margin-bottom:5px}",1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().y,5);
}
#[test]
fn flex_safe_alignment_prefixed_normal_stretches_row_column_and_grid() {
 for display in ["flex","grid"] {for direction in ["row","column"] {for mode in ["safe","unsafe"] {
  let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>",&format!("#flex{{display:{display};width:60px;height:60px;flex-direction:{direction};align-items:flex-start}}#a{{align-self:{mode} normal}}"),1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();let b=p.border_rects[n].unwrap();assert_eq!(if display=="flex"&&direction=="column"{b.width}else{b.height},60,"{display}/{direction}/{mode}");
 }}}
}
#[test]
fn flex_safe_alignment_grid_fitting_tracks_and_positive_space() {
 for track in [40,80] {for (mode,position) in [("safe","center"),("unsafe","center"),("safe","self-end"),("unsafe","end")] {
  let spare=track-40;let expected=if mode=="safe"&&spare<0{0}else if position=="center"{spare/2}else{spare};
  let(d,p)=empty_leaf_page("<div id=grid><div id=a>a</div><div id=b>b</div></div>",&format!("#grid{{display:grid;width:60px;grid-template-columns:30px 30px;align-items:{mode} {position}}}#a{{height:40px}}#b{{height:{track}px}}"),1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().y,expected,"{track}/{mode}/{position}");
 }}
}
#[test]
fn flex_safe_alignment_native_font_links_follow_safe_and_unsafe_geometry() {
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {for mode in ["safe","unsafe"] {
  let(_,p)=empty_leaf_page("<div id=flex><a href='safe-target'>Ao</a></div>",&format!("#flex{{display:flex;width:60px;height:20px;align-items:{mode} center}}#flex>a{{flex:none;width:30px;height:40px}}"),zoom,&fonts);assert_eq!(p.runs.len(),1);let run=&p.runs[0];assert_eq!(p.link_at(run.x+1,run.y+1),Some("safe-target"));
 }}
}

#[test]
fn flex_safe_alignment_uses_final_constrained_margin_box() {
 for (mode,y) in [("safe",5),("unsafe",-10)] {
  let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>",&format!("#flex{{display:flex;width:60px;height:20px;align-items:{mode} center}}#a{{flex:none;width:20px;height:10px;min-height:40px;margin-top:5px;margin-bottom:5px}}"),1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();let b=p.border_rects[n].unwrap();assert_eq!((b.y,b.height),(y,40),"{mode}");
 }
}

#[test]
fn flex_safe_content_main_unsafe_center_original_witness() {
 let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>","#flex{display:flex;width:60px;justify-content:flex-end;justify-content:unsafe center}#a{flex:none;width:20px;height:20px}",1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().x,20);
}
#[test]
fn flex_safe_content_main_safe_overflow_original_witness() {
 let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>","#flex{display:flex;width:20px;justify-content:flex-end;justify-content:safe center}#a{flex:none;width:40px;height:20px}",1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().x,0);
}
#[test]
fn flex_safe_content_cross_safe_overflow_original_witness() {
 let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div><div>b</div></div>","#flex{display:flex;flex-wrap:wrap;width:20px;height:20px;align-content:flex-end;align-content:safe center}#flex>div{flex:none;width:20px;height:40px}",1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().y,0);
}
#[test]
fn flex_safe_content_grid_unsafe_overflow_original_witness() {
 let(d,p)=empty_leaf_page("<div id=grid><div id=a>a</div></div>","#grid{display:grid;width:60px;height:20px;align-content:flex-end;align-content:unsafe center}#a{height:60px}",1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().y,-20);
}

#[test]
fn flex_safe_content_main_axes_overflow_fit_positive_space_and_zoom() {
 for zoom in [1.0,2.0] {for direction in ["row","row-reverse","column","column-reverse"] {for size in [20,40,80] {for mode in ["safe","unsafe"] {for position in ["center","start","end","flex-start","flex-end"] {
  let row=direction.starts_with("row");let reverse=direction.ends_with("reverse");let free=size-40;let offset=if mode=="safe"&&free<0{0}else{match position{"center"=>free/2,"flex-end"=>free,"start" if reverse=>free,"end" if !reverse=>free,_=>0}};let expected=if reverse{size-40-offset}else{offset};
  let(width,height)=if row{(size,60)}else{(60,size)};let(iw,ih)=if row{(40,20)}else{(20,40)};let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>",&format!("#flex{{display:flex;flex-direction:{direction};width:{width}px;height:{height}px;justify-content:{mode} {position}}}#a{{flex:none;width:{iw}px;height:{ih}px}}"),zoom,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();let b=p.border_rects[n].unwrap();assert_eq!(if row{b.x}else{b.y},expected*zoom as i32,"{direction}/{size}/{mode}/{position}/{zoom}");
 }}}}}
}
#[test]
fn flex_safe_content_multiline_cross_axes_gap_reverse_and_zoom() {
 for zoom in [1.0,2.0] {for direction in ["row","row-reverse"] {for wrap in ["wrap","wrap-reverse"] {for size in [20,90,120] {for mode in ["safe","unsafe"] {for position in ["center","start","end","flex-start","flex-end"] {
  let reverse=wrap=="wrap-reverse";let free=size-90;let start=if mode=="safe"&&free<0{0}else{match position{"center"=>free/2,"flex-end"=>free,"start" if reverse=>free,"end" if !reverse=>free,_=>0}};let first=if reverse{size-40-start}else{start};let second=if reverse{first-50}else{first+50};
  let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div><div id=b>b</div></div>",&format!("#flex{{display:flex;flex-direction:{direction};flex-wrap:{wrap};width:20px;height:{size}px;gap:10px;align-items:flex-start;align-content:{mode} {position}}}#flex>div{{flex:none;width:20px;height:40px}}"),zoom,&Book::empty());let y=|name|{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap();p.border_rects[n].unwrap().y};assert_eq!((y("a"),y("b")),(first*zoom as i32,second*zoom as i32),"{direction}/{wrap}/{size}/{mode}/{position}/{zoom}");
 }}}}}}
}
#[test]
fn flex_safe_content_grid_signed_tracks_overflow_fit_and_positive_space() {
 for zoom in [1.0,2.0] {for size in [20,70,100] {for mode in ["safe","unsafe"] {for position in ["center","start","end","flex-start","flex-end"] {
  let free=size-70;let start=if mode=="safe"&&free<0{0}else{match position{"center"=>free/2,"end"|"flex-end"=>free,_=>0}};
  let(d,p)=empty_leaf_page("<div id=grid><div id=a>a</div><div id=b>b</div></div>",&format!("#grid{{display:grid;width:60px;height:{size}px;gap:10px;align-content:{mode} {position}}}#a{{height:40px}}#b{{height:20px}}"),zoom,&Book::empty());let y=|name|{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap();p.border_rects[n].unwrap().y};assert_eq!((y("a"),y("b")),(start*zoom as i32,(start+50)*zoom as i32),"{size}/{mode}/{position}/{zoom}");
 }}}}
}
#[test]
fn flex_safe_content_preserves_auto_margins_nowrap_and_bare_grid_defaults() {
 for mode in ["safe","unsafe"] {
  let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>",&format!("#flex{{display:flex;width:80px;height:60px;justify-content:{mode} center;align-content:{mode} flex-end;align-items:flex-start}}#a{{flex:none;width:20px;height:20px;margin-left:auto}}"),1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();let b=p.border_rects[n].unwrap();assert_eq!((b.x,b.y),(60,0));
 }
 for align in ["center","flex-end"] {
  let(d,p)=empty_leaf_page("<div id=grid><div id=a>a</div></div>",&format!("#grid{{display:grid;width:60px;height:20px;align-content:{align}}}#a{{height:60px}}"),1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().y,0);
 }
}
#[test]
fn flex_safe_content_native_font_links_follow_multiline_distribution() {
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {for mode in ["safe","unsafe"] {
  let(_,p)=empty_leaf_page("<div id=flex><a href='content-a'>Ao</a><a href='content-b'>Ao</a></div>",&format!("#flex{{display:flex;flex-wrap:wrap-reverse;width:30px;height:20px;align-content:{mode} center;align-items:flex-start}}#flex>a{{flex:none;width:30px;height:40px}}"),zoom,&fonts);assert_eq!(p.runs.len(),2);assert!(p.runs[0].y>p.runs[1].y);for(run,target)in p.runs.iter().zip(["content-a","content-b"]){assert_eq!(p.link_at(run.x+1,run.y+1),Some(target));}
 }}
}

#[test]
fn flex_safe_content_grid_inline_fixed_tracks_signed_space_and_bare_defaults() {
 for zoom in [1.0,2.0] {for size in [20,90,120] {for mode in ["safe","unsafe"] {for position in ["center","start","end","flex-start","flex-end"] {
  let free=size-90;let start=if mode=="safe"&&free<0{0}else{match position{"center"=>free/2,"end"|"flex-end"=>free,_=>0}};
  let(d,p)=empty_leaf_page("<div id=grid><div id=a>a</div><div id=b>b</div></div>",&format!("#grid{{display:grid;width:{size}px;grid-template-columns:40px 40px;gap:10px;justify-content:{mode} {position}}}#grid>div{{height:20px}}"),zoom,&Book::empty());let x=|name|{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap();p.border_rects[n].unwrap().x};assert_eq!((x("a"),x("b")),(start*zoom as i32,(start+50)*zoom as i32),"{size}/{mode}/{position}/{zoom}");
 }}}}
 for position in ["center","flex-end"] {
  let(d,p)=empty_leaf_page("<div id=grid><div id=a>a</div></div>",&format!("#grid{{display:grid;width:20px;grid-template-columns:40px;justify-content:{position}}}#a{{height:20px}}"),1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().x,0);
 }
}

#[test]
fn flex_physical_justify_row_right_original_witness() {
 let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>","#flex{display:flex;width:80px;justify-content:center;justify-content:right}#a{flex:none;width:20px;height:20px}",1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().x,60);
}
#[test]
fn flex_physical_justify_reverse_row_left_original_witness() {
 let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>","#flex{display:flex;flex-direction:row-reverse;width:80px;justify-content:flex-start;justify-content:left}#a{flex:none;width:20px;height:20px}",1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().x,0);
}
#[test]
fn flex_physical_justify_grid_unsafe_right_original_witness() {
 let(d,p)=empty_leaf_page("<div id=grid><div id=a>a</div></div>","#grid{display:grid;width:80px;grid-template-columns:20px;justify-content:flex-start;justify-content:unsafe right}#a{height:20px}",1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().x,60);
}

#[test]
fn flex_physical_justify_main_axes_overflow_fit_positive_space_and_zoom() {
 for zoom in [1.0,2.0] {for direction in ["row","row-reverse","column","column-reverse"] {for size in [20,40,80] {for mode in ["","safe ","unsafe "] {for position in ["left","right"] {
  let row=direction.starts_with("row");let reverse=direction.ends_with("reverse");let free=size-40;let expected=if mode=="safe "&&free<0{if reverse{free}else{0}}else if row&&position=="right"{free}else{0};let(width,height)=if row{(size,60)}else{(60,size)};let(iw,ih)=if row{(40,20)}else{(20,40)};
  let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>",&format!("#flex{{display:flex;flex-direction:{direction};width:{width}px;height:{height}px;justify-content:{mode}{position}}}#a{{flex:none;width:{iw}px;height:{ih}px}}"),zoom,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();let b=p.border_rects[n].unwrap();assert_eq!(if row{b.x}else{b.y},expected*zoom as i32,"{direction}/{size}/{mode}{position}/{zoom}");
 }}}}}
}
#[test]
fn flex_physical_justify_grid_fixed_columns_signed_modes_and_bare_policy() {
 for zoom in [1.0,2.0] {for size in [20,90,120] {for mode in ["","safe ","unsafe "] {for position in ["left","right"] {
  let free=size-90;let expected=if position=="left"||(free<0&&mode!="unsafe "){0}else{free};let(d,p)=empty_leaf_page("<div id=grid><div id=a>a</div><div id=b>b</div></div>",&format!("#grid{{display:grid;width:{size}px;grid-template-columns:40px 40px;gap:10px;justify-content:{mode}{position}}}#grid>div{{height:20px}}"),zoom,&Book::empty());let x=|name|{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap();p.border_rects[n].unwrap().x};assert_eq!((x("a"),x("b")),(expected*zoom as i32,(expected+50)*zoom as i32),"{size}/{mode}{position}/{zoom}");
 }}}}
}
#[test]
fn flex_physical_justify_preserves_main_auto_margins_and_semantic_order() {
 for mode in ["","safe ","unsafe "] {for position in ["left","right"] {
  let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>",&format!("#flex{{display:flex;width:80px;justify-content:{mode}{position}}}#a{{flex:none;width:20px;height:20px;margin-left:auto}}"),1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().x,60);
 }}
 for (direction,a,b) in [("row",80,50),("row-reverse",50,80)] {
  let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div><div id=b>b</div></div>",&format!("#flex{{display:flex;flex-direction:{direction};width:100px;gap:10px;justify-content:right}}#flex>div{{flex:none;width:20px;height:20px}}#a{{order:2}}#b{{order:1}}"),1.0,&Book::empty());let x=|name|{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap();p.border_rects[n].unwrap().x};assert_eq!((x("a"),x("b")),(a,b));
 }
}
#[test]
fn flex_physical_justify_safe_fallback_precedes_nonhorizontal_start_after_constraints() {
 for direction in ["row-reverse","column-reverse"] {for mode in ["safe ","unsafe "] {for position in ["left","right"] {
  let row=direction=="row-reverse";let dimensions=if row{"width:10px;min-width:40px;height:20px;margin-left:5px;margin-right:5px"}else{"width:20px;height:10px;min-height:40px;margin-top:5px;margin-bottom:5px"};let expected=if mode=="safe "||(row&&position=="right"){-25}else{5};let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>",&format!("#flex{{display:flex;flex-direction:{direction};width:20px;height:20px;justify-content:{mode}{position}}}#a{{flex:none;{dimensions}}}"),1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();let b=p.border_rects[n].unwrap();assert_eq!(if row{(b.x,b.width)}else{(b.y,b.height)},(expected,40),"{direction}/{mode}{position}");
 }}}
}
#[test]
fn flex_physical_justify_does_not_leak_to_grid_block_content_alignment() {
 for value in ["left","right","safe left","unsafe right"] {
  let(d,p)=empty_leaf_page("<div id=grid><div id=a>a</div><div>b</div></div>",&format!("#grid{{display:grid;width:60px;height:100px;align-content:unsafe flex-end;align-content:{value}}}#grid>div{{height:20px}}"),1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();assert_eq!(p.border_rects[n].unwrap().y,60);
 }
}
#[test]
fn flex_physical_justify_native_font_links_follow_physical_distribution() {
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {for display in ["flex","grid"] {for direction in ["row","row-reverse"] {for position in ["left","right"] {
  let(_,p)=empty_leaf_page("<div id=box><a href='physical-a'>Ao</a><a href='physical-b'>Ao</a></div>",&format!("#box{{display:{display};flex-direction:{direction};width:100px;grid-template-columns:30px 30px;gap:10px;justify-content:unsafe {position}}}#box>a{{flex:none;width:30px;height:20px}}"),zoom,&fonts);assert_eq!(p.runs.len(),2);for(run,target)in p.runs.iter().zip(["physical-a","physical-b"]){assert_eq!(p.link_at(run.x+1,run.y+1),Some(target));}
 }}}}
}

#[test]
fn flex_first_baseline_value_items_original_witness() {
 let(_,p)=empty_leaf_page("<div id=flex><div style='font-size:8px;line-height:12px'>a</div><div style='font-size:24px;line-height:32px'>b</div></div>","#flex{display:flex;width:100px;height:80px;align-items:flex-end;align-items:first baseline}",1.0,&Book::empty());assert_eq!(p.runs.len(),2);assert_eq!(p.runs[0].y+p.runs[0].ascent(),p.runs[1].y+p.runs[1].ascent());
}
#[test]
fn flex_first_baseline_value_self_original_witness() {
 let(_,p)=empty_leaf_page("<div id=flex><div id=a style='font-size:8px;line-height:12px'>a</div><div style='font-size:24px;line-height:32px'>b</div></div>","#flex{display:flex;width:100px;height:80px;align-items:baseline}#a{align-self:flex-end;align-self:first baseline}",1.0,&Book::empty());assert_eq!(p.runs.len(),2);assert_eq!(p.runs[0].y+p.runs[0].ascent(),p.runs[1].y+p.runs[1].ascent());
}

#[test]
fn flex_first_baseline_value_existing_geometry_alias_matrix() {
 let html="<div id=flex><div id=a>a</div><div id=b>b</div><div id=c>c</div></div>";
 for zoom in [1.0,2.0] {for direction in ["row","row-reverse"] {for wrap in ["nowrap","wrap","wrap-reverse"] {for property in ["align-items","align-self"] {for value in ["first baseline","baseline first"] {
  let sheet=|v:&str|format!("#flex{{display:flex;width:70px;height:100px;flex-direction:{direction};flex-wrap:{wrap};align-items:{}}}#flex>div{{flex:none;width:30px;{property}:{v}}}#a{{font-size:8px;line-height:12px}}#b{{font-size:24px;line-height:32px}}#c{{font-size:12px;line-height:18px}}",if property=="align-items"{v}else{"baseline"});
  let(_,reference)=empty_leaf_page(html,&sheet("baseline"),zoom,&Book::empty());let(_,actual)=empty_leaf_page(html,&sheet(value),zoom,&Book::empty());assert_eq!(actual.runs.len(),3);assert_eq!(actual.border_rects.iter().map(|r|r.map(|b|(b.x,b.y,b.width,b.height))).collect::<Vec<_>>(),reference.border_rects.iter().map(|r|r.map(|b|(b.x,b.y,b.width,b.height))).collect::<Vec<_>>(),"{direction}/{wrap}/{property}/{value}/{zoom}");for(a,b)in actual.runs.iter().zip(&reference.runs){assert_eq!((a.x,a.y,a.ascent()),(b.x,b.y,b.ascent()));}
 }}}}}
}
#[test]
fn flex_first_baseline_value_preserves_auto_margin_exclusion() {
 let html="<div id=flex><div id=a>a</div><div id=b>b</div></div>";
 for value in ["first baseline","baseline first"] {for margin in ["margin-top:auto","margin-bottom:auto","margin-top:auto;margin-bottom:auto"] {
  let sheet=|v:&str|format!("#flex{{display:flex;width:100px;height:100px;align-items:{v}}}#a{{font-size:8px;line-height:12px;{margin}}}#b{{font-size:24px;line-height:32px}}");let(_,reference)=empty_leaf_page(html,&sheet("baseline"),1.0,&Book::empty());let(_,actual)=empty_leaf_page(html,&sheet(value),1.0,&Book::empty());assert_eq!(actual.border_rects.iter().map(|r|r.map(|b|(b.x,b.y,b.width,b.height))).collect::<Vec<_>>(),reference.border_rects.iter().map(|r|r.map(|b|(b.x,b.y,b.width,b.height))).collect::<Vec<_>>());for(a,b)in actual.runs.iter().zip(&reference.runs){assert_eq!((a.x,a.y),(b.x,b.y));}
 }}
}
#[test]
fn flex_first_baseline_value_nested_native_export_and_links() {
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 let html="<div id=flex><a href='baseline-a'><span id=nested>Ao</span></a><a href='baseline-b'>Ao</a></div>";
 for zoom in [1.0,2.0] {for wrap in ["wrap","wrap-reverse"] {for value in ["first baseline","baseline first"] {
  let sheet=|v:&str|format!("#flex{{display:flex;width:100px;height:80px;flex-wrap:{wrap};align-items:{v}}}#flex>a{{flex:none;width:30px}}#nested{{display:inline-flex;font-size:8px;line-height:12px}}#flex>a+a{{font-size:24px;line-height:32px}}");let(_,reference)=empty_leaf_page(html,&sheet("baseline"),zoom,&fonts);let(_,actual)=empty_leaf_page(html,&sheet(value),zoom,&fonts);assert_eq!(actual.runs.len(),2);assert_eq!(actual.border_rects.iter().map(|r|r.map(|b|(b.x,b.y,b.width,b.height))).collect::<Vec<_>>(),reference.border_rects.iter().map(|r|r.map(|b|(b.x,b.y,b.width,b.height))).collect::<Vec<_>>());for((a,b),target)in actual.runs.iter().zip(&reference.runs).zip(["baseline-a","baseline-b"]){assert_eq!((a.x,a.y,a.ascent()),(b.x,b.y,b.ascent()));assert_eq!(actual.link_at(a.x+1,a.y+1),Some(target));}
 }}}
}

#[test]
fn flex_place_content_flex_original_witness() {
 let(d,p)=empty_leaf_page("<div id=flex><div id=a>a</div></div>","#flex{display:flex;flex-wrap:wrap;width:100px;height:100px;align-items:flex-start;place-content:center}#a{flex:none;width:20px;height:20px}",1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();let b=p.border_rects[n].unwrap();assert_eq!((b.x,b.y),(40,40));
}
#[test]
fn flex_place_content_grid_original_witness() {
 let(d,p)=empty_leaf_page("<div id=grid><div id=a>a</div></div>","#grid{display:grid;width:100px;height:100px;grid-template-columns:20px;place-content:end right}#a{height:20px}",1.0,&Book::empty());let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();let b=p.border_rects[n].unwrap();assert_eq!((b.x,b.y),(80,80));
}

#[test]
fn flex_place_content_existing_flex_grid_geometry_aliases() {
 let html="<div id=box><div id=a>a</div><div id=b>b</div></div>";
 for zoom in [1.0,2.0] {for display in ["flex","grid"] {for direction in ["row","row-reverse"] {for wrap in ["wrap","wrap-reverse"] {for(value,first,second)in[("center","center","center"),("normal","normal","normal"),("space-between","space-between","space-between"),("safe center unsafe right","safe center","unsafe right"),("end left","end","left")] {
  let sheet=|declaration:&str|format!("#box{{display:{display};width:40px;height:100px;grid-template-columns:30px;flex-direction:{direction};flex-wrap:{wrap};align-items:flex-start;gap:10px;{declaration}}}#box>div{{flex:none;width:30px;height:20px}}");let(_,reference)=empty_leaf_page(html,&sheet(&format!("align-content:{first};justify-content:{second}")),zoom,&Book::empty());let(_,actual)=empty_leaf_page(html,&sheet(&format!("place-content:{value}")),zoom,&Book::empty());assert_eq!(actual.runs.len(),2);let rects=|p:&Layout|p.border_rects.iter().map(|r|r.map(|b|(b.x,b.y,b.width,b.height,b.fixed))).collect::<Vec<_>>();assert_eq!(rects(&actual),rects(&reference),"{display}/{direction}/{wrap}/{value}/{zoom}");for(a,b)in actual.runs.iter().zip(&reference.runs){assert_eq!((a.x,a.y),(b.x,b.y));}
 }}}}}
}
#[test]
fn flex_place_content_native_font_links_follow_content_movement() {
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in [1.0,2.0] {for display in ["flex","grid"] {for value in ["center","end right","safe center unsafe left"] {
  let(_,p)=empty_leaf_page("<div id=box><a href='place-a'>Ao</a><a href='place-b'>Ao</a></div>",&format!("#box{{display:{display};width:40px;height:100px;grid-template-columns:30px;flex-wrap:wrap-reverse;align-items:flex-start;place-content:{value}}}#box>a{{flex:none;width:30px;height:20px}}"),zoom,&fonts);assert_eq!(p.runs.len(),2);for(run,target)in p.runs.iter().zip(["place-a","place-b"]){assert_eq!(p.link_at(run.x+1,run.y+1),Some(target));}
 }}}
}
