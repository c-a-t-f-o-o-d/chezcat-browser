//! Current native topology, inert ownership and atomic structural query results.
use super::*;
fn fixture() -> (Document, Forms, Page) {
    let mut d=crate::html::parse("<html><body><div id=mount><span id=a></span><!--c--><b id=b></b><span id=c>x</span></div><input id=neighbor value=seed></body></html>");
    d.scripting_enabled = true;
    let mut f = Forms::new(&d);
    let mut p = Page::with_limits(crate::javascript::limits::BROWSER);
    assert_eq!(p.start(&mut d, &mut f, &[]).errors, 0);
    (d, f, p)
}
fn run(d: &mut Document, f: &mut Forms, p: &mut Page, s: &str) {
    let out = p.console_eval(d, f, s);
    assert_eq!(out.errors, 0, "{}", p.report());
}
#[test]
fn structural_selector_queries_follow_mutations_and_keep_saved_snapshots() {
    let (mut d, mut f, mut p) = fixture();
    run(
        &mut d,
        &mut f,
        &mut p,
        r#"
var mount=document.getElementById('mount'),a=document.getElementById('a'),b=document.getElementById('b'),c=document.getElementById('c');var saved=mount.querySelectorAll(':nth-child(odd)');if(saved.length!==2||saved[0]!==a||saved[1]!==c||!c.matches('span:last-of-type')||!a.matches(':empty')||c.matches(':empty'))throw 'original structural queries';
mount.insertBefore(c,a);if(mount.querySelector(':first-child')!==c||mount.querySelector('span:nth-of-type(2)')!==a||mount.querySelector(':last-child')!==b||saved[0]!==a||saved[1]!==c)throw 'real current topology versus static snapshot';
var caught=false;try{mount.querySelector('span,:nth-child(2 n)');}catch(e){caught=e.name==='SyntaxError';}if(!caught||saved[0]!==a||document.getElementById('neighbor').value!=='seed')throw 'invalid whole list/native neighbor';
"#,
    );
}
#[test]
fn structural_selector_inert_template_and_fragment_queries_share_real_element_positions() {
    let (mut d, mut f, mut p) = fixture();
    run(
        &mut d,
        &mut f,
        &mut p,
        r#"
var template=document.createElement('template');template.innerHTML='<div id=i></div><!--comment--><span id=j>x</span><div id=k></div>';var content=template.content,i=content.querySelector('#i'),j=content.querySelector('#j'),k=content.querySelector('#k');
if(content.querySelector('div:nth-child(3)')!==k||content.querySelector(':only-of-type')!==j||!i.matches(':first-child:empty')||j.matches(':empty')||k.closest(':last-of-type')!==k)throw 'real inert structural positions';
content.insertBefore(k,i);if(content.querySelector('div:first-child')!==k||content.querySelector('div:last-of-type')!==i)throw 'inert mutation invalidation';
var fragment=document.createDocumentFragment(),child=document.createElement('div');fragment.appendChild(document.createComment('ignored'));fragment.appendChild(child);if(fragment.querySelector(':only-child')!==child||!child.matches(':first-child:last-child'))throw 'ordinary fragment siblings';
"#,
    );
}

/// Runs a script that ends with the text to compare.
fn told(html: &str, script: &str) -> String {
    let mut d = crate::html::parse(html);
    d.scripting_enabled = true;
    let mut f = Forms::new(&d);
    let mut p = Page::with_limits(crate::javascript::limits::BROWSER);
    assert_eq!(p.start(&mut d, &mut f, &[]).errors, 0);
    run(&mut d, &mut f, &mut p, &format!("function ids(root,s){{return [].map.call(root.querySelectorAll(s),function(e){{return e.id}}).join('')}}var out=[];{script};document.title=out.join('|')"));
    d.title
}

#[test]
fn a_list_behind_of_follows_changes_of_classes_and_controls() {
    let rows = "<ul id=u><li id=a class=k></li><li id=b></li><li id=c class=k></li><li id=d class=k></li></ul><div id=f><input id=p type=checkbox checked><input id=q type=checkbox><input id=r type=checkbox checked></div>";
    assert_eq!(told(rows, "var g=function(i){return document.getElementById(i)};
        function look(){out.push(ids(document,'li.k:nth-child(2)')+' '+ids(document,'li:nth-child(2 of li.k)')+' '+ids(document,':nth-last-child(1 of :checked)')+ids(document,':nth-child(2 of :checked)'))}
        look();g('a').className='';look();g('b').className='k';look();g('u').removeChild(g('c'));look();g('u').insertBefore(g('d'),g('a'));look();
        g('p').checked=false;look();g('q').checked=true;look();g('d').id='x';look();
        out.push(g('b').matches(':nth-child(2 of .k)')+','+(g('b').closest(':nth-child(1 of ul)')===g('u')));
        ['2 of','2 of .k,','of .k','2 of > li','2 of ::before'].forEach(function(s){try{document.querySelector('li:nth-child('+s+')');out.push('valid '+s)}catch(e){out.push(e.name)}})"),
        " c rr| d rr|b c rr|b d rr| b rr| b r| b rr| b rr|true,true|SyntaxError|SyntaxError|SyntaxError|SyntaxError|SyntaxError");
}

#[test]
fn attribute_operators_read_the_present_value() {
    let ops = "['[t]','[t=\"a b\"]','[t~=b]','[t|=a]','[t^=a]','[t$=b]','[t*=\" \"]','[t^=\"\"]',':not([t$=\"\"])']";
    assert_eq!(told("<p id=p></p>", &format!("var e=document.getElementById('p');function look(){{out.push({ops}.map(function(s){{return e.matches(s)?1:0}}).join(''))}}
        look();[' ','a b','a-b','ab','b\\ta','b\\va','','x\\ud800'].forEach(function(v){{e.setAttribute('t',v);look()}});out.push(e.matches('[t=\"\\\\d800\"]'));e.setAttributeNS('urn:x','y:t','a b');look();e.removeAttribute('t');look();out.push(e.matches('[*|t~=b]'))")),
        "000000001|100000101|111011101|100111001|100011001|101000001|100000001|100000001|100000001|false|100000001|000000001|true");
}

#[test]
fn edges_and_the_root_follow_the_real_tree() {
    assert_eq!(told("<html id=h><head id=e></head><body id=b><div id=x>text<!--c--></div></body></html>", "var x=document.getElementById('x');
        function edges(n){return [':first-child',':last-child',':only-child',':nth-child(1 of *)',':root',':empty'].map(function(s){return n.matches(s)?1:0}).join('')}
        out.push(edges(document.documentElement));var p=document.createElement('p');out.push(edges(p));x.appendChild(p);out.push(edges(p));
        var q=document.createElement('p');x.insertBefore(q,p);out.push(edges(p)+edges(q));x.removeChild(p);out.push(edges(p)+edges(q));
        var f=document.createDocumentFragment();f.appendChild(document.createTextNode('t'));f.appendChild(p);out.push(edges(p));f.appendChild(q);out.push(edges(p)+edges(q));
        var h=document.createElement('html');out.push(edges(h));out.push(f.querySelectorAll(':root').length+x.querySelectorAll(':root').length);
        h.appendChild(p);out.push(h.querySelectorAll(':root p').length);out.push(ids(document.body,':root > body > div'));
        var t=document.createElement('template');t.innerHTML='<html><p> </p>';out.push(edges(t.content.firstChild)+edges(t))"),
        "111110|111101|111101|010001100101|111101111101|111101|100101010001|111101|0|0|x|111101111101");
}

#[test]
fn text_from_a_script_leaves_an_element_empty_or_not() {
    assert_eq!(told("<p id=p></p>", "var p=document.getElementById('p'),t=document.createTextNode('');p.appendChild(t);
        ['',' ','\\n\\t ','\\r','\\f','\\v','\\u00a0','\\u3000',' x'].forEach(function(v){t.data=v;out.push(p.matches(':empty')?1:0)});t.data=' ';p.appendChild(document.createTextNode('\\n'));p.appendChild(document.createComment('long'));out.push(p.matches(':empty'));
        p.lastChild.data='longer';p.appendChild(document.createTextNode('a'));out.push(p.matches(':empty'));p.removeChild(p.lastChild);out.push(p.matches(':empty'));p.style.whiteSpace='pre';out.push(p.matches(':empty'));p.appendChild(document.createElement('br'));out.push(p.matches(':empty'))"),
        "1|1|1|0|0|0|0|0|0|true|false|true|true|false");
}
