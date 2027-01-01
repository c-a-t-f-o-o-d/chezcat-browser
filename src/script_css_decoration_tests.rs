//! The lines of text for scripts.
use super::*;

#[test]
fn scripts_read_and_change_marks() {
    run("text-emphasis:open dot", r#"
same(style.textEmphasis,'open dot');same(style.textEmphasisStyle,'open dot');same(style.textEmphasisColor,'rgb(1, 2, 3)');same(style.textEmphasisPosition,'over');same(style.getPropertyValue('text-emphasis'),'open dot');
var high=t.getBoundingClientRect().height;same(high>20,true);
t.style.textEmphasis='none';same(t.getBoundingClientRect().height,20);same(getComputedStyle(b).textEmphasisStyle,'none');
t.setAttribute('style','text-emphasis:"Ab" red');same(t.style.textEmphasis,'"Ab" red');same(getComputedStyle(b).textEmphasis,'"Ab" rgb(255, 0, 0)');
t.style.textEmphasis='triangle red';same(t.style.textEmphasis,'triangle red');same(getComputedStyle(b).textEmphasis,'triangle rgb(255, 0, 0)');
t.style.textEmphasisStyle='nonsense';t.style.textEmphasisStyle='sesame';same(style.textEmphasis,'sesame rgb(255, 0, 0)');
t.style.textEmphasisPosition='left under';same(getComputedStyle(b).textEmphasisPosition,'under left');same(t.getBoundingClientRect().height,high);
t.style.textEmphasis='';same(style.textEmphasis,'open dot');same(t.style.cssText,'text-emphasis-position: left under;');
var yes=[['text-emphasis','dot red'],['text-emphasis','"x"'],['text-emphasis-style','open'],['text-emphasis-color','rgb(0 0 0 / 50%)'],['text-emphasis-position','under left']];
var no=[['text-emphasis','dot dot'],['text-emphasis-style','square'],['text-emphasis-position','left'],['text-emphasis-skip','spaces']];"#);
}

#[test]
fn scripts_read_and_change_shadows() {
    run("text-shadow:1px 2px 3px red", r#"
same(style.textShadow,'rgb(255, 0, 0) 1px 2px 3px');same(style.getPropertyValue('text-shadow'),'rgb(255, 0, 0) 1px 2px 3px');same(getComputedStyle(b).textShadow,'rgb(255, 0, 0) 1px 2px 3px');
var high=t.getBoundingClientRect().height,wide=document.documentElement.scrollWidth;
t.style.textShadow='1em 500px, blue 900px 0 2px';same(t.style.textShadow,'1em 500px, blue 900px 0 2px');same(style.textShadow,'rgb(1, 2, 3) 16px 500px 0px, rgb(0, 0, 255) 900px 0px 2px');
same(t.getBoundingClientRect().height,high);same(document.documentElement.scrollWidth,wide);
t.style.textShadow='1px';t.style.textShadow='1px 2px -3px';same(t.style.textShadow,'1em 500px, blue 900px 0 2px');
t.style.textShadow='none';same(style.textShadow,'none');t.style.textShadow='';same(style.textShadow,'rgb(255, 0, 0) 1px 2px 3px');
var yes=[['text-shadow','none'],['text-shadow','1px 1px'],['text-shadow','inset 0 0 2px 1px red, 1px 1px']];
var no=[['text-shadow','1px'],['text-shadow','1px 1px 10%'],['text-shadow','1px 1px,'],['text-shadow','red']];"#);
}

#[test]
fn scripts_read_and_change_the_lines_of_text() {
    run("text-decoration:underline", r#"
same(style.textDecoration,'underline');same(style.textDecorationLine,'underline');same(style.textDecorationStyle,'solid');same(style.textDecorationColor,'rgb(1, 2, 3)');same(style.textDecorationThickness,'auto');
same(style.textDecorationSkipInk,'auto');same(style.textUnderlinePosition,'auto');same(style.textUnderlineOffset,'auto');
same(getComputedStyle(b).textDecorationLine,'none');same(getComputedStyle(s).getPropertyValue('text-decoration'),'line-through');
t.style.textDecorationColor='rgb(255 0 0 / 50%)';same(style.textDecorationColor,'rgba(255, 0, 0, 0.5)');
t.style.textDecoration='overline wavy 2px';same(style.textDecoration,'overline 2px wavy');same(t.style.textDecoration,'overline wavy 2px');
t.style.textDecorationLine='line-through';t.style.textDecorationLine='nonsense';same(t.style.textDecorationLine,'line-through');same(style.textDecoration,'line-through 2px wavy');t.style.textDecorationLine='';
t.style.textUnderlineOffset='1em';same(getComputedStyle(b).textUnderlineOffset,'16px');
t.style.textUnderlinePosition='right under';same(getComputedStyle(b).textUnderlinePosition,'under right');
t.style.textDecorationSkipInk='none';same(getComputedStyle(b).textDecorationSkipInk,'none');
t.style.textDecoration='';same(style.textDecoration,'underline');t.style.textDecorationStyle='dotted';same(t.style.cssText.indexOf('text-decoration-style: dotted')>=0,true);
var yes=[['text-decoration','line-through'],['text-decoration','underline wavy red 2px'],['text-decoration-line','overline underline'],['text-decoration-style','double'],['text-decoration-color','transparent'],['text-decoration-thickness','from-font'],['text-underline-offset','calc(1px + 2%)'],['text-underline-position','under left'],['text-decoration-skip-ink','all']];
var no=[['text-decoration','blink'],['text-decoration-line','underline blink'],['text-decoration-line','underline red'],['text-decoration-style','solid double'],['text-decoration-thickness','2'],['text-underline-position','auto under']];"#);
}

fn run(rule: &str, script: &str) {
    let mut doc = crate::html::parse(&format!("<!doctype html><html><head><style>p{{margin:0;font:16px/20px serif;color:#010203;{rule}}}</style></head><body><p id=target>a<b id=b>b</b><s id=s>c</s></p></body></html>"));
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    let result = page.console_eval(&mut doc, &mut forms, &[r#"try{
var t=document.getElementById('target'),b=document.getElementById('b'),s=document.getElementById('s');
function same(found,wanted){if(found!==wanted)throw 'found '+found+', wanted '+wanted;}
var style=getComputedStyle(t);
"#, script, r#"
for(var e of yes)same(e+CSS.supports(e[0],e[1]),e+'true');for(var e of no)same(e+CSS.supports(e[0],e[1]),e+'false');
document.title='done';}catch(error){document.title=String(error);}
"#].concat());
    assert_eq!((result.errors, doc.title.as_str()), (0, "done"), "{:?}", page.report());
}
