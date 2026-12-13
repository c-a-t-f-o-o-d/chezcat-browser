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
