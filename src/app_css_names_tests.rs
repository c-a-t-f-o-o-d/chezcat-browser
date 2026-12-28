//! Pages whose sheets name elements and attributes by their namespace.
use super::*;

const PAGE: &str = "<html xmlns='http://www.w3.org/1999/xhtml' xmlns:x='urn:x' xmlns:y='urn:y'><head><title>-</title><link rel='stylesheet' href='main.css'/>
    <style>@namespace y 'urn:x';y|b+div{width:40px!important}</style></head><body><x:b/><div id='a' class='m'>x</div><b/><div id='b' class='m'>x</div><div id='c' x:t='1' y:t='2'>x</div>
    <script>LOOK;function error(selector){try{document.querySelector(selector);return 'none'}catch(problem){return problem.name}}
    window.onload=function(){var out=[look()],c=document.getElementById('c');
        out.push(document.querySelectorAll('*|b').length,document.querySelectorAll('|b').length,error('y|b'),error('[y|t]'),c.matches('[*|t=\"2\"]'),c.matches('[|t]'),c.closest('*|body').localName);
        c.removeAttributeNS('urn:x','t');out.push(look());c.setAttributeNS('urn:x','z:t','1');out.push(look());
        document.querySelector('style').textContent='@namespace y \"urn:y\";y|b+div{width:41px}[y|t]{width:42px!important}';out.push(look());
        document.title='widths'+out.join()}</script></body></html>";

#[test]
fn a_page_follows_the_namespaces_of_its_sheets() {
    let page = PAGE.replace("LOOK", LOOK);
    let kind = "200 OK\r\nContent-Type: application/xhtml+xml;charset=utf-8";
    let expected = "widths 40 20 30,2,0,SyntaxError,SyntaxError,true,false,body, 40 20 612, 40 20 30, 10 20 42";
    in_both(|app| {
        let page = page.clone();
        let server = Server::new(move |path, port| match path {
            "/page" => Some((kind.into(), page.clone().into_bytes())),
            // The prefix means something else in each sheet.
            "/main.css" => css("@import 'sub.css';@namespace 'http://www.w3.org/1999/xhtml';@namespace y 'urn:x';.m{width:10px}b+.m{width:20px}[y|t='1']{width:30px}y|t{width:1px}"),
            "/sub.css" => css("y|b+div,[y|t]{width:99px!important}div{width:612px}"),
            _ => small(path, port),
        });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), expected, "{:?}", app.events);
    });
}

#[test]
fn queries_of_scripts_know_no_prefix() {
    let page = "<html xmlns='http://www.w3.org/1999/xhtml' xmlns:x='urn:x'><head><title>-</title><style>@namespace x 'urn:x';</style></head><body><x:p x:t='1'/><p xmlns='' t='1'/><p id='p' t='1'/><script><![CDATA[
        window.onload=function(){var out=[],p=document.getElementById('p'),other=new DOMParser().parseFromString('<r xmlns:x=\"urn:x\"><x:p/><p/><P/><p xmlns=\"urn:y\"/></r>','application/xml');
            ['x|p','[x|t]','p,x|p','x|*'].forEach(function(selector){['querySelector','querySelectorAll','matches','closest'].forEach(function(name){
                [name in document?document:p,other.documentElement].forEach(function(node){try{node[name](selector);out.push(selector+name)}catch(error){if(error.name!='SyntaxError')out.push(error.name)}})})});
            [document,other].forEach(function(root){['p','|p','*|p','P','[t]','[*|t]','p:last-of-type',':is(x|p,|p)'].forEach(function(selector){out.push(root.querySelectorAll(selector).length)})});
            document.title='widths '+out.join(' ')}]]></script></body></html>";
    in_both(|app| {
        let server = Server::new(move |path, port| match path {
            "/page" => Some(("200 OK\r\nContent-Type: application/xhtml+xml;charset=utf-8".into(), page.as_bytes().to_vec())),
            _ => small(path, port),
        });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 3 1 3 0 2 3 3 1 3 1 3 1 0 0 3 1", "{:?}", app.events);
    });
}

#[test]
fn a_page_follows_empty_elements_and_the_siblings_that_count() {
    let page = "<!doctype html><html><head><title>-</title><style>
        .r{width:10px}.r:nth-child(even of :not([hidden])){width:20px}.r:nth-last-child(1 of .k){width:30px}
        #e{width:10px}#e:empty{width:20px}</style></head><body><div id=box><div class=r></div><div class=r></div><div class=r></div><div class='r k'></div></div><div id=e>
        </div><script>window.onload=function(){
            var out=[],box=document.getElementById('box'),rows=[].slice.call(box.children),e=document.getElementById('e');
            function look(){out.push(rows.concat(e).map(function(node){return node.offsetWidth}).join(' ')+(box.querySelectorAll(':nth-child(even of :not([hidden]))').length)+(e.matches(':empty')?'e':'f'))}
            look();rows[0].setAttribute('hidden','');look();rows[1].className='r k';rows[3].className='r';look();
            box.insertBefore(rows[3],rows[1]);look();rows[0].removeAttribute('hidden');box.removeChild(rows[2]);box.appendChild(rows[2]);look();
            e.firstChild.data='x';look();e.firstChild.data=' ';look();e.appendChild(document.createTextNode('y'));look();e.lastChild.data='';look();
            e.appendChild(document.createComment('c'));look();e.appendChild(document.createElement('b'));look();e.removeChild(e.lastChild);look();e.firstChild.data='\\r';look();e.firstChild.data='\\f';look();
            document.title='widths '+out.join(',')}</script></body></html>";
    in_both(|app| {
        let server = Server::new(move |path, port| match path { "/page" => html("", page), _ => small(path, port) });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 10 20 10 30 202e,0 10 20 30 201e,0 30 20 10 201e,0 30 10 10 201e,10 30 20 20 202e,10 30 20 20 102f,10 30 20 20 202e,10 30 20 20 102f,10 30 20 20 202e,10 30 20 20 202e,10 30 20 20 102f,10 30 20 20 202e,10 30 20 20 102f,10 30 20 20 102f", "{:?}", app.events);
    });
}

#[test]
fn a_page_follows_everything_that_its_selectors_ask_for() {
    let long = format!("{}.w", ".none,".repeat(300));
    let page = format!("<!doctype html><html><head><title>-</title><style>
        i{{display:block;width:1px}}
        .on i.a{{width:2px}}#new i.b{{width:3px}}[data-x~=y] ~ div i.c{{width:4px}}#f:has(:checked) + div i.d{{width:5px}}
        body:has(#gone) i.e{{width:6px}}:target ~ div i.f{{width:7px}}#box:not(:has(i.g ~ u)) i.g{{width:8px}}:is({long}) i.h{{width:9px}}
        #f:focus-within ~ div i.k{{width:11px}}@media (max-width:1px){{i.a{{width:99px}}}}</style></head>
        <body><p id=t></p><p id=s></p><p id=f><input id=c type=checkbox></p><div id=box><i class=a></i><i class=b></i><i class=c></i><i class=d></i><i class=e></i><i class=f></i><i class=g></i><i class=h></i><i class=k></i></div><b id=gone></b><script>window.onload=function(){{
            var out=[],g=function(i){{return document.getElementById(i)}},box=g('box'),all=[].slice.call(box.children);
            function look(){{out.push(all.map(function(n){{return n.offsetWidth.toString(16)}}).join(''))}}
            look();box.className='on';look();box.id='new';look();g('s').setAttribute('data-x','z y');look();g('c').checked=true;look();g('c').checked=false;look();
            document.body.removeChild(g('gone'));look();location.hash='t';setTimeout(function wait(){{if(!g('t').matches(':target'))return setTimeout(wait,5);look();box.id='box';look();box.appendChild(document.createElement('u'));look();
            box.className='w';look();g('c').focus();look();g('c').blur();look();document.body.insertBefore(box,document.body.firstChild);look();
            document.title='widths '+out.join(',')}},5)}}</script></body></html>");
    in_both(|app| {
        let page = page.clone();
        let server = Server::new(move |path, port| match path { "/page" => html("", &page), _ => small(path, port) });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 111161811,211161811,231161111,234161111,234561111,234161111,234111111,234117111,214117811,214117111,114117191,11411719b,114117191,111111191", "{:?}", app.events);
    });
}

#[test]
fn a_page_follows_changes_of_links_languages_directions_and_controls() {
    const SHEET: &str = "i{display:block;width:1px}#a:link{width:2px}#a:visited{width:99px}#b:lang(de){width:3px}#c:dir(rtl){width:4px}
        div:has(input:required) + #d{width:5px}div:has(:read-only) + #e{width:6px}form:has(#send:default) ~ #f{width:7px}details:open + #g{width:8px}div:has(#x:enabled) ~ #h{width:9px}";
    let page = "<!doctype html><html><head><title>-</title><link rel=stylesheet href=/s.css></head><body><a id=a style='display:block'>x</a><p id=l><i id=b>x</i><i id=c>x</i></p>
        <div><input id=n></div><i id=d>x</i><div><input id=r></div><i id=e>x</i><form id=o><button id=send type=button>x</button></form><i id=f>x</i><details id=q><summary>x</summary></details><i id=g>x</i>
        <div><input id=x disabled></div><i id=h>x</i><script>window.onload=function(){
        function $(id){return document.getElementById(id)}
        function all(){return 'abcdefgh'.split('').map(function(id){return $(id).offsetWidth}).join(' ')}
        var out=[$('a').matches(':link')+all().slice(all().indexOf(' '))];
        $('a').setAttribute('href','/page');$('l').setAttribute('lang','de-CH');$('l').dir='rtl';$('n').required=true;$('r').readOnly=true;$('send').type='submit';$('q').open=true;$('x').disabled=false;
        out.push(all(),$('b').closest(':lang(\"*-CH\")').id,document.querySelectorAll(':visited').length);
        $('a').removeAttribute('href');$('l').lang='fr';$('l').dir='ltr';$('n').required=false;$('r').readOnly=false;$('send').type='reset';$('q').open=false;$('x').disabled=true;
        out.push($('a').matches(':any-link')+all().slice(all().indexOf(' ')));document.title='widths '+out.join(',')}</script></body></html>";
    in_both(|app| {
        let server = Server::new(move |path, port| match path { "/page" => html("", page), "/s.css" => css(SHEET), _ => small(path, port) });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths false 1 1 1 1 1 1 1,2 3 4 5 6 7 8 9,b,0,false 1 1 1 1 1 1 1", "{:?}", app.events);
    });
}

/// `all` and the keywords that take declarations back, also from scripts.
/// https://www.w3.org/TR/2022/CR-css-cascade-5-20220113/#all-shorthand
#[test]
fn elements_are_reset_with_all_and_revert() {
    let page = "<html><head><style>@layer base{.box{color:rgb(1,2,3);width:40px}} \
        .box{display:block;color:red;width:90px;opacity:.5} .low{color:revert-layer;width:revert-layer} .none{all:unset} \
        h1.look{font-size:9px;opacity:.5} h1.look.back{all:revert}</style></head><body>\
        <div id=low class='box low'>a</div><div id=none class='box none' style='--x:1px'>a</div><div id=own class=box>a</div>\
        <h1 id=plain>a</h1><h1 id=back class='look back'>a</h1><script>\
        function of(id, name) { return getComputedStyle(document.getElementById(id)).getPropertyValue(name); }\
        var out = ['widths', document.getElementById('low').offsetWidth, of('low', 'color'), of('low', 'opacity'),\
            of('none', 'display'), of('none', 'color'), of('none', 'opacity'), of('none', '--x')];\
        out.push(of('back', 'font-size') === of('plain', 'font-size') && of('back', 'opacity') === '1' && of('back', 'font-weight') === '700');\
        out.push(CSS.supports('all', 'unset'), CSS.supports('all', 'red'), CSS.supports('all: revert-layer'));\
        var own = document.getElementById('own');\
        own.style.setProperty('all', 'revert-layer'); out.push(own.style.length > 0, own.offsetWidth, of('own', 'color'));\
        own.setAttribute('style', 'all: initial'); out.push(of('own', 'display'), of('own', 'color'));\
        own.setAttribute('style', 'width: revert-layer'); out.push(own.offsetWidth);\
        document.title = out.join('|');</script></body></html>";
    in_both(|app| {
        let server = Server::new(move |path, port| match path { "/page" => html("", page), _ => small(path, port) });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)),
            "widths|40|rgb(1, 2, 3)|0.5|inline|rgb(38, 54, 74)|1|1px|true|true|false|true|true|90|rgb(255, 0, 0)|inline|rgb(38, 54, 74)|90", "{:?}", app.events);
    });
}
