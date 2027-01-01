//! Annotated texts for scripts, which see the document without added boxes.
use super::*;

#[test]
fn scripts_read_and_change_annotated_texts() {
    let mut doc = crate::html::parse("<!doctype html><html><head><style>p{margin:0;font:16px/20px serif;width:400px}</style></head><body><p id=target>一<ruby id=ruby>漢<rt id=rt>かんかん</rt></ruby>二</p></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    let result = page.console_eval(&mut doc, &mut forms, r#"try{
var t=document.getElementById('target'),ruby=document.getElementById('ruby'),rt=document.getElementById('rt');
function same(found,wanted){if(found!==wanted)throw 'found '+found+', wanted '+wanted;}
same(CSS.supports('display','ruby'),true);same(CSS.supports('display: block ruby'),true);same(CSS.supports('ruby-position','over under'),false);
same(CSS.supports('visibility','collapse'),true);same(CSS.supports('text-justify','ruby'),true);
var style=getComputedStyle(rt);
same(style.display,'ruby-text');same(getComputedStyle(ruby).display,'ruby');same(style.fontSize,'8px');same(style.textJustify,'ruby');same(style.unicodeBidi,'isolate');same(style.whiteSpace,'nowrap');
same(style.rubyPosition,'alternate');same(style.rubyAlign,'space-around');same(style.rubyMerge,'separate');same(style.rubyOverhang,'auto');
ruby.style.rubyPosition='under alternate';same(style.rubyPosition,'alternate under');
ruby.style.rubyPosition='under over';same(style.rubyPosition,'alternate under');ruby.style.rubyPosition='';
same(t.childNodes.length,3);same(ruby.innerHTML,'漢<rt id="rt">かんかん</rt>');same(t.textContent,'一漢かんかん二');
function rect(node){var r=node.getBoundingClientRect();return [r.left,r.width,r.height]+'';}
function letters(node,from,to){var range=document.createRange();range.setStart(node,from);range.setEnd(node,to);var r=range.getBoundingClientRect();return [r.left,r.width]+'';}
same(rect(rt),'20,24,9');same(letters(ruby.firstChild,0,1),'26,12');same(letters(rt.firstChild,1,3),'26,12');same(letters(t.lastChild,0,1),'44,12');same(t.offsetHeight,27);
same(rt.getBoundingClientRect().bottom<=ruby.getBoundingClientRect().top+1,true);
rt.style.rubyPosition='under';same(t.offsetHeight,27);ruby.style.rubyPosition='under';same(rt.getBoundingClientRect().top>=ruby.getBoundingClientRect().bottom-1,true);
rt.style.visibility='collapse';same(t.offsetHeight,20);same(letters(t.lastChild,0,1),'32,12');rt.style.visibility='';
rt.textContent='漢';same(t.offsetHeight,20);rt.textContent='か';same(rect(rt),'20,12,9');
rt.remove();same(t.offsetHeight,20);same(letters(ruby.firstChild,0,1),'20,12');
ruby.style.display='block ruby';same(getComputedStyle(ruby).display,'block ruby');
document.title='done';}catch(error){document.title=String(error);}
"#);
    assert_eq!((result.errors, doc.title.as_str()), (0, "done"), "{:?}", page.report());
}

#[test]
fn scripts_read_the_rectangles_of_each_line() {
    let rects = |body: &str| {
        let mut doc = crate::html::parse(&format!("<!doctype html><html><head><style>body{{margin:0;font:16px/20px serif}}</style></head><body>{body}</body></html>"));
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
        page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
        page.start(&mut doc, &mut forms, &[]);
        let result = page.console_eval(&mut doc, &mut forms, r#"var o='';for(const e of document.querySelectorAll('[id]')){o+=e.id+':';for(const r of e.getClientRects())o+=[r.left,r.top,r.width,r.height]+';';
var r=e.getBoundingClientRect();o+='='+[r.left,r.top,r.width,r.height]+' ';}document.title=o;"#);
        assert_eq!(result.errors, 0, "{}", page.report());
        doc.title.trim().to_string()
    };
    // Containers surround their bases or annotations.
    assert_eq!(rects("<ruby><rbc id=c><rb id=b>東</rb><rb>京</rb></rbc><rtc id=t><rt>とう</rt><rt id=a>きょう</rt></rtc></ruby>"),
        "c:0,8,30,18;=0,8,30,18 b:0,8,12,18;=0,8,12,18 t:0,-1,30,9;=0,-1,30,9 a:12,-1,18,9;=12,-1,18,9");
    // On two lines they have two rectangles.
    assert_eq!(rects("<div style='width:24px;ruby-merge:merge'><ruby id=r><rb>五</rb><rbc id=c><rb>東</rb><rb>京</rb></rbc><rtc id=t><rt>と</rt><rt id=a>き</rt></rtc></ruby></div>"),
        "r:0,8,24,18;0,35,12,18;=0,8,24,45 c:12,8,12,18;0,35,12,18;=0,8,24,45 t:15,-1,6,9;3,26,6,9;=3,-1,18,36 a:3,26,6,9;=3,26,6,9");
    // So do a base and an annotation that a line ends in.
    let (edges, wrap) = ("white-space:normal;padding:0 4px 1px 3px", "white-space:normal");
    assert_eq!(rects(&format!("<div style='width:100px'><ruby><rb id=b style='{edges}'>one two three</rb><rt id=a style='{wrap}'>一二三</rt></ruby></div>")),
        "b:0,8,87,19;0,35,64,19;=0,8,87,46 a:0,-1,87,9;0,26,64,9;=0,-1,87,36");
    // Without an annotation that shows, containers still have an answer.
    assert_eq!(rects("<ruby><rbc id=c></rbc><rtc id=t></rtc></ruby>"), "c:=0,0,0,0 t:=0,0,0,0");
}
