//! Script access to SVG and MathML that the HTML parser created.
use super::*;

const MARKUP: &str = "<math id=m><mi id=i data-v=1>x</mi><mo>+</mo><annotation-xml id=x encoding=text/html><p id=p>note</p></annotation-xml></math>\
<svg id=s viewbox='0 0 4 4' xlink:href='#a'><foreignobject id=f><div id=d>card</div></foreignobject><fegaussianblur id=b stddeviation=2 /><text id=t><![CDATA[a<b]]></text></svg><p id=after>end</p>";

const CHECK: &str = "var HTML='http://www.w3.org/1999/xhtml',SVG='http://www.w3.org/2000/svg',MATH='http://www.w3.org/1998/Math/MathML';\
function check(value,name){if(!value)throw new Error('failed: '+name);}\
function same(actual,expected,name){if(actual!==expected)throw new Error('failed: '+name+' expected '+String(expected)+' got '+String(actual));}";

fn load(markup: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse_loaded_document_with_scripting(
        &format!("<!doctype html><html><head><title>Foreign</title></head><body>{markup}</body></html>"), true, &|| Ok(())).unwrap();
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    page.set_location(&crate::navigation::address("https://foreign.test/", &crate::navigation::Location::home()).unwrap());
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    (doc, forms, page)
}

fn run(source: &str) {
    let (mut doc, mut forms, mut page) = load(MARKUP);
    let source = format!("(function(){{{CHECK}var parsed=new DOMParser().parseFromString('<!doctype html><body>'+{MARKUP:?},'text/html');{source}}})();");
    assert_eq!(page.console_eval(&mut doc, &mut forms, &source).errors, 0, "{source}\n{}", page.report());
}

#[test]
fn foreign_content_script_names_and_namespaces_are_exact() {
    run("for(var doc of [document,parsed]){var get=function(id){return doc.getElementById(id);};\
for(var item of [['m',MATH,'math'],['i',MATH,'mi'],['x',MATH,'annotation-xml'],['s',SVG,'svg'],['f',SVG,'foreignObject'],['b',SVG,'feGaussianBlur'],['t',SVG,'text']]){\
var node=get(item[0]);check(node,'node '+item[0]);same(node.namespaceURI,item[1],'namespace '+item[0]);same(node.localName,item[2],'local '+item[0]);same(node.tagName,item[2],'tag '+item[0]);same(node.prefix,null,'prefix '+item[0]);\
check(node instanceof Element,'element '+item[0]);check(!(node instanceof HTMLElement),'not HTML '+item[0]);}\
for(var id of ['p','d','after']){same(get(id).namespaceURI,HTML,'HTML '+id);check(get(id) instanceof HTMLElement,'HTML interface '+id);}\
same(get('s').getAttribute('viewBox'),'0 0 4 4','viewBox');same(get('s').getAttribute('viewbox'),null,'case');same(get('s').getAttributeNS('http://www.w3.org/1999/xlink','href'),'#a','xlink');\
same(get('b').getAttribute('stdDeviation'),'2','stdDeviation');same(get('i').getAttribute('data-v'),'1','math attribute');same(get('t').textContent,'a<b','CDATA text');same(get('t').firstChild.nodeType,3,'text node');}");
}

#[test]
fn foreign_content_script_queries_and_traversal_reach_every_element() {
    run("for(var doc of [document,parsed]){same(doc.getElementsByTagNameNS(MATH,'mi').length,1,'by namespace');same(doc.getElementsByTagNameNS(MATH,'*').length,4,'all math');same(doc.getElementsByTagNameNS(SVG,'*').length,4,'all SVG');\
same(doc.querySelector('math > mi').id,'i','child selector');same(doc.querySelector('svg div').id,'d','HTML in SVG');same(doc.querySelectorAll('math *').length,4,'descendants');same(doc.querySelector('[stdDeviation]').id,'b','attribute selector');\
same(doc.getElementById('d').closest('svg').id,'s','closest');same(doc.getElementById('p').parentNode.id,'x','parent');same(doc.getElementById('m').childNodes.length,3,'children');same(doc.getElementById('m').textContent,'x+note','text');\
same(doc.getElementById('m').nextSibling.id,'s','sibling');same(doc.getElementById('s').nextSibling.id,'after','content after foreign elements');}");
}

#[test]
fn foreign_content_script_clones_keep_mathml_and_svg() {
    run("for(var doc of [document,parsed]){var copy=doc.cloneNode(true);check(copy.isEqualNode(doc)||doc===document,'equal document');same(copy.querySelectorAll('*').length,doc.querySelectorAll('*').length,'count');\
for(var id of ['m','i','x','s','f','b','t','d']){var made=copy.getElementById(id),old=doc.getElementById(id);check(made!==old,'new '+id);same(made.ownerDocument,copy,'owner '+id);same(made.namespaceURI,old.namespaceURI,'namespace '+id);same(made.localName,old.localName,'name '+id);same(made.isEqualNode(old),true,'equal '+id);}\
copy.getElementById('i').textContent='changed';same(doc.getElementById('i').textContent,'x','source');}");
}

#[test]
fn foreign_content_script_changes_nested_html() {
    run("var box=document.getElementById('d'),note=document.getElementById('p');box.textContent='new';var more=document.createElement('b');more.id='more';note.appendChild(more);\
same(document.getElementById('s').querySelector('#d').textContent,'new','HTML in SVG');same(document.getElementById('m').querySelector('#more'),more,'HTML in MathML');box.className='on';same(document.querySelectorAll('svg .on').length,1,'class');\
box.parentNode.removeChild(box);same(document.getElementById('d'),null,'removed');same(document.getElementById('f').childNodes.length,0,'empty foreignObject');");
}

#[test]
fn foreign_content_script_reads_markup() {
    run("{var doc=document,made=doc.getElementById('m');same(made.innerHTML,'<mi id=\"i\" data-v=\"1\">x</mi><mo>+</mo><annotation-xml id=\"x\" encoding=\"text/html\"><p id=\"p\">note</p></annotation-xml>','math markup');\
same(doc.getElementById('f').outerHTML,'<foreignObject id=\"f\"><div id=\"d\">card</div></foreignObject>','SVG markup');same(doc.getElementById('t').innerHTML,'a&lt;b','escaped text');}");
}

#[test]
fn foreign_content_script_moves_and_edits_graphics_without_drawing_support() {
    run("var text=document.getElementById('t'),svg=document.getElementById('s'),frame=document.getElementById('f'),math=document.getElementById('m'),mi=document.getElementById('i'),after=document.getElementById('after');\
text.firstChild.data='8';same(text.textContent,'8','text data');text.textContent='9';same(text.textContent,'9','SVG text');mi.textContent='y';same(mi.textContent,'y','MathML text');\
var card=document.createElement('div');card.id='card';frame.appendChild(card);same(card.parentNode,frame,'HTML into foreignObject');frame.appendChild(text);same(text.parentNode,frame,'SVG move');svg.appendChild(text);same(svg.lastChild,text,'SVG move back');\
after.appendChild(svg);same(svg.parentNode,after,'SVG subtree move');document.body.insertBefore(math,document.body.firstChild);same(document.body.firstChild,math,'MathML subtree move');\
document.body.replaceChild(card,math);same(math.isConnected,false,'MathML replaced');same(math.firstChild,mi,'MathML subtree kept');after.removeChild(svg);same(svg.isConnected,false,'SVG removed');same(svg.querySelector('text').textContent,'9','SVG subtree kept');");
}

#[test]
fn foreign_content_script_uses_no_html_meaning_for_shared_names() {
    let markup = "<title>Page</title><math><form id=mf><annotation-xml encoding=text/html><input id=mc></annotation-xml></form><a id=ma href='#x'>a</a></math>\
<svg viewBox='0 0 1 1' id=sv><title id=st>Label</title><details id=sd><foreignObject><summary id=hs></summary></foreignObject></details></svg><form id=hf><input id=hc></form>";
    let (mut doc, mut forms, mut page) = load(markup);
    let source = format!("(function(){{{CHECK}var get=function(id){{return document.getElementById(id);}};\
same(get('mc').form,null,'MathML form owns nothing');same(get('hc').form,get('hf'),'HTML form');same(document.title,'Foreign','title');check(!(get('ma') instanceof HTMLElement),'MathML a');same(get('hs').tabIndex,-1,'summary without HTML details');\
same(document.querySelectorAll('[viewBox]').length,1,'exact attribute case');same(document.querySelectorAll('[viewbox]').length,0,'folded attribute case');same(document.querySelectorAll('foreignObject').length,1,'exact type case');\
}})();");
    assert_eq!(page.console_eval(&mut doc, &mut forms, &source).errors, 0, "{}", page.report());
}
