//! Script access to trees whose tokens need recovery, replacement or repair.
use super::*;

const MARKUP: &str = "<p id=a A='&amp;lt;&copy=1&not;' title='x\0y' TITLE=late>1&amp2&#x41;&notit;\0</p><!--c--!><!d\0><?t v?>\
<p id=b><b>x</p>\r\n<x-n\0 id=c></x-n\0><script id=s>var kept='<!--<script></script>&amp;';</script><i id=i />z</i>";
/// Replacing content of a connected page refuses these two for now.
const TEXT: &str = "<style id=x>&lt;</stylee></style x><textarea id=t>\r\n&lt;/textarea&gt;</textarea >";

const CHECK: &str = "function same(actual,expected,name){if(actual!==expected)throw new Error('failed: '+name+' expected '+JSON.stringify(expected)+' got '+JSON.stringify(actual));}\
function verify(root,find){var a=find('a');same(a.getAttribute('a'),'&lt;&copy=1\\u00ac','attribute references');same(a.title,'x\\ufffdy','attribute NULL and first duplicate');same(a.attributes.length,3,'attribute count');\
same(a.textContent,'1&2A\\u00acit;','text references');var c=a.nextSibling;same(c.nodeType+c.data,'8c','repaired comment');c=c.nextSibling;same(c.nodeType+c.data,'8d\\ufffd','bogus comment');\
c=c.nextSibling;same(c.nodeType+c.target+' '+c.data,'7t v','instruction');same(find('c').localName,'x-n\\ufffd','element name NULL');same(find('s').textContent,\"var kept='<!--<script></script>&amp;';\",'script text');\
same(find('i').textContent,'z','self-closing syntax on HTML');}\
function verifyText(find){same(find('x').textContent,'&lt;</stylee>','raw text');same(find('t').textContent,'</textarea>','RCDATA text');}";

#[test]
fn html_tokens_reach_scripts_alike_from_documents_and_fragments() {
    let mut doc = crate::html::parse_loaded_document_with_scripting(
        &format!("<!doctype html><html><head><title>Tokens</title></head><body><div id=host></div>{MARKUP}{TEXT}</body></html>"), true, &|| Ok(())).unwrap();
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    page.set_location(&crate::navigation::address("https://tokens.test/", &crate::navigation::Location::home()).unwrap());
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    let markup = MARKUP.replace('\\', "\\\\").replace('\0', "\\0").replace('\r', "\\r").replace('\n', "\\n").replace('"', "\\\"").replace("</script", "<\\/script");
    let source = format!("(function(){{{CHECK}var markup=\"{markup}\";\
for(var item of [document,new DOMParser().parseFromString('<!doctype html><body>'+markup+{TEXT:?},'text/html')]){{var find=function(id){{return item.getElementById(id);}};verify(item,find);verifyText(find);}}\
var host=document.createElement('div');host.innerHTML=markup;verify(host,function(id){{return host.querySelector('#'+id);}});\
var template=document.createElement('template');template.innerHTML=markup;verify(template.content,function(id){{return template.content.querySelector('#'+id);}});\
host.innerHTML='<pre>\\n\\0a</pre><pre>\\0\\na</pre>\\0';same(host.childNodes.length,2,'ignored NULL');same(host.firstChild.textContent,'a','first newline');same(host.lastChild.textContent,'\\na','later newline');\
}})();");
    assert_eq!(page.console_eval(&mut doc, &mut forms, &source).errors, 0, "{}", page.report());
}
