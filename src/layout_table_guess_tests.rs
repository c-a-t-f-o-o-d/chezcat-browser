//! Original nonspanning automatic-table sizing-stage regressions.
use super::*;
const LABELS:&str="Label Label Label Label Label Label";
const DATA:&str="Data Data Data Data Data Data Data Data";
fn page(css:&str,markup:&str,z:f32)->(Document,Layout){
    let d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0}}table,.table{{display:table;width:200px;border-spacing:0;padding:0;border:0}}td,.cell{{display:table-cell;padding:0;border:0;margin:0;font-size:16px;line-height:20px}}.row{{display:table-row}}{css}</style>{markup}"));
    let p=build_viewport(&d,1000,800,z,&HashMap::new(),&HashMap::new());(d,p)
}
fn rect(d:&Document,p:&Layout,id:&str)->BorderRect{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap();p.border_rects[n].unwrap()}
fn check(d:&Document,p:&Layout,a:i32,b:i32){let x=rect(d,p,"a");let y=rect(d,p,"b");println!("guesses a={x:?} b={y:?} table={:?}",rect(d,p,"t"));assert_eq!((x.width,y.width),(a,b));assert_eq!(x.x+x.width,y.x);assert_eq!(x.width+y.width,rect(d,p,"t").width);}
#[test]
fn percentage_guess_precedes_automatic_preferred_content(){
    let(d,p)=page("",&format!("<table id=t><tr><td id=a style='width:50%'>{LABELS}</td><td id=b>{DATA}</td></tr></table>"),1.0);check(&d,&p,100,100);
}
#[test]
fn specified_guess_precedes_automatic_preferred_content(){
    let(d,p)=page("",&format!("<table id=t><tr><td id=a>{LABELS}</td><td id=b>{DATA}</td></tr><tr><td style='width:120px'>Label</td><td>Data</td></tr></table>"),1.0);check(&d,&p,152,48);
}
#[test]
fn interpolate_adjacent_percentage_guesses_and_preserve_specified_floors(){
    let(d,p)=page("",&format!("<table id=t><tr><td id=a style='width:80%'>{LABELS}</td><td id=b style='width:80%'>Data</td></tr></table>"),1.0);check(&d,&p,103,97);
    let(d,p)=page("",&format!("<table id=t><tr><td id=a style='width:180px'>{LABELS}</td><td id=b style='width:180px'>Data</td></tr></table>"),1.0);check(&d,&p,180,180);
}
#[test]
fn percentage_stages_keep_spacing_edges_zoom_and_nested_css_ownership(){
    for z in[0.5,1.0,1.5,2.0]{let(d,p)=page("table{width:300px;border-spacing:6px 8px;padding:5px;border:3px solid green}",&format!("<table id=t><tr><td id=a style='width:50%'>Label</td><td id=b>{DATA}</td></tr></table>"),z);let a=rect(&d,&p,"a");let b=rect(&d,&p,"b");let t=rect(&d,&p,"t");let gap=(6.0*z).round()as i32;let edge=2*((5.0*z).round()as i32+(3.0*z).round()as i32);let room=t.width-edge-3*gap;println!("guesses edges z={z} room={room} a={a:?} b={b:?}");assert_eq!(a.width,(room as f32*0.5).round()as i32);assert_eq!(a.width+b.width,room);assert_eq!(a.x+a.width+gap,b.x);}
    let(d,p)=page("#outer{width:300px}",&format!("<div class=table id=outer><div class=row><div class=cell><div class=table id=t><div class=row><div class=cell id=a style='width:50%'>{LABELS}</div><div class=cell id=b>{DATA}</div></div></div></div></div></div>"),1.0);check(&d,&p,100,100);assert!(rect(&d,&p,"outer").width>=rect(&d,&p,"t").width);
}
#[test]
fn column_stage_classification_combines_originating_rows(){
    let(d,p)=page("",&format!("<table id=t><tr><td id=a style='width:50%'>{LABELS}</td><td id=b>{DATA}</td></tr><tr><td id=c style='width:120px'>Label</td><td id=d>Data</td></tr></table>"),1.0);check(&d,&p,120,80);assert_eq!(rect(&d,&p,"c").width,120);assert_eq!(rect(&d,&p,"d").width,80);
}
#[test]
fn stages_preserve_minima_hidden_empty_zero_and_excess_priorities(){
    let(d,p)=page("table{width:1px}","<table id=t><tr><td id=a style='width:50%'>Label</td><td id=b>Data</td><td style='display:none;min-width:900px'>Hidden</td></tr></table>",1.0);check(&d,&p,60,48);assert!(!p.runs.iter().any(|r|r.text=="Hidden"));
    let(d,p)=page("table{width:400px}","<table id=t><tr><td id=a style='width:100px'>Label</td><td id=b></td></tr></table>",1.0);check(&d,&p,100,300);
    let(d,p)=page("table{width:0}","<table id=t><tr><td id=a></td><td id=b></td></tr></table>",1.0);check(&d,&p,0,0);
    let(d,p)=page("table{width:400px}","<table id=t><tr><td id=a style='width:10%'></td><td id=b style='width:30%'></td></tr></table>",1.0);check(&d,&p,100,300);
}
