//! What CSS makes of the text that a script hands over: one kind of line
//! break, and the sign for an unknown character for null and half ones.
//! https://drafts.csswg.org/css-syntax/#input-preprocessing
use super::*;

fn run(source: &str) {
    let mut doc = crate::html::parse("<!doctype html><body><p id=p class='a\u{fffd}b'>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    page.set_location(&crate::navigation::Location::home());
    page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
    page.start(&mut doc, &mut forms, &[]);
    let help = "var p=document.getElementById('p'),style=p.style,wrong='\\ufffd',
        breaks=['\\r\\n','\\r','\\f','\\n'],signs=['\\0','\\ud800','\\udc00'];
        function is(a,b,what){if(a!==b)throw what+': '+escape(String(a))+' instead of '+escape(String(b));}
        function name(act){try{act()}catch(error){return error.name}return 'none'}";
    let outcome = page.console_eval(&mut doc, &mut forms, &format!("{help}{source}"));
    assert_eq!(outcome.errors, 0, "{}", page.report());
}

/// Every way to set a declaration, with the text at the place of the sign.
const SET: &str = "var ways={
    cssText:function(name,value){style.cssText=name+':'+value},
    style:function(name,value){p.style=name+':'+value},
    attribute:function(name,value){p.setAttribute('style',name+':'+value)},
    setProperty:function(name,value){style.cssText='';style.setProperty(name,value)}};";

#[test]
fn line_breaks_become_one_and_null_and_half_characters_the_sign_for_unknown_ones() {
    run(&(SET.to_owned() + r#"
Object.keys(ways).forEach(function(way){
    breaks.concat(signs).forEach(function(input,index){
        var what=way+' '+index,expected='b'+(index<breaks.length?'\n':wrong)+'c';
        ways[way]('--a','b'+input+'c');
        is(style.getPropertyValue('--a'),expected,what);is(style.cssText,'--a: '+expected+';',what+' as text');is(style.length,1,what+' alone');
        if(way!=='attribute')is(p.getAttribute('style').indexOf(expected)>0,true,what+' in the attribute');
        // One line break ends a string that is not closed, and a sign does not.
        ways[way]('font-family','"a'+input+'b"');
        is(style.fontFamily,index<breaks.length?'':'"a'+wrong+'b"',what+' in a string');
        // A line break is a space between words, and a sign is a part of them.
        ways[way]('color',input+'red');
        is(style.color,index<breaks.length?'red':'',what+' before a word');
    });
});
// A drawing has the same style object.
var svg=document.createElementNS('http://www.w3.org/2000/svg','svg'),lone=document.createElement('i');
[svg,lone].forEach(function(element){
    element.style='--a:b\ud800c';is(element.style.getPropertyValue('--a'),'b'+wrong+'c',element.localName+' style');
    element.style.cssText='--a:\udc00\f';is(element.style.getPropertyValue('--a'),wrong,element.localName+' cssText');
});
// The attribute keeps what it was given.
p.setAttribute('style','--a:b\ud800\rc');is(p.getAttribute('style'),'--a:b\ud800\rc','the attribute');
// A whole character stays, and two halves make one.
style.cssText='--a:\ud83d\ude00'+'\ud83d'+'\ude00';is(style.getPropertyValue('--a'),'\ud83d\ude00\ud83d\ude00','whole characters');
"#));
}

#[test]
fn names_and_priorities_with_half_characters_are_read_too() {
    run(r#"
['\ud800','\udc00'].forEach(function(half){
    style.cssText='color:red';
    style.setProperty('color','blue',half);style.setProperty('color'+half,'blue');style.color=half;style['color']='bl'+half;
    is(style.cssText,'color: red;','nothing changes');
    is(style.getPropertyValue('color'+half),'','no such value');is(style.getPropertyPriority(half),'','no such priority');is(style.removeProperty(half+'color'),'','nothing to remove');
    is(style.length,1,'one is left');
    style.setProperty('--x'+half,'1','important');
    is(style.getPropertyValue('--x'+half),'1','the same name');is(style.getPropertyValue('--x'+wrong),'1','the name that it has');
    is(style[1],'--x'+wrong,'in the list');is(style.getPropertyPriority('--x'+half),'important','its priority');is(style.removeProperty('--x'+half),'1','removed');is(style.length,1,'one again');
    var computed=getComputedStyle(p,half);is(computed.getPropertyValue(half),'','computed value');is(computed.getPropertyPriority(half),'','computed priority');
});
"#);
}

#[test]
fn selectors_with_half_characters_match_the_sign_for_unknown_ones() {
    run(r#"
var other=document.implementation.createHTMLDocument('');other.body.innerHTML='<b class="a'+wrong+'b"></b>';
signs.forEach(function(input,index){
    var selector='.a'+input+'b';
    is(document.querySelector(selector),p,'document '+index);is(document.body.querySelector(selector),p,'element '+index);is(document.querySelectorAll(selector).length,1,'all '+index);
    is(p.matches(selector),true,'matches '+index);is(p.closest(selector),p,'closest '+index);
    is(other.querySelectorAll(selector).length,1,'another document '+index);is(other.querySelector('.a'+input),null,'not in part '+index);
    is(p.matches('.x'+input),false,'no match '+index);
    is(name(function(){document.querySelector('p >'+input+'>')}),'SyntaxError','invalid '+index);
});
breaks.forEach(function(input,index){is(document.querySelector('body'+input+'.a\\fffd b'),p,'a line break '+index);});
"#);
}

#[test]
fn other_css_text_with_half_characters_is_not_valid_and_does_not_end_the_script() {
    run(r#"
var context=document.createElement('canvas').getContext('2d');context.fillStyle='#010203';
signs.forEach(function(input,index){
    var list=matchMedia('(min-width:'+input+'1px)');is(list.media,'not all','media '+index);is(list.matches,false,'no match '+index);
    is(name(function(){new DOMMatrix('scale('+input+'2)')}),'SyntaxError','matrix '+index);
    context.fillStyle='re'+input+'d';is(context.fillStyle,'#010203','color '+index);
    is(CSS.supports('color','re'+input+'d'),false,'supports '+index);
});
breaks.forEach(function(input,index){
    is(matchMedia('(min-width:'+input+'1px)').media,'(min-width: 1px)','media with a break '+index);
    is(new DOMMatrix('scale('+input+'2)').a,2,'matrix with a break '+index);
});
"#);
}

#[test]
fn the_page_computes_the_same_from_every_place_of_a_declaration() {
    run(&(SET.to_owned() + r#"
ways['a style element']=function(name,value){style.cssText='';if(!ways.sheet){ways.sheet=document.createElement('style');document.head.append(ways.sheet)}ways.sheet.textContent='#p{'+name+':'+value+'}'};
var computed=getComputedStyle(p);
['cssText','style','attribute','setProperty','a style element'].forEach(function(way){
    breaks.concat(signs).forEach(function(input,index){
        ways[way]('--a','b'+input+'c');
        is(computed.getPropertyValue('--a'),'b'+(index<breaks.length?'\n':wrong)+'c',way+' '+index);
        ways[way]('color',input+'red');
        is(computed.color==='rgb(255, 0, 0)',index<breaks.length,way+' color '+index);
    });
});
"#));
}
