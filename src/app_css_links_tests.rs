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
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 10 612 30, 10 20 30, 612 20 30, 612 20 30", "{:?}", app.events);
    });
}

/// Boxes a and b belong to the sets x and y.
#[test]
fn the_response_can_choose_the_sheets_of_a_page() {
    let sheets = "<style title=x>#a{width:10px}</style><style title=y>#b{width:20px}</style>";
    for (head, more, expected) in [
        ("", "", " 10 612 612"), ("\r\nDefault-Style: y", "", " 612 20 612"), ("\r\nDefault-Style: x\r\ndefault-style: y", "", " 612 20 612"),
        ("\r\nDefault-Style: none", "", " 612 612 612"), ("\r\nDefault-Style:", "", " 10 612 612"),
        // The element comes later than the response.
        ("\r\nDefault-Style: y", "<meta http-equiv=default-style content=x>", " 10 612 612"),
    ] {
        in_both(|app| {
            let server = Server::new(move |path, port| match path {
                "/page" => html(head, &format!("<!doctype html><html><head><title>-</title>{more}{sheets}</head><body>{THREE}<script>{LOOK};window.onload=function(){{document.title='widths'+look()}}</script></body></html>")),
                _ => small(path, port),
            });
            assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), format!("widths{expected}"), "{head} {more} {:?}", app.events);
        });
    }
}

#[test]
fn a_response_with_one_language_gives_it_to_its_page() {
    let look = "var seen=['de','en'].map(function(tag){return document.querySelector('p:lang('+tag+')')?tag:''}).join('');
        document.title='widths '+seen+document.getElementById('one').offsetWidth";
    for (head, more, expected) in [
        ("", "", "612"), ("\r\nContent-Language: de-AT", "", "de30"), ("\r\ncontent-language: DE", "", "de30"), ("\r\nContent-Language: de, en", "", "612"),
        ("\r\nContent-Language: de\r\nContent-Language: en", "", "612"), ("\r\nContent-Language: de_AT", "", "612"),
        // What the page says itself comes first.
        ("\r\nContent-Language: de", "<meta http-equiv=content-language content=en>", "en40"), ("\r\nContent-Language: de", "<meta http-equiv=content-language content='en, fr'>", "de30"),
        ("\r\nContent-Language: de", "<script>document.documentElement.lang='en'</script>", "en40"), ("\r\nContent-Language: de", "<script>document.documentElement.lang=''</script>", "612"),
    ] {
        in_both(|app| {
            let server = Server::new(move |path, port| match path {
                "/page" => html(head, &format!("<!doctype html><html><head><title>-</title>{more}<style>p{{margin:0}}p:lang(de){{width:30px}}p:lang(en){{width:40px}}</style></head>
                    <body><p id=one>x</p><script>window.onload=function(){{{look}}}</script></body></html>")),
                _ => small(path, port),
            });
            assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), format!("widths {expected}"), "{head} {more} {:?}", app.events);
        });
    }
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

/// Each way puts the title together once the link has loaded.
#[test]
fn a_link_applies_once_a_script_has_enabled_it() {
    for (link, way, expected) in [
        ("disabled rel='alternate stylesheet'", "link.removeAttribute('disabled')", "loaded 612 20 612"),
        ("disabled rel='alternate stylesheet'", "link.disabled=false", "loaded 612 20 612"),
        ("disabled rel='alternate stylesheet'", "link.toggleAttribute('disabled')", "loaded 612 20 612"),
        ("disabled rel='alternate stylesheet'", "link.removeAttributeNode(link.getAttributeNode('disabled'))", "loaded 612 20 612"),
        ("rel='alternate stylesheet'", "link.disabled=true;link.disabled=false", "loaded 612 20 612"),
        ("disabled title=later rel='alternate stylesheet'", "link.disabled=false", "loaded 612 20 612"),
        // Another set is the chosen one.
        ("disabled title=later rel='alternate stylesheet'><style title=first>#a{width:10px}</style><i", "link.disabled=false", "loaded 10 612 612"),
        // Nothing was removed, so the link stays an alternate one.
        ("rel='alternate stylesheet'", "link.disabled=false;link.removeAttribute('disabled')", "612 612 612"),
        ("disabled rel='alternate stylesheet'", "link.disabled=true", "612 612 612"),
    ] {
        in_both(|app| {
            let server = Server::new(move |path, port| match path {
                "/page" => html("", &format!("<!doctype html><html><head><title>-</title><link id=one href=one.css {link}></head><body>{THREE}<script>{LOOK};
                    window.onload=function(){{var link=document.getElementById('one'),seen='';link.onload=function(){{seen=' loaded'}};{way};
                        setTimeout(function wait(){{if(seen||{})document.title='widths'+seen+look();else setTimeout(wait,20)}},{})}}</script></body></html>",
                    !expected.starts_with("loaded"), if expected.starts_with("loaded") { 0 } else { 300 })),
                _ => small(path, port),
            });
            assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), format!("widths {expected}"), "{link} {way} {:?}", app.events);
            assert_eq!(server.count("/one.css"), usize::from(expected.starts_with("loaded")), "{link} {way}");
        });
    }
}

#[test]
fn an_enabled_link_stays_enabled_and_its_copy_is_an_alternate_one() {
    in_both(|app| {
        let server = Server::new(|path, port| match path {
            "/page" => html("", &format!("<!doctype html><html><head><title>-</title><link id=one disabled rel='alternate stylesheet' href=one.css></head><body>{THREE}<script>{LOOK};
                window.onload=function(){{var link=document.getElementById('one'),seen='',copy=link.cloneNode();copy.removeAttribute('id');
                    link.onload=function(){{seen+=look()+',';link.onload=function(){{
                        seen+=look()+',';link.remove();seen+=look()+',';copy=link.cloneNode();copy.href='two.css';document.head.append(copy);
                        setTimeout(function(){{document.title='widths'+seen+look()}},300)}};link.href='three.css'}};link.disabled=false}}</script></body></html>")),
            "/three.css" => css("#b{width:40px}"),
            _ => small(path, port),
        });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 612 20 612, 612 40 612, 612 612 612, 612 612 612", "{:?}", app.events);
        assert_eq!((server.count("/one.css"), server.count("/two.css"), server.count("/three.css")), (1, 0, 1));
    });
}

#[test]
fn new_text_of_an_instruction_changes_its_sheet() {
    // Each step waits for the widths after it.
    let steps = "[['data=\"href=\\'two.css\\'\"',' 612 612 30'],['nodeValue=\"href=\\'one.css\\'\"',' 612 20 612'],['data+=\" media=\\'print\\'\"',' 612 612 612'],
        ['data=\"href=\\'one.css\\'\"',' 612 20 612'],['textContent=\"href=one.css\"',' 612 612 612'],['appendData(\" \")',' 612 612 612'],
        ['replaceData(0,99,\"href=\\'two.css\\' alternate=\\'yes\\'\")',' 612 612 612'],['data=\"href=\\'two.css\\'\"',' 612 612 30']]";
    let page = format!("<?xml-stylesheet href='one.css'?><html xmlns='http://www.w3.org/1999/xhtml'><head><title>-</title></head><body><div id='a'>x</div><div id='b'>x</div><div id='c'>x</div><script><![CDATA[{LOOK};
        window.onload=function(){{var own=document.firstChild,steps={steps},at=0,tries=0,seen=look();
            (function go(){{
                if(at&&look()!==steps[at-1][1]&&tries++<500)return setTimeout(go,10);
                if(at)seen+=','+look();tries=0;if(at===steps.length){{document.title='widths'+seen;return}}
                var step=steps[at++][0];if(step.startsWith('data+='))own.data+=\" media='print'\";else Function('own','own.'+step)(own);go();
            }})()}}]]></script></body></html>");
    in_both(|app| {
        let page = page.clone();
        let server = Server::new(move |path, port| if path == "/page" { Some((XHTML.into(), page.clone().into_bytes())) } else { small(path, port) });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)),
            "widths 612 20 612, 612 612 30, 612 20 612, 612 612 612, 612 20 612, 612 612 612, 612 612 612, 612 612 612, 612 612 30", "{:?}", app.events);
    });
}

#[path = "app_base_element_tests.rs"]
mod base_element;
