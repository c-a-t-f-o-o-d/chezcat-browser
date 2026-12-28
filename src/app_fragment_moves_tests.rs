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

/// Links that stay in the window, and a title that tells where the page is.
const LINKS: &str = "<style>a{position:fixed;left:300px;width:60px;height:20px}</style><a id=l1 href=#one style=top:0>1</a><a id=l2 href=#two style=top:30px>2</a><a id=l3 href=#none style=top:60px>3</a>\
    <script>onpopstate=function(e){log+=' pop'+e.state};var start=history.length;\
    setInterval(function(){document.title=[location.hash,document.querySelector(':target')&&document.querySelector(':target').id,Math.round(scrollY),document.activeElement.id||'-',history.length-start,String(history.state)].join(' ')+' |'+log},15)</script>";

/// Follow a link as the browser window does: the page answers what the click asks for.
#[track_caller]
fn click(app: &mut App, y: i32) {
    use crate::app::anchor::AnchorDefault;
    let y = app.content_top() + y;
    let (_, hit) = app.primary_anchor_down(320, y, false);
    let (_, mut default) = app.release_anchor_pointer(hit, 320, y, false, crate::scripting::AnchorMouseInput::default());
    if let Some(ticket) = app.native_anchor_ticket() {
        let deadline = Instant::now() + Duration::from_secs(40);
        default = loop {
            if let Some(answer) = app.take_native_anchor_default(ticket) { break answer; }
            assert!(Instant::now() < deadline, "the page did not answer the click");
            turn(app);
        };
    }
    let Some(AnchorDefault::Link(target, _)) = default else { panic!("no link was followed: {}", app.status) };
    app.open_link_target(target);
}

#[test]
fn links_the_address_bar_and_the_first_fragment_reach_the_place_of_a_script() {
    for (style, inner, outer) in [
        ("", "", "#one one 1040"), ("#one{scroll-margin-top:30px}", "", "#one one 1010"), ("html{scroll-padding-top:25px}", "", "#one one 1015"),
        // The box around the target scrolls first.
        ("#box{height:100px;width:200px;overflow:auto}", "box.scrollTop", "#one one 1040 200"),
    ] {
        let mut page = PAGE.replace("</style>", &format!("{style}</style>"));
        if !inner.is_empty() { page = page.replace("<div id=one>1</div>", "<div id=box><div style=height:200px></div><div id=one>1</div><div style=height:900px></div></div>"); }
        let page = format!("{page}{LINKS}").replace("Math.round(scrollY),", if inner.is_empty() { "Math.round(scrollY)," } else { "Math.round(scrollY),document.getElementById('box').scrollTop," });
        for way in ["script", "link", "address", "first"] {
            let page = if way == "script" { format!("{page}<script>setTimeout(function(){{location.hash='one'}},50)</script>") } else { page.clone() };
            both(|app| {
                let site = Site::new(&[("/page", &page)]);
                site.open(app, if way == "first" { "/page#one" } else { "/page" });
                if matches!(way, "link" | "address") {
                    wait(app, "the page", |app| !app.is_loading() && app.document.title.contains(" |"));
                    match way {
                        "link" => click(app, 5),
                        _ => app.navigate_location(Location { fragment: Some("one".into()), ..app.location.clone() }, true),
                    }
                }
                wait(app, &format!("{outer} by {way} with {style}"), |app| app.document.title.starts_with(outer) && Some(app.scroll) == outer.split(' ').nth(2).and_then(|place| place.parse().ok()));
            });
        }
    }
}

#[test]
fn a_link_makes_the_steps_of_the_standard() {
    both(|app| {
        let site = Site::new(&[("/page", &format!("{PAGE}{LINKS}").replace("log+=' '+e.newURL.split('#')[1]", "log+=' '+e.newURL.split('#')[1]+'('+document.activeElement.id+Math.round(scrollY)+')'"))]);
        site.open(app, "/page");
        wait(app, "the page", |app| !app.is_loading() && app.document.title.contains(" |"));
        // The place and the focus are there before the event tells about them.
        click(app, 35);
        wait(app, "the target of the link", |app| app.document.title == "#two two 1080 two 1 null | popnull two(two1080)" && app.scroll == 1080);
        // The same address again replaces its entry and shows the target again.
        app.set_scroll(0);
        app.navigate_location(app.location.clone(), true);
        wait(app, "the target again", |app| app.document.title == "#two two 1080 two 1 null | popnull two(two1080) popnull" && app.scroll == 1080);
        // A name without an element leaves everything at its place. A page with
        // its own thread has moved the focus to the link that was pressed.
        let focus = if app.native_page_key().is_some() { "l3" } else { "two" };
        click(app, 65);
        wait(app, "the missing target", |app| app.document.title == format!("#none 1080 {focus} 2 null | popnull two(two1080) popnull popnull none({focus}1080)"));
        wait(app, "the message", |app| app.status.contains("No anchor named none"));
        assert_eq!(site.requests.lock().unwrap().iter().filter(|path| *path == "/page").count(), 1);
    });
}

#[test]
fn a_link_shows_a_hidden_target_with_a_change_that_scripts_see() {
    both(|app| {
        let page = format!("{PAGE}{LINKS}<div id=late hidden=until-found>4</div><p></p><script>by=function(x){{return document.getElementById(x)}};by('l1').href='#late';\
            by('late').addEventListener('beforematch',function(){{log+=' match'}});\
            new MutationObserver(function(all){{all.forEach(function(x){{log+=' '+x.attributeName+'='+x.oldValue}})}}).observe(by('late'),{{attributes:true,attributeOldValue:true}})</script>");
        let site = Site::new(&[("/page", &page)]);
        site.open(app, "/page");
        wait(app, "the page", |app| !app.is_loading() && app.document.title.contains(" |"));
        click(app, 5);
        wait(app, "the shown target", |app| app.document.title == "#late late 3120 - 1 null | popnull match hidden=until-found late" && app.scroll == 3120);
    });
}

#[test]
fn a_listener_that_moves_on_wins_over_a_link() {
    both(|app| {
        let page = format!("{PAGE}{LINKS}<script>var once=true;addEventListener('popstate',function(){{if(once){{once=false;location.hash='two'}}}})</script>");
        let site = Site::new(&[("/page", &page)]);
        site.open(app, "/page");
        wait(app, "the page", |app| !app.is_loading() && app.document.title.contains(" |"));
        click(app, 5);
        wait(app, "the target of the listener", |app| app.document.title.starts_with("#two two 1080 two 2 ") && app.scroll == 1080);
        assert_eq!(app.location.fragment.as_deref(), Some("two"));
        assert!(app.address.text().ends_with("#two"));
    });
}

#[test]
fn a_page_without_scripts_goes_to_the_same_place() {
    for (style, zoom, one, two) in [("", 1.0, 1040, 1080), ("#one{scroll-margin-top:30px}", 1.0, 1010, 1080), ("html{scroll-padding-top:25px}", 1.0, 1015, 1055), ("#two{scroll-margin:10px 0 0}html{scroll-padding:5px}", 2.0, 2070, 2130)] {
        both(|app| {
            app.scripts_enabled = false;
            app.resize(640, 480);
            app.set_zoom(zoom);
            let page = format!("{PAGE}{LINKS}").replace("</style>", &format!("{style}</style>"));
            let site = Site::new(&[("/page", &page), ("/start", "<title>Start</title>")]);
            let open = |app: &mut App, path: &str| app.navigate_location(crate::navigation::address(&format!("http://{}{path}", site.address), &Location::home()).unwrap(), true);
            open(app, "/start");
            wait(app, "the page before", |app| !app.is_loading() && app.document.title == "Start");
            open(app, "/page#one");
            wait(app, &format!("the first target with {style}"), |app| !app.is_loading() && app.scroll == one);
            for _ in 0..2 {
                // The same address again makes no other entry.
                app.navigate_location(Location { fragment: Some("two".into()), ..app.location.clone() }, true);
                wait(app, &format!("the second target with {style}"), |app| !app.is_loading() && app.scroll == two);
                app.set_scroll(0);
                wait(app, "the scrolled window", |app| !app.is_loading() && app.scroll == 0);
            }
            app.key(0x25, false, false, true);
            wait(app, "the entry before", |app| !app.is_loading() && app.location.fragment.as_deref() == Some("one"));
            app.key(0x25, false, false, true);
            wait(app, "the page before", |app| !app.is_loading() && app.document.title == "Start");
        });
    }
}

/// A box in a box, both with more than they show.
const BOXES: &str = "<!doctype html><title>Boxes</title><style>body{margin:0}p{margin:0;height:900px}.box{overflow:auto;border:3px solid;height:200px;width:300px}.box .box{height:120px;width:150px;margin:250px 0 600px 400px}\
    .in{height:300px;width:900px}i{display:block;width:50px;height:20px;margin-left:200px;background:#123456}#two{background:#654321}</style><p></p><div class=box id=outer><div class=box id=inner><div class=in></div><i id=one>1</i><div class=in></div><i id=two>2</i><div class=in></div></div></div><p></p><p></p>";

#[test]
fn boxes_that_scroll_show_a_target_with_and_without_scripts() {
    for (style, zoom) in [("", 1.0), ("i{scroll-margin:7px 11px 13px 17px}", 1.0), (".box{scroll-padding:10% 9px 8px 5px}html{scroll-padding:12px}", 1.0), ("#one{width:400px;scroll-margin:9px}", 2.0)] {
        let places = std::cell::RefCell::new(Vec::new());
        for scripts in [true, false] {
            both(|app| {
                app.scripts_enabled = scripts;
                app.resize(640, 480);
                app.set_zoom(zoom);
                let page = BOXES.replace("</style>", &format!("{style}</style>"));
                let site = Site::new(&[("/page", &page)]);
                app.navigate_location(crate::navigation::address(&format!("http://{}/page#one", site.address), &Location::home()).unwrap(), true);
                // The place of the page, and where the target can be seen: left, top, width and height.
                let at = |app: &App, name: &str| {
                    let image = app.draw();
                    let color = if name == "one" { 0x123456 } else { 0x654321 };
                    let spots: Vec<_> = image.pixels.iter().enumerate().filter(|(_, pixel)| **pixel == color).map(|(at, _)| (at % 640, at / 640)).collect();
                    let around = |list: Vec<usize>| list.iter().min().map(|&least| (least, list.iter().max().unwrap() + 1 - least));
                    (app.scroll, around(spots.iter().map(|spot| spot.0).collect()), around(spots.iter().map(|spot| spot.1).collect()))
                };
                let mut seen = Vec::new();
                for (name, step) in [("one", 0), ("two", 1), ("one", 2)] {
                    if step > 0 { app.navigate_location(Location { fragment: Some(name.into()), ..app.location.clone() }, true); }
                    wait(app, name, |app| !app.is_loading() && app.scroll > 0 && at(app, name).1.is_some());
                    // Another frame keeps the boxes where they are.
                    let place = at(app, name);
                    app.reflow();
                    let deadline = Instant::now() + Duration::from_millis(60);
                    while Instant::now() < deadline { turn(app); }
                    assert_eq!(at(app, name), place, "{name} with {style}, scripts {scripts}");
                    seen.push(place);
                }
                assert_eq!(seen[0], seen[2], "{style}, scripts {scripts}");
                places.borrow_mut().push(seen);
            });
        }
        let places = places.into_inner();
        assert_eq!(places.len(), 4);
        assert!(places.iter().all(|place| *place == places[0]), "{style}: {places:?}");
    }
}

#[test]
fn a_scrolled_box_stays_at_its_place_in_the_next_frames() {
    both(|app| {
        let site = Site::new(&[("/page", "<!doctype html><title>Waiting</title><style>body{margin:0}#box{height:100px;width:200px;overflow:auto}#in{width:900px}</style>\
            <div id=box><div id=in><div style=height:200px;background:#111111></div><div style=height:100px;background:#123456></div><div style=height:900px;background:#111111></div></div></div><p id=text>1</p>\
            <script>var box=document.getElementById('box'),turns=0;setTimeout(function(){box.scrollTop=200;box.scrollLeft=30;\
            setInterval(function(){turns++;document.getElementById('text').textContent=turns;document.title=box.scrollTop+' '+box.scrollLeft+(turns>9?' later':'')},15)},50)</script>")]);
        site.open(app, "/page");
        wait(app, "the place of the box", |app| app.document.title == "200 30 later");
        assert!(app.draw().pixels.iter().filter(|&&pixel| pixel == 0x123456).count() > 10_000, "the box shows its second part");
    });
}

#[test]
fn the_tab_key_goes_on_from_the_last_target() {
    for scripts in [true, false] {
        both(|app| {
            app.scripts_enabled = scripts;
            app.resize(640, 480);
            let site = Site::new(&[("/page", &format!("{PAGE}{LINKS}"))]);
            app.navigate_location(crate::navigation::address(&format!("http://{}/page", site.address), &Location::home()).unwrap(), true);
            wait(app, "the page", |app| !app.is_loading() && app.document.title.contains(if scripts { " |" } else { "Waiting" }));
            for (name, place) in [("one", 1040), ("none", 1040)] {
                app.navigate_location(Location { fragment: Some(name.into()), ..app.location.clone() }, true);
                wait(app, name, |app| !app.is_loading() && app.scroll == place && app.location.fragment.as_deref() == Some(name));
            }
            let start = app.test_page_read(|doc, _, _| doc.fragment_focus_start.get().and_then(|node| doc.attr(node, "id").map(str::to_owned)));
            assert_eq!(start.as_deref(), Some("one"), "with scripts {scripts}");
            // Only a page with its own thread gives the focus to such elements.
            if app.native_page_key().is_none() { return; }
            app.key(9, false, false, false);
            let deadline = Instant::now() + Duration::from_secs(40);
            loop {
                let id = app.test_page_read(|doc, _, _| doc.native_focus.get().and_then(|node| doc.attr(node, "id").map(str::to_owned)));
                if id.is_some() { assert_eq!(id.as_deref(), Some("two"), "with scripts {scripts}"); break; }
                assert!(Instant::now() < deadline, "nothing got the focus with scripts {scripts}");
                turn(app);
            }
        });
    }
}
