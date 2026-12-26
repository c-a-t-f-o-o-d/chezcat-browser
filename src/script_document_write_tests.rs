use super::*;
use crate::html::parse_loaded_document_with_scripting;

/// A page as the loader hands it over, with its inline scripts.
fn load(markup: &str) -> (Document, Forms, Page, Vec<Script>) {
    let doc = parse_loaded_document_with_scripting(markup, true, &|| Ok(())).unwrap();
    let sources = (0..doc.nodes.len()).filter(|&node| doc.nodes.logs_script(node) && doc.attr(node, "type").is_none()).map(|node| {
        let source = doc.nodes[node].children.iter().map(|&child| match &doc.nodes[child].kind { NodeKind::Text(text) => text.as_str(), _ => "" }).collect();
        Script { node, source, label: format!("inline node {node}").into() }
    }).collect();
    let forms = Forms::new(&doc);
    let mut page = Page::new();
    page.set_location(&crate::navigation::address("https://write.test/", &crate::navigation::Location::home()).unwrap());
    (doc, forms, page, sources)
}

const HELP: &str = "<script>var log=[];function same(actual,expected,name){if(actual!==expected)throw new Error(name+': expected '+JSON.stringify(expected)+', got '+JSON.stringify(actual));}</script>";

fn run(markup: &str) -> (Document, Forms, Page) {
    let (mut doc, mut forms, mut page, sources) = load(&format!("<!doctype html><head>{HELP}{markup}"));
    let result = page.start(&mut doc, &mut forms, &sources);
    assert_eq!(result.errors, 0, "{markup}\n{}", page.report());
    (doc, forms, page)
}

/// The body of the finished document, without its scripts.
fn body(doc: &Document) -> String {
    fn show(doc: &Document, node: usize, out: &mut String) {
        match &doc.nodes[node].kind {
            NodeKind::Text(text) => out.push_str(text.as_str()),
            NodeKind::Element { tag, .. } if tag == "script" => {}
            NodeKind::Element { tag, .. } => {
                out.push_str(&format!("<{tag}{}>", doc.attr(node, "id").map(|id| format!(" {id}")).unwrap_or_default()));
                for &child in &doc.nodes[node].children { show(doc, child, out); }
                out.push_str("</>");
            }
            _ => {}
        }
    }
    let body = (0..doc.nodes.len()).find(|&node| tag(doc, node) == "body" && doc.nodes.connected(node)).unwrap();
    let mut out = String::new();
    for &child in &doc.nodes[body].children { show(doc, child, &mut out); }
    out
}

fn by_id(doc: &Document, id: &str) -> usize {
    (0..doc.nodes.len()).find(|&node| doc.nodes.connected(node) && doc.attr(node, "id") == Some(id)).unwrap_or_else(|| panic!("no {id}"))
}

#[test]
fn written_markup_is_in_place_when_the_call_returns() {
    let (doc, ..) = run("<body><p id=a>a<script>document.write('<p id=w>w<b>', 1, null);same(document.getElementById('w').textContent,'w1null','text');\
same(document.body.lastChild.id,'w','last');same(document.getElementById('z'),null,'later markup');document.writeln('x');</script>r</b><p id=z>z");
    assert_eq!(body(&doc), "<p a>a</><p w>w<b>1nullx\nr</></><p z>z</>");
}

#[test]
fn written_scripts_run_at_once_and_write_in_turn() {
    let (doc, ..) = run("<body><script>log.push(1);document.write('<i>a</i><script>log.push(2);document.write(\"<b>b</b><script>log.push(3);same(document.currentScript.id,\\\\\"\\\\\",\\\\\"current\\\\\")<\\\\/script><u>c</u>\");\
log.push(4);<\\/script><s>d</s><script>log.push(5)<\\/script>');log.push(6);same(log.join(''),'123456','order');same(document.currentScript.parentNode,document.body,'outer');</script><p>e<script>same(log.join(''),'123456','once')</script>");
    assert_eq!(body(&doc), "<i>a</><b>b</><u>c</><s>d</><p>e</>");
}

#[test]
fn tags_and_scripts_can_be_written_in_pieces() {
    let (doc, ..) = run("<body><script>document.write('<di');document.write('v id=d>x<scr');document.write('ipt>log.push(\"in\")</scr');same(log.length,0,'not finished');\
document.write('ipt>y');same(log[0],'in','finished');</script>z</div><script>document.write('<p id=p')</script> class=k>q<script>same(document.getElementById('p').className,'k','tag from both')</script>");
    assert_eq!(body(&doc), "<div d>xyz</><p p>q</>");
}

#[test]
fn later_scripts_and_controls_of_the_source_stay_the_same() {
    let (doc, forms, _) = run("<body><script>document.write('<form id=f><input id=w value=2><select id=s><option>one<option selected>two</select><textarea id=t>\\nlong</textarea>');\
same(document.getElementById('w').value,'2','written value');same(document.getElementById('s').value,'two','written choice');same(document.getElementById('t').value,'long','written text');\
document.getElementById('w').value='3';</script><input id=n value=1><script>log.push('late');document.getElementById('n').value='4';</script></form><input id=o><script>same(log.join(),'late','ran')</script>");
    let control = |id| { let node = by_id(&doc, id); let control = &forms.controls[&node]; (control.owner, control.value.text()) };
    let form = Some(by_id(&doc, "f"));
    assert_eq!(control("w"), (form, "3".into()));
    assert_eq!(control("n"), (form, "4".into()));
    assert_eq!(control("o"), (None, String::new()));
}

#[test]
fn a_script_that_written_text_hides_does_not_run() {
    let (doc, forms, page) = run("<body><script>document.write('<!--')</script><p>x<input id=gone><script>log.push('hidden')</script>--><p>seen<script>same(log.length,0,'hidden script')</script>");
    assert_eq!(body(&doc), "<p>seen</>");
    assert!(forms.controls.is_empty(), "{}", page.report());
    // The text turns into markup that runs.
    let (doc, ..) = run("<body><script>document.write('<!-- ')</script> <!-- --><script>log.push('was a comment')</script><p>seen<script>same(log.join(),'was a comment','new script')</script>");
    assert_eq!(body(&doc), "<p>seen</>");
}

#[test]
fn handlers_images_and_styles_of_written_elements_work() {
    let (mut doc, mut forms, mut page) = run("<body><script>document.write('<button id=b onclick=\"log.push(this.id)\">x</button><style>b{color:red}</style><img id=i src=w.png>');</script><b>y</b>");
    let button = by_id(&doc, "b");
    page.dispatch(&mut doc, &mut forms, button, "click", true);
    assert_eq!(page.console_eval(&mut doc, &mut forms, "same(log.join(),'b','clicked')").errors, 0, "{}", page.report());
    assert!(page.state.images.entries.contains_key(&by_id(&doc, "i")));
    let style = (0..doc.nodes.len()).find(|&node| tag(&doc, node) == "style").unwrap();
    assert!(page.state.stylesheets.sources.contains_key(&style));
}

#[test]
fn observers_and_ranges_see_written_nodes() {
    run("<body><div id=d><script>var records=[],observer=new MutationObserver(function(list){list.forEach(function(r){r.addedNodes.forEach(function(n){records.push(n.nodeName)})})});\
observer.observe(document.getElementById('d'),{childList:true,subtree:true});var range=document.createRange();range.setStart(document.body,0);range.setEnd(document.body,1);\
document.write('<i>a</i></div><p>b');same(range.endOffset,1,'range');</script>c<script>same(records.join(),'I,#text','records')</script>");
}

#[test]
fn the_title_follows_the_first_title_element() {
    let (doc, ..) = run("<script>document.write('<title>written</title>');same(document.title,'written','at once');</script><title>source</title><body>");
    assert_eq!(doc.title, "written");
    let (doc, ..) = run("<script>document.write('<meta name=a>');same(document.title,'','not yet');</script><title>source</title><body>");
    assert_eq!(doc.title, "source");
}

#[test]
fn writing_after_parsing_replaces_the_document() {
    // Each of these events comes after the parsing. The new page has its own.
    for (when, before) in [("document.addEventListener('DOMContentLoaded',go)", "interactive content"), ("onload=go", "interactive content complete"),
        ("document.onreadystatechange=function(){if(document.readyState==='complete')go()}", "interactive content complete"), ("onpageshow=go", "interactive content complete load"), ("setTimeout(go,0)", "interactive content complete load")] {
        let mut page = Loading::start(&format!("{EVENTS}<body onclick='log.push(1)'><p id=old>a<script>var kept=1;log=[];function go(){{log.push('go');document.write('<title>new</title><p id=p>gone');log.push(document.readyState)}}{when}</script>"));
        page.page.finish_loading(&mut page.doc, &mut page.forms);
        page.tasks();
        let start = page.log().split(" go").next().unwrap().to_owned();
        assert_eq!(start, before, "{when}");
        assert_eq!((body(&page.doc).as_str(), page.doc.title.as_str()), ("<p p>gone</>", "new"), "{when}");
        page.eval(&format!("same(log.slice(log.indexOf('go')).join(),'go,loading','no old listeners');same(kept,1,'window');same(document.getElementById('old'),null,'old');log=[];{RELISTEN}\
            document.close();same(document.readyState,'interactive','closed');same(log.join(),'interactive','sent at once');document.close();same(document.body.lastChild.id,'p','not twice')"));
        page.tasks();
        assert_eq!(page.log(), "interactive content complete load", "{when}: {}", page.page.report());
        assert!(!page.page.state.dynamic.ordered_retry.is_some_and(|due| due <= Instant::now()));
    }
}

#[test]
fn the_methods_are_ordinary_members_of_the_interface() {
    run("<body><script>same(document.write.length,0,'length');same(document.writeln.name,'writeln','name');same(Document.prototype.write,document.write,'inherited');\
same(document.hasOwnProperty('write'),false,'own');same('writeln' in document,true,'in');var said=[];document.write({toString:function(){said.push(1);return 'a'}},{toString:function(){said.push(2);return 'b'}});\
same(said.join(),'1,2','conversion order');same(document.body.lastChild.data,'ab','one text');var failed='';try{document.write('c',{toString:function(){throw 'no'}})}catch(error){failed=error}same(failed,'no','thrown');\
same(document.body.lastChild.data,'ab','nothing written');failed='';try{Document.prototype.write.call({},'x')}catch(error){failed=error.name}same(failed,'TypeError','receiver');\
failed='';try{document.implementation.createDocument(null,'a').write('x')}catch(error){failed=error.name}same(failed,'InvalidStateError','xml');</script>");
}

#[test]
fn opening_and_closing_change_nothing_while_the_parser_waits() {
    let (mut doc, mut forms, mut page) = run("<body><p>a<script>same(document.open(),document,'open');document.write('<b>w</b>');same(document.close(),undefined,'close');\
document.write('x');var failed='';try{document.open('/a','b','c')}catch(error){failed=error.name}same(failed,'NotSupportedError','window');</script>b");
    assert_eq!(body(&doc), "<p>a<b>w</>xb</>");
    assert_eq!(page.console_eval(&mut doc, &mut forms, "document.close();same(document.body.childNodes.length,1,'kept');document.open();same(document.childNodes.length,0,'emptied');document.close();same(document.body.childNodes.length,0,'new body')").errors, 0, "{}", page.report());
}

#[test]
fn a_failed_or_endless_script_does_not_lose_the_document() {
    let (mut doc, mut forms, mut page, sources) = load("<body><script>document.write('<i>a</i><script>throw new Error(1)<\\/script><b>b</b>')</script><p>c");
    assert_eq!(page.start(&mut doc, &mut forms, &sources).errors, 1, "{}", page.report());
    assert_eq!(body(&doc), "<i>a</><b>b</><p>c</>");
    let (mut doc, mut forms, mut page, sources) = load("<body><script>function f(){document.write('<script>f()<\\/script>')}f()</script><p id=c>c<script>document.title='on'</script>");
    assert!(page.start(&mut doc, &mut forms, &sources).errors > 0);
    by_id(&doc, "c");
    assert_eq!(doc.title, "on", "{}", page.report());
}

#[test]
fn a_script_without_an_end_tag_never_runs() {
    let (mut doc, mut forms, mut page) = run("<body><p>a<script>log.push('first')</script><script id=cut>log.push('cut')");
    assert_eq!(page.console_eval(&mut doc, &mut forms, "same(log.join(),'first','cut')").errors, 0, "{}", page.report());
    let cut = by_id(&doc, "cut");
    assert!(Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state }.dynamic_script_started(cut));
    let (mut doc, mut forms, mut page) = run("<body><script>document.write('<script>')</script>log.push('cut')");
    assert_eq!(page.console_eval(&mut doc, &mut forms, "same(log.length,0,'cut')").errors, 0, "{}", page.report());
}

#[test]
fn written_scripts_and_policies_obey_the_policy() {
    let start = |header: &str, markup: &str| {
        let (mut doc, mut forms, mut page, sources) = load(markup);
        let mut policy = crate::csp::PolicySet::new(&crate::navigation::address("https://write.test/", &crate::navigation::Location::home()).unwrap());
        if !header.is_empty() { policy.add_header(header); }
        page.start_with_policy(&mut doc, &mut forms, &sources, &policy);
        (doc, page)
    };
    let written = "<body><script nonce=n>document.write('<script>document.title+=1<\\/script><script nonce=n>document.title+=2<\\/script>')</script>";
    assert_eq!(start("script-src 'nonce-n'", written).0.title, "2");
    assert_eq!(start("", written).0.title, "12");
    // A written address is not trusted as one that a script inserted.
    let (_, page) = start("script-src 'nonce-n' 'strict-dynamic'", "<body><script nonce=n>document.write('<script src=/a.js><\\/script>');</script>");
    assert!(page.state.dynamic.pending.iter().all(|request| request.error.is_some()), "{}", page.report());
    assert_eq!(page.state.dynamic.pending.len(), 1);
    // A written policy covers what is written after it.
    let (doc, _) = start("", "<head><script>document.write('<meta http-equiv=Content-Security-Policy content=\"script-src \\'none\\'\">');document.write('<script>document.title=1<\\/script>')</script>");
    assert_eq!(doc.title, "");
}

#[test]
fn written_controls_have_the_state_of_parsed_ones() {
    let markup = "<form id=f><fieldset disabled><legend><input value=a></legend><input value=b></fieldset><input type=radio name=r checked><input type=radio name=r checked>\
<select><option>one<option selected>two</select><textarea maxlength=3>\nabc</textarea><button name=n value=v>go</button></form><input form=f type=checkbox checked><input form=none>\
<datalist><input></datalist><template><input></template><noscript><input></noscript><input type=password value=p readonly required tabindex=3>";
    let state = |doc: &Document, forms: &Forms| {
        let mut all: Vec<_> = forms.controls.iter().collect();
        all.sort_by_key(|(node, _)| doc.nodes.ancestors(**node).count() * 1000 + doc.nodes.parents()[**node].map_or(0, |parent| doc.nodes[parent].children.iter().position(|at| at == *node).unwrap()));
        all.into_iter().map(|(_, c)| format!("{:?} {} {} {} {} {} {} {} {} {} {} {:?}", c.owner.map(|at| doc.attr(at, "id").map(str::to_owned)), c.value.text(), c.name, c.caption,
            c.disabled, c.readonly, c.required, c.checked, c.password, c.max_length, c.tab_index, c.select.as_ref().map(|select| select.selected))).collect::<Vec<_>>()
    };
    let (doc, expected, ..) = load(&format!("<!doctype html><body>{markup}"));
    let mut forms = Forms::default();
    let nodes: Vec<_> = (0..doc.nodes.len()).filter(|&node| doc.nodes.connected(node)).collect();
    forms.add_parsed(&doc, &nodes, |id| (id != "none").then(|| by_id(&doc, id)));
    assert_eq!(state(&doc, &forms), state(&doc, &expected));
    assert_eq!(forms.controls.len(), 10);
}

#[test]
fn an_xml_page_refuses_all_four_methods_and_keeps_its_tree() {
    let (mut doc, mut forms, mut page, sources) = load(&format!("<!doctype html><body>{HELP}<p>a<script>var count=document.getElementsByTagName('*').length;\
['write','writeln','open','close'].forEach(function(name){{var failed='';try{{document[name]({{toString:function(){{log.push(name);return '<b>x</b>'}}}})}}catch(error){{failed=error.name+' '+error.code}}\
same(failed,'InvalidStateError 11',name)}});same(log.join(),'write,writeln','converted first');same(document.getElementsByTagName('*').length,count,'tree');</script><p>b"));
    doc.kind = crate::html::DocumentKind::Xml;
    assert_eq!(page.start(&mut doc, &mut forms, &sources).errors, 0, "{}", page.report());
    assert_eq!(body(&doc), "<p>a</><p>b</>");
}

/// A document that has started, with the files that its scripts ask for.
struct Loading { doc: Document, forms: Forms, page: Page, asked: Vec<script_resources::DynamicScript> }

impl Loading {
    fn start(markup: &str) -> Self {
        let (mut doc, mut forms, mut page, sources) = load(&format!("<!doctype html><head>{HELP}{markup}"));
        page.start_before_load(&mut doc, &mut forms, &sources, &crate::csp::PolicySet::default());
        let mut loading = Self { doc, forms, page, asked: Vec::new() };
        loading.collect();
        loading
    }

    fn collect(&mut self) {
        let mut batch = self.page.take_dynamic_scripts();
        while let Some(request) = batch.pop_front() { self.asked.push(request); }
    }

    /// The addresses that are asked for and not answered.
    fn files(&self) -> Vec<String> { self.asked.iter().map(|request| request.target.display().rsplit('/').next().unwrap().to_owned()).collect() }

    fn answer(&mut self, file: &str, source: Result<&str, &str>) {
        let at = self.files().iter().position(|asked| asked == file).unwrap_or_else(|| panic!("{file} is not asked for: {:?}", self.files()));
        let request = self.asked.remove(at);
        let result = source.map(|source| Script { node: request.node, source: source.into(), label: file.to_owned().into() }).map_err(str::to_owned);
        self.page.complete_dynamic_script(&mut self.doc, &mut self.forms, &request, result);
        self.collect();
    }

    /// What the scripts have logged, joined.
    fn log(&mut self) -> String {
        let probe = Script { node: 0, source: "document.documentElement.setAttribute('data-log', log.join(' '))".into(), label: "probe".to_owned().into() };
        self.page.run_script(&mut self.doc, &mut self.forms, &probe, Some(0));
        let root = (0..self.doc.nodes.len()).find(|&node| tag(&self.doc, node) == "html" && self.doc.nodes.connected(node)).unwrap();
        self.doc.attr(root, "data-log").unwrap_or_default().to_owned()
    }

    /// Run all tasks that are due.
    fn tasks(&mut self) {
        while self.page.next_timer_deadline().is_some_and(|due| due <= Instant::now() + Duration::from_millis(20)) {
            // Requests are due too, but the window takes them.
            if self.page.poll_timer(&mut self.doc, &mut self.forms).is_none() && self.page.next_queued_timer_deadline().is_none_or(|due| due <= Instant::now()) { break; }
        }
        self.collect();
    }

    fn eval(&mut self, source: &str) {
        let result = self.page.console_eval(&mut self.doc, &mut self.forms, source);
        assert_eq!(result.errors, 0, "{source}\n{}", self.page.report());
        self.collect();
    }
}

const EVENTS: &str = "<script>document.addEventListener('readystatechange',function(){log.push(document.readyState)});document.addEventListener('DOMContentLoaded',function(){log.push('content')});onload=function(){log.push('load')}</script>";

/// The same listeners as in `EVENTS`, for a document that was opened.
const RELISTEN: &str = "document.addEventListener('readystatechange',function(){log.push(document.readyState)});document.addEventListener('DOMContentLoaded',function(){log.push('content')});onload=function(){log.push('load')};";

#[test]
fn the_parser_waits_for_a_written_script_from_a_file() {
    let mut page = Loading::start(&format!("{EVENTS}<body><p id=a>a</p><script>document.write('<script id=x src=x.js onload=\"log.push(\\'x loaded\\')\"><\\/script><i id=i>i</i><script>log.push(\"inner\")<\\/script>');\
        same(document.getElementById('i'),null,'text after the written script');log.push('outer');</script><p id=b>b</p><script>log.push('next')</script><p id=c>c</p>"));
    assert_eq!((page.files(), page.log()), (vec!["x.js".to_owned()], "outer".into()));
    assert_eq!(body(&page.doc), "<p a>a</>");
    // The resources of the page can arrive in the meantime.
    page.page.finish_loading(&mut page.doc, &mut page.forms);
    page.answer("x.js", Ok("log.push('x');same(document.currentScript.id,'x','current');same(document.body.lastChild.id,'x','end of the document');same(document.readyState,'loading','state');\
        document.write('<u>u</u>');same(document.body.lastChild.localName,'u','written');"));
    assert_eq!(page.log(), "outer x x loaded inner next interactive content complete load", "{}", page.page.report());
    assert_eq!(body(&page.doc), "<p a>a</><u>u</><i i>i</><p b>b</><p c>c</>");
}

#[test]
fn what_scripts_write_while_the_parser_waits_keeps_its_order() {
    // The inner script writes behind its own text, the outer one behind all
    // of its own.
    let mut page = Loading::start("<body><script>document.write('<script>document.write(\"<script src=x.js><\\\\/script>1\");document.write(\"2\");log.push(\"inner\")<\\/script>3');\
        document.write('4');document.write('<b>5</b>');log.push('outer');</script>6<script>log.push(document.body.textContent.replace(/[^0-9]/g,'').slice(-6))</script>");
    assert_eq!((page.log().as_str(), body(&page.doc).as_str()), ("inner outer", ""));
    page.answer("x.js", Ok("document.write('0');document.write('<script src=y.js><\\/script>');document.write('.')"));
    assert_eq!(body(&page.doc), "0");
    page.answer("y.js", Ok("log.push('y')"));
    assert_eq!(body(&page.doc), "0.1234<b>5</>6", "{}", page.page.report());
    assert!(page.log().starts_with("inner outer y"), "{}", page.log());
}

#[test]
fn a_written_script_that_fails_lets_the_parser_go_on() {
    let mut page = Loading::start("<body><script>document.write('<script src=x.js onerror=\"log.push(\\'failed\\')\"><\\/script><i>i</i>')</script><b>b</b><script>log.push('next')</script>");
    page.answer("x.js", Err("not found"));
    assert_eq!((page.log().as_str(), body(&page.doc).as_str()), ("failed next", "<i>i</><b>b</>"));
    // A script that throws has loaded.
    let mut page = Loading::start("<body><script>document.write('<script src=x.js onload=\"log.push(\\'loaded\\')\"><\\/script>')</script><b>b</b>");
    page.answer("x.js", Ok("throw 1"));
    assert_eq!((page.log().as_str(), body(&page.doc).as_str()), ("loaded", "<b>b</>"));
}

#[test]
fn only_a_script_that_blocks_holds_the_parser() {
    let mut page = Loading::start(&format!("{EVENTS}<body><script>document.write('<script async src=a.js><\\/script><script defer src=d.js><\\/script><script defer src=e.js><\\/script><i>i</i>');log.push('writer')</script><b>b</b><script>log.push('next')</script>"));
    assert_eq!((page.files(), page.log()), (vec!["a.js".into(), "d.js".into(), "e.js".into()], "writer next interactive".into()));
    assert_eq!(body(&page.doc), "<i>i</><b>b</>");
    page.answer("e.js", Ok("log.push('e')"));
    page.answer("a.js", Ok("log.push('a')"));
    assert_eq!(page.log(), "writer next interactive a");
    page.page.finish_loading(&mut page.doc, &mut page.forms);
    page.answer("d.js", Ok("log.push('d');document.write('ignored')"));
    assert_eq!(page.log(), "writer next interactive a d e content complete load", "{}", page.page.report());
    assert_eq!(body(&page.doc), "<i>i</><b>b</>");
}

#[test]
fn the_page_goes_on_with_its_tasks_while_the_parser_waits() {
    let mut page = Loading::start("<body><script>setTimeout(function(){log.push('timer '+document.readyState);document.body.appendChild(document.createElement('u'))},0);\
        document.write('<script src=x.js><\\/script>');</script><b>b</b>");
    page.tasks();
    assert_eq!(page.log(), "timer loading");
    page.answer("x.js", Ok("log.push('x')"));
    assert_eq!((page.log().as_str(), body(&page.doc).as_str()), ("timer loading x", "<u></><b>b</>"));
}

#[test]
fn a_task_between_two_scripts_replaces_the_document_and_ends_its_parser() {
    // The parser waits for a script of the source, or for a written one.
    for waits in ["document.write('<script src=x.js><\\/script>')", "document.write('<script defer src=d.js><\\/script><script async src=x.js><\\/script><script src=y.js><\\/script>')"] {
        let mut page = Loading::start(&format!("{EVENTS}<title>old</title><body><i>i</i><script>setTimeout(function(){{document.write('<p>new');document.write('<b>b</b>')}},0);{waits}</script><input id=n><script>log.push('next')</script><img src=late.png>"));
        assert_eq!(body(&page.doc), "<i>i</>");
        page.tasks();
        assert_eq!((body(&page.doc).as_str(), page.doc.title.as_str()), ("<p>new<b>b</></>", ""));
        // Scripts that only the old parser would run stay silent.
        for file in page.files() { page.answer(&file, Ok(&format!("log.push('{file}')"))); }
        page.page.finish_loading(&mut page.doc, &mut page.forms);
        page.eval(&format!("same(log.join(),{},'old scripts');log=[];{RELISTEN}document.write('c');document.close()", if waits.contains("async") { "'x.js'" } else { "''" }));
        page.tasks();
        assert_eq!(page.log(), "interactive content complete load", "{}", page.page.report());
        assert_eq!(body(&page.doc), "<p>new<b>b</>c</>");
        assert!(page.forms.controls.is_empty());
        assert_eq!(page.page.state.dynamic.in_flight, 0);
    }
}

#[test]
fn written_scripts_of_an_opened_document_run_in_order() {
    let mut page = Loading::start("<body>old");
    page.page.finish_loading(&mut page.doc, &mut page.forms);
    page.eval("document.open();document.write('<body><i>1</i><script>log.push(\"in\");same(document.open(),document,\"open\");same(document.body.lastChild,document.currentScript,\"kept\");document.write(\"<i>2</i>\");document.close();document.write(\"<i>3</i>\");<\\/script><i>4</i>');\
        same(document.body.textContent.slice(-3),'234','order');same(document.readyState,'interactive','closed by the inner script');log.push('out')");
    page.tasks();
    assert_eq!(page.log(), "in out");
    assert_eq!(body(&page.doc), "<i>1</><i>2</><i>3</><i>4</>");
    // Writing now opens a third document. A file holds its parser.
    page.eval(&format!("log=[];document.write('<i>a</i><script src=x.js><\\/script><i>c</i>');{RELISTEN}document.write('<i>d</i>');same(document.body.lastChild.localName,'script','waits');document.close();same(document.readyState,'loading','not yet');document.write('<i>e</i>')"));
    page.answer("x.js", Ok("log.push('x');document.open();document.write('<i>b</i>')"));
    page.tasks();
    assert_eq!(page.log(), "x interactive content complete load", "{}", page.page.report());
    assert_eq!(body(&page.doc), "<i>a</><i>b</><i>c</><i>d</><i>e</>");
}

#[test]
fn an_open_document_goes_on_with_each_text() {
    let mut page = Loading::start("<!doctype html><body>old<script>onload=function(){log.push('old load')}</script>");
    page.page.finish_loading(&mut page.doc, &mut page.forms);
    page.eval(&format!("same(document.compatMode,'CSS1Compat','old mode');document.write('<scr');{RELISTEN}same(document.documentElement,null,'no element');document.write('ipt src=x.js></scr'+'ipt><p cla')"));
    page.answer("x.js", Ok("log.push('x')"));
    assert_eq!(body_or(&page.doc), None);
    page.eval("document.write('ss=k>t');same(document.body.lastChild.className,'k','one tag');same(document.compatMode,'BackCompat','new mode');same(document.readyState,'loading','open')");
    page.tasks();
    assert_eq!(page.log(), "old load x");
    page.eval("document.write('<!--');document.close()");
    page.tasks();
    assert_eq!(page.log(), "old load x interactive content complete load");
}

/// The body, if there is one.
fn body_or(doc: &Document) -> Option<String> {
    (0..doc.nodes.len()).any(|node| tag(doc, node) == "body" && doc.nodes.connected(node)).then(|| body(doc))
}

#[test]
fn the_document_has_a_handler_for_its_readiness() {
    let mut page = Loading::start("<body><script>same(document.onreadystatechange,null,'empty');same('onreadystatechange' in document,true,'in');same('onreadystatechange' in document.body,false,'not of an element');same(window.onreadystatechange,undefined,'not of the window');\
        document.onreadystatechange=function(event){log.push(document.readyState);same(this,document,'this');same(event.type,'readystatechange','type')}</script>");
    page.page.finish_loading(&mut page.doc, &mut page.forms);
    assert_eq!(page.log(), "interactive complete", "{}", page.page.report());
    page.eval("var f=document.onreadystatechange;same(typeof f,'function','kept');document.onreadystatechange=null;same(document.onreadystatechange,null,'removed')");
}

#[test]
fn a_script_from_a_file_does_not_replace_its_document_but_its_event_does() {
    let mut page = Loading::start("<body><b>b</b><script>var s=document.createElement('script');s.src='a.js';s.onload=function(){document.write('<i>'+(typeof ran)+'</i>')};document.body.appendChild(s)</script>");
    page.answer("a.js", Ok("var ran=document.body.firstChild.localName;document.write('no');same(document.body.firstChild.localName,ran,'kept');Promise.resolve().then(function(){document.write('no');ran=document.body.childNodes.length})"));
    assert_eq!(body(&page.doc), "<i>number</>", "{}", page.page.report());
    page.eval("same(ran>1,true,'also in its promises')");
    // A script without an address that a script inserts can do it.
    let mut page = Loading::start("<body><b>b</b>");
    page.eval("var s=document.createElement('script');s.text='document.write(\"<u>u</u>\")';document.body.appendChild(s)");
    assert_eq!(body(&page.doc), "<u>u</>");
}

#[test]
fn opening_takes_everything_of_the_old_page_with_it() {
    let mut page = Loading::start("<style>b{color:red}</style><link rel=stylesheet href=a.css><title>t</title><body><p id=p><b id=b>b</b></p><input id=n value=1><video id=v></video>");
    page.page.finish_loading(&mut page.doc, &mut page.forms);
    let style = (0..page.doc.nodes.len()).find(|&node| tag(&page.doc, node) == "style").unwrap();
    assert!(page.page.state.stylesheets.sources.contains_key(&style));
    page.eval("var b=document.getElementById('b'),p=b.parentNode,n=document.getElementById('n'),root=document.documentElement,seen=[],heard=[];n.value='2';n.focus();\
        [window,document,b].forEach(function(target){target.addEventListener('x',function(){heard.push(1)});target.onclick=function(){heard.push(2)}});var free=document.createElement('i');free.addEventListener('x',function(){heard.push('free')});\
        new MutationObserver(function(list){list.forEach(function(r){seen.push(r.target.nodeName+' -'+r.removedNodes.length+' +'+r.addedNodes.length)})}).observe(document,{childList:true});\
        var range=document.createRange();range.selectNodeContents(b);setTimeout(function(){heard.push('timer')},0);\
        document.open();same(document.childNodes.length,0,'empty');same(document.body,null,'body');same(document.title,'','title');same(root.parentNode,null,'taken out');same(b.parentNode,p,'whole');\
        same(range.startContainer,document,'range');same(range.startOffset+range.endOffset,0,'offset');same(document.activeElement,null,'focus');same(n.value,'2','value');\
        [window,document,b,free].forEach(function(target){target.dispatchEvent(new Event('x'));if(target!==free)target.dispatchEvent(new Event('click'))});same(heard.join(),'free','listeners');same(window.onclick,null,'handler');same(b.onclick,null,'handler of an element')");
    page.tasks();
    page.eval("same(heard.join(),'free,timer','the window goes on');same(seen.join(),'#document -2 +0','record');document.write('<p>');document.close();document.body.appendChild(b);same(b.textContent,'b','again')");
    assert!(!page.page.state.stylesheets.sources.contains_key(&style), "{}", page.page.report());
    assert_eq!(body(&page.doc), "<p></><b b>b</>");
}

#[test]
fn written_elements_of_an_opened_document_work_at_once() {
    let mut page = Loading::start("<body>old");
    page.eval("document.write('<body onload=\"log.push(1)\"><form id=f><input id=n value=1 onclick=\"log.push(this.value)\" onfocus=\"log.push(2)\"></form><style>p{color:red}</style><img src=w.png onerror=\"log.push(3)\">');\
        var n=document.getElementById('n');same(n.form,document.getElementById('f'),'owner');n.dispatchEvent(new Event('click'));n.focus();same(log.join(),'1,2','handlers');same(typeof document.images[0].onerror,'function','picture');same(typeof document.body.onload,'function','window')");
    run("<body><script>document.write('<button id=b onclick=\"log.push(1)\" onclick=no>');document.getElementById('b').dispatchEvent(new Event('click'));same(log.join(),'1','while the parser waits')</script>");
    let image = (0..page.doc.nodes.len()).find(|&node| tag(&page.doc, node) == "img").unwrap();
    assert!(page.page.state.images.entries.contains_key(&image));
    // The script after a style sheet waits for it.
    let sheets = page.page.take_dynamic_stylesheets();
    assert!(sheets.is_empty());
    page.eval("log=[];document.write('<link rel=stylesheet href=a.css><script>log.push(\"after\")<\\/script>z');same(log.length,0,'waits')");
    let request = page.page.take_dynamic_stylesheets().pop_front().unwrap();
    page.eval("document.write('y');document.close()");
    page.page.complete_dynamic_stylesheet(&mut page.doc, &mut page.forms, &mut Default::default(), &request, Err("gone".into()));
    page.tasks();
    assert_eq!(page.log(), "after", "{}", page.page.report());
    assert!(body(&page.doc).ends_with("zy"), "{}", body(&page.doc));
}

#[test]
fn opening_ends_a_navigation_and_does_nothing_while_the_page_is_left() {
    let mut page = Loading::start("<body><b>b</b><script>['beforeunload','pagehide','unload'].forEach(function(name){addEventListener(name,function(){document.open();document.write('no');document.close();log.push(name+document.body.childNodes.length)})})</script>");
    page.page.finish_loading(&mut page.doc, &mut page.forms);
    page.eval("location.href='https://write.test/next'");
    assert!(page.page.state.navigation.is_some());
    page.page.begin_document_retirement(&mut page.doc, &mut page.forms, crate::session_history::ScrollRestoration::Auto);
    assert_eq!(body(&page.doc), "<b>b</>");
    let mut page = Loading::start("<body>old");
    page.eval("location.href='https://write.test/next';document.write('new')");
    assert!(page.page.state.navigation.is_none());
    assert_eq!(body(&page.doc), "new");
    // The parser that waits is aborted with the navigation, and nothing can be written any more.
    let mut page = Loading::start("<body><b>b</b><script src=x.js></script><script>document.write('<script src=y.js><\\/script>')</script>");
    page.eval("location.href='https://write.test/next';document.open();document.write('no');same(document.childNodes.length,0,'empty');document.close()");
    page.tasks();
    assert!(page.page.state.navigation.is_none());
    assert_eq!((page.page.state.ready, body(&page.doc).as_str()), ("interactive", ""));
}

#[test]
fn text_after_an_endless_script_is_parsed_in_a_later_turn() {
    let mut page = Loading::start("<body>old");
    page.page.finish_loading(&mut page.doc, &mut page.forms);
    let signal = crate::javascript::ExecutionInterrupt::new();
    page.page.set_execution_interrupt(signal.clone());
    let cancel = std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(30)); signal.cancel(); });
    page.page.console_eval(&mut page.doc, &mut page.forms, "document.write('<i>i</i><script>log.push(\"in\");for(;;){}<\\/script><b>b</b><script>log.push(\"next\")<\\/script>');");
    cancel.join().unwrap();
    assert_eq!(body(&page.doc), "<i>i</>");
    page.page.set_execution_interrupt(crate::javascript::ExecutionInterrupt::new());
    page.tasks();
    assert_eq!((page.log().as_str(), body(&page.doc).as_str()), ("in next", "<i>i</><b>b</>"), "{}", page.page.report());
    page.eval("document.write('c');document.close()");
    assert_eq!(body(&page.doc), "<i>i</><b>b</>c");
}

#[test]
fn a_stopped_document_does_not_go_on_when_its_script_arrives() {
    let mut page = Loading::start("<body><script>document.write('<script src=x.js><\\/script>')</script><b>b</b><script>log.push('next')</script>");
    page.page.clear_host_requests();
    page.answer("x.js", Ok("log.push('x')"));
    assert_eq!((page.log().as_str(), body(&page.doc).as_str()), ("", ""));
}

#[test]
fn an_interrupted_turn_keeps_the_script_that_arrived() {
    let mut page = Loading::start("<body><script>document.write('<script src=x.js><\\/script>')</script><b>b</b><script>log.push('next')</script>");
    let signal = crate::javascript::ExecutionInterrupt::new();
    signal.cancel();
    page.page.set_execution_interrupt(signal);
    page.answer("x.js", Ok("log.push('x')"));
    assert_eq!(body(&page.doc), "");
    page.page.set_execution_interrupt(crate::javascript::ExecutionInterrupt::new());
    assert!(page.page.next_timer_deadline().is_some_and(|due| due <= Instant::now()));
    page.page.poll_timer(&mut page.doc, &mut page.forms).unwrap();
    assert_eq!((page.log().as_str(), body(&page.doc).as_str()), ("x next", "<b>b</>"));
}

#[test]
fn a_written_script_without_a_turn_does_not_hold_the_load_event() {
    // The startup allowance ends before the deferred script has its turn.
    let mut page = Loading::start(&format!("{EVENTS}<body><script>document.write('<script defer src=d.js><\\/script><script src=x.js><\\/script>')</script><b>b</b>"));
    page.page.finish_loading(&mut page.doc, &mut page.forms);
    page.page.state.startup.as_mut().unwrap().left = Duration::ZERO;
    page.answer("x.js", Ok("log.push('x')"));
    assert_eq!((page.log().as_str(), body(&page.doc).as_str()), ("content", "<b>b</>"));
    page.answer("d.js", Ok("log.push('d')"));
    assert_eq!(page.log(), "content complete load", "{}", page.page.report());
}

#[test]
fn a_script_that_gets_an_address_after_parsing_does_not_stop_the_page() {
    let mut page = Loading::start(&format!("{EVENTS}<body><script>document.write('<script id=s><\\/script>');document.getElementById('s').src='s.js';</script><b>b</b><script>log.push('next')</script>"));
    assert_eq!((page.files(), page.log()), (vec!["s.js".into()], "next interactive content".into()));
    page.page.finish_loading(&mut page.doc, &mut page.forms);
    page.answer("s.js", Ok("log.push('s')"));
    assert_eq!(page.log(), "next interactive content s complete load");
}

#[test]
fn written_scripts_with_defer_run_between_those_of_the_source() {
    let mut page = Loading::start("<body><script defer src=p.js>log.push('p')</script><script>document.write('<script defer src=d.js><\\/script>')</script><script defer src=q.js>log.push('q')</script><script>log.push('inline')</script>");
    assert_eq!(page.log(), "inline p");
    page.answer("d.js", Ok("log.push('d')"));
    assert_eq!(page.log(), "inline p d q", "{}", page.page.report());
}

/// Interrupt the scripts while the answer runs, as a navigation or Stop does.
fn interrupt(page: &mut Loading, file: &str, source: &str) {
    let signal = crate::javascript::ExecutionInterrupt::new();
    page.page.set_execution_interrupt(signal.clone());
    let cancel = std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(30)); signal.cancel(); });
    page.answer(file, Ok(source));
    cancel.join().unwrap();
    assert!(page.page.execution_interrupted());
}

/// The interrupted script has written an element, a script and text.
const WRITES: &str = "log.push('x');document.write('<u>u</u><script>log.push(\"written\")<\\/script><s>s</s>');for(;;){}";

#[test]
fn the_parser_goes_on_when_the_navigation_that_interrupted_it_fails() {
    let mut page = Loading::start(&format!("{EVENTS}<body><script src=y.js defer>log.push('deferred')</script><script>document.write('<script src=x.js><\\/script>')</script><b>b</b><script>log.push('next')</script><p>p</p>"));
    interrupt(&mut page, "x.js", WRITES);
    assert_eq!(body(&page.doc), "<u>u</><s>s</>");
    page.page.set_execution_interrupt(crate::javascript::ExecutionInterrupt::new());
    assert!(page.page.next_timer_deadline().is_some_and(|due| due <= Instant::now()));
    page.page.poll_timer(&mut page.doc, &mut page.forms).unwrap();
    assert_eq!(page.log(), "x written next interactive deferred content", "{}", page.page.report());
    assert_eq!(body(&page.doc), "<u>u</><s>s</><b>b</><p>p</>");
    page.page.finish_loading(&mut page.doc, &mut page.forms);
    assert_eq!(page.log(), "x written next interactive deferred content complete load");
}

#[test]
fn an_aborted_parser_leaves_the_document_as_far_as_it_got() {
    for during in [false, true] {
        let mut page = Loading::start(&format!("{EVENTS}<body><script>document.write('<script src=x.js><\\/script>')</script><b>b</b><script>log.push('next')</script>"));
        page.page.finish_loading(&mut page.doc, &mut page.forms);
        if during { interrupt(&mut page, "x.js", "log.push('x');document.write('<u>u</u>');for(;;){}"); }
        page.page.clear_host_requests();
        page.page.set_execution_interrupt(crate::javascript::ExecutionInterrupt::new());
        while page.page.next_timer_deadline().is_some_and(|due| due <= Instant::now()) { page.page.poll_timer(&mut page.doc, &mut page.forms); }
        page.page.finish_loading(&mut page.doc, &mut page.forms);
        let expected = if during { ("x interactive complete", "<u>u</>") } else { ("interactive complete", "") };
        assert_eq!((page.log().as_str(), body(&page.doc).as_str()), expected, "{}", page.page.report());
        // The document goes on without its parser.
        let result = page.page.console_eval(&mut page.doc, &mut page.forms, "document.write('<i>late</i>');document.body.appendChild(document.createElement('em'))");
        assert_eq!(result.errors, 0, "{}", page.page.report());
        assert_eq!(body(&page.doc), format!("{}<em></>", expected.1));
    }
}

#[test]
fn observers_hear_of_everything_that_was_parsed_around_an_interruption() {
    let many = "<i></i>".repeat(PARSER_RECORDS * 2);
    let mut page = Loading::start(&format!("<body><script>var seen=0;new MutationObserver(function(list){{list.forEach(function(r){{seen+=[].filter.call(r.addedNodes,function(n){{return n.localName==='i'}}).length}});if(window.hang){{hang=false;for(;;){{}}}}}}).observe(document.body,{{childList:true}});var hang=false;</script>\
<script>document.write('<script src=x.js><\\/script>')</script>{many}<script>log.push(seen)</script>"));
    interrupt(&mut page, "x.js", "log.push('x');hang=true");
    page.page.set_execution_interrupt(crate::javascript::ExecutionInterrupt::new());
    assert_eq!(page.page.console_eval(&mut page.doc, &mut page.forms, "hang=false").errors, 0, "{}", page.page.report());
    page.page.poll_timer(&mut page.doc, &mut page.forms).unwrap();
    assert_eq!(page.log(), format!("x {}", PARSER_RECORDS * 2), "{}", page.page.report());
}

#[test]
fn a_script_that_stops_the_page_ends_the_parser_around_it() {
    let states = "log.push('before '+document.readyState);window.stop();log.push('after '+document.readyState);document.write('<i>no</i>');same(document.open(),document,'open');document.close();stop()";
    for markup in [
        format!("<p>a</p><script>{states}</script><p>b</p><script>log.push('next')</script>"),
        format!("<p>a</p><script>document.write('<b>b</b><script>'+{}+'<\\/script><i>no</i>');log.push('writer');document.write('<i>no</i>')</script><p>b</p>", serde(states)),
    ] {
        let written = markup.contains("writer");
        let mut page = Loading::start(&format!("{EVENTS}<body>{markup}"));
        page.tasks();
        page.page.finish_loading(&mut page.doc, &mut page.forms);
        assert_eq!(page.log(), format!("before loading interactive complete after complete{}", if written { " writer" } else { "" }), "{}", page.page.report());
        assert_eq!(body(&page.doc), if written { "<p>a</><b>b</>" } else { "<p>a</>" });
        assert_eq!(page.page.state.errors, 0, "{}", page.page.report());
        // The page itself goes on.
        page.eval("setTimeout(function(){log.push('timer')},0)");
        page.tasks();
        assert!(page.log().ends_with(" timer"));
    }
}

/// A script source as a string of another script in markup.
fn serde(source: &str) -> String { format!("\"{}\"", source.replace('/', "\\/")) }

#[test]
fn a_task_that_stops_the_page_ends_the_parser_that_waits() {
    let mut page = Loading::start(&format!("{EVENTS}<body><p>a</p><script>document.write('<script src=x.js><\\/script>')</script><p>b</p><script>log.push('next')</script>"));
    page.eval("stop();log.push('stopped');document.open();document.write('no')");
    assert_eq!(page.log(), "interactive complete stopped");
    page.answer("x.js", Ok("log.push('x')"));
    page.tasks();
    page.page.finish_loading(&mut page.doc, &mut page.forms);
    assert_eq!((page.log().as_str(), body(&page.doc).as_str()), ("interactive complete stopped", "<p>a</>"));
    // The same for a document that a script has opened.
    let mut page = Loading::start("<body>old");
    page.tasks();
    page.eval("document.open();document.write('<p>a</p>');stop();document.write('<p>b</p>');document.close();same(document.readyState,'complete','state')");
    page.tasks();
    assert_eq!(body(&page.doc), "<p>a</>");
}

#[test]
fn stopping_after_parsing_gives_up_the_files_and_lets_the_load_event_come() {
    let mut page = Loading::start(&format!("{EVENTS}<body><script>document.write('<script src=x.js defer><\\/script><script src=y.js defer><\\/script><script src=z.js><\\/script>')</script><script>document.addEventListener('readystatechange',function(){{if(document.readyState==='interactive'){{stop();log.push('stopped')}}}})</script><p>a</p>"));
    page.answer("y.js", Ok("log.push('y')"));
    page.answer("z.js", Ok(""));
    page.tasks();
    page.page.finish_loading(&mut page.doc, &mut page.forms);
    page.answer("x.js", Ok("log.push('x')"));
    page.tasks();
    assert_eq!(page.log(), "interactive stopped y content complete load", "{}", page.page.report());
    // No parser was aborted, so a script can replace the document.
    page.eval("stop();document.write('new')");
    assert!(body(&page.doc).ends_with("new"));
}

#[test]
fn stopping_ends_a_navigation_that_has_not_begun_and_is_a_method_of_the_window() {
    let mut page = Loading::start("<body><script>location.href='https://write.test/next';stop()</script>");
    page.tasks();
    assert!(page.page.state.navigation.is_none());
    page.eval("same(stop.name+stop.length+('stop' in window)+(window.stop===stop),'stop0truetrue','method');same(stop.call(undefined),undefined,'result');\
        var error='';try{stop.call({})}catch(e){error=e.name}same(error,'TypeError','receiver');stop();location.href='https://write.test/later'");
    assert!(page.page.state.navigation.is_some());
    run("<body><script>function stop(){return 'mine'}same(window.stop(),'mine','own')</script>");
}
