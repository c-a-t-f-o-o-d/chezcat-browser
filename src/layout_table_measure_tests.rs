//! Original table definite, percentage and automatic-width controls.
use super::*;
fn page(display:&str,rules:&str,text:&str,z:f32)->(Layout,usize){
 let d=crate::html::parse(&format!("<!doctype html><style>html,body,section{{margin:0;padding:0;border:0}}section{{height:200px}}</style><section><span id=card style='display:{display};border-spacing:0;padding:4px;border:2px solid red;box-sizing:border-box;{rules}'><div style='display:table-row'><div style='display:table-cell'>{text}</div></div></span></section>"));
 let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("card")).unwrap();
 (build_viewport(&d,400,400,z,&HashMap::new(),&HashMap::new()),n)
}
#[test]fn table_definite_width_retains_constraints_and_descendant_text(){
 for display in ["table"]{for z in [0.5,1.0,1.5,2.0]{for(rules,w,h)in[("width:120px;height:40px",120,40),("width:120px;height:40px;min-width:140px",140,40),("width:200px;height:40px;max-width:160px",160,40)]{
 let(p,n)=page(display,rules,"Original table text",z);let r=p.border_rects[n].unwrap();assert_eq!((r.width,r.height),((w as f32*z).round()as i32,(h as f32*z).round()as i32));assert!(p.runs.iter().any(|r|r.text.contains("Original")));assert!(r.x>=0&&r.y>=0);
 }}}
}
#[test]fn table_percentage_width_retains_containing_block_and_edges(){
 for display in ["table"]{for z in [0.5,1.0,1.5,2.0]{
 let(p,n)=page(display,"width:50%;height:40px","Percentage table content",z);let r=p.border_rects[n].unwrap();assert_eq!((r.width,r.height),(200,(40.0*z).round()as i32));assert!(p.runs.iter().any(|r|r.text.contains("Percentage")));
 }}
}
#[test]fn table_automatic_width_still_measures_intrinsic_content(){
 for z in [0.5,1.0,1.5,2.0]{
 let(p,n)=page("table","white-space:nowrap","Hello",z);let r=p.border_rects[n].unwrap();let text=p.runs.iter().map(TextRun::width).sum::<i32>();assert!(text>0);assert_eq!(r.width,text+(12.0*z).round()as i32,"automatic short content needs its intrinsic width");
 let(p,n)=page("table","max-width:100px;white-space:nowrap",&"Original".repeat(50),z);let r=p.border_rects[n].unwrap();assert_eq!(r.width,(100.0*z).round()as i32);assert!(p.runs.iter().map(TextRun::width).sum::<i32>()>r.width,"max-width does not suppress text");
 }
}
