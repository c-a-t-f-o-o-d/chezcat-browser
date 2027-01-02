//! Original computed list-item marker generation and suppression witnesses.
use super::*;
fn node(d:&Document,name:&str)->usize {(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap()}
#[test]
fn computed_list_item_generation_uses_authored_display_for_non_li_elements() {
    for zoom in [0.5,1.0,2.0] {
        let d=crate::html::parse("<style>body{margin:0;padding:40px}#custom{--Display:list-item;display:var(--Display);list-style-type:circle;color:#123456}</style><div id=custom><a href='#destination'>Article</a></div>");
        let p=build_viewport(&d,640,360,zoom,&HashMap::new(),&HashMap::new());let n=node(&d,"custom");
        let runs:Vec<_>=p.runs.iter().filter(|r|r.node==n&&r.link.is_none()).collect();assert_eq!(runs.len(),1,"Authored list-item marker zoom{zoom}");
        assert_eq!(runs[0].text,"\u{25e6}");assert_eq!(runs[0].color,0x123456);assert!(runs[0].width()>0);assert_eq!(p.link_node_at(runs[0].x+1,runs[0].y+1),None);
        let link=p.runs.iter().find(|r|r.text=="Article").unwrap();assert_eq!(p.link_at(link.x+1,link.y+1),Some("#destination"));
    }
}
#[test]
fn computed_list_item_suppression_follows_block_display_even_on_li() {
    let d=crate::html::parse("<ul><li id=ordinary style='display:block;list-style-type:square'><a href='#destination'>Ordinary</a></li><li id=actual>Actual</li></ul>");let p=layout(&d,640);
    let ordinary=node(&d,"ordinary");assert!(!p.runs.iter().any(|r|r.node==ordinary&&r.link.is_none()),"A block li has no marker");
    assert!(p.runs.iter().any(|r|r.node==node(&d,"actual")&&r.text=="\u{2022}"));let link=p.runs.iter().find(|r|r.text=="Ordinary").unwrap();assert_eq!(p.link_at(link.x+1,link.y+1),Some("#destination"));
}
/// An li that is no item is not counted, and its value is set all the same.
/// https://html.spec.whatwg.org/multipage/rendering.html#lists
#[test]
fn computed_list_item_order_advances_only_actual_items_in_existing_list_scope() {
    let d=crate::html::parse("<ol start=5><li id=first>First</li><li id=ordinary value=90 style='display:block'>Ordinary</li><div id=custom style='display:list-item'>Custom</div><li id=last>Last</li></ol>");let p=layout(&d,640);
    for (name,text) in [("first","5."),("custom","91."),("last","92.")] {let n=node(&d,name);assert!(p.runs.iter().any(|r|r.node==n&&r.text==text),"{name} expected{text}");}
    assert!(!p.runs.iter().any(|r|r.node==node(&d,"ordinary")&&r.link.is_none()));for text in ["First","Ordinary","Custom","Last"]{assert!(p.runs.iter().any(|r|r.text==text));}
}
#[test]
fn computed_list_item_style_admission_and_existing_hidden_none_controls() {
    let d=crate::html::parse("<style>#custom{--Display:list-item;display:var(--Display)}</style><ul><div id=custom>Custom</div><li id=ordinary style='display:block'>Ordinary</li><li id=none style='list-style-type:none'>No marker</li><li id=hidden style='display:none'>Hidden</li></ul>");
    let styles=crate::css::compute(&d,&HashMap::new());assert_eq!(styles[node(&d,"custom")].display_alias,Some("list-item"));assert_eq!(styles[node(&d,"ordinary")].display_alias,None);
    let p=layout(&d,640);assert!(!p.runs.iter().any(|r|r.node==node(&d,"none")&&r.link.is_none()));assert!(!p.runs.iter().any(|r|r.text=="Hidden"));
}


#[test]
fn computed_list_item_html_value_stays_li_only_and_marker_none_still_counts() {
    let d=crate::html::parse("<ol start=3><div id=custom value=90 style='display:list-item'>Custom</div><li id=none style='list-style-type:none'>None</li><li id=hidden value=100 style='display:none'>Hidden</li><li id=last>Last</li><li id=override value=-7>Override</li><li id=after>After</li></ol>");let p=layout(&d,640);
    for (name,text) in [("custom","3."),("last","5."),("override","-7."),("after","-6.")] {assert!(p.runs.iter().any(|r|r.node==node(&d,name)&&r.text==text),"{name} expected{text}");}
    assert!(!p.runs.iter().any(|r|r.node==node(&d,"none")&&r.link.is_none()));assert!(!p.runs.iter().any(|r|r.text=="Hidden"));
}
