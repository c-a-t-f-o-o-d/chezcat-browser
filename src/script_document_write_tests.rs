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
fn a_document_without_a_waiting_parser_is_not_replaced() {
    let (mut doc, mut forms, mut page) = run("<body><p>a<script>var after=0;document.addEventListener('DOMContentLoaded',function(){try{document.write('gone')}catch(error){after=error.name}});</script>");
    assert_eq!(body(&doc), "<p>a</>");
    assert_eq!(page.console_eval(&mut doc, &mut forms, "same(after,'NotSupportedError','refused')").errors, 0, "{}", page.report());
    assert_eq!(page.console_eval(&mut doc, &mut forms, "document.write('x')").errors, 1);
    assert_eq!(body(&doc), "<p>a</>");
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
    assert_eq!(page.console_eval(&mut doc, &mut forms, "document.close();var late='';try{document.open()}catch(error){late=error.name}same(late,'NotSupportedError','late');same(document.body.childNodes.length,1,'kept')").errors, 0, "{}", page.report());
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
        let root = (0..self.doc.nodes.len()).find(|&node| tag(&self.doc, node) == "html").unwrap();
        self.doc.attr(root, "data-log").unwrap_or_default().to_owned()
    }
}

const EVENTS: &str = "<script>document.addEventListener('readystatechange',function(){log.push(document.readyState)});document.addEventListener('DOMContentLoaded',function(){log.push('content')});onload=function(){log.push('load')}</script>";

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
    let mut page = Loading::start("<body><script>setTimeout(function(){log.push('timer '+document.readyState);var e=document.createElement('u');document.body.appendChild(e);try{document.write('no')}catch(error){log.push(error.name)}},0);\
        document.write('<script src=x.js><\\/script>');</script><b>b</b>");
    let due = page.page.next_timer_deadline().unwrap();
    std::thread::sleep(due.saturating_duration_since(Instant::now()));
    page.page.poll_timer(&mut page.doc, &mut page.forms).unwrap();
    assert_eq!(page.log(), "timer loading NotSupportedError");
    page.answer("x.js", Ok("log.push('x')"));
    assert_eq!((page.log().as_str(), body(&page.doc).as_str()), ("timer loading NotSupportedError x", "<u></><b>b</>"));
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
