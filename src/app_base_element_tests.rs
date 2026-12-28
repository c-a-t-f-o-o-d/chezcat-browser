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

/// Every kind of file behind a script that moves the base. The page asks for
/// files ahead, so the server can see the old address too.
#[test]
fn files_behind_a_script_come_from_the_base_that_it_leaves() {
    let files = "<link rel=stylesheet href=a.css><style>@import url(b.css);</style><script src=a.js></script><script async src=b.js></script><script defer src=c.js></script><img src=a.ppm><picture><source srcset=b.ppm><img src=no.ppm></picture>";
    for (head, script, base) in [
        ("<base href=/one/>", "document.querySelector('base').href='/two/'", "/two"),
        ("", "var own=document.createElement('base');own.href='/two/';document.head.prepend(own)", "/two"),
        ("<base href=/one/>", "document.querySelector('base').remove()", "/own"),
        ("<base href=/one/>", "document.querySelector('base').removeAttribute('href')", "/own"),
        ("", "history.replaceState(null,'','/two/page')", "/two"),
        ("<base href=/one/><base href=/two/>", "document.querySelector('base').remove()", "/two"),
    ] {
        let page = format!("<!doctype html><html><head><title>-</title>{head}<script>var ran=''</script><script src=/first.js></script><script>{script}</script>{files}</head><body><p id=box>x</p><p id=far>x</p><script>
            window.onload=function(){{document.title='widths '+[ran.split(' ').filter(function(one){{return one!=='/first.js'}}).sort().join(' '),Array.from(document.images).map(function(all){{return all.currentSrc.replace(/^.*:\\d+/,'')}}).join(),box.offsetWidth,far.offsetWidth].join('|')}};
            var box=document.getElementById('box'),far=document.getElementById('far')</script></body></html>");
        in_both(|app| {
            let (page, folder) = (page.clone(), base.to_owned());
            let server = Server::new(move |path, _| match path.rsplit_once('/')? {
                (from, "a.css") => css(if from == folder { "#box{width:31px}" } else { "#box{width:77px}" }),
                (from, "b.css") => css(if from == folder { "#far{width:32px}" } else { "#far{width:78px}" }),
                _ => answer(&page, path),
            });
            assert_eq!(title(app, |app| app.navigate_location(at(&server, "/own/page"), true)),
                format!("widths {base}/a.js {base}/b.js {base}/c.js|{base}/a.ppm,{base}/b.ppm|31|32"), "{head} {script} {:?}", app.events);
        });
    }
}

/// A script moves the base, and a `base` element of the markup takes over
/// further down. Files between them use the base of the script.
#[test]
fn files_between_a_script_and_a_later_base_element() {
    let page = "<!doctype html><html><head><title>-</title><base id=own href=/one/><script>var ran='';document.getElementById('own').removeAttribute('href')</script><script src=a.js></script><script async src=b.js></script>
        <script defer src=c.js></script><base href=/far/><script defer src=d.js></script><script async src=e.js></script><img src=a.ppm></head><body><script src=f.js></script><script>
        window.onload=function(){document.title='widths '+[ran.split(' ').sort().join(' '),document.images[0].currentSrc.replace(/^.*:\\d+/,'')].join('|')}</script></body></html>";
    in_both(|app| {
        let server = Server::new(move |path, _| answer(page, path));
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/own/page"), true)), "widths /far/d.js /far/e.js /far/f.js /own/a.js /own/b.js /own/c.js|/far/a.ppm", "{:?}", app.events);
    });
}

/// The same with a script that also writes markup.
#[test]
fn files_behind_a_script_that_writes_and_moves_the_base() {
    let files = "<link rel=stylesheet href=a.css><script src=a.js></script><script async src=b.js></script><script defer src=c.js></script><img src=a.ppm>";
    for (script, last, base) in [
        ("document.write('<p>x</p>');document.querySelector('base').href='/two/'", "", "/two"),
        ("document.write('<p>x</p>');document.querySelector('base').remove()", "", "/own"),
        ("document.querySelector('base').remove();document.write('<base href=/two/>')", "", "/two"),
        ("document.querySelector('base').remove();document.write('<p>x</p>')", "<base href=/two/>", "/two"),
    ] {
        let page = format!("<!doctype html><html><head><title>-</title><base href=/one/><script>var ran=''</script><script>{script}</script>{last}{files}<p id=box>x</p><script>
            window.onload=function(){{document.title='widths '+[ran.split(' ').sort().join(' '),document.images[0].currentSrc.replace(/^.*:\\d+/,''),document.getElementById('box').offsetWidth].join('|')}}</script></body></html>");
        in_both(|app| {
            let (page, folder) = (page.clone(), base.to_owned());
            let server = Server::new(move |path, _| match path.rsplit_once('/')? {
                (from, "a.css") => css(if from == folder { "#box{width:31px}" } else { "#box{width:77px}" }),
                _ => answer(&page, path),
            });
            assert_eq!(title(app, |app| app.navigate_location(at(&server, "/own/page"), true)), format!("widths {base}/a.js {base}/b.js {base}/c.js|{base}/a.ppm|31"), "{script} {last} {:?}", app.events);
        });
    }
}

/// A script with `async` arrives while the parser still waits for the one
/// before it. It runs when the parser has reached it, with the right address.
#[test]
fn an_early_async_script_waits_for_the_parser() {
    for (change, expected) in [("", "/one/b.js"), ("document.querySelector('base').href='/two/';", "/two/b.js")] {
        let page = "<!doctype html><html><head><title>-</title><base href=/one/><script>var ran='',seen=[]</script><script src=/slow.js></script><p id=mark></p><script async id=late src=b.js></script></head><body><script>
            window.onload=function(){document.title='widths '+ran+seen.join()}</script></body></html>";
        in_both(|app| {
            let early = Arc::new(AtomicBool::new(false));
            let server = Server::new(move |path, _| {
                if path == "/slow.js" {
                    let end = Instant::now() + Duration::from_secs(5);
                    while !early.load(Ordering::Acquire) && Instant::now() < end { std::thread::sleep(Duration::from_millis(5)); }
                    std::thread::sleep(Duration::from_millis(80));
                    return Some(("200 OK\r\nContent-Type: text/javascript".into(), change.as_bytes().to_vec()));
                }
                if path.ends_with("b.js") {
                    early.store(true, Ordering::Release);
                    let code = format!("ran+='{path}';seen.push(!!document.getElementById('late'),document.currentScript===document.getElementById('late'))");
                    return Some(("200 OK\r\nContent-Type: text/javascript".into(), code.into_bytes()));
                }
                answer(page, path)
            });
            assert_eq!(title(app, |app| app.navigate_location(at(&server, "/own/page"), true)), format!("widths {expected}true,true"), "{:?}", app.events);
        });
    }
}

/// Markup that is replaced or stopped while the parser waits for a script. A
/// script with `async` further down never runs, whether its file is there
/// already or comes later, and the page does not wait for it.
#[test]
fn an_async_script_that_the_parser_never_reaches_does_not_run() {
    let open = "document.open();document.write('<title>-</title><p>new</p><script>onload=function(){fetch(\"/shown\",{referrerPolicy:\"no-referrer\"});setTimeout(function(){document.title=\"widths \"+ran+\"end\"},300)}</'+'script>');document.close()";
    let stop = "window.stop();setTimeout(function(){document.title='widths '+ran+'end'},300)";
    for (change, early) in [(open, true), (open, false), (stop, true)] {
        let page = format!("<!doctype html><html><head><title>-</title><script>var ran='';fetch('/go',{{referrerPolicy:'no-referrer'}}).then(function(){{setTimeout(function(){{{}}},0)}})</script><script src=/slow.js></script><p id=mark></p><script async src=/one/b.js></script></head><body></body></html>",
            change.replace("</'+'script>", "<'+'/script>"));
        in_both(|app| {
            let page = page.clone();
            let (answered, shown) = (AtomicBool::new(false), AtomicBool::new(false));
            let until = |flag: &AtomicBool| {
                let end = Instant::now() + Duration::from_secs(5);
                while !flag.load(Ordering::Acquire) && Instant::now() < end { std::thread::sleep(Duration::from_millis(5)); }
            };
            let server = Server::new(move |path, _| {
                match path {
                    "/go" => {
                        if early { until(&answered); }
                        std::thread::sleep(Duration::from_millis(80));
                        return Some(("200 OK\r\nContent-Type: text/plain".into(), Vec::new()));
                    }
                    "/slow.js" => std::thread::sleep(Duration::from_millis(1500)),
                    "/shown" => { shown.store(true, Ordering::Release); return Some(("200 OK\r\nContent-Type: text/plain".into(), Vec::new())); }
                    "/one/b.js" if early => answered.store(true, Ordering::Release),
                    "/one/b.js" => until(&shown),
                    _ => {}
                }
                answer(&page, path)
            });
            assert_eq!(title(app, |app| app.navigate_location(at(&server, "/own/page"), true)), "widths end", "{change} {early} {:?}", app.events);
        });
    }
}

/// Without another address nothing is asked for twice.
#[test]
fn files_with_the_same_address_are_asked_for_once() {
    let files = "<link rel=stylesheet href=/far/a.css><style>@import url(/far/b.css);</style><script src=/far/a.js></script><script async src=/far/b.js></script><script defer src=/far/c.js></script><img src=/far/a.ppm>";
    for script in ["", "document.querySelector('base').href='/two/'", "document.querySelector('base').target='x'"] {
        // The base of a style element decides about its imports.
        let files = if script.contains("href") { files.replace("<style>@import url(/far/b.css);</style>", "") } else { files.to_owned() };
        let page = format!("<!doctype html><html><head><title>-</title><base href=/one/><script>var ran='';{script}</script>{files}</head><body><script>window.onload=function(){{document.title='widths '+ran.split(' ').sort().join(' ')}}</script></body></html>");
        in_both(|app| {
            let page = page.clone();
            let server = Server::new(move |path, _| answer(&page, path));
            assert_eq!(title(app, |app| app.navigate_location(at(&server, "/own/page"), true)), "widths /far/a.js /far/b.js /far/c.js", "{script} {:?}", app.events);
            let mut expected = vec!["/far/a.css", "/far/a.js", "/far/a.ppm", "/far/b.css", "/far/b.js", "/far/c.js"];
            if script.contains("href") { expected.remove(3); }
            assert_eq!(asked(&server), expected, "{script}");
        });
    }
}
