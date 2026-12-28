//! Pages with sheet instructions, titles and alternate sheets.
use super::*;

const XHTML: &str = "200 OK\r\nContent-Type: application/xhtml+xml;charset=utf-8";

fn answer(path: &str, port: u16) -> Option<Answer> {
    match path {
        "/css/main.css" => css("@import 'sub.css';#a{width:10px}#b{width:10px}"),
        "/css/sub.css" => css("#c{width:30px}"),
        "/css/old.css" => Some(("200 OK\r\nContent-Type: text/css".into(), b"#c.\xe9{width:33px}".to_vec())),
        "/last.css" => css("#b{width:20px}"),
        _ => small(path, port),
    }
}

/// Instructions before the root element, and one behind it.
fn instructions(end: &str) -> String {
    format!("<?xml version='1.0'?><?xml-stylesheet href='css/main.css' type='text/css'?><?xml-stylesheet href=\"css/old.css\" charset=\"windows-1252\"?><?xml-stylesheet href='print.css' media='print'?>
        <?xml-stylesheet href='table.xsl' type='text/xsl'?><!DOCTYPE html><html xmlns='http://www.w3.org/1999/xhtml'><head><title>-</title><link rel='stylesheet' href='last.css'/></head>
        <body><div id='a'>x</div><div id='b'>x</div><div id='c' class='\u{e9}'>x</div>{end}</body></html><?xml-stylesheet href='behind.css'?>")
}

#[test]
fn sheets_of_instructions_come_before_all_others() {
    let look = format!("<script>{LOOK};window.onload=function(){{document.title='widths'+look()}}</script>");
    in_both(|app| {
        let page = instructions(&look);
        let server = Server::new(move |path, port| if path == "/page" { Some((XHTML.into(), page.clone().into_bytes())) } else { answer(path, port) });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 10 20 33", "{:?}", app.events);
        for (path, times) in [("/css/main.css", 1), ("/css/sub.css", 1), ("/print.css", 1), ("/table.xsl", 0), ("/behind.css", 0)] { assert_eq!(server.count(path), times, "{path}"); }
    });
    // Without scripts, from files, and with the policy of a page.
    let widths = |app: &App| ["a", "b", "c"].map(|id| {
        let node = (0..app.document.nodes.len()).find(|&node| app.document.attr(node, "id") == Some(id)).unwrap();
        app.page.border_rects[node].unwrap().width
    });
    for (policy, expected) in [("", [10, 20, 33]), ("\r\nContent-Security-Policy: style-src 'none'", [612; 3])] {
        let server = Server::new(move |path, port| if path == "/page" { Some((format!("{XHTML}{policy}"), instructions("").into_bytes())) } else { answer(path, port) });
        let mut app = App::new();
        app.scripts_enabled = false;
        app.resize(640, 480);
        app.navigate_location(at(&server, "/page"), true);
        wait(&mut app, |app| !app.is_loading());
        assert_eq!(widths(&app), expected, "{policy} {:?}", app.events);
    }
    let folder = std::env::temp_dir().join(format!("chezcat-css-instructions-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("css")).unwrap();
    std::fs::write(folder.join("page.xhtml"), instructions("")).unwrap();
    for path in ["css/main.css", "css/sub.css", "css/old.css", "last.css"] { std::fs::write(folder.join(path), answer(&format!("/{path}"), 0).unwrap().1).unwrap(); }
    in_both(|app| {
        app.resize(640, 480);
        app.open(&folder.join("page.xhtml"));
        wait(app, |app| !app.is_loading() && !app.styles.is_empty());
        assert_eq!(app.styles.len(), 3, "{:?}", app.events);
    });
    std::fs::remove_dir_all(&folder).unwrap();
}

/// Every source sets the same width. A script takes away one after the other.
#[test]
fn sources_keep_their_order_and_their_addresses() {
    let page = "<?xml-stylesheet href='own.css'?><html xmlns='http://www.w3.org/1999/xhtml' xmlns:v='http://www.w3.org/2000/svg' xmlns:x='urn:x'><head><title>-</title><base href='/theme/'/>
        <link rel='stylesheet' href='own.css'/><v:style>#a{width:30px}</v:style><style>@import 'last.css';#b{width:7px}</style>
        <link xmlns='' rel='stylesheet' href='no.css'/><x:link rel='stylesheet' href='no.css'/><x:style>#a{width:1px!important}</x:style><style xmlns=''>#a{width:2px!important}</style><v:link rel='stylesheet' href='no.css'/></head>
        <body><div id='a' style='width:50px'>x</div><div id='b'>x</div><script>window.onload=function(){
            var a=document.getElementById('a'),out=[],look=function(){out.push(a.offsetWidth)};look();a.removeAttribute('style');look();
            ['style','v:style','link'].forEach(function(name){var own=document.getElementsByTagName(name)[0];own.parentNode.removeChild(own);look()});
            document.title='widths '+out.join(' ')}</script></body></html>";
    in_both(|app| {
        let server = Server::new(move |path, port| match path {
            "/pages/page" => Some((XHTML.into(), page.as_bytes().to_vec())),
            "/pages/own.css" | "/theme/own.css" => css(if path == "/theme/own.css" { "#a{width:20px}" } else { "#a{width:10px}" }),
            "/theme/last.css" => css("#a{width:40px}"),
            _ => small(path, port),
        });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/pages/page"), true)), "widths 50 40 30 20 10", "{:?}", app.events);
        assert_eq!(server.count("/theme/no.css"), 0);
    });
}

#[test]
fn an_alternate_sheet_waits_until_a_script_wants_it() {
    in_both(|app| {
        let server = Server::new(|path, port| match path {
            "/page" => html("", &format!("<!doctype html><html><head><title>-</title><script>{LOOK};var seen=''</script>
                <link rel='alternate stylesheet' title=later href=one.css onload=\"seen=look();this.title='';this.rel='stylesheet'\"><link rel='alternate stylesheet' href=never.css></head>
                <body>{THREE}<script>window.onload=function(){{document.title='widths'+seen+','+look()}}</script></body></html>")),
            _ => small(path, port),
        });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 612 612 612, 612 20 612", "{:?}", app.events);
        assert_eq!((server.count("/one.css"), server.count("/never.css")), (1, 0));
    });
}

#[test]
fn the_first_title_chooses_the_sheets_of_a_page() {
    in_both(|app| {
        let server = Server::new(|path, port| match path {
            "/page" => html("", &format!("<!doctype html><html><head><title>-</title><style title=x>#a{{width:10px}}</style><link id=one rel=stylesheet title=y href=one.css><link id=two rel=stylesheet title=x href=two.css></head>
                <body>{THREE}<script>{LOOK};window.onload=function(){{var seen=look(),style=document.querySelector('style');
                    document.getElementById('one').title='x';seen+=','+look();style.title='z';seen+=','+look();style.remove();seen+=','+look();
                    document.title='widths'+seen}}</script></body></html>")),
            _ => small(path, port),
        });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 10 612 30, 10 20 30, 10 612 612, 612 20 30", "{:?}", app.events);
    });
}

#[test]
fn a_file_loads_only_the_links_that_count() {
    let folder = std::env::temp_dir().join(format!("chezcat-css-links-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let link = |more: &str, name: &str| {
        std::fs::write(folder.join(format!("{name}.css")), format!("#{name}{{width:9px}}")).unwrap();
        format!("<link {more} href={name}.css>")
    };
    let head = [link("rel=stylesheet disabled", "a"), link("rel=stylesheet type=text/less", "b"), link("rel='alternate stylesheet' title=x", "c"), link("rel=stylesheet", "d"), link("rel=stylesheet title=y type=text/css", "e")].concat();
    std::fs::write(folder.join("page.html"), format!("<!doctype html><html><head><title>-</title>{head}</head><body>{BOXES}{WIDTHS}</body></html>")).unwrap();
    in_both(|app| assert_eq!(title(app, |app| app.open(&folder.join("page.html"))), "widths 612 612 612 9 9 612 612 612", "{:?}", app.events));
    std::fs::remove_dir_all(&folder).unwrap();
}
