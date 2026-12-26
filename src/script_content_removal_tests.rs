//! Replacing the content of an element, whatever the old content is.
use super::*;

fn parsed(source: &str) -> (Document, Forms) {
    let mut doc = crate::html::parse(source);
    doc.scripting_enabled = true;
    let forms = Forms::new(&doc);
    (doc, forms)
}

/// The scripts in the document, as the loader gives them to the page.
fn inline_scripts(doc: &Document) -> Vec<Script> {
    (0..doc.nodes.len()).filter(|&node| tag(doc, node) == "script").map(|node| {
        let NodeKind::Text(source) = &doc.nodes[doc.nodes[node].children[0]].kind else { panic!("inline source") };
        Script { node, source: source.to_string().into(), label: "inline".into() }
    }).collect()
}

fn page(body: &str) -> (Document, Forms, Page) {
    let (mut doc, mut forms) = parsed(&format!("<!doctype html><html><head><title>Page</title></head><body><div id=box>{body}</div><p id=after>After</p></body></html>"));
    let mut page = Page::for_test();
    page.set_location(&crate::navigation::Location::home());
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    (doc, forms, page)
}

/// Runs script like the page does and gives back its last value as text.
fn text(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) -> String {
    page.begin_job();
    match page.runtime.execute(source, &mut Bridge { doc, forms, state: &mut page.state }) {
        Ok(Value::String(text)) => text.to_string(),
        Ok(other) => format!("{other:?}"),
        Err(error) => panic!("{source}: {error}"),
    }
}

const REPLACEMENTS: [&str; 7] = ["while(box.firstChild)box.removeChild(box.firstChild)", "box.textContent=''", "box.textContent='new'", "box.innerText='new'",
    "box.innerHTML='new'", "box.replaceChildren()", "box.replaceChildren('new')"];

#[test]
fn every_way_of_replacing_content_removes_every_kind_of_content() {
    let kinds = ["<script>1</script>", "<script src=a.js></script>", "<script type=module>1</script>", "<script type=text/plain>1</script>",
        "<input value=v>", "<input type=checkbox checked>", "<input type=radio name=r checked>", "<input type=submit>", "<input type=file>", "<input type=image>", "<input type=range>",
        "<textarea>t</textarea>", "<button>b<b>c</b></button>", "<select><option>1<option>2</select>", "<select multiple><optgroup label=g><option selected>1</optgroup></select>",
        "<datalist><option value=1></datalist>", "<fieldset disabled><legend><input></legend><input></fieldset>", "<form><input><input type=submit></form>",
        "<img src=data:,>", "<picture><source srcset=data:,><img></picture>", "<embed src=data:,>", "<map name=m><area href=a></map>",
        "<style>p{color:red}</style>", "<link rel=stylesheet href=a.css>", "<link rel=icon href=a.png>", "<meta name=a content=b>", "<title>Second</title>",
        "<svg><style>p{}</style><script>1</script><title>t</title><rect/></svg>", "<math><mi>x</mi></math>", "<canvas></canvas>", "<template><script>1</script></template>",
        "<details open><summary>s</summary></details>", "<dialog open>d</dialog>", "<noscript>n</noscript>", "<table><tr><td><input></table>", "<x-card><input></x-card>",
        "<iframe></iframe>", "<iframe src=a.html srcdoc=x>y</iframe>", "<video src=a.webm controls></video>", "<video><source src=a.webm><track src=a.vtt></video>",
        "<audio src=a.mp3 controls></audio>", "<audio><source src=a.mp3></audio>", "<base href=/a>", "<base target=_top>"];
    for kind in kinds {
        for way in REPLACEMENTS {
            let (mut doc, mut forms, mut page) = page(kind);
            let result = text(&mut doc, &mut forms, &mut page, &format!(r#"
var box=document.getElementById('box'),old=[].slice.call(box.childNodes),range=new Range(),log=new MutationObserver(function(){{}});
range.selectNodeContents(old[0]);log.observe(box,{{childList:true}});
{way};
var gone=[],added=0;log.takeRecords().forEach(function(record){{added+=record.addedNodes.length;for(var i=0;i<record.removedNodes.length;i++)gone.push(record.removedNodes[i]);}});
var same=gone.length===old.length&&old.every(function(node,i){{return gone[i]===node&&node.parentNode===null&&!node.isConnected;}});
[same,box.childNodes.length===added,range.startContainer===box&&range.startOffset===0&&range.collapsed,document.title,document.getElementById('after').textContent].join()+'/'+box.textContent"#));
            let new = if way.contains("'new'") { "new" } else { "" };
            assert_eq!(result, format!("true,true,true,Page,After/{new}"), "{kind}: {way}");
            // No control of the removed content belongs to a form any more.
            for (&node, control) in &forms.controls {
                assert!(doc.nodes.connected(node) || control.owner.is_none() || !doc.nodes.connected(control.owner.unwrap()), "{kind}: {way}");
            }
            assert_eq!(page.console_eval(&mut doc, &mut forms, "old.forEach(function(node){node.textContent;node.cloneNode&&node.nodeName;});").errors, 0, "{kind}: {way}");
        }
    }
}

#[test]
fn an_object_leaves_with_the_content_around_it() {
    // Script does not see the element itself, so it cannot name it.
    for way in &REPLACEMENTS[1..] {
        let (mut doc, mut forms, mut page) = page("<object data=data:,>o<input></object>");
        let object = (0..doc.nodes.len()).find(|&node| tag(&doc, node) == "object").unwrap();
        text(&mut doc, &mut forms, &mut page, &format!("var box=document.getElementById('box');{way};''"));
        assert!(!doc.nodes.connected(object), "{way}");
    }
}

#[test]
fn containers_of_every_kind_take_text_for_their_content() {
    let source = "<html><head><title>T</title><script>1</script></head><body><form><input></form><fieldset><legend>l</legend></fieldset><datalist><option>1</datalist><object><b>o</b></object><picture><source><img></picture><canvas>c</canvas><dialog>d</dialog><details><summary>s</summary></details><marquee>m</marquee><svg><g><rect/></g></svg><math><mrow><mi>x</mi></mrow></math><menu><li>1</menu></body></html>";
    for target in ["head", "body", "form", "fieldset", "legend", "datalist", "picture", "canvas", "dialog", "details", "summary", "marquee", "svg", "g", "math", "mrow", "menu"] {
        for way in &REPLACEMENTS[1..] {
            if way.contains("innerText") && matches!(target, "svg" | "g" | "math" | "mrow") { continue; }
            let (mut doc, mut forms) = parsed(source);
            let mut page = Page::for_test();
            page.set_location(&crate::navigation::Location::home());
            assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
            let new = if way.contains("'new'") { "new" } else { "" };
            let result = text(&mut doc, &mut forms, &mut page, &format!("var box=document.querySelector('{target}');{way};box.childNodes.length+box.textContent"));
            assert_eq!(result, format!("{}{new}", usize::from(!new.is_empty())), "{target}: {way}");
        }
    }
}

#[test]
fn a_button_takes_text_in_place_of_its_picture() {
    for (way, caption) in [("textContent='Stop'", "Stop"), ("textContent=''", ""), ("innerText='Go'", "Go"),
        ("replaceChildren()", ""), ("removeChild(b.firstChild);b.textContent+=''", "Play")] {
        let (mut doc, mut forms, mut page) = page("<button id=b><img src=data:, alt=a><svg><rect/></svg><b>Play</b></button>");
        let button = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("b")).unwrap();
        assert_eq!(text(&mut doc, &mut forms, &mut page, &format!("var b=document.getElementById('b');b.{way};b.textContent+b.childNodes.length")), format!("{caption}{}", usize::from(!caption.is_empty())), "{way}");
        assert_eq!(forms.controls[&button].caption, caption, "{way}");
    }
}

#[test]
fn a_script_replaces_the_content_around_itself_and_goes_on() {
    for way in ["textContent=''", "textContent='x'", "innerText='x'", "innerHTML='x'", "replaceChildren()"] {
        let (mut doc, mut forms) = parsed(&format!("<p id=p>Before<script>var own=document.currentScript,p=document.getElementById('p');p.{way};document.title='went on '+(own.parentNode===null)+(document.currentScript===own)+own.isConnected;</script>After</p><script>document.title+=' next';</script>"));
        let mut page = Page::for_test();
        page.set_location(&crate::navigation::Location::home());
        let sources = inline_scripts(&doc);
        assert_eq!(sources.len(), 2);
        assert_eq!(page.start(&mut doc, &mut forms, &sources).errors, 0, "{way}: {}", page.report());
        assert_eq!(doc.title, "went on truetruefalse next", "{way}");
    }
}

#[test]
fn a_script_that_waits_for_its_turn_still_runs_after_its_removal() {
    let (mut doc, mut forms) = parsed("<script>document.getElementById('box').textContent='';</script><div id=box><script>document.title='ran '+document.querySelectorAll('script').length;</script></div>");
    let mut page = Page::for_test();
    page.set_location(&crate::navigation::Location::home());
    let sources = inline_scripts(&doc);
    assert_eq!(page.start(&mut doc, &mut forms, &sources).errors, 0, "{}", page.report());
    assert_eq!(doc.title, "ran 1");
}

#[test]
fn a_removed_script_does_not_run_again_when_it_comes_back() {
    let (mut doc, mut forms) = parsed("<div id=box><script>window.count=(window.count||0)+1;</script></div><p id=other></p>");
    let mut page = Page::for_test();
    page.set_location(&crate::navigation::Location::home());
    let sources = inline_scripts(&doc);
    assert_eq!(page.start(&mut doc, &mut forms, &sources).errors, 0, "{}", page.report());
    let result = text(&mut doc, &mut forms, &mut page, r#"
var box=document.getElementById('box'),other=document.getElementById('other'),script=box.firstChild;
box.textContent='';other.appendChild(script);var one=script.parentNode===other;
box.replaceChildren(script);var two=script.parentNode===box;
var b=document.createElement('b');box.replaceChild(b,script);box.replaceChild(script,b);
[one,two,script.parentNode===box,window.count].join()"#);
    assert_eq!(result, "true,true,true,1");
    assert!(page.take_dynamic_scripts().is_empty());
}

#[test]
fn removed_controls_keep_their_values_and_leave_their_form() {
    let (mut doc, mut forms, mut page) = page("<form id=f><span id=in><input id=a name=a value=1><input id=r type=range name=r value=5><input id=s type=submit name=s value=go><select id=m name=m multiple><option selected>x</select><textarea id=t name=t>t</textarea></span><input id=k name=k value=2></form>");
    let result = text(&mut doc, &mut forms, &mut page, r#"
var form=document.getElementById('f'),inner=document.getElementById('in'),a=document.getElementById('a'),own=a.form===form;
a.value='edited';a.focus();var focused=document.activeElement===a;inner.textContent='';
[own,focused,document.activeElement===document.body,a.value,a.form===null].join()"#);
    assert_eq!(result, "true,true,true,edited,true");
    let form = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("f")).unwrap();
    let owned: Vec<_> = forms.controls.values().filter(|control| control.owner == Some(form)).map(|control| control.name.clone()).collect();
    assert_eq!(owned, ["k"]);
    // It comes back with the value the user saw.
    assert_eq!(text(&mut doc, &mut forms, &mut page, "inner.appendChild(a);[a.value,a.form===form].join()"), "edited,true");
}

#[test]
fn the_next_legend_of_a_disabled_fieldset_takes_the_place_of_a_removed_one() {
    let (mut doc, mut forms, mut page) = page("<fieldset disabled><legend id=l1><input id=i1></legend><legend id=l2><input id=i2></legend><input id=i3></fieldset>");
    let disabled = |doc: &Document, forms: &Forms, id: &str| forms.controls[&(0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap()].disabled;
    assert_eq!(["i1", "i2", "i3"].map(|id| disabled(&doc, &forms, id)), [false, true, true]);
    text(&mut doc, &mut forms, &mut page, "var first=document.getElementById('l1');first.remove();''");
    assert_eq!(["i1", "i2", "i3"].map(|id| disabled(&doc, &forms, id)), [false, false, true]);
}

#[test]
fn a_removed_title_gives_the_page_the_next_one() {
    let (mut doc, mut forms) = parsed("<html><head><title>One</title><title>Two  words</title></head><body><p>x</p></body></html>");
    let mut page = Page::for_test();
    page.set_location(&crate::navigation::Location::home());
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    assert_eq!(doc.title, "One");
    assert_eq!(text(&mut doc, &mut forms, &mut page, "var first=document.querySelector('title');first.remove();document.title"), "Two words");
    assert_eq!(doc.title, "Two words");
    assert_eq!(text(&mut doc, &mut forms, &mut page, "document.head.textContent='';document.title"), "");
    assert_eq!(doc.title, "");
}

#[test]
fn a_title_that_enters_the_page_names_it() {
    let (mut doc, mut forms, mut page) = page("<svg><title>Drawing</title></svg>");
    for (source, title) in [
        ("var first=document.querySelector('title'),made=document.createElement('title');made.textContent='  Made  title ';document.body.append(made)", "Page"),
        ("document.head.insertBefore(made,first)", "Made title"),
        ("document.head.append(made)", "Page"),
        ("document.head.moveBefore(made,first)", "Made title"),
        ("first.remove();var part=new DocumentFragment();part.append(first,'x');made.replaceWith(part)", "Page"),
        ("document.createElement('p').append(first)", ""),
        ("var svg=document.querySelector('svg');svg.append(svg.firstChild)", ""),
        ("made.remove()", ""),
        ("document.body.replaceChildren(made)", "Made title"),
    ] {
        text(&mut doc, &mut forms, &mut page, &format!("{source};if(document.title!=='{title}')throw 'title '+document.title;''"));
        assert_eq!(doc.title, title, "{source}");
    }
}

#[test]
fn rules_of_removed_styles_stop_and_come_back() {
    for way in REPLACEMENTS {
        let (mut doc, mut forms, mut page) = page("<style id=s>#after{color:rgb(1, 2, 3)}</style>");
        page.set_geometry(crate::script_geometry::Geometry::new(800, 600, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
        let color = "getComputedStyle(document.getElementById('after')).color";
        assert_eq!(text(&mut doc, &mut forms, &mut page, color), "rgb(1, 2, 3)", "{way}");
        let result = text(&mut doc, &mut forms, &mut page, &format!("var box=document.getElementById('box'),style=box.firstChild;{way};{color}"));
        assert_ne!(result, "rgb(1, 2, 3)", "{way}");
        assert_eq!(text(&mut doc, &mut forms, &mut page, &format!("box.appendChild(style);{color}")), "rgb(1, 2, 3)", "{way}");
    }
}

#[test]
fn a_removed_stylesheet_link_drops_its_request_and_its_rules() {
    for (loaded, way) in [(false, "box.textContent=''"), (true, "box.textContent=''"), (true, "box.innerHTML=''"), (false, "box.replaceChildren()"), (true, "link.remove()")] {
        let (mut doc, mut forms, mut page) = page("");
        let mut styles = HashMap::new();
        text(&mut doc, &mut forms, &mut page, "var box=document.getElementById('box'),loads=0,link=document.createElement('link');link.rel='stylesheet';link.href='/a.css';link.onload=function(){loads++;};box.appendChild(link);''");
        let request = page.take_dynamic_stylesheets().pop_front().unwrap();
        if loaded {
            assert_eq!(page.complete_dynamic_stylesheet(&mut doc, &mut forms, &mut styles, &request, Ok("p{color:red}".into())).errors, 0, "{}", page.report());
            assert!(styles.contains_key(&request.node));
        }
        text(&mut doc, &mut forms, &mut page, &format!("{way};''"));
        assert!(page.state.stylesheets.removed.contains(&request.node), "{way}");
        assert!(request.cancel.load(std::sync::atomic::Ordering::Acquire), "{way}");
        if !loaded {
            assert_eq!(page.complete_dynamic_stylesheet(&mut doc, &mut forms, &mut styles, &request, Ok("p{color:red}".into())).errors, 0, "{}", page.report());
            assert!(!styles.contains_key(&request.node), "{way}");
        }
        assert_eq!(text(&mut doc, &mut forms, &mut page, "String(loads)"), if loaded { "1" } else { "0" }, "{way}");
        // The link asks again when it comes back.
        text(&mut doc, &mut forms, &mut page, "box.appendChild(link);''");
        assert_eq!(page.take_dynamic_stylesheets().len(), 1, "{way}");
    }
}

#[test]
fn a_link_of_the_markup_takes_its_loaded_rules_along() {
    for way in REPLACEMENTS {
        let (mut doc, mut forms) = parsed("<html><body><div id=box><link rel=stylesheet href=/a.css></div></body></html>");
        let link = (0..doc.nodes.len()).find(|&node| tag(&doc, node) == "link").unwrap();
        let mut page = Page::for_test();
        page.set_location(&crate::navigation::Location::home());
        page.set_stylesheet_sources(&doc, &HashMap::from([(link, "p{color:red}".to_string())]));
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
        assert!(page.state.stylesheets.sources.contains_key(&link));
        text(&mut doc, &mut forms, &mut page, &format!("var box=document.getElementById('box');{way};''"));
        assert!(!page.state.stylesheets.sources.contains_key(&link), "{way}");
        assert_eq!(page.take_stylesheet_removals(), HashSet::from([link]), "{way}");
    }
}

#[test]
fn a_frame_without_content_leaves_with_the_text_around_it() {
    for way in REPLACEMENTS {
        let (mut doc, mut forms, mut page) = page("");
        page.set_location(&crate::navigation::address("https://frames.test/", &crate::navigation::Location::home()).unwrap());
        let result = text(&mut doc, &mut forms, &mut page, &format!("var box=document.getElementById('box'),frame=document.createElement('iframe');frame.hidden=true;box.appendChild(frame);var live=frame.contentWindow!==null;{way};[live,frame.parentNode===null,frame.contentWindow===null].join()"));
        assert_eq!(result, "true,true,true", "{way}");
    }
}

#[test]
fn a_picture_keeps_the_sources_of_its_image() {
    let (mut doc, mut forms, mut page) = page("<picture><source srcset=data:,><img></picture>");
    let result = text(&mut doc, &mut forms, &mut page, "var picture=document.querySelector('picture'),caught='';try{picture.firstChild.remove();}catch(error){caught=error.name;}caught+picture.childNodes.length");
    assert_eq!(result, "NotSupportedError2");
}

#[test]
fn reached_limits_leave_the_old_content_in_place() {
    for mode in 0..4 {
        let (mut doc, mut forms, mut page) = page("<script>1</script><input value=v><title>t</title>");
        text(&mut doc, &mut forms, &mut page, "var box=document.getElementById('box'),old=[].slice.call(box.childNodes),log=new MutationObserver(function(){});log.observe(box,{childList:true});''");
        let limits = (page.state.retained_limit, page.state.node_limit);
        page.begin_job();
        match mode { 0 => page.state.host_work = 0, 1 => page.state.copy_work = 0, 2 => page.state.retained_limit = page.state.retained, _ => page.state.node_limit = doc.nodes.len() }
        assert!(page.runtime.execute("box.textContent='new';", &mut Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state }).is_err(), "{mode}");
        (page.state.retained_limit, page.state.node_limit) = limits;
        assert_eq!(text(&mut doc, &mut forms, &mut page, "[log.takeRecords().length,old.every(function(node,i){return box.childNodes[i]===node;})].join()"), "0,true", "{mode}");
        assert_eq!(text(&mut doc, &mut forms, &mut page, "box.textContent='new';box.textContent"), "new", "{mode}");
    }
}

#[test]
fn the_parser_goes_on_in_the_element_that_its_script_emptied() {
    for (way, body, own) in [
        ("textContent=''", "<p id=\"p\">After<b>bold</b></p><i>next</i>", "After<b>bold</b>"),
        ("textContent='x'", "<p id=\"p\">xAfter<b>bold</b></p><i>next</i>", "xAfter<b>bold</b>"),
        ("innerHTML='<u>x</u>'", "<p id=\"p\"><u>x</u>After<b>bold</b></p><i>next</i>", "<u>x</u>After<b>bold</b>"),
        ("replaceChildren()", "<p id=\"p\">After<b>bold</b></p><i>next</i>", "After<b>bold</b>"),
        ("remove();p.textContent=''", "<i>next</i>", "After<b>bold</b>"),
    ] {
        let markup = format!("<!doctype html><body><p id=p>Before<script>var p=document.getElementById('p');p.{way};</script>After<b>bold</b></p><i>next</i>");
        let mut doc = crate::html::parse_loaded_document_with_scripting(&markup, true, &|| Ok(())).unwrap();
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        page.set_location(&crate::navigation::Location::home());
        let sources = inline_scripts(&doc);
        assert_eq!(page.start(&mut doc, &mut forms, &sources).errors, 0, "{}", page.report());
        assert_eq!(text(&mut doc, &mut forms, &mut page, "document.body.innerHTML+' | '+p.innerHTML"), format!("{body} | {own}"), "{way}");
    }
}

/// A page with a playing video in its box and a second video after it.
fn playing(body: &str) -> (Document, Forms, Page, usize) {
    let (mut doc, mut forms, mut page) = page(body);
    let node = crate::embedded_video::authored_node(&doc).unwrap();
    page.set_embedded_video(Some(crate::embedded_video::Snapshot {
        tasks: crate::media_tasks::Tasks::new(16), node, film: crate::media_tasks::Film::new(), current_src: "a.ivf".into(),
        width: 64, height: 48, duration: Some(std::time::Duration::from_secs(3)), position: std::time::Duration::from_secs(1), observed: std::time::Instant::now(),
        clock: crate::embedded_video::ClockKind::WallTime, playing: true, paused: false, load_pending: false, frame_ready: true,
        error_code: None, ended: false, seeking: false, ready: 4, network: 1,
    }));
    let out = page.console_eval(&mut doc, &mut forms, "var box=document.getElementById('box'),video=box.querySelector('video'),seen=[];video.addEventListener('pause',function(){seen.push('pause '+video.isConnected);});");
    assert_eq!(out.errors, 0, "{}", page.report());
    (doc, forms, page, node)
}

fn eval(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
    let out = page.console_eval(doc, forms, source);
    assert_eq!(out.errors, 0, "{source}\n{}", page.report());
}

#[test]
fn a_playing_video_pauses_once_the_script_that_removed_it_has_ended() {
    for way in REPLACEMENTS.into_iter().chain(["video.remove()", "video.replaceWith('x')", "box.replaceChild(document.createElement('i'),video)", "document.createElement('p').appendChild(video)", "new DocumentFragment().append(video)", "box.remove()"]) {
        let (mut doc, mut forms, mut page, node) = playing("<video></video>");
        eval(&mut doc, &mut forms, &mut page, &format!("{way};if(video.isConnected||video.paused)throw 'too early';Promise.resolve().then(function(){{seen.push('then '+video.paused);}});"));
        assert!(page.media_pause().is_some_and(|request| request.node == node && !request.applied), "{way}");
        page.mark_media_pause_applied();
        let request = page.take_media_pause_task().unwrap();
        page.dispatch_media_task(&mut doc, &mut forms, request.node, script_media::MediaTask::Pause);
        assert_eq!(text(&mut doc, &mut forms, &mut page, "[video.paused,video.readyState,seen].join()"), "true,4,then true,pause false", "{way}");
    }
}

#[test]
fn a_video_that_comes_back_in_the_same_script_plays_on() {
    for way in ["box.after(video)", "video.remove();box.append(video)", "box.textContent='';document.body.append(video)", "document.body.moveBefore(video,null)",
        "var part=new DocumentFragment();part.append(video);document.body.append(part)", "box.replaceWith(video)", "document.body.append(box)", "document.createElement('p').append(video);Promise.resolve();box.prepend(video)"] {
        let (mut doc, mut forms, mut page, _) = playing("<video><source src=a.ivf></video>");
        eval(&mut doc, &mut forms, &mut page, way);
        assert_eq!(text(&mut doc, &mut forms, &mut page, "[video.isConnected,video.paused,seen.length].join()"), "true,false,0", "{way}");
        assert!(page.media_pause().is_none() && !page.runtime.has_microtasks(), "{way}");
    }
    // Later, the video plays outside of the document when a script says so.
    let (mut doc, mut forms, mut page, _) = playing("<video></video>");
    page.state.last_activation = Some(Instant::now());
    eval(&mut doc, &mut forms, &mut page, "video.remove();video.play().then(function(){seen.push('played');},function(error){seen.push(error.name);})");
    assert_eq!(text(&mut doc, &mut forms, &mut page, "''+video.paused"), "true");
    page.state.last_activation = Some(Instant::now());
    eval(&mut doc, &mut forms, &mut page, "video.play();document.createElement('p').append(video)");
    assert_eq!(text(&mut doc, &mut forms, &mut page, "''+video.paused"), "false");
}

#[test]
fn a_removed_video_pauses_at_once_when_no_job_can_follow() {
    let (mut doc, mut forms, mut page, _) = playing("<video></video>");
    let mut bridge = Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state };
    let node = bridge.state.embedded_video.as_ref().unwrap().node;
    let parent = bridge.doc.nodes.parent(node).unwrap();
    let ticket = bridge.prepare_media_microtask(node_handle(parent), "removeChild", &[Value::Host(node_handle(node))], false).unwrap().unwrap();
    bridge.cancel_media_microtask(ticket);
    bridge.mutate_dom_tree(parent, "removeChild", &[Value::Host(node_handle(node))]).unwrap();
    assert!(bridge.state.embedded_video.as_ref().unwrap().paused);
    assert!(page.media_pause().is_some());
}

#[test]
fn a_video_started_by_the_window_just_before_it_left_pauses_too() {
    let (mut doc, mut forms, mut page, node) = playing("<video></video>");
    let started = page.state.embedded_video.clone().unwrap();
    let mut idle = started.clone();
    (idle.playing, idle.paused) = (false, true);
    page.set_embedded_video(Some(idle));
    eval(&mut doc, &mut forms, &mut page, "video.remove()");
    assert!(page.media_pause().is_none());
    page.set_embedded_video(Some(started));
    page.pause_player_outside(&mut doc, &mut forms).unwrap();
    assert!(page.media_pause().is_some_and(|request| request.node == node));
    assert_eq!(text(&mut doc, &mut forms, &mut page, "''+video.paused"), "true");
}

#[test]
fn media_and_frames_of_the_page_source_move_and_come_back() {
    for kind in ["<audio src=a.mp3></audio>", "<audio><source src=a.mp3></audio>", "<video src=b.webm></video>", "<iframe src=a.html></iframe>", "<iframe hidden></iframe>"] {
        for way in ["box.after(old)", "old.remove();box.append(old)", "box.textContent='';box.append('x',old)", "box.replaceChild(old,box.firstChild)", "document.createElement('p').append(old);box.replaceChildren(old)", "document.body.append(box)"] {
            let (mut doc, mut forms, mut page) = page(&format!("<b>x</b>{kind}"));
            let result = text(&mut doc, &mut forms, &mut page, &format!("var box=document.getElementById('box'),old=box.lastChild,html=old.outerHTML;{way};[old.isConnected,old.outerHTML===html,old.contentWindow===undefined||old.contentWindow===null].join()"));
            assert_eq!(result, "true,true,true", "{kind}: {way}");
            assert!(page.state.blank_frames.is_empty(), "{kind}: {way}");
        }
    }
}

#[test]
fn head_and_body_leave_and_make_room_for_new_ones() {
    for (source, expected) in [
        ("var body=document.body;body.remove();[document.body===null,body.parentNode===null,body.textContent.indexOf('After')>=0,document.title].join()", "true,true,true,Page"),
        ("var head=document.head;head.remove();var gone=[document.head===null,document.title,document.body.isConnected].join();document.documentElement.prepend(head);[gone,document.head===head,document.body.isConnected].join()", "true,,true,true,true"),
        ("var old=document.body,body=document.createElement('body');body.textContent='fresh';old.parentNode.replaceChild(body,old);[document.body===body,body.isConnected,old.isConnected,document.title].join()", "true,true,false,Page"),
        ("document.body.replaceWith(document.createElement('frameset'));document.body.tagName", "FRAMESET"),
        ("var body=document.body;document.documentElement.append(body,document.createElement('body'));''+(document.body===body)", "true"),
        ("document.documentElement.textContent='';[document.body===null,document.head===null,document.title,document.documentElement.childNodes.length].join()", "true,true,,0"),
    ] {
        let (mut doc, mut forms, mut page) = page("<input>");
        assert_eq!(text(&mut doc, &mut forms, &mut page, source), expected, "{source}");
        assert!(page.runtime.execute("document.createElement('p').textContent='goes on';", &mut Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state }).is_ok());
    }
}

#[test]
fn a_created_audio_element_enters_the_page() {
    let (mut doc, mut forms, mut page) = page("");
    assert_eq!(text(&mut doc, &mut forms, &mut page, "var box=document.getElementById('box'),audio=document.createElement('audio');audio.setAttribute('src','a.mp3');box.append(audio);var there=audio.isConnected;box.innerHTML='';[there,audio.isConnected].join()"), "true,false");
}
