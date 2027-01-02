//! Longhands that a shorthand sets, in the style object.
//! https://drafts.csswg.org/cssom/#dom-cssstyledeclaration-getpropertyvalue
use super::*;

/// A value of each shorthand with the values of its longhands, in their order.
const CASES: &[(&str, &str, &[&str])] = &[
    ("background", "url(a.png) no-repeat left 10px / 20px auto content-box red", &["url(a.png)", "left 10px", "20px auto", "no-repeat", "scroll", "content-box", "content-box", "red"]),
    ("background", "red", &["none", "0% 0%", "auto", "repeat", "scroll", "padding-box", "border-box", "red"]),
    ("background", "50% 50% repeat-x padding-box border-box", &["none", "50% 50%", "auto", "repeat-x", "scroll", "padding-box", "border-box", "transparent"]),
    ("border", "2px solid rgb(1 2 3)", &["2px", "2px", "2px", "2px", "solid", "solid", "solid", "solid", "rgb(1 2 3)", "rgb(1 2 3)", "rgb(1 2 3)", "rgb(1 2 3)"]),
    ("border", "solid", &["medium", "medium", "medium", "medium", "solid", "solid", "solid", "solid", "currentcolor", "currentcolor", "currentcolor", "currentcolor"]),
    ("border-top", "red 3px", &["3px", "none", "red"]),
    ("border-left", "solid blue", &["medium", "solid", "blue"]),
    ("border-inline-start", "1px solid red", &["1px", "solid", "red"]),
    ("border-block", "1px solid red", &["1px", "1px", "solid", "solid", "red", "red"]),
    ("border-width", "1px 2px 3px", &["1px", "2px", "3px", "2px"]),
    ("border-style", "solid none", &["solid", "none", "solid", "none"]),
    ("border-color", "red rgb(1, 2, 3) blue lime", &["red", "rgb(1, 2, 3)", "blue", "lime"]),
    ("border-radius", "1px 2px / 3px", &["1px 3px", "2px 3px", "1px 3px", "2px 3px"]),
    ("margin", "1px auto", &["1px", "auto", "1px", "auto"]),
    ("padding", "calc(1px + 2px)", &["calc(1px + 2px)", "calc(1px + 2px)", "calc(1px + 2px)", "calc(1px + 2px)"]),
    ("inset", "1px 2px 3px 4px", &["1px", "2px", "3px", "4px"]),
    ("margin-inline", "1px 2px", &["1px", "2px"]),
    ("padding-block", "3px", &["3px", "3px"]),
    ("flex", "2", &["2", "1", "0%"]),
    ("flex", "none", &["0", "0", "auto"]),
    ("flex", "auto", &["1", "1", "auto"]),
    ("flex", "3px 2 4", &["2", "4", "3px"]),
    ("flex-flow", "wrap column", &["column", "wrap"]),
    ("flex-flow", "wrap-reverse", &["row", "wrap-reverse"]),
    ("gap", "1px 2px", &["1px", "2px"]),
    ("gap", "normal", &["normal", "normal"]),
    ("overflow", "hidden scroll", &["hidden", "scroll"]),
    ("place-content", "center space-between", &["center", "space-between"]),
    ("place-items", "center", &["center", "center"]),
    ("place-items", "safe center safe end", &["safe center", "safe end"]),
    ("place-self", "auto end", &["auto", "end"]),
    ("grid-column", "2 / span 3", &["2", "span 3"]),
    ("grid-column", "-2", &["-2", "auto"]),
    ("list-style", "square inside", &["inside", "none", "square"]),
    ("list-style", "url(a.png) none", &["outside", "url(a.png)", "none"]),
    ("list-style", "\"- \" outside", &["outside", "none", "\"- \""]),
    ("list-style", "none", &["outside", "none", "none"]),
    ("marker", "url(#m)", &["url(#m)", "url(#m)", "url(#m)"]),
    ("text-decoration", "red underline overline 2px wavy", &["underline overline", "2px", "wavy", "red"]),
    ("text-decoration", "none", &["none", "auto", "solid", "currentcolor"]),
    ("text-emphasis", "open dot red", &["open dot", "red"]),
    ("text-emphasis", "\"x\"", &["\"x\"", "currentcolor"]),
    ("text-align", "center", &["center", "auto"]),
    ("text-align", "justify-all", &["justify", "justify"]),
    ("vertical-align", "top", &["auto", "baseline", "top"]),
    ("vertical-align", "3px first middle", &["first", "middle", "3px"]),
    ("white-space", "pre-line", &["preserve-breaks", "wrap", "none"]),
    ("white-space", "nowrap discard-before", &["collapse", "nowrap", "discard-before"]),
];

#[test]
fn a_shorthand_has_the_values_of_its_longhands_and_back() {
    for (name, value, values) in CASES {
        assert!(crate::css::supports::declaration(name, value), "{name}: {value}");
        assert_eq!(split(name, value).as_deref(), Some(&values.iter().map(|value| (*value).to_owned()).collect::<Vec<_>>()[..]), "{name}: {value}");
        let whole = join(name, values).unwrap_or_else(|| panic!("{name}: {value}"));
        assert!(crate::css::supports::declaration(name, &whole), "{name}: {whole}");
        for (part, value) in parts(name).unwrap().iter().zip(*values) {
            assert!(*part == "background-attachment" || crate::css::supports::declaration(part, value), "{part}: {value}");
        }
    }
    for (name, _) in shorthands() {
        assert!(CASES.iter().any(|(known, ..)| known == name) || crate::css::logical_names::known(name) || name.starts_with("border-"), "{name} has no case");
        for value in ["inherit", "revert-layer"] {
            let values = split(name, value).unwrap();
            assert!(values.iter().all(|part| part == value), "{name}");
            assert_eq!(join(name, &vec![value; values.len()]).as_deref(), Some(value), "{name}");
        }
        assert_eq!(split(name, "var(--x)"), None, "{name}");
    }
}

#[test]
fn a_shorthand_has_the_shortest_value_of_its_longhands() {
    for (name, values, whole) in [
        ("margin", &["1px", "2px", "1px", "2px"][..], Some("1px 2px")), ("margin", &["1px", "2px", "3px", "4px"], Some("1px 2px 3px 4px")),
        ("margin", &["1px", "1px", "1px", "1px"], Some("1px")), ("margin", &["1px", "2px", "3px", "2px"], Some("1px 2px 3px")),
        ("margin", &["1px", "inherit", "1px", "1px"], None), ("border-radius", &["1px 2px", "1px 2px", "1px 2px", "1px 2px"], Some("1px / 2px")),
        ("border", &["1px", "1px", "1px", "1px", "solid", "solid", "solid", "solid", "red", "red", "red", "red"], Some("1px solid red")),
        ("border", &["1px", "2px", "1px", "1px", "solid", "solid", "solid", "solid", "red", "red", "red", "red"], None),
        ("border-top", &["medium", "none", "currentcolor"], Some("medium")), ("gap", &["1px", "1px"], Some("1px")),
        ("flex-flow", &["row", "nowrap"], Some("row")), ("flex", &["1", "1", "0%"], Some("1 1 0%")),
        ("list-style", &["outside", "none", "disc"], Some("outside")), ("list-style", &["inside", "url(a.png)", "none"], Some("inside url(a.png) none")),
        ("marker", &["none", "none", "url(#a)"], None), ("text-align", &["start", "justify"], None), ("text-align", &["justify", "justify"], Some("justify-all")),
        ("vertical-align", &["auto", "baseline", "0"], Some("baseline")), ("white-space", &["preserve", "nowrap", "none"], Some("pre")),
        ("white-space", &["preserve", "wrap", "discard-inner"], Some("preserve discard-inner")), ("text-decoration", &["none", "auto", "solid", "currentcolor"], Some("none")),
        ("background", &["none", "0% 0%", "auto", "repeat", "scroll", "padding-box", "border-box", "transparent"], Some("none")),
        ("background", &["none", "0% 0%", "cover", "repeat", "scroll", "border-box", "border-box", "red"], Some("0% 0% / cover border-box red")),
        ("background", &["none, url(a)", "0% 0%", "auto", "repeat", "scroll", "padding-box", "border-box", "red"], None),
        ("grid-column", &["1", "auto"], Some("1")), ("grid-column", &["a", "auto"], Some("a / auto")), ("grid-column", &["a", "a"], Some("a")),
        ("place-items", &["center", "start"], Some("center start")), ("overflow", &["hidden", ""], None),
    ] {
        assert_eq!(join(name, values).as_deref(), whole, "{name} {values:?}");
    }
    assert_eq!(split("background", "url(a) left / cover, red").unwrap()[..3], ["url(a), none", "left, 0% 0%", "cover, auto"]);
}

fn check(script: &str) {
    let mut doc = crate::html::parse("<!doctype html><html><body><p id=target>a</p></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    let result = page.console_eval(&mut doc, &mut forms, &[r#"try{
var s=document.getElementById('target').style,now=getComputedStyle(document.getElementById('target'));
function same(found,wanted,what){if(found!==wanted)throw (what||'')+' found '+found+', wanted '+wanted;}
function get(name){return s.getPropertyValue(name);}
function text(from,wanted){s.cssText=from;same(s.cssText,wanted||from);}
"#, script, "\ndocument.title='done';}catch(error){document.title=String(error);}"].concat());
    assert_eq!((result.errors, doc.title.as_str()), (0, "done"), "{}", page.report());
}

#[test]
fn every_longhand_can_be_read_changed_and_removed() {
    for (name, value, values) in CASES {
        let names = parts(name).unwrap();
        let pairs: String = names.iter().zip(*values).filter(|(name, _)| known(name).is_some()).map(|(name, value)| format!("['{name}','{value}'],")).collect();
        let whole = join(name, values).unwrap();
        check(&format!(r#"
var name='{name}',value='{value}',pairs=[{pairs}],whole='{whole}',reset={reset};
for(var pair of pairs){{
  s.cssText='';s.setProperty(name,value);document.title=name+' '+pair[0];
  same(get(pair[0]),pair[1],name+' read');same(get(name),value,'written');same(s.getPropertyPriority(pair[0]),'');
  same(s.removeProperty(pair[0]),pair[1],'return of '+pair[0]);same(get(pair[0]),'',name+': '+value+' without '+pair[0]);same(get(name),'','incomplete');
  for(var other of pairs)if(other!==pair)same(get(other[0]),other[1],'left of '+pair[0]);
  s.setProperty(pair[0],pair[1]);same(get(pair[0]),pair[1],'again');
  if(!reset)same(get(name),whole,'whole again');
  s.cssText='';s.setProperty(name,value,'important');same(s.getPropertyPriority(pair[0]),'important',pair[0]);
  s.setProperty(pair[0],'inherit');same(get(pair[0]),'inherit','less important');same(s.getPropertyPriority(pair[0]),'');same(get(name),'','two priorities');
  for(var other of pairs)if(other!==pair)same(s.getPropertyPriority(other[0]),'important',other[0]);
  s.setProperty(name,value);same(get(name),value,'set over it');same(get(pair[0]),pair[1],'set over '+pair[0]);same(s.getPropertyPriority(pair[0]),'');
}}
s.cssText='color: red;';s.setProperty(name,value);
for(var i=0,listed=[];i<s.length;i++)listed.push(s[i]);
for(var pair of pairs)same(listed.filter(n=>n===pair[0]).length,1,'listed '+pair[0]);
same(listed.includes(name),false,name);
s.removeProperty(name);same(s.cssText,'color: red;');
function seen(){{return pairs.map(pair=>now.getPropertyValue(pair[0])).join('|');}}
s.cssText='';s.setProperty(name,value);var shown=seen();
s.cssText='';for(var pair of pairs)s.setProperty(pair[0],pair[1]);same(seen(),shown,'the style of the longhands');if(!reset)same(get(name),whole,'from the longhands');
same(s.removeProperty(name),reset?'':whole);same(s.cssText,'','all gone');"#, reset = *name == "background"));
    }
}

#[test]
fn a_change_goes_behind_what_would_win_over_it() {
    check(r#"
s.cssText='row-gap:1px;gap:2px 3px';s.rowGap='4px';same(get('row-gap'),'4px');same(get('gap'),'4px 3px');
text('border: 1px solid red; border-top-color: blue;');same(get('border-top'),'1px solid blue');same(get('border'),'');same(get('border-color'),'blue red red');
s.borderTopColor='red';same(get('border'),'1px solid red');
s.cssText='margin-top:1px;margin:2px';s.marginTop='3px';same(get('margin'),'3px 2px 2px');
s.cssText='text-decoration-line:overline;text-decoration:underline';s.textDecorationLine='line-through';same(get('text-decoration'),'line-through');same(now.textDecorationLine,'line-through');
s.cssText='margin:2px';s.setProperty('margin-top','');same(s.cssText,'margin-right: 2px; margin-bottom: 2px; margin-left: 2px;');
s.cssText='border:1px solid red;border-left:0 none blue';s.removeProperty('border-color');
same(get('border-color'),'');same(get('border-left-width'),'0');same(get('border-top-width'),'1px');same(get('border-left-style'),'none');
"#);
}

#[test]
fn a_change_that_changes_nothing_leaves_the_text() {
    check(r#"
var e=document.getElementById('target');
for(var pair of [['gap:1px 2px','row-gap','1px'],['row-gap:5px;gap:1px 2px','row-gap','1px'],['margin:1px','padding-top',''],['gap:1px','color',''],['row-gap:1px;column-gap:1px','gap','1px']]){
  e.setAttribute('style',pair[0]);s.setProperty(pair[1],pair[2]);
  if(pair[0]!=='gap:1px 2px')same(e.getAttribute('style'),pair[0],pair[1]);same(get(pair[1]),pair[2]);
}
e.setAttribute('style','gap:nothing;row-gap:1px');same(s.length,1);same(get('gap'),'');s.removeProperty('column-gap');same(e.getAttribute('style'),'gap:nothing;row-gap:1px');
"#);
}

#[test]
fn a_shorthand_that_waits_for_its_variables_stays_whole() {
    check(r#"
for(var pair of [['gap','row-gap'],['list-style','list-style-type'],['border-top','border-top-color'],['flex','flex-grow']]){
  s.cssText='';s.setProperty(pair[0],'var(--x)');
  same(get(pair[0]),'var(--x)');same(get(pair[1]),'',pair[1]);
  s.removeProperty(pair[1]);same(s.cssText,pair[0]+': var(--x);');
  s.setProperty(pair[1],'inherit');same(get(pair[1]),'inherit');same(get(pair[0]),'');
}
s.cssText='border:var(--b)';same(get('border-top'),'');same(get('border-width'),'');
"#);
}

#[test]
fn names_are_listed_where_their_winner_stands() {
    check(r#"
function names(text){s.cssText=text;return Array.from({length:s.length},(_, i)=>s.item(i)).join(' ');}
same(names('white-space:pre'),'white-space-collapse text-wrap-mode white-space-trim');
same(names('white-space:pre;white-space-collapse:collapse'),'text-wrap-mode white-space-trim white-space-collapse');
same(names('white-space:pre!important;color:red;white-space-collapse:collapse'),'white-space-collapse text-wrap-mode white-space-trim color');
same(names('list-style-type:square;list-style:inside'),'list-style-position list-style-image list-style-type');
same(names('list-style:1px'),'');same(names('grid-column:1;grid-column-start:2'),'grid-column-end grid-column-start');
same(names('marker:none;color:red'),'marker-start marker-mid marker-end color');
"#);
}

#[test]
fn the_list_style_of_a_script_is_that_of_the_page() {
    check(r#"
s.listStyle='square inside';same(s.listStyle,'square inside');same(now.listStyleType,'square');same(now.listStylePosition,'inside');
s.listStyleType='circle';same(s.listStyle,'inside circle');same(now.listStyleType,'circle');same(now.listStylePosition,'inside');
s.listStylePosition='';same(s.listStyle,'');same(now.listStylePosition,'outside');
s.listStyle='none';same(now.listStyleType,'none');s.listStyle='square circle';same(s.listStyle,'none');
s.setProperty('list-style','url(a.png) inside','important');same(s.getPropertyPriority('list-style'),'important');same(s.getPropertyPriority('list-style-image'),'important');
same(s.listStyleImage,'url(a.png)');same(s.cssText,'list-style: url(a.png) inside !important;');
s.listStyle=null;same(s.length,0);same('listStyle' in s&&'list-style' in s,true);same(CSS.supports('list-style','square inside'),true);
"#);
}

#[test]
fn a_kept_style_object_lists_what_is_left() {
    check(r#"
function names(){return Array.from({length:s.length},(_, i)=>s[i]).join(' ');}
var kept=document.getElementById('target').style;
s.cssText='margin:1px;color:red!important;margin-left:2px;color:blue';
same(names(),'margin-top margin-right margin-bottom color margin-left');same(get('color'),'red');same(get('margin'),'1px 1px 1px 2px');
s.removeProperty('margin-left');same(names(),'margin-top margin-right margin-bottom color');s.marginLeft='3px';same(names(),'margin-top margin-right margin-bottom color margin-left');
same(s[5],undefined);same(s.item(5),'');same(s[99999],undefined);same(s.item(-1),'');same(get('nothing'),'');same(5 in s,false);
s.cssText='';same(s.length,0);same(s[0],undefined);same(s.item(0),'');
same(kept===s&&kept===document.getElementById('target').style,true);
"#);
}

#[test]
fn reading_follows_names_and_leaves_the_text() {
    check(r#"
var e=document.getElementById('target');
var raw='CoLoR:red;--Color:a;--color:b!IMPORTANT;margin:1px !ImPoRtAnT;margin-top:2px;padding:1px;padding-left:2px!important;gap:var(--x)';e.setAttribute('style',raw);
same(get('COLOR'),'red');same(get('--Color'),'a');same(get('--color'),'b');same(get('--COLOR'),'');
same(get('MARGIN'),'1px');same(get('Margin-Top'),'1px');same(get('padding'),'');same(get('padding-left'),'2px');same(get('inset'),'');
same(get('gap'),'var(--x)');same(get('row-gap'),'');
function rank(name){return s.getPropertyPriority(name);}
same(rank('--color'),'important');same(rank('--Color'),'');same(rank('--COLOR'),'');same(rank('MARGIN'),'important');same(rank('margin-top'),'important');
same(rank('padding'),'');same(rank('padding-left'),'important');same(rank('padding-top'),'');same(rank('inset'),'');same(rank('nothing'),'');
same(e.getAttribute('style'),raw,'nothing is written');
s.removeProperty('margin-top');same(get('margin'),'');same(get('margin-left'),'1px');
"#);
}

#[test]
fn an_empty_value_comes_before_a_wrong_priority() {
    check(r#"
var e=document.getElementById('target');
s.cssText='width:1px;border:1px solid red;color:blue';
s.setProperty('border-top-width','2px','nothing');same(get('border'),'1px solid red');s.setProperty('border','2px solid red','!important');same(get('border'),'1px solid red');
s.setProperty('border-top-width','2px !important');same(get('border'),'1px solid red');s.setProperty('border-top-width','wide');same(get('border'),'1px solid red');
s.setProperty('border-top-width','','nothing');same(get('border'),'');same(get('border-top-width'),'');same(get('border-left-width'),'1px');
s.setProperty('border','','nothing');same(s.cssText,'width: 1px; color: blue;');
s.setProperty('nothing','1px');s.setProperty('nothing','');same(s.cssText,'width: 1px; color: blue;');
s.setProperty('width','3px','IMPORTANT');same(s.getPropertyPriority('width'),'important');
for(var change of [()=>now.setProperty('color','red'),()=>now.setProperty('color',''),()=>now.removeProperty('color'),()=>{now.cssText='';}]){
  var name='';try{change();}catch(error){name=error.name;}same(name,'NoModificationAllowedError');
}
same(s.cssText,'width: 3px !important; color: blue;');
"#);
}

#[test]
fn a_side_goes_behind_its_other_name() {
    check(r#"
function names(){return Array.from({length:s.length},(_, i)=>s[i]).join(' ');}
var e=document.getElementById('target');
s.cssText='margin-left:1px;color:red;margin-inline-start:2px';s.marginLeft='3px';same(names(),'color margin-inline-start margin-left');
s.setProperty('margin-inline-start','4px');same(names(),'color margin-left margin-inline-start');
var raw=e.getAttribute('style');s.setProperty('margin-inline-start','4px');same(e.getAttribute('style'),raw,'no change');
s.direction='rtl';s.marginInlineStart='5px';same(names(),'color margin-left margin-inline-start direction');
s.cssText='margin:1px;margin-inline:2px;width:3px';s.marginLeft='4px';same(names(),'margin-top margin-right margin-bottom margin-inline-start margin-inline-end width margin-left');
same(get('margin-inline'),'2px');same(get('margin'),'1px 1px 1px 4px');same(get('width'),'3px');
s.cssText='margin-inline:1px;margin-left:2px';s.marginInlineStart='3px';same(names(),'margin-inline-end margin-left margin-inline-start');
"#);
}

#[test]
fn removal_gives_the_value_and_writes_only_then() {
    check(r#"
var e=document.getElementById('target');
var raw='/* a */gap:1px 2px;padding:1px;padding-top:2px!important;--Side:a';e.setAttribute('style',raw);
same(s.removeProperty('inset'),'');same(s.removeProperty('--side'),'');same(s.removeProperty('nothing'),'');same(s.removeProperty('border-top'),'');
same(e.getAttribute('style'),raw,'nothing is written');
same(s.removeProperty('GAP'),'1px 2px');same(s.removeProperty('padding'),'','two priorities');same(s.removeProperty('--Side'),'a');same(s.length,0);
s.cssText='border-top:1px solid red;color:blue';same(s.removeProperty('border-width'),'');same(s.cssText,'border-top-style: solid; border-top-color: red; color: blue;');
"#);
}

#[test]
fn a_background_that_its_longhands_cannot_say_stays_whole() {
    check(r#"
s.cssText='background:url(a.png), url(b.png) red';same(get('background-color'),'red');same(get('background-image'),'url(a.png), url(b.png)');
same(s.removeProperty('background-color'),'red');same(s.cssText,'background: url(a.png), url(b.png) red;');
s.cssText='background:red fixed';s.removeProperty('background-color');same(s.cssText,'background: red fixed;');
s.cssText='background:red scroll';s.removeProperty('background-color');same(s.cssText.includes('background:'),false);same(get('background-clip'),'border-box');
"#);
}
