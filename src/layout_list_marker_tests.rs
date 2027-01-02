//! Original marker symbol, native text and ownership witnesses.
use super::*;
#[test]
fn predefined_marker_layout_emits_distinct_symbols_without_changing_content_or_links() {
    for zoom in [0.5,1.0,2.0] {
        let d=crate::html::parse("<style>body{margin:0;padding:0}ul{margin:0;padding-left:40px}li{font-size:16px;color:#123456;line-height:24px}</style><ul><li id=disc style='list-style-type:disc'><a href='#one'>First</a></li><li id=circle style='list-style-type:circle'>Second</li><li id=square style='list-style-type:square'>Third</li></ul>");
        let p=build_viewport(&d,640,360,zoom,&HashMap::new(),&HashMap::new());
        for(name,symbol)in[("disc","\u{2022}"),("circle","\u{25e6}"),("square","\u{25aa}")] {
            let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap();
            let r=p.runs.iter().find(|r|r.node==n&&r.link.is_none()).expect("Native marker run");
            assert_eq!(r.text,symbol,"{name} at zoom{zoom}");assert_eq!(r.color,0x123456);assert!(r.width()>0);
            assert!(p.link_node_at(r.x+r.width()/2,r.y+r.height()/2).is_none());
        }
        let r=p.runs.iter().find(|r|r.text=="First").unwrap();assert_eq!(p.link_at(r.x+1,r.y+1),Some("#one"));
        assert_eq!(p.runs.iter().filter(|r|matches!(r.text.as_str(),"First"|"Second"|"Third")).count(),3);
    }
}
#[test]
fn predefined_marker_layout_decimal_none_and_hidden_controls() {
    let d=crate::html::parse("<ol start=-2><li>A</li><li value=7>B</li><li>C</li><li style='list-style-type:none'>D</li><li style='display:none'>Hidden</li></ol>");let p=layout(&d,640);
    for s in ["-2.","7.","8.","A","B","C","D"] {assert!(p.runs.iter().any(|r|r.text==s),"{s}");}
    assert!(!p.runs.iter().any(|r|r.text=="9."||r.text=="Hidden"));
}

/// Markers show the counter of the list, also where the boxes of a page are
/// laid out more than once or in another order.
#[test]
fn predefined_marker_layout_follows_the_counters_of_the_page() {
    let markers = |sheet: &str, body: &str| {
        let d = crate::html::parse(&format!("<!doctype html><style>li,i{{list-style-type:decimal}}{sheet}</style>{body}"));
        let p = layout(&d, 640);
        let mut runs: Vec<_> = p.runs.iter().filter(|run| run.text.ends_with('.')).map(|run| (run.y, run.x, run.text.clone())).collect();
        runs.sort();
        runs.into_iter().map(|run| run.2).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(markers("", "<ol reversed><li>a<li>b<li>c</ol>"), "3. 2. 1.");
    assert_eq!(markers("li{counter-increment:list-item 5}", "<ol start=3><li>a<li>b</ol>"), "7. 12.");
    assert_eq!(markers("ol{display:flex;flex-direction:column}li{padding:3px}", "<ol><li>a<li>b<li>c</ol>"), "1. 2. 3.");
    assert_eq!(markers("ol{display:flex;flex-direction:column-reverse}", "<ol><li>a<li>b<li>c</ol>"), "3. 2. 1.");
    assert_eq!(markers("li::first-line{color:red}li::first-letter{color:blue}", "<ol><li>ab<li>cd<ol><li>ef</ol><li>gh</ol>"), "1. 2. 1. 3.");
    assert_eq!(markers("p::before{content:'x';display:list-item;list-style:decimal}", "<div><p>a</p><p>b</p></div>"), "1. 1.");
    assert_eq!(markers("div{counter-reset:list-item 4}p::before{content:'x';display:list-item;list-style:decimal}", "<div><p>a</p><p>b</p></div>"), "5. 6.");
}
