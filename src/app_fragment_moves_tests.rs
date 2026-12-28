//! The window follows a page that moves to a fragment itself.
use super::*;

const PAGE: &str = "<!doctype html><title>Waiting</title><style>body{margin:0}p{margin:0;height:1000px}div,i{display:block;height:40px;width:100px}:target{width:200px}</style>\
    <i tabindex=0 id=before>0</i><p></p><div id=one>1</div><i tabindex=0 id=two>2</i><p></p><p></p>\
    <script>var log='';onhashchange=function(e){log+=' '+e.newURL.split('#')[1]};\
    function told(){return location.hash+' '+document.querySelector(':target').id+' '+document.querySelector(':target').offsetWidth+' '+Math.round(scrollY)+' '+document.activeElement.id}\
    function go(x){location.hash=x;document.title=told()}</script>";

#[test]
fn the_window_shows_the_place_and_the_address_of_the_page() {
    both(|app| {
        let page = PAGE.replace("</script>", "onload=function(){setTimeout(function(){go('one')},50)};onpopstate=function(){log+=' popstate'};\
            onscroll=function(){log+=' scroll'};var step=0;setInterval(function(){if(location.hash==='#one'&&scrollY===1040&&log.indexOf('one')>0&&step===0){step=1;go('two')}},20);</script>");
        let site = Site::new(&[("/page", &page)]);
        site.open(app, "/page");
        wait(app, "the second target", |app| app.document.title == "#two two 200 1080 two");
        wait(app, "the address", |app| app.location.fragment.as_deref() == Some("two") && app.scroll == 1080);
        assert!(app.address.text().ends_with("/page#two"), "{}", app.address.text());
        assert_eq!(app.history_controls().index(), 2 + usize::from(app.history_controls().index() > 2));
        // Nothing asks the server again.
        assert_eq!(site.requests.lock().unwrap().iter().filter(|path| *path == "/page").count(), 1);
        // The history goes back to the first target and to the start.
        for (fragment, scroll) in [(Some("one"), 1040), (None, 0)] {
            app.key(0x25, false, false, true);
            wait(app, "the entry before", |app| app.location.fragment.as_deref() == fragment && app.scroll == scroll);
        }
    });
}

#[test]
fn a_script_moves_while_the_page_is_loading() {
    // The first target is there already, and the parser reaches the second one later.
    for (target, there) in [("one", true), ("late", false)] {
        both(|app| {
            let page = format!("{PAGE}<script>var before=history.length;location.hash='{target}';document.title=location.hash+' '+(document.querySelector(':target')!==null)</script>\
                <script src=/held.js></script><p></p><div id=late>4</div><p></p><script>document.title='End '+(history.length-before)</script>");
            let site = Site::new(&[("/page", &page), ("/held.js", "")]);
            site.open(app, "/page");
            wait(app, "the page before the script", |app| app.document.title == format!("#{target} {there}") && site.seen("/held.js"));
            if there { wait(app, "the first target", |app| app.scroll > 1000); }
            site.release();
            wait(app, "the end of loading", |app| !app.is_loading() && app.document.title == "End 0");
            wait(app, "the place of the target", |app| app.scroll > if there { 1000 } else { 3900 });
            assert_eq!(app.location.fragment.as_deref(), Some(target));
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(150) { turn(app); }
            assert!(app.scroll > if there { 1000 } else { 3900 } && app.scroll < if there { 1100 } else { 4200 }, "{}", app.scroll);
        });
    }
}

#[test]
fn a_page_from_a_file_can_move_too() {
    let folder = std::env::temp_dir().join(format!("chezcat-fragment-moves-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("page.html"), PAGE.replace("</script>", "onload=function(){setTimeout(function(){go('two')},50)}</script>")).unwrap();
    both(|app| {
        app.resize(640, 480);
        app.scripts_enabled = true;
        app.open(&folder.join("page.html"));
        wait(app, "the target", |app| app.document.title == "#two two 200 1080 two" && app.scroll == 1080);
        assert_eq!(app.location.fragment.as_deref(), Some("two"));
        assert!(app.location.path.is_some());
    });
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_script_moves_on_from_the_target_of_the_user() {
    both(|app| {
        let page = PAGE.replace("</script>", "addEventListener('hashchange',function(){if(location.hash==='#two')go('one')});</script>");
        let site = Site::new(&[("/page", &page)]);
        site.open(app, "/page");
        wait(app, "the page", |app| !app.is_loading() && app.document.title == "Waiting");
        let location = Location { fragment: Some("two".into()), ..app.location.clone() };
        app.navigate_location(location, true);
        wait(app, "the target of the script", |app| app.document.title.starts_with("#one one 200 1040") && app.scroll == 1040);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(300) { turn(app); }
        assert_eq!((app.scroll, app.location.fragment.as_deref()), (1040, Some("one")));
        assert_eq!(app.address.text(), app.location.display());
        let focus = app.test_page_read(|doc, _, _| doc.native_focus.get());
        assert_eq!(focus, None);
    });
}
