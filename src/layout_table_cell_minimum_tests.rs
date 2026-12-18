//! Original table-cell min-content floors under max-width constraints.
use super::*;
const WORDS:&str="Label Label Label Label Label Label";
fn page(css:&str,markup:&str,z:f32)->(Document,Layout){
    let d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0}}table,.table{{display:table;width:auto;border-spacing:0;padding:0;border:0}}td,.cell{{display:table-cell;padding:0;border:0;margin:0;font-size:16px;line-height:20px}}.row{{display:table-row}}{css}</style>{markup}"));
    let p=build_viewport(&d,1000,800,z,&HashMap::new(),&HashMap::new());(d,p)
}
fn rect(d:&Document,p:&Layout,id:&str)->BorderRect{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap();p.border_rects[n].unwrap()}
fn run_width(p:&Layout,text:&str)->i32{p.runs.iter().find(|r|r.text==text).unwrap().width()}
#[test]
fn cell_max_width_retains_finite_unbreakable_content_and_height(){
    for width in[0,10]{let(d,p)=page("",&format!("<table id=t><tr><td id=a style='width:{width}px;max-width:40px'>{WORDS}</td><td id=b>Data</td></tr></table>"),1.0);let a=rect(&d,&p,"a");let b=rect(&d,&p,"b");println!("minimum finite width={width} cell={a:?} value={b:?}");assert_eq!(a.width,run_width(&p,"Label"));assert_eq!(a.height,120);assert_eq!(rect(&d,&p,"t").width,a.width+b.width);assert_eq!(p.runs.iter().filter(|r|r.text=="Label").count(),6);for r in p.runs.iter().filter(|r|r.text=="Label"){assert!(r.x+r.width()<=a.x+a.width&&r.y+r.height()<=a.y+a.height);}}
    for(text,extra)in[("UnbreakableUnbreakable",""),(WORDS,"white-space:nowrap")]{let(d,p)=page("",&format!("<table id=t><tr><td id=a style='width:10px;max-width:40px;{extra}'>{text}</td><td id=b>Data</td></tr></table>"),1.0);let a=rect(&d,&p,"a");assert!(a.width>=200);for r in p.runs.iter().filter(|r|r.x<rect(&d,&p,"b").x){assert!(r.x+r.width()<=a.x+a.width);}}
}
#[test]
fn cell_max_width_retains_automatic_content_floor(){
    let(d,p)=page("",&format!("<table id=t><tr><td id=a style='max-width:40px'>{WORDS}</td><td id=b>Data</td></tr></table>"),1.0);let a=rect(&d,&p,"a");println!("minimum auto cell={a:?} table={:?}",rect(&d,&p,"t"));assert_eq!(a.width,run_width(&p,"Label"));assert_eq!(rect(&d,&p,"t").width,a.width+run_width(&p,"Data"));assert_eq!(a.height,120);
}
#[test]
fn cell_max_width_content_floor_adds_edges_once_at_zoom(){
    for z in[0.5,1.0,1.5,2.0]{for sizing in["content-box","border-box"]{let(d,p)=page("",&format!("<table id=t><tr><td id=a style='width:0;max-width:40px;padding:3px;border:2px solid green;box-sizing:{sizing}'>{WORDS}</td><td id=b>Data</td></tr></table>"),z);let edges=2*((3.0*z).round()as i32+(2.0*z).round()as i32);let a=rect(&d,&p,"a");println!("minimum edges z={z} sizing={sizing} cell={a:?}");assert_eq!(a.width,run_width(&p,"Label")+edges);assert_eq!(rect(&d,&p,"t").width,a.width+run_width(&p,"Data"));}}
}
#[test]
fn cell_max_width_content_floor_reaches_nested_css_tables(){
    let(d,p)=page("#host{display:inline-block}",&format!("<div id=host><div class=table id=outer><div class=row><div class=cell id=holder><div class=table id=inner><div class=row><div class=cell id=a style='width:0;max-width:40px'>{WORDS}</div><div class=cell id=b>Data</div></div></div></div></div></div></div>"),1.0);let a=rect(&d,&p,"a");let inner=rect(&d,&p,"inner");println!("minimum nested cell={a:?} inner={inner:?}");assert_eq!(a.width,run_width(&p,"Label"));assert_eq!(inner.width,a.width+run_width(&p,"Data"));for id in["holder","outer","host"]{assert!(rect(&d,&p,id).width>=inner.width);}
}
#[test]
fn cell_max_width_preserves_above_floor_min_width_hidden_empty_and_block_constraints(){
    for(style,expected)in[("max-width:80px",80),("width:0;min-width:80px;max-width:40px",80)]{let(d,p)=page("",&format!("<table id=t><tr><td id=a style='{style}'>{WORDS}</td><td id=b>Data</td></tr></table>"),1.0);assert_eq!(rect(&d,&p,"a").width,expected);assert_eq!(rect(&d,&p,"t").width,expected+run_width(&p,"Data"));}
    let(d,p)=page("","<table id=t><tr><td style='width:0;max-width:40px'></td><td id=b>Data</td></tr></table>",1.0);assert_eq!(rect(&d,&p,"t").width,run_width(&p,"Data"));
    for hidden in["","<td style='display:none;min-width:900px'>Hidden</td>"]{let(d,p)=page("",&format!("<table id=t><tr><td id=a style='width:100px;max-width:200px'>Label</td><td id=b>Data</td>{hidden}</tr></table>"),1.0);assert_eq!(rect(&d,&p,"a").width,100);assert_eq!(rect(&d,&p,"t").width,100+run_width(&p,"Data"));assert!(!p.runs.iter().any(|r|r.text=="Hidden"));}
    let(d,p)=page("#block{width:0;max-width:40px;padding:0;border:0}","<div id=block>Label</div>",1.0);assert_eq!(rect(&d,&p,"block").width,0);
}
