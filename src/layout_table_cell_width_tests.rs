//! Original constrained-cell preferred contribution witnesses.
use super::*;
const WORDS:&str="Label Label Label Label Label Label";
fn page(css:&str,markup:&str,z:f32)->(Document,Layout){
    let d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0}}table,.table{{display:table;width:auto;border-spacing:0;padding:0;border:0}}td,.cell{{display:table-cell;padding:0;border:0;margin:0;font-size:16px;line-height:20px}}.row{{display:table-row}}{css}</style>{markup}"));
    let p=build_viewport(&d,1000,800,z,&HashMap::new(),&HashMap::new());(d,p)
}
fn rect(d:&Document,p:&Layout,id:&str)->BorderRect{let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap();p.border_rects[n].unwrap()}
fn run_width(p:&Layout,text:&str)->i32{p.runs.iter().find(|r|r.text==text).unwrap().width()}
#[test]
fn cell_finite_preferred_wraps_and_retains_content_height(){
    let(d,p)=page("",&format!("<table id=t><tr><td id=a style='width:100px'>{WORDS}</td><td id=b>Data</td></tr></table>"),1.0);
    let a=rect(&d,&p,"a");let b=rect(&d,&p,"b");let t=rect(&d,&p,"t");println!("finite preferred label={a:?} value={b:?} table={t:?}");
    assert_eq!(a.width,100);assert_eq!(b.width,run_width(&p,"Data"));assert_eq!(t.width,a.width+b.width);assert_eq!(a.height,120);assert_eq!(t.height,120);assert_eq!(p.runs.iter().filter(|r|r.text=="Label").count(),6);
    for r in p.runs.iter().filter(|r|r.text=="Label"){assert!(r.x>=a.x&&r.x+r.width()<=a.x+a.width&&r.y+r.height()<=a.y+a.height);}
}
#[test]
fn cell_zero_preferred_keeps_unbreakable_word_floor(){
    let(d,p)=page("",&format!("<table id=t><tr><td id=a style='width:0'>{WORDS}</td><td id=b>Data</td></tr></table>"),1.0);
    let a=rect(&d,&p,"a");println!("zero preferred cell={a:?} table={:?}",rect(&d,&p,"t"));assert_eq!(a.width,run_width(&p,"Label"));assert_eq!(a.height,120);assert_eq!(rect(&d,&p,"t").width,a.width+run_width(&p,"Data"));
}
#[test]
fn cell_preferred_edges_and_zoom_are_added_once(){
    for z in[0.5,1.0,1.5,2.0]{for box_sizing in["content-box","border-box"]{
        let(d,p)=page("",&format!("<table id=t><tr><td id=a style='width:100px;padding:3px;border:2px solid green;box-sizing:{box_sizing}'>{WORDS}</td><td id=b>Data</td></tr></table>"),z);
        let edges=2*((3.0*z).round()as i32+(2.0*z).round()as i32);let declared=(100.0*z).round()as i32;let expected=if box_sizing=="border-box"{declared}else{declared+edges};
        let a=rect(&d,&p,"a");println!("edges preferred z={z} sizing={box_sizing} cell={a:?}");assert_eq!(a.width,expected);assert_eq!(rect(&d,&p,"t").width,expected+run_width(&p,"Data"));
    }}
}
#[test]
fn cell_preferred_reaches_nested_css_table_wrapper(){
    let(d,p)=page("#host{display:inline-block}",&format!("<div id=host><div class=table id=outer><div class=row><div class=cell id=holder><div class=table id=inner><div class=row><div class=cell id=a style='width:100px'>{WORDS}</div><div class=cell id=b>Data</div></div></div></div></div></div></div>"),1.0);
    let a=rect(&d,&p,"a");let inner=rect(&d,&p,"inner");println!("nested preferred cell={a:?} inner={inner:?} host={:?}",rect(&d,&p,"host"));assert_eq!(a.width,100);assert_eq!(inner.width,100+run_width(&p,"Data"));for id in["holder","outer","host"]{assert!(rect(&d,&p,id).width>=inner.width);}
}
#[test]
fn cell_preferred_preserves_auto_percentage_nowrap_hidden_and_long_words(){
    for width in["auto","25%"]{let(d,p)=page("",&format!("<table id=t><tr><td id=a style='width:{width}'>{WORDS}</td><td id=b>Data</td><td style='display:none;width:900px'>Hidden</td></tr></table>"),1.0);assert!(rect(&d,&p,"a").width>=run_width(&p,"Label"));let(d2,p2)=page("",&format!("<table id=t><tr><td id=a style='width:{width}'>{WORDS}</td><td id=b>Data</td></tr></table>"),1.0);for id in["t","a","b"]{assert_eq!(rect(&d,&p,id).width,rect(&d2,&p2,id).width,"hidden cell must not contribute");}assert!(!p.runs.iter().any(|r|r.text=="Hidden"));}
    for (text,extra) in[("UnbreakableUnbreakable",""),(WORDS,"white-space:nowrap")]{let(d,p)=page("",&format!("<table id=t><tr><td id=a style='width:10px;{extra}'>{text}</td><td id=b>Data</td></tr></table>"),1.0);let a=rect(&d,&p,"a");let runs=p.runs.iter().filter(|r|r.y==a.y&&r.x<a.x+a.width).collect::<Vec<_>>();assert!(a.width>=200);assert!(runs.iter().all(|r|r.x+r.width()<=a.x+a.width));}
    let(d,p)=page("","<table id=t><tr><td id=a style='width:100px'></td><td id=b>Data</td></tr></table>",1.0);assert_eq!(rect(&d,&p,"a").width,100);assert_eq!(rect(&d,&p,"t").width,100+run_width(&p,"Data"));
}
