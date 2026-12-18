//! Original caption min-content contribution and wrapper/grid width witnesses.
use super::*;
const WORD:&str="CaptionCaptionCaptionCaption";
fn page(css:&str,markup:&str,z:f32)->(Document,Layout){
    let d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0}}table,.table{{display:table;width:40px;border-spacing:0;padding:5px;border:3px solid #224488}}caption,.cap{{display:table-caption;padding:0;border:0;margin:0;font-size:16px;line-height:20px}}td,.cell{{display:table-cell;width:10px;padding:0;border:0}}{css}</style>{markup}"));
    let p=build_viewport(&d,640,600,z,&HashMap::new(),&HashMap::new());(d,p)
}
fn node(d:&Document,id:&str)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap()}
fn rect(d:&Document,p:&Layout,id:&str)->BorderRect{p.border_rects[node(d,id)].unwrap()}
#[test]
fn caption_width_definite_table_includes_caption_edges_once(){
    for z in[0.5,1.0,1.5,2.0]{for side in["top","bottom"]{
        let(d,p)=page(&format!("caption{{caption-side:{side};padding:3px;border:2px solid green;margin:0 4px}}"),&format!("<table id=t><caption id=k><a href='#caption'>{WORD}</a></caption><tr><td>Data</td></tr></table>"),z);
        let t=rect(&d,&p,"t");let k=rect(&d,&p,"k");let r=p.runs.iter().find(|r|r.text==WORD).unwrap();
        let margins=2*(4.0*z).round()as i32;let edges=2*((3.0*z).round()as i32+(2.0*z).round()as i32);
        assert_eq!(t.width,r.width()+edges+margins,"caption contribution including its edges, grid edges only once; zoom={z} side={side}");
        assert_eq!(k.x,t.x+margins/2);assert_eq!(k.width,t.width-margins);
        if side=="top"{assert_eq!(t.y,k.y+k.height);}else{assert_eq!(k.y,t.y+t.height);}
        assert_eq!(p.link_at(r.x+1,r.y+1),Some("#caption"));
    }}
}
#[test]
fn caption_width_auto_table_reaches_shrink_to_fit_parent(){
    for z in[0.5,1.0,1.5,2.0]{let(d,p)=page("table{width:auto}#wrapper{display:inline-block}",&format!("<div id=wrapper><table id=t><caption id=k>{WORD}</caption><tr><td>Data</td></tr></table></div>"),z);
        let t=rect(&d,&p,"t");let k=rect(&d,&p,"k");let w=rect(&d,&p,"wrapper");let r=p.runs.iter().find(|r|r.text==WORD).unwrap();
        assert!(t.width>=r.width(),"automatic table must include caption minimum");assert!(w.width>=t.width,"intrinsic parent must include caption-sized table");assert_eq!(k.width,t.width);
    }
}
#[test]
fn caption_width_multiple_hidden_empty_and_nested_stay_scoped(){
    let(d,p)=page(".hidden{display:none}",&format!("<div class=table id=empty><div class=cap id=only>{WORD}</div><div class='cap hidden'>{WORD}{WORD}{WORD}</div></div><table id=outer><caption>Short</caption><tr><td id=cell><table id=inner><caption id=k style='caption-side:bottom'>{WORD}</caption><tr><td>Data</td></tr></table></td></tr></table>"),1.0);
    let run=p.runs.iter().find(|r|r.text==WORD).unwrap();assert_eq!(rect(&d,&p,"empty").width,run.width());
    assert_eq!(p.runs.iter().filter(|r|r.text==WORD).count(),2);assert!(!p.runs.iter().any(|r|r.text==format!("{WORD}{WORD}{WORD}")));
    let inner=rect(&d,&p,"inner");let outer=rect(&d,&p,"outer");assert!(inner.width>=run.width());assert!(rect(&d,&p,"cell").width>=inner.width);assert!(outer.x+outer.width>=inner.x+inner.width);assert_eq!(rect(&d,&p,"k").y,inner.y+inner.height);
}
#[test]
fn caption_width_minimum_survives_table_width_constraints(){
    for style in["width:40px","width:40px;max-width:40px","width:40px;box-sizing:border-box","width:10%;max-width:20px","width:auto;max-width:20px"]{for side in["top","bottom"]{
        let(d,p)=page("#host{width:300px}",&format!("<div id=host><table id=t style='{style}'><caption id=k style='caption-side:{side}'>{WORD}</caption><tr><td>Data</td></tr></table></div>"),1.0);
        let r=p.runs.iter().find(|r|r.text==WORD).unwrap();assert!(rect(&d,&p,"t").width>=r.width(),"{style} {side}");assert_eq!(rect(&d,&p,"k").width,rect(&d,&p,"t").width);
    }}
}
