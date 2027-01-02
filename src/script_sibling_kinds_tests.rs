//! Element siblings in every kind of tree.
//! https://dom.spec.whatwg.org/#interface-nondocumenttypechildnode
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

/// Compare the getters with the other members of the nodes in a tree.
const WALK: &str = "
function walk(parent,name){
    var nodes=Array.from(parent.childNodes),count=0;
    nodes.forEach(function(node,index){
        if(node.nodeType===10)return;
        var element=function(other){return other.nodeType===1;},next=nodes.slice(index+1).find(element),last=nodes.slice(0,index).reverse().find(element);
        same(node.nextElementSibling,next||null,name+' next '+index);
        same(node.previousElementSibling,last||null,name+' previous '+index);
        count+=1+walk(node,name+'/'+node.nodeName);
    });
    return count;
}";

fn walk(markup: &str, script: &str) { assert_eq!(run(markup, &format!("{WALK}{script}")), "done"); }

#[test]
fn drawings_and_formulas_have_element_siblings() {
    walk("<!doctype html><body><p id=box>a<svg><rect></rect>b<!--c--><g><text>d<tspan>e</tspan>f</text></g><foreignObject><p></p><p></p></foreignObject></svg>g<math><mi>x</mi><mo>+</mo></math><b></b></p>",
        "same(walk(at('box'),'box')>18,true,'count');var rect=document.querySelector('rect');
        same(rect.nextElementSibling,document.querySelector('g'),'rect');same(document.querySelector('svg').nextElementSibling,document.querySelector('math'),'svg');");
}

#[test]
fn templates_and_made_documents_have_element_siblings() {
    walk("<!doctype html><body><template id=box>a<i></i>b<b><u></u><!--c--><svg><g></g><g></g></svg></b></template>",
        "same(walk(at('box').content,'template')>8,true,'count');
        var parser=new DOMParser(),html=parser.parseFromString('<!doctype html><p>a<i></i></p>b<b></b>','text/html'),xml=parser.parseFromString('<a>t<b/><?p d?><![CDATA[x]]><c/><!--z--></a>','text/xml');
        same(walk(html,'html')>6,true,'html');same(walk(xml,'xml'),7,'xml');
        same(html.head.nextElementSibling,html.body,'head');
        var made=document.implementation.createHTMLDocument('x');same(made.body.previousElementSibling,made.head,'made');
        var lone=made.createElement('p');same(lone.nextElementSibling,null,'lone');
        same('nextElementSibling' in html.doctype,false,'doctype');same('nextElementSibling' in at('box').content,false,'fragment');");
}

#[test]
fn siblings_follow_nodes_between_documents() {
    walk("<!doctype html><body><div id=box><i></i></div><template id=from><b></b><u></u></template>",
        "var box=at('box'),from=at('from').content,u=from.lastChild,get=Object.getOwnPropertyDescriptor(Element.prototype,'previousElementSibling').get;
        var b=from.firstChild;same(get.call(u),b,'before');box.appendChild(at('from').content.cloneNode(true));b=box.childNodes[1];
        same(get.call(box.lastChild),box.childNodes[1],'after');same(b.nextElementSibling,box.lastChild,'moved');same(b.previousElementSibling,box.firstChild,'first');
        var other=document.implementation.createHTMLDocument('x');other.body.appendChild(box.lastChild);same(b.nextElementSibling,null,'left');same(other.body.lastChild.nextElementSibling,null,'alone');
        var failed='';try{get.call(from);}catch(error){failed=error.name;}same(failed,'TypeError','fragment');");
}

/// A doctype is no element and no text, so it has none of their members. Like
/// every object it takes those of a script.
#[test]
fn a_doctype_has_its_own_members_only() {
    assert_eq!(run("<!doctype html><body>", "
        var made=document.implementation.createDocumentType('a','b','c'),parsed=new DOMParser().parseFromString('<!doctype q><p>','text/html').doctype;
        [['page',document.doctype,'html','',''],['made',made,'a','b','c'],['parsed',parsed,'q','','']].forEach(function(own){
            var name=own[0],type=own[1];
            ['nextElementSibling','previousElementSibling','firstElementChild','id','tagName','data','assignedSlot','other'].forEach(function(key){same(type[key],undefined,name+' '+key);same(key in type,false,name+' has '+key);});
            same([type.name,type.publicId,type.systemId].join(),own.slice(2).join(),name);
            same([type.nodeName,type.nodeType,type.nodeValue,type.textContent,type.childNodes.length,type.firstChild].join(),own[2]+',10,,,0,',name+' node');
            type.other=3;same(type.other,3,name+' property');same(Object.keys(type).join(),'other',name+' keys');same(delete type.other,true,name+' delete');same('other' in type,false,name+' gone');
            type.name='new';same(type.name,own[2],name+' read only');same(type instanceof DocumentType,true,name+' interface');
            same(Object.getPrototypeOf(type),DocumentType.prototype,name+' prototype');
        });
        same(document.doctype.nextSibling,document.documentElement,'next');same(document.doctype.ownerDocument,document,'owner');"), "done");
}
