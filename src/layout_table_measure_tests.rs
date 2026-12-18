//! Original admitted-column minima versus table outer geometry controls.
use super::*;
fn page(rules:&str,z:f32)->(Layout,usize){
 let d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0;border:0}}#table{{display:table;padding:0;border:2px solid red;box-sizing:border-box;border-spacing:0;overflow:hidden;{rules}}}.row{{display:table-row}}.a{{display:table-cell;min-width:120px;padding:0;border:0}}.b{{display:table-cell;min-width:140px;padding:0;border:0}}</style><div id=table><div class=row><div class=a>First</div><div class=b>Second</div></div></div>"));
 let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("table")).unwrap();(build_viewport(&d,500,500,z,&HashMap::new(),&HashMap::new()),n)
}
#[test]fn table_narrow_definite_width_contains_admitted_column_minima(){for z in[0.5,1.0,1.5,2.0]{let(p,n)=page("width:100px",z);assert_eq!(p.border_rects[n].unwrap().width,(264.0*z).round()as i32);assert!(p.runs.iter().any(|r|r.text.contains("Second")));}}
#[test]fn table_percentage_width_contains_admitted_column_minima(){for z in[0.5,1.0,1.5,2.0]{let(p,n)=page("width:50%",z);assert_eq!(p.border_rects[n].unwrap().width,250.max((264.0*z).round()as i32));}}
#[test]fn table_wide_and_automatic_width_keep_existing_column_geometry(){for z in[0.5,1.0,1.5,2.0]{let(p,n)=page("width:400px",z);assert_eq!(p.border_rects[n].unwrap().width,(400.0*z).round()as i32);let(p,n)=page("",z);assert_eq!(p.border_rects[n].unwrap().width,(264.0*z).round()as i32);}}
