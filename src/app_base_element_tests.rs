//! What a page asks for before and behind its `base` element.
use super::*;

const DOT: &str = "200 OK\r\nContent-Type: image/x-portable-pixmap";

fn answer(page: &str, path: &str) -> Option<Answer> {
    if path == "/own/page" { return html("", page); }
    match path.rsplit_once('.')?.1 {
        "ppm" => Some((DOT.into(), b"P6\n1 1\n255\n\x64\0\0".to_vec())),
        "js" => Some(("200 OK\r\nContent-Type: text/javascript".into(), format!("ran+=' {path}'").into_bytes())),
        "css" => css(""),
        _ => None,
    }
}

/// The files that the page asked for, in the order of their names.
fn asked(server: &Server) -> Vec<String> {
    let mut all: Vec<_> = server.requests.lock().unwrap().iter().filter(|path| *path != "/own/page").cloned().collect();
    all.sort();
    all
}

#[test]
fn scripts_and_pictures_use_the_base_that_the_parser_has_reached() {
    let page = "<!doctype html><html><head><title>-</title><script>var ran='',bases=[document.baseURI]</script><img src=a.ppm><script src=a.js></script><script async src=b.js></script><script defer src=c.js></script>
        <img id=late src=b.ppm><link rel=stylesheet href=a.css><base href=/far/><base href=/never/><link rel=stylesheet href=b.css><script src=d.js></script><script async src=e.js></script><script defer src=f.js></script>
        <img src=c.ppm><script>bases.push(document.baseURI)</script></head><body><script>
        window.onload=function(){document.title='widths '+[bases.map(function(all){return all.replace(/^.*:\\d+/,'')}).join(),Array.from(document.images).map(function(all){return all.currentSrc.replace(/^.*:\\d+/,'')}).join(),
            ran.split(' ').sort().join(' ')].join('|')}</script></body></html>";
    in_both(|app| {
        let server = Server::new(move |path, _| answer(page, path));
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/own/page"), true)),
            "widths /own/page,/far/|/own/a.ppm,/far/b.ppm,/far/c.ppm| /far/d.js /far/e.js /far/f.js /own/a.js /own/b.js /own/c.js", "{:?}", app.events);
        assert_eq!(asked(&server), ["/far/b.css", "/far/b.ppm", "/far/c.ppm", "/far/d.js", "/far/e.js", "/far/f.js", "/own/a.css", "/own/a.js", "/own/a.ppm", "/own/b.js", "/own/c.js"]);
    });
}

#[test]
fn pictures_use_the_same_address_without_scripts_and_from_a_file() {
    let page = "<!doctype html><html><head><title>-</title><img src=a.ppm><script>'x'</script><img src=b.ppm><base href=far/c.ppm><img src=c.ppm></head><body></body></html>";
    in_both(|app| {
        let server = Server::new(move |path, _| answer(page, path));
        app.scripts_enabled = false;
        app.navigate_location(at(&server, "/own/page"), true);
        wait(app, |app| !app.is_loading() && app.images.len() == 3);
        assert_eq!(asked(&server), ["/own/a.ppm", "/own/far/b.ppm", "/own/far/c.ppm"]);
    });
    let folder = std::env::temp_dir().join(format!("chezcat-base-element-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("far")).unwrap();
    for file in ["a.ppm", "far/b.ppm", "far/c.ppm"] { std::fs::write(folder.join(file), answer("", file).unwrap().1).unwrap(); }
    std::fs::write(folder.join("page.html"), page).unwrap();
    in_both(|app| {
        app.open(&folder.join("page.html"));
        wait(app, |app| !app.is_loading() && app.images.len() == 3);
    });
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn what_a_script_asks_for_before_a_base_element_uses_the_address_of_the_page() {
    let make = |name: &str| format!("(function(){{var a=new Image,b=document.createElement('script'),c=document.createElement('link');a.src='{name}.ppm';b.src='{name}.js';c.rel='stylesheet';c.href='{name}.css';document.head.append(a,b,c)}})()");
    let page = format!("<!doctype html><html><head><title>-</title><script>var ran='';{}</script><img loading=lazy src=c.ppm style='position:absolute;left:0;top:0'><script>'x'</script><base href=/far/><script>{}</script>
        <img loading=lazy src=d.ppm style='position:absolute;left:0;top:0'></head><body><script>window.onload=function(){{document.title='widths'}}</script></body></html>", make("a"), make("b"));
    in_both(|app| {
        let page = page.clone();
        let server = Server::new(move |path, _| answer(&page, path));
        title(app, |app| app.navigate_location(at(&server, "/own/page"), true));
        wait(app, |_| asked(&server).len() == 8);
        assert_eq!(asked(&server), ["/far/b.css", "/far/b.js", "/far/b.ppm", "/far/d.ppm", "/own/a.css", "/own/a.js", "/own/a.ppm", "/own/c.ppm"]);
    });
}

#[test]
fn a_base_element_of_the_markup_counts_only_where_it_is_the_first() {
    let page = "<!doctype html><html><head><title>-</title><script>var all=[],own=document.createElement('base'),note=function(){all.push(document.baseURI.replace(/^.*:\\d+/,''))};
        note();own.setAttribute('href','/near/');document.head.prepend(own);note()</script><base href=/far/><script>note();own.remove();note()</script><base href=/never/>
        </head><body><script>note();history.replaceState(null,'','/moved/page');note();document.querySelector('base').remove();note();
        window.onload=function(){document.title='widths '+all.join()}</script></body></html>";
    in_both(|app| {
        let server = Server::new(move |path, _| answer(page, path));
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/own/page"), true)), "widths /own/page,/near/,/near/,/far/,/far/,/far/,/never/", "{:?}", app.events);
    });
}

/// The policy of the page refuses the first `base` element.
#[test]
fn a_refused_base_element_changes_no_address() {
    let page = "<!doctype html><html><head><title>-</title><meta http-equiv=Content-Security-Policy content=\"base-uri 'self'\"><script>var ran=''</script><img src=a.ppm><script src=a.js></script><base href=http://localhost:1/far/><script src=b.js></script><img src=b.ppm>
        </head><body><script>window.onload=function(){document.title='widths '+document.baseURI.replace(/^.*:\\d+/,'')+ran}</script></body></html>";
    in_both(|app| {
        let server = Server::new(move |path, _| answer(page, path));
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/own/page"), true)), "widths /own/page /own/a.js /own/b.js", "{:?}", app.events);
        assert_eq!(asked(&server), ["/own/a.js", "/own/a.ppm", "/own/b.js", "/own/b.ppm"]);
    });
}

/// The first `base` element stays in charge when its address is refused, so
/// the second one has no effect.
#[test]
fn addresses_with_code_or_data_are_no_base() {
    for address in ["data:text/html,x", "javascript:1", " JavaScript:void(0)", "da&#9;ta:x", "http://["] {
        let page = format!("<!doctype html><html><head><title>-</title><script>var ran=''</script><base href='{address}'><base href=/far/><script src=a.js></script><img src=a.ppm>
            </head><body><script>window.onload=function(){{document.title='widths '+document.baseURI.replace(/^.*:\\d+/,'')+ran}}</script></body></html>");
        in_both(|app| {
            let page = page.clone();
            let server = Server::new(move |path, _| answer(&page, path));
            assert_eq!(title(app, |app| app.navigate_location(at(&server, "/own/page"), true)), "widths /own/page /own/a.js", "{address} {:?}", app.events);
            assert_eq!(asked(&server), ["/own/a.js", "/own/a.ppm"], "{address}");
        });
    }
}

#[test]
fn a_script_moves_the_base_with_the_members_of_the_element() {
    let page = "<!doctype html><html><head><title>-</title><base href=/one/ target=side><script>var ran='',base=document.querySelector('base'),all=[base.href,base.target];
        base.href='two/';base.target='';all.push(base.href,base.target,document.baseURI);
        var code=document.createElement('script'),dot=new Image;code.src='a.js';dot.src='a.ppm';document.head.append(code,dot)</script></head><body><script>
        window.onload=function(){document.title='widths '+all.map(function(one){return one.replace(/^.*:\\d+/,'')}).join()+ran}</script></body></html>";
    in_both(|app| {
        let server = Server::new(move |path, _| answer(page, path));
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/own/page"), true)), "widths /one/,side,/own/two/,,/own/two/ /own/two/a.js", "{:?}", app.events);
        assert_eq!(asked(&server), ["/own/two/a.js", "/own/two/a.ppm"]);
    });
}
