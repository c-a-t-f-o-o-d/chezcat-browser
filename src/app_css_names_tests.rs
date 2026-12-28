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
