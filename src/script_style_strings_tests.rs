//! The style object takes the values that a style sheet takes.
//! https://drafts.csswg.org/cssom/#dom-cssstyledeclaration-setproperty
use super::*;

fn check(script: &str) { check_all(&[script]); }

/// Each script runs alone in the same page.
fn check_all(scripts: &[&str]) {
    let mut doc = crate::html::parse("<!doctype html><html><body><p id=target title=t>a</p></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    for script in scripts {
        let result = page.console_eval(&mut doc, &mut forms, &[r#"try{
var t=document.getElementById('target'),style=t.style;
function same(found,wanted,what){if(found!==wanted)throw (what||'')+' found '+found+', wanted '+wanted;}
"#, script, "\ndocument.title='done';}catch(error){document.title=String(error);}"].concat());
        assert_eq!((result.errors, doc.title.as_str()), (0, "done"), "{}", page.report());
    }
}

/// Each value goes through every way of setting it, between two others.
const WAYS: &str = r#"
function all(name,member,value){
  var ways=[function(){style.setProperty(name,value);},function(){style[member]=value;},
    function(){style.cssText='color: red; '+name+': '+value+'; width: 3px';},
    function(){t.setAttribute('style','color: red; '+name+': '+value+'; width: 3px');}];
  for(var way of ways){
    t.setAttribute('style','color: red; width: 3px');way();
    same(style.getPropertyValue(name),value,name);same(style[member],value,member);
    same(style.color,'red',value);same(style.width,'3px',value);same(style.length,3,value);
    style.height='4px';same(style.getPropertyValue(name),value,'after another');
    style.setProperty(name,value,'important');same(style.getPropertyPriority(name),'important',value);
    same(style.removeProperty(name),value);same(style.cssText,'color: red; width: 3px; height: 4px;');
  }
}
"#;

#[test]
fn a_string_can_hold_what_ends_a_declaration() {
    check(&[WAYS, r#"
all('content','content','"a"');
all('content','content','"a;b!c{d}@e(" attr(title)');
all('content','content','"url(x)" / "y"');
all('content','content',"'\"' open-quote");
all('content','content','"\\"; color: blue"');
all('content','content','"\\201c"');
all('quotes','quotes','"<" ">" "{" "}"');
all('textOverflow'.replace('O','-o'),'textOverflow','";"');
all('text-overflow','textOverflow','ellipsis');
all('font-family','fontFamily','x\\;y');
"#].concat());
}

#[test]
fn a_value_that_the_property_does_not_take_changes_nothing() {
    check(r#"
var kept=[['content','"a"'],['quotes','"a" "b"'],['text-overflow','"a"'],['color','red'],['width','1px']];
var bad=['"a\nb"','"a" x"','"a"; color: blue','"a" !important','"a" }','"a" @x','"a" url(b.png)','\\','"a" "b" "c" nothing'];
for(var pair of kept)for(var value of bad){
  t.removeAttribute('style');style.setProperty(pair[0],pair[1]);var before=style.cssText;
  style.setProperty(pair[0],value);same(style.cssText,before,pair[0]+' '+value);
}
for(var name of ['color','width','z-index','display','background-image']){
  t.removeAttribute('style');style.setProperty(name,'"a"');same(style.cssText,'',name);
}
"#);
}

#[test]
fn a_string_without_an_end_is_closed() {
    check(r#"style.content='"a';same(style.content,'"a"');style.width='1px';same(style.width,'1px');same(style.content,'"a"');"#);
}

#[test]
fn escaped_words_are_supported_like_the_words() {
    check(r#"
for(var e of [['z-index','\\61uto'],['pointer-events','\\6eone'],['grid-template-columns','\\61uto'],['float','l\\65 ft'],['display','bl\\6f ck']]){
  same(CSS.supports(e[0],e[1]),true,e[0]);same(CSS.supports('('+e[0]+':'+e[1]+')'),true,e[0]);
}
same(CSS.supports('z-index','\\31'),false,'an escaped digit is a name');
same(CSS.supports('z-index','"auto"'),false,'a string is no word');
same(CSS.supports('pointer-events','\\6e ones'),false);
"#);
}

#[test]
fn the_priority_of_white_space_can_be_read() {
    check(r#"
for(var name of ['white-space','white-space-collapse','text-wrap-mode','white-space-trim']){
  t.removeAttribute('style');same(style.getPropertyPriority(name),'',name);
}
t.removeAttribute('style');style.setProperty('white-space','pre','important');
same(style.getPropertyPriority('white-space'),'important');same(style.getPropertyValue('white-space'),'pre');
same(style.getPropertyPriority('white-space-collapse'),'important','part');same(style.getPropertyPriority('text-wrap-mode'),'important','part');
style.setProperty('white-space','pre');same(style.getPropertyPriority('white-space'),'');
t.setAttribute('style','white-space:nowrap!important;text-wrap-mode:wrap');same(style.getPropertyPriority('white-space'),'important','attribute');
"#);
}

#[test]
fn computed_styles_follow_strings_of_the_style_object() {
    check(r#"
var now=getComputedStyle(t);
style.quotes='"<;" "}>"';same(now.quotes,'"<;" "}>"');
style.textOverflow='"!;"';same(now.textOverflow,'"!;"');
style.cssText='text-overflow:"}"';same(now.textOverflow,'"}"');same(now.quotes,'auto');
"#);
}

#[test]
fn every_property_takes_the_same_values_in_all_places() {
    let values = r##"var values=['"a"','"a;b!c{d}@e("',"'a' 'b'",'"<" ">" "{" "}"','"a" / "b"','attr(title) "x"','open-quote "x"','"a" x"','"a" "b" "c"','"a\nb"',
'"a" url(b.png)','url(a.png)','url("a;b.png")','url(#a)','\\61uto','\\6eone','clip "-"','ell\\69psis','x\\;y','x\\','@x','zz-none','[a] 1px'];
"##;
    // Style sheets show pictures in `content` and in markers. Scripts cannot
    // set them yet.
    let scripts: Vec<String> = script_inline_style::PROPERTIES.iter().map(|name| format!(r#"{values}var name='{name}';if(name==='content'||name==='list-style-image')values=values.filter(function(value){{return !value.includes('url(');}});
for(var value of values){{
  t.removeAttribute('style');style.setProperty(name,value);var one=style.getPropertyValue(name)!=='';
  style.cssText=name+': '+value;var two=style.getPropertyValue(name)!=='';
  same(one,CSS.supports(name,value),name+' '+value);same(two,one,name+' text '+value);
}}"#)).collect();
    check_all(&scripts.iter().map(String::as_str).collect::<Vec<_>>());
}
