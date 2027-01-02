//! The geometry properties of drawings in `getComputedStyle()`.
//! https://www.w3.org/TR/SVG2/geometry.html
use super::*;

/// Run checks `same(found, wanted, name)` and give what went wrong.
fn run(markup: &str, script: &str) -> String {
    let mut doc = crate::html::parse(markup);
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    let script = format!("var wrong=[];
function at(id){{return document.getElementById(id);}}
function same(found,wanted,name){{if(found!==wanted)wrong.push(name+': '+(found&&found.nodeName||found)+' and not '+(wanted&&wanted.nodeName||wanted));}}
{script}
document.title=wrong.join('\\n')||'done';");
    let result = page.console_eval(&mut doc, &mut forms, &script);
    assert_eq!(result.errors, 0, "{}", page.report());
    doc.title.as_str().to_owned()
}

#[test]
fn computed_geometry_has_the_winning_values() {
    let markup = "<!doctype html><style>#a{x:10px;width:30%;rx:2em;font-size:10px}#b{cx:calc(10% + 5px);cy:calc(10% - 1in);r:0%}#c{ry:3px;rx:min(10%,5px)}#e{rx:calc(-5%);ry:calc(-5px)}#d{x:.1em;y:inherit;r:-3px}</style>\
        <body><p id=p></p><svg id=svg y=4><rect id=a y=7 height=5 rx=1></rect><circle id=b r=9></circle><ellipse id=c></ellipse><rect id=d r=4 width='20%'></rect><g id=g></g><rect id=e></rect></svg>";
    assert_eq!(run(markup, "
        function all(id,wanted){var style=getComputedStyle(at(id));Object.keys(wanted).forEach(function(name){
            same(style[name],wanted[name],id+' '+name);same(style.getPropertyValue(name.toUpperCase()),wanted[name],id+' value of '+name);same(name in style,name!=='width'&&name!=='height',id+' has '+name);});}
        all('a',{x:'10px',y:'7px',width:'30%',height:'5px',rx:'20px',ry:'auto',cx:'0px',cy:'0px',r:'0px'});
        all('b',{cx:'calc(10% + 5px)',cy:'calc(10% - 96px)',r:'0%',width:'auto'});
        all('c',{rx:'min(10%, 5px)',ry:'3px'});
        all('d',{x:'1.6px',y:'4px',width:'20%',height:'auto',r:'0px'});
        all('e',{rx:'0%',ry:'0px'});
        all('g',{x:'0px',rx:'auto',width:'auto'});
        all('p',{x:'0px',cx:'0px',ry:'auto'});
        ['p','svg'].forEach(function(id){var style=getComputedStyle(at(id));same(style.width,undefined,id+' width');same(style.getPropertyValue('height'),'',id+' height');});"), "done");
}

#[test]
fn computed_geometry_is_live_and_read_only() {
    assert_eq!(run("<!doctype html><body><svg><rect id=a width=5></rect></svg>", "
        var a=at('a'),style=getComputedStyle(a);same(style.width,'5px','attribute');
        a.setAttribute('style','width:12px;x:1px');same(style.width,'12px','rule');same(style.x,'1px','x');same(a.getAttribute('width'),'5','kept');
        a.setAttribute('width','8');same(style.width,'12px','weak attribute');a.removeAttribute('style');same(style.width,'8px','attribute again');same(style.x,'0px','initial');
        var failed='';try{style.setProperty('x','2px');}catch(error){failed=error.name;}same(failed,'NoModificationAllowedError','write');
        var svg=a.parentNode;svg.removeChild(a);same(style.x,'','removed');same(style.width,'','width removed');svg.appendChild(a);same(style.width,'8px','back');"), "done");
}

/// A value that the browser does not know how to compute is no other value.
#[test]
fn computed_geometry_that_is_unknown_is_an_error() {
    let mut doc = crate::html::parse("<!doctype html><style>#a{width:calc-size(auto,size);x:3px}</style><body><svg><rect id=a width=5></rect></svg>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    let mut errors = |name: &str| page.console_eval(&mut doc, &mut forms, &format!("getComputedStyle(document.getElementById('a')).{name}")).errors;
    assert_eq!((errors("x"), errors("width"), errors("y")), (0, 1, 0));
}
