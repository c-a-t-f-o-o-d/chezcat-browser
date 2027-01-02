//! Each expectation follows the steps of the standard.
//! https://html.spec.whatwg.org/multipage/dom.html#the-innertext-idl-attribute
use super::*;

/// Run a script with `same`, `text` and `tree`, and give what went wrong.
fn run(markup: &str, script: &str) -> String {
    let mut doc = crate::html::parse(markup);
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    let script = format!("var wrong=[];
function same(found,wanted,name){{if(found!==wanted)wrong.push((name||'')+': '+JSON.stringify(found)+' and not '+JSON.stringify(wanted));}}
var box=document.getElementById('box');
function text(markup,wanted,id){{box.innerHTML=markup;var e=id?document.getElementById(id):box;same(e.innerText,wanted,markup);same(e.outerText,wanted,'outer '+markup);}}
function tree(node){{return Array.from(node.childNodes,function(n){{return n.nodeType===3?JSON.stringify(n.data):n.localName+(n.firstChild?'('+tree(n)+')':'');}}).join(' ');}}
{script}
document.title=wrong.join('\\n')||'done';");
    let result = page.console_eval(&mut doc, &mut forms, &script);
    assert_eq!(result.errors, 0, "{}", page.report());
    doc.title.as_str().to_owned()
}

fn check(script: &str) { assert_eq!(run("<!doctype html><body><div id=box></div>", script), "done"); }

#[test]
fn white_space_follows_the_lines_of_the_page() {
    check(r#"
text('abc','abc');text('  abc  def\n\t ghi ','abc def ghi');text('','');text('  ','');
text('<b>a </b> <i> b</i> ','a b');text('a <b id=t> b </b> c','b ','t');text('<b id=t> b </b>','b','t');
text('x<b id=t> b</b>',' b','t');text('a<div> b </div> c','a\nb\nc');
text('a <br> b','a\nb');text('a<br><br>b','a\n\nb');text('a<br>','a\n');text('<br>','\n');
text('<pre>a  b\n c </pre>','a  b\n c ');text('<div style="white-space:pre-line"> a  b \n  c </div>','a b\nc');
text('<div style="white-space:pre"> a\r\n\tb </div>',' a\n\tb ');text('a <span style="white-space:pre"> b </span> c','a  b  c');
text('a&nbsp; b','a\u00a0 b');text('a&shy;b','a\u00adb');
text('\u4e2d\n\u6587','\u4e2d\u6587');text('\u4e2d\nabc','\u4e2d abc');
text('a <img> b','a  b');text('a <input> b','a  b');text('a <span style="display:inline-block"> b </span> c','a b c');
text('<span hidden>a</span> b','b');text('<div style="width:1px">a b</div>','a b');
"#);
}

#[test]
fn blocks_and_paragraphs_ask_for_line_ends() {
    check(r#"
text('<div>a</div><div>b</div>','a\nb');text('a<div></div>b','a\nb');text('a<div> </div><div></div>b','a\nb');
text('<div>a</div>b<div>c</div>','a\nb\nc');text('<div><div>a</div></div>b','a\nb');
text('a<p>b</p>c','a\n\nb\n\nc');text('<p>a</p><p>b</p>','a\n\nb');text('<p>a</p><div>b</div>','a\n\nb');text('<p>a<br></p>b','a\n\n\nb');
text('<h1>a</h1><ul><li>b<li>c</ul>','a\nb\nc');text('a<hr>b','a\nb');
text('a<span style="display:block">b</span>c','a\nb\nc');text('<p style="display:inline">a</p>b','a\n\nb');
text('a <span style="float:left"> b </span> c','a \nb\nc');text('a<span style="position:absolute">b</span>c','a\nb\nc');text('a <span style="float:left">b</span><i id=t> c</i>','c','t');
text('<div style="display:flex"><span>a</span> <span>b</span></div>','a\nb');text('<div style="display:grid;white-space:pre"> <b>a</b> <b>b</b></div>','a\nb');
text('<div style="display:contents">a</div>b','ab');text('<div><p style="display:contents">a</p></div>b','a\nb');
text('<div style="display:inline-flex">a</div>b','ab');text('<fieldset>a</fieldset>b','a\nb');
"#);
}

#[test]
fn tables_have_tabs_and_line_ends() {
    check(r#"
text('<table><tr><td>a<td>b<tr><td>c<td>d</table>','a\tb\nc\td');
text('<table style="white-space:pre"> <tr> <td>a</td> <td>b</td> </tr> </table>','a\tb');
text('<table><caption>t</caption><tr><td>a</table>x','t\na\nx');
text('<table><tfoot><tr><td>f</tfoot><tbody><tr><td>b</table>','f\nb');
text('<table><thead><tr><th>h</thead><tbody><tr><td>b</table>','h\nb');
text('<table><tr><td><table><tr><td>a<tr><td>b</table><td>c</table>','a\nb\n\tc');
text('<table><tr><td>a<td style="display:none">b</table>','a');text('<table><tr><td><td>b</table>','\tb');
text('<table><tr id=t><td>a<td>b<tr><td>c</table>','a\tb','t');text('<table><tr><td id=t>a<td>b</table>','a','t');
text('<div style="display:table-row"><i style="display:table-cell">a</i><i style="display:table-cell">b</i></div><div style="display:table-row">c</div>','a\tb\nc');
text('<div style="display:inline-table"><b style="display:table-cell">a</b></div>b','ab');
"#);
}

#[test]
fn hidden_and_replaced_content_is_left_out() {
    for (markup, wanted, id) in [
        ("a<b hidden>b</b>c", "ac", "box"),
        ("a<script>b</script><style>c</style>d", "ad", "box"),
        ("a<b style='visibility:hidden'>b<i style='visibility:visible'>c</i></b>", "ac", "box"),
        ("a<div style='visibility:hidden'>b</div>c", "ac", "box"),
        ("a<div style='visibility:hidden'><p style='visibility:visible'>b</p></div>c", "a\n\nb\n\nc", "box"),
        ("a<b style='visibility:hidden'>b<br>c</b>d", "ad", "box"),
        ("a<textarea>b</textarea><video>c</video><canvas>d</canvas><iframe>e</iframe><meter>f</meter>g", "ag", "box"),
        ("<textarea id=t>a</textarea>", "", "t"),
        ("a<button>b <i>c</i></button>", "ab c", "box"),
        ("<button id=t> a  b </button>", "a b", "t"),
        ("<select><option>a<option>b</select>", "a\nb", "box"),
        ("<select id=t>\n<optgroup label=x>\n<option>a</option>\n<option> b </option>\n</optgroup></select>", "a\nb", "t"),
        ("a<select><option>b</select>c", "a\nb\nc", "box"),
        ("<select><option id=t> a b </option><option>c</select>", "a b", "t"),
        ("<select><option hidden>a<option>b</select>", "b", "box"),
        ("<div style='content-visibility:hidden'>a</div>b", "b", "box"),
        ("<svg><defs><text>a</text></defs><text>b</text></svg>", "b", "box"),
        ("a<template>b</template>", "a", "box"),
    ] {
        let page = format!("<!doctype html><body><div id=box>{markup}</div>");
        assert_eq!(run(&page, &format!("same(document.getElementById('{id}').innerText,{wanted:?});")), "done", "{markup}");
    }
}

#[test]
fn an_element_without_a_box_gives_all_of_its_text() {
    check(r#"
text('<div id=t hidden> a <p>b</p>\n<b hidden>c</b></div>',' a b\nc','t');
text('<div hidden><div id=t> a <br>b</div></div>',' a b','t');
text('<div style="display:contents" id=t> a <p>b</p></div>',' a b','t');
text('<canvas><p id=t> a </p></canvas>',' a ','t');text('<div style="content-visibility:hidden"><b id=t> a </b></div>',' a ','t');
text('<div style="content-visibility:hidden" id=t> a </div>','','t');
text('<style id=t>a  {\n}<\/style>','a  {\n}','t');
var loose=document.createElement('div');loose.innerHTML=' a <br> b';same(loose.innerText,' a  b');same(loose.outerText,' a  b');
var other=new DOMParser().parseFromString('<p> a <br> b','text/html');same(other.querySelector('p').innerText,' a  b');
var shape=document.createElementNS('http://www.w3.org/2000/svg','g');same(shape.innerText,undefined);same(shape.outerText,undefined);
"#);
}

#[test]
fn letters_are_those_that_the_page_shows() {
    check(r#"
text('<b style="text-transform:uppercase">stra\u00dfe</b>','STRASSE');text('<b style="text-transform:lowercase">ABC</b>D','abcD');
text('<b style="text-transform:capitalize">one two-three</b>','One Two-Three');text('<b style="text-transform:full-width">a b</b>','\uff41 \uff42');
text('<b style="text-transform:capitalize">o<i>ne t</i>wo</b>','One Two');text('<b style="text-transform:capitalize">o<i id=t>ne t</i>wo</b>','ne T','t');
text('<div style="text-transform:capitalize">it\u2019<i id=t>s</i> own</div>','s','t');
text('<b lang=tr style="text-transform:uppercase">i</b>','\u0130');text('<b style="text-transform:uppercase">i</b>','I');
text('<b style="text-transform:lowercase">\u039f\u03a3</b>','\u03bf\u03c2');text('<div style="text-transform:lowercase">\u039f<i id=t>\u03a3</i>\u039f</div>','\u03c3','t');
text('<div style="text-transform:uppercase">a  <br> b<table><tr><td>c<td>d</table></div>','A\nB\nC\tD');
text('<div style="text-transform:uppercase">a <b style="text-transform:none">b</b></div>','A b');
box.textContent='a\ud800 b\ud83d\ude00';same(box.innerText,'a\ud800 b\ud83d\ude00','halves');
box.style.textTransform='uppercase';same(box.innerText,'A\ud800 B\ud83d\ude00','changed halves');box.style.textTransform='';
document.documentElement.lang='tr';text('<b style="text-transform:uppercase">i</b>','\u0130');document.documentElement.lang='';
"#);
    let page = "<!doctype html><meta http-equiv=content-language content=tr><body><div id=box><b style='text-transform:uppercase'>i</b></div>";
    assert_eq!(run(page, "same(box.innerText,'\\u0130');"), "done");
}

#[test]
fn a_text_with_line_ends_gets_br_elements() {
    check(r#"
function set(value,wanted){box.innerHTML='<i>old</i>x';box.innerText=value;same(tree(box),wanted,JSON.stringify(value));}
set('a\nb','"a" br "b"');set('a\r\nb\rc\n\nd','"a" br "b" br "c" br br "d"');set('\n','br');set('\na\n','br "a" br');
set('a<b>','"a<b>"');set('','');set(null,'');set(undefined,'"undefined"');set(5,'"5"');set('\n\r','br br');
set('a\ud800\nb','"a\\ud800" br "b"');
var seen=new MutationObserver(function(){});box.innerHTML='<i>x</i>';seen.observe(box,{childList:true});var old=box.firstChild;
box.innerText='a\nb';var records=seen.takeRecords();same(records.length,1);same(records[0].removedNodes[0],old);same(records[0].addedNodes.length,3);same(old.parentNode,null);
box.innerText='c';same(seen.takeRecords().length,1);seen.disconnect();
same(box.firstChild.namespaceURI,undefined);box.innerText='\n';same(box.firstChild instanceof HTMLBRElement,true);
var order=[];box.innerText={toString:function(){order.push('text');return 'a\nb';}};same(order.length+tree(box),'1"a" br "b"');
var failed='';try{box.innerText={toString:function(){throw 'own';}};}catch(e){failed=e;}same(failed,'own');same(tree(box),'"a" br "b"');
var b=document.createElement('button');box.replaceChildren(b);b.innerText='a\nb';same(tree(b),'"a" br "b"');
var loose=document.createElement('p');loose.innerText='a\nb';same(tree(loose),'"a" br "b"');
var other=new DOMParser().parseFromString('<p>x','text/html').querySelector('p');other.innerText='a\nb';same(tree(other),'"a" br "b"');same(other.lastChild.ownerDocument,other.ownerDocument);
other.innerText='c';same(tree(other),'"c"');
"#);
}

#[test]
fn outer_text_takes_the_place_of_the_element() {
    check(r#"
function set(markup,value,wanted){box.innerHTML=markup;document.getElementById('t').outerText=value;same(tree(box),wanted,markup+JSON.stringify(value));}
set('<b id=t>x</b>','a','"a"');set('<b id=t>x</b>','a\nb','"a" br "b"');set('<b id=t>x</b>','','""');set('<b id=t>x</b>',null,'""');
set('1<b id=t>x</b>2','a','"1a2"');set('1<b id=t>x</b>2','a\nb','"1a" br "b2"');set('1<b id=t>x</b>2','','"12"');set('1<b id=t>x</b>2','\n','"1" br "2"');
set('<i></i><b id=t>x</b><i></i>','a','i "a" i');set('<i></i><b id=t>x</b>2','a','i "a2"');set('1<b id=t>x</b><i></i>','a','"1a" i');
box.innerHTML='1<b id=t>x</b>2';var first=box.firstChild,last=box.lastChild,t=document.getElementById('t');
t.outerText='a';same(box.firstChild,first);same(last.parentNode,null);same(t.parentNode,null);same(t.textContent,'x');
function kind(e){try{e.outerText='a';return 'none';}catch(error){return error.name;}}
same(kind(document.createElement('b')),'NoModificationAllowedError');same(kind(document.documentElement),'HierarchyRequestError');
var part=document.createDocumentFragment(),inside=document.createElement('b');part.append('1',inside);inside.outerText='a';same(tree(part),'"1a"');
box.innerHTML='1<b id=t>x</b>';var seen=new MutationObserver(function(){});seen.observe(box,{childList:true,characterData:true,subtree:true});
document.getElementById('t').outerText='a';same(seen.takeRecords().map(function(r){return r.type;}).join(),'childList,characterData,childList');
"#);
}

#[test]
fn both_are_accessors_of_html_elements() {
    check(r#"
for(var name of ['innerText','outerText']){
  var d=Object.getOwnPropertyDescriptor(HTMLElement.prototype,name);
  same(typeof d.get+typeof d.set+d.enumerable+d.configurable,'functionfunctiontruetrue',name);
  same(d.get.name+','+d.set.name+','+d.get.length+d.set.length,'get '+name+',set '+name+',01');
  same(name in box,true);same(Object.hasOwn(box,name),false);same(name in Element.prototype,false);
  for(var other of [{},document,document.createElementNS('http://www.w3.org/2000/svg','g'),document.createTextNode('a')]){
    var kind='none';try{d.get.call(other);}catch(e){kind=e.name;}same(kind,'TypeError');kind='none';try{d.set.call(other,'a');}catch(e){kind=e.name;}same(kind,'TypeError');
  }
}
Object.getOwnPropertyDescriptor(HTMLElement.prototype,'innerText').set.call(box,'a\nb');same(tree(box),'"a" br "b"');
"#);
}

/// As many rebuilds as a job has are fewer than the turns of this loop.
#[test]
fn changes_of_text_keep_the_styles_of_the_elements() {
    let page = "<!doctype html><style>i:empty+b{text-transform:uppercase}</style><body><div id=box><p id=p>a</p><i id=i>x</i><b id=b>b</b></div>";
    assert_eq!(run(page, r#"
var p=document.getElementById('p'),i=document.getElementById('i'),b=document.getElementById('b');
for(var n=0;n<3000;n++){p.innerText='  n'+n+' ';if(p.innerText!=='n'+n){wrong.push(n+p.innerText);break;}}
for(n=0;n<3000;n++){p.firstChild.data=' d'+n;if(p.innerText!=='d'+n){wrong.push(n+p.innerText);break;}}
same(b.innerText,'b');i.textContent='';same(b.innerText,'B');i.textContent='y';same(b.innerText,'b');
i.firstChild.data='';same(b.innerText,'B','an empty text node');
p.style.textTransform='uppercase';p.innerText='x';same(p.innerText,'X');p.hidden=true;p.innerText=' y ';same(p.innerText,' y ');
p.hidden=false;p.style.textTransform='';p.innerText='long and longer';var wide=p.getClientRects().length;same(wide,1);same(p.innerText,'long and longer');
"#), "done");
}

#[test]
fn an_element_that_is_a_picture_shows_no_text() {
    assert_eq!(run("<!doctype html><style>.picture{content:url(data:image/gif;base64,R0lGODlhAQABAAAAACw=)}</style><body><div id=box></div>", "
        text('a<p class=picture>b<b>c</b></p>d','a\\n\\nd');
        text('a <span class=picture> b </span> d','a  d');
        text('<p class=picture>b <b id=in> c </b></p>',' c ','in');
        text('<p id=in class=picture>b</p>','','in');
        box.firstChild.className='';same(box.innerText,'b','no picture');"), "done");
}
