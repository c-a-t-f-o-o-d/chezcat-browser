//! Live grid CSSOM writes drive the same native layout used by paint and input.
use super::*;

fn fixture() -> (Document, Forms, Page) {
    let mut doc = crate::html::parse("<!doctype html><html><head><style>html,body{margin:0;padding:0}#g{display:grid;width:300px;grid-template-columns:100px 1fr;--Columns:1fr 1fr}#g div{height:20px;min-width:0}</style></head><body><div id=g><div id=a></div><div id=b></div><div id=c></div></div></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));
    assert_eq!(page.start(&mut doc,&mut forms,&[]).errors,0);
    (doc,forms,page)
}
fn run(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
    let result=page.console_eval(doc,forms,source);assert_eq!(result.errors,0,"{source}\n{}",page.report());
}

#[test]
fn grid_columns_cssom_mutations_relayout_native_rectangles_and_rows() {
    let (mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,r#"
var g=document.getElementById('g'),a=document.getElementById('a'),b=document.getElementById('b'),c=document.getElementById('c');
if(a.getBoundingClientRect().width!==100||b.getBoundingClientRect().x!==100||c.getBoundingClientRect().y!==20)throw 'initial columns';
g.style.gridTemplateColumns='60px 1fr';
if(g.style.gridTemplateColumns!=='60px 1fr'||a.getBoundingClientRect().width!==60||b.getBoundingClientRect().width!==240)throw 'live columns';
g.style.setProperty('grid-template-columns','repeat(3, minmax(0, 1fr))');
if(a.getBoundingClientRect().width!==100||b.getBoundingClientRect().x!==100||c.getBoundingClientRect().x!==200||c.getBoundingClientRect().y!==0)throw 'live row placement';
g.style.removeProperty('grid-template-columns');
if(g.style.gridTemplateColumns!==''||a.getBoundingClientRect().width!==100||c.getBoundingClientRect().y!==20)throw 'stylesheet restored';
"#);
}

#[test]
fn grid_columns_cssom_invalid_values_preserve_attribute_observers_and_geometry() {
    let (mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,r#"
var g=document.getElementById('g'),a=document.getElementById('a'),style=g.style,calls=0;
var observer=new MutationObserver(function(){});observer.observe(g,{attributes:true,attributeOldValue:true});
style.gridTemplateColumns={toString:function(){calls++;return '50px 1fr';}};
if(calls!==1||observer.takeRecords().length!==1||a.getBoundingClientRect().width!==50)throw 'ordered conversion';
var before=g.getAttribute('style');
style.gridTemplateColumns='minmax(1fr, 2fr)';style.gridTemplateColumns='repeat(0,1fr)';style.setProperty('grid-template-columns','-1px 1fr');
style.setProperty('grid-template-columns','90px 1fr','bad');
if(g.getAttribute('style')!==before||observer.takeRecords().length||a.getBoundingClientRect().width!==50)throw 'invalid mutation';
var threw=false;try{style.gridTemplateColumns=Symbol();}catch(e){threw=e instanceof TypeError;}
if(!threw||g.getAttribute('style')!==before)throw 'conversion error';
style.gridTemplateColumns=null;if(style.gridTemplateColumns!==''||a.getBoundingClientRect().width!==100)throw 'null removes native declaration';
style['grid-template-columns']={toString:function(){calls++;return '70px 1fr';}};
if(calls!==2||a.getBoundingClientRect().width!==70)throw 'kebab setter ordered conversion';
"#);
}

#[test]
fn grid_columns_css_text_and_case_sensitive_variables_share_live_layout() {
    let (mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,r#"
var g=document.getElementById('g'),a=document.getElementById('a');
g.style.cssText='grid-template-columns:25% 1fr;grid-template-columns:bogus';
if(g.style.getPropertyValue('grid-template-columns')!=='25% 1fr'||a.getBoundingClientRect().width!==75)throw 'whole block';
g.style.gridTemplateColumns='var(--Columns)';
if(g.style.gridTemplateColumns!=='var(--Columns)'||a.getBoundingClientRect().width!==150)throw 'variable case';
g.style.setProperty('--Columns','40px 1fr');if(a.getBoundingClientRect().width!==40)throw 'variable change';
g.style.gridTemplateColumns='var(--missing)';if(a.getBoundingClientRect().width!==300)throw 'unset substituted winner';
"#);
}

#[test]
fn grid_columns_cssom_resource_refusal_keeps_attribute_and_allows_recovery() {
    let (mut doc,mut forms,mut page)=fixture();
    let target=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("g")).unwrap();
    let before=doc.attr(target,"style").map(str::to_owned);
    page.begin_job();page.state.copy_work=32;
    let generation=page.state.dom_commits;
    assert!(Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}.set_style(target,"grid-template-columns","repeat(1000, minmax(0, 1fr))","").is_err());
    assert_eq!(doc.attr(target,"style"),before.as_deref());assert_eq!(page.state.dom_commits,generation);
    run(&mut doc,&mut forms,&mut page,"document.getElementById('g').style.gridTemplateColumns='70px 1fr';if(document.getElementById('a').getBoundingClientRect().width!==70)throw 'grid recovery';");
}
