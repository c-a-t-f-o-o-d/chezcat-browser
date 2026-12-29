//! Pages whose sheets name elements and attributes by their namespace.
use super::*;

#[path = "app_float_tests.rs"]
mod floats;
#[path = "app_display_tests.rs"]
mod displays;
#[path = "app_sizing_keywords_tests.rs"]
mod sizes;
#[path = "app_logical_names_tests.rs"]
mod logical;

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

/// Layers of all kinds of sheets have one order, also after a script has
/// added a sheet, and scripts read the color that is painted.
/// https://www.w3.org/TR/css-cascade-5/#layer-ordering
#[test]
fn layers_of_all_sheets_of_a_page_have_one_order() {
    let page = "<html><head><style>@layer default,theme\\.one,top;</style><link rel=stylesheet href=/s.css>\
        <style>@layer default{#a,#b{width:20px!important;color:red}#c{width:90px}}#c{color:rgb(4,5,6)}</style></head><body>\
        <div id=a>a</div><div id=b style='width:70px'>b</div><div id=c>c</div><script>window.onload=function(){\
        function of(id) { var e = document.getElementById(id); return e.offsetWidth + ' ' + getComputedStyle(e).color; }\
        var out = ['widths', of('a'), of('b'), of('c')];\
        var sheet = document.createElement('style'); sheet.textContent = '@layer top{#c{width:50px;color:lime}}@layer late{#a{color:rgb(7,8,9)}}';\
        document.head.appendChild(sheet); out.push(of('a'), of('c')); sheet.remove(); out.push(of('a'), of('c'));\
        out.push(CSS.supports('grid-column', '1 / span 2'), CSS.supports('stroke-width: 2px'), CSS.supports('filter', 'none'));\
        document.title = out.join('|')}</script></body></html>";
    const SHEET: &str = r"@layer top{#c{width:40px}}@layer theme\.one{#a{color:rgb(1,2,3);width:60px}#b{color:rgb(1,2,3)}}@layer inherit{#a{color:lime!important}}";
    in_both(|app| {
        let server = Server::new(move |path, port| match path { "/page" => html("", page), "/s.css" => css(SHEET), _ => small(path, port) });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)),
            "widths|20 rgb(1, 2, 3)|20 rgb(1, 2, 3)|40 rgb(4, 5, 6)|20 rgb(7, 8, 9)|50 rgb(4, 5, 6)|20 rgb(1, 2, 3)|40 rgb(4, 5, 6)|true|true|false", "{:?}", app.events);
    });
}

/// Calculations and units of the window in a page, also after the window has
/// another size and from scripts. A scroll bar takes nothing from the units.
/// https://www.w3.org/TR/css-values-4/#math
#[test]
fn boxes_follow_calculations_and_the_window() {
    let page = "<html><head><style>body{margin:0;--half:calc(100% / 2)}div{height:10px}#a{width:min(100% - 2rem,300px)}#b{width:max(10vmin,20px)}\
        #c{width:clamp(50px,50vw,400px)}#d{width:round(down,var(--half),50px)}#e{width:calc(10dvw + 1em);font-size:max(20px,1rem)}#f{width:hypot(30px,40px)}</style></head><body>\
        <div id=a></div><div id=b></div><div id=c></div><div id=d></div><div id=e></div><div id=f></div><script>\
        function sizes(){return 'abcdef'.split('').map(function(id){return document.getElementById(id).offsetWidth})}\
        function tell(){var w=document.documentElement.clientWidth,all=innerWidth>500?640:400,rem=16;\
        var want=[Math.min(w-2*rem,300),Math.max(Math.min(all,innerHeight)/10,20),Math.min(Math.max(50,all/2),400),Math.floor(w/2/50)*50,all/10+20,50];\
        var near=sizes().every(function(size,at){return Math.abs(size-want[at])<=1});document.title='widths '+innerWidth+' '+(near?'right':sizes()+' not '+want)}\
        window.onload=function(){var f=document.getElementById('f');f.style.width='calc(1px * (2 + 3))';var set=f.offsetWidth;f.style.width='calc(1px + 1)';\
        if(set!==5||f.offsetWidth!==5)document.title='widths wrong '+set;else{f.style.width='';setInterval(tell,20)}}</script></body></html>";
    in_both(|app| {
        let server = Server::new(move |path, port| match path { "/page" => html("", page), _ => small(path, port) });
        let first = title(app, |app| app.navigate_location(at(&server, "/page"), true));
        assert!(first.ends_with(" right"), "{first} {:?}", app.events);
        app.resize(400, 300);
        wait(app, |app| app.document.title != first);
        assert!(app.document.title.ends_with(" right"), "{}", app.document.title);
    });
}

/// A page for phones reads the covered edges of the window, which has none.
/// https://www.w3.org/TR/css-env-1/#env-function
#[test]
fn a_page_uses_the_variables_of_the_window() {
    let page = "<html><head><style>body{margin:0}div{height:10px;width:0}#a{padding-left:max(12px,env(safe-area-inset-left))}#b{padding-left:calc(8px + env(safe-area-inset-bottom,50px))}\
        #c{--bar:env(tab-bar,30px)}#d{padding-left:var(--bar)}@supports (padding:env(safe-area-inset-top)){#e{padding-left:40px}}#f{padding-left:5px;padding-left:env()}</style></head><body>\
        <div id=a></div><div id=b></div><div id=c><div id=d></div></div><div id=e></div><div id=f></div><script>window.onload=function(){\
        function all(){return 'abdef'.split('').map(function(id){return document.getElementById(id).offsetWidth}).join(' ')}\
        var f=document.getElementById('f'),out=[all()];f.style.setProperty('padding-left','env(other, 60px)');out.push(f.offsetWidth);\
        f.style.setProperty('padding-left','env(1px)');out.push(f.offsetWidth);document.getElementById('c').style.setProperty('--bar','env(safe-area-inset-top)');out.push(all());\
        out.push(CSS.supports('padding','env(safe-area-inset-top)'),CSS.supports('padding','env()'));document.title='widths '+out.join()}</script></body></html>";
    in_both(|app| {
        let server = Server::new(move |path, port| match path { "/page" => html("", page), _ => small(path, port) });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 12 8 30 40 5,60,60,12 8 0 40 60,true,false", "{:?}", app.events);
    });
}

/// An address in a custom property is asked for where a property uses it,
/// from the place of that sheet and under the policy of the page.
/// https://www.w3.org/TR/css-variables-1/#variables-in-shorthands
#[test]
fn addresses_of_custom_properties_are_asked_for_by_their_users() {
    in_both(|app| {
        let server = Server::new(|path, port| match path {
            "/page" => html("\r\nContent-Security-Policy: img-src 'self'", "<html><head><link rel=stylesheet href=/a/theme.css><link rel=stylesheet href=/b/page.css></head><body>\
                <div id=one>x</div><div id=two>x</div><div id=three>x</div><script>window.onload=function(){document.title='widths '+(getComputedStyle(document.getElementById('one')).getPropertyValue('--picture'))}</script></body></html>"),
            "/a/theme.css" => css(&format!(":root{{--picture:url(icon.ppm);--unused:url(unused.ppm);--far:url(http://localhost:{port}/far.ppm)}}")),
            "/b/page.css" => css("div{height:10px}#one{background:var(--picture)}#two{background-image:var(--far)}#three{background-image:var(--none,url(rest.ppm))}"),
            "/b/icon.ppm" | "/b/rest.ppm" | "/far.ppm" => Some(("200 OK\r\nContent-Type: image/x-portable-pixmap".into(), b"P6\n1 1\n255\n\x64\0\0".to_vec())),
            _ => small(path, port),
        });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths url(icon.ppm)", "{:?}", app.events);
        wait(app, |_| server.count("/b/icon.ppm") + server.count("/b/rest.ppm") == 2);
        for path in ["/a/icon.ppm", "/icon.ppm", "/a/unused.ppm", "/b/unused.ppm", "/unused.ppm", "/far.ppm"] { assert_eq!(server.count(path), 0, "{path}"); }
    });
}

/// Margins that meet become one, also after a script has changed what stands
/// between them.
/// https://www.w3.org/TR/2011/REC-CSS2-20110607/box.html#collapsing-margins
#[test]
fn a_page_joins_margins_and_follows_its_scripts() {
    let page = "<!doctype html><html><head><style>html,body{margin:0}div{line-height:20px}#a{height:20px;margin-bottom:10px}#p{margin-top:30px}#c{height:20px;margin:40px 0}#n{height:20px;margin-top:15px}</style></head><body>\
        <div id=a></div><div id=p><div id=c></div></div><div id=n></div><script>window.onload=function(){\
        function e(id){return document.getElementById(id)}function all(){return ['p','c','n'].map(function(id){return e(id).getBoundingClientRect().top}).join(' ')+' '+e('p').offsetHeight}\
        var out=[all()];e('p').style.paddingTop='1px';out.push(all());e('p').style.paddingTop='0';e('p').style.overflow='hidden';out.push(all());\
        e('p').style.overflow='visible';e('p').removeChild(e('c'));out.push([e('p').getBoundingClientRect().top,e('n').getBoundingClientRect().top].join(' '));\
        document.title='widths '+out.join()}</script></body></html>";
    in_both(|app| {
        let server = Server::new(move |path, port| match path { "/page" => html("", page), _ => small(path, port) });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 60 60 120 20,50 91 151 61,50 90 165 100,50 50", "{:?}", app.events);
    });
}

/// Content below any number of elements is there for the pointer and for
/// scripts, not only in the picture.
#[test]
fn a_deep_page_can_be_used_like_a_flat_one() {
    let inside = "<div id=box style='width:80px;height:40px;overflow:auto;background:#010203'><div style='height:400px'></div></div>\
        <button id=press type=button style='display:block;margin:0;width:80px;height:20px'>x</button><input id=field style='display:block;margin:0;width:80px;height:20px'>\
        <a id=link href='#here' style='display:block;width:80px;height:20px'>x</a>";
    for levels in [1, 400] {
        let page = format!("<!doctype html><html><head><title>-</title><style>body{{margin:0}}</style></head><body>{}{inside}{}<script>\
            var seen=0;document.getElementById('press').onclick=function(){{seen++;document.title='clicked '+seen}};\
            document.getElementById('field').oninput=function(){{document.title='typed '+this.value}};\
            document.getElementById('box').onscroll=function(){{document.title='scrolled '+(this.scrollTop>0)}};\
            window.onload=function(){{var r=document.getElementById('press').getBoundingClientRect();document.title='widths '+[r.left,r.top,r.width,document.getElementById('box').scrollHeight]}}\
            </script></body></html>", "<div>".repeat(levels), "</div>".repeat(levels));
        in_both(|app| {
            let page = page.clone();
            let server = Server::new(move |path, port| match path { "/page" => html("", &page), _ => small(path, port) });
            assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 0,40,80,400", "{levels}");
            app.draw();
            let top = app.content_top();
            let until = |app: &mut App, wanted: &str| wait(app, |app| app.document.title == wanted);
            app.pointer_down(10, top + 45, false); app.pointer_up(10, top + 45);
            until(app, "clicked 1");
            app.pointer_down(10, top + 70, false); app.pointer_up(10, top + 70); app.text_input('q');
            until(app, "typed q");
        });
        // The pointer finds the link, and the wheel over the inner box moves
        // that box and not the page.
        let mut app = App::new();
        app.resize(300, 300);
        let page = page.clone();
        let server = Server::new(move |path, port| match path { "/page" => html("", &page), _ => small(path, port) });
        title(&mut app, |app| app.navigate_location(at(&server, "/page"), true));
        app.draw();
        let node = (0..app.document.nodes.len()).find(|&node| app.document.attr(node, "id") == Some("box")).unwrap();
        let link = (0..app.document.nodes.len()).find(|&node| app.document.attr(node, "id") == Some("link"));
        assert!(link.is_some() && app.page.link_node_at(10, 90) == link, "{levels}");
        let top = app.content_top();
        app.wheel_at(10, top + 10, -120, false, false);
        assert!(app.page.nested_scrolls().get(&node).is_some_and(|&offset| offset > 0) && app.scroll == 0, "{levels}");
    }
}

#[test]
fn any_number_of_nested_groups_with_opacity_is_painted() {
    for levels in [2, 127, 128, 400, 3000] {
        let doc = format!("<!doctype html><html><head><title>-</title><style>body{{margin:0}}p{{margin:0}}div{{opacity:.999}}</style></head><body><p>before</p>{}\
            <b style='position:absolute;left:0;top:100px;width:20px;height:10px;background:#010203'></b>{}</body></html>", "<div>".repeat(levels), "</div>".repeat(levels));
        let server = Server::new(move |path, port| match path { "/page" => html("", &doc), _ => small(path, port) });
        let mut app = App::new();
        app.resize(300, 300);
        app.navigate_location(at(&server, "/page"), true);
        wait(&mut app, |app| app.document.title == "-" && !app.is_loading());
        let canvas = app.draw();
        assert!(!app.page.opacity_unavailable && !app.page.opacity_draw_refused.get(), "{levels}");
        assert_eq!(app.page.reached_limit.get(), None, "{levels}");
        let color = canvas.pixels[(app.content_top() + 105) as usize * canvas.width + 5] & 0xffffff;
        assert_ne!(color, 0xffffff, "{levels}");
    }
}
