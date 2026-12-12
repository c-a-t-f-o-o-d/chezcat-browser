//! Original end-to-end component spellings compared with their admitted legacy modes.
use super::*;
const CASES:&[(&str,&str)]=&[("wrap","normal"),("collapse","normal"),("preserve","pre-wrap"),("preserve-breaks","pre-line"),("collapse wrap","normal"),("wrap collapse","normal"),("collapse nowrap","nowrap"),("nowrap collapse","nowrap"),("preserve wrap","pre-wrap"),("wrap preserve","pre-wrap"),("preserve nowrap","pre"),("nowrap preserve","pre"),("preserve-breaks wrap","pre-line"),("wrap preserve-breaks","pre-line"),("break-spaces wrap","break-spaces"),("wrap break-spaces","break-spaces")];
fn page(mode:&str,width:i32,body:&str)->(Document,Layout){let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font-size:16px;line-height:20px;white-space:{mode};width:{width}px;tab-size:19px}}</style><body>{body}</body>"));let p=build_viewport(&d,600,480,1.0,&HashMap::new(),&HashMap::new());(d,p)}
fn runs(p:&Layout)->Vec<(String,&'static str,i32,i32,i32)>{p.runs.iter().map(|r|(r.text.clone(),r.separator_before,r.x,r.y,r.pixel_width)).collect()}
#[test]
fn white_space_components_layout_and_plaintext_follow_existing_modes() {
 for &(source,legacy)in CASES{for width in [30,100]{let(_,p)=page(source,width,"a  bb\tc\n d");let(_,control)=page(legacy,width,"a  bb\tc\n d");assert_eq!(runs(&p),runs(&control),"{source}/{width}");}}
 let(_,collapsed)=page("collapse wrap",100,"a  b");let(_,preserved)=page("preserve nowrap",100,"a  b");assert_ne!(runs(&collapsed),runs(&preserved));
}
#[test]
fn white_space_components_intrinsic_boxes_and_nested_inheritance_match_existing_modes() {
 for &(source,legacy)in CASES{for width in [1,100]{let body="<span id=box style='display:inline-block'><em>a  bb\tc\n d</em></span>";let(d,p)=page(source,width,body);let(cd,control)=page(legacy,width,body);let node=|d:&Document|(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();let rect=|p:&Layout,n:usize|p.border_rects[n].map(|r:BorderRect|(r.x,r.y,r.width,r.height,r.fixed));assert_eq!(rect(&p,node(&d)),rect(&control,node(&cd)),"{source}/{width}");assert_eq!(runs(&p),runs(&control),"{source}/{width}");}}
}

#[test]
fn white_space_no_trim_component_positions_preserve_runs_and_intrinsic_geometry() {
 for &(source,legacy) in CASES {let tokens:Vec<_>=source.split_ascii_whitespace().collect();for position in 0..=tokens.len(){let mut parts=tokens.clone();parts.insert(position,"none");let source=parts.join(" ");for width in [1,100]{let body="<span id=box style='display:inline-block'><em>a  bb\tc\n d</em></span>";let(d,p)=page(&source,width,body);let(cd,control)=page(legacy,width,body);let node=|d:&Document|(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();let rect=|p:&Layout,n:usize|p.border_rects[n].map(|r:BorderRect|(r.x,r.y,r.width,r.height,r.fixed));assert_eq!(rect(&p,node(&d)),rect(&control,node(&cd)),"{source}/{width}");assert_eq!(runs(&p),runs(&control),"{source}/{width}");}}}
 let(_,p)=page("none",30,"a  bb\tc\n d");let(_,control)=page("normal",30,"a  bb\tc\n d");assert_eq!(runs(&p),runs(&control));
}
