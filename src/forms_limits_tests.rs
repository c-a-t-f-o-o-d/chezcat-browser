use super::*;
use crate::scripting::Page;

fn loaded(markup: &str) -> (Document, Forms) {
    let doc = crate::html::parse_loaded_document_with_scripting(&format!("<!doctype html><body>{markup}"), true, &|| Ok(())).unwrap();
    let forms = Forms::new(&doc);
    (doc, forms)
}

fn address(text: &str) -> Location { navigation::address(text, &Location::home()).unwrap() }

fn by_id(doc: &Document, id: &str) -> usize { (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap() }

/// What the first form of the page sends.
fn sent(doc: &Document, forms: &Forms) -> Result<Vec<(String, String)>, String> {
    let form = (0..doc.nodes.len()).find(|&node| tag(doc, node) == "form").unwrap();
    let here = address("https://forms.test/");
    let crate::http::Request::FormPost { body, .. } = forms.submit_request(doc, form, None, &here, &here)?.request else { panic!("a POST") };
    Ok(String::from_utf8(body).unwrap().split('&').map(|entry| entry.split_once('=').map(|(name, value)| (name.into(), value.into())).unwrap()).collect())
}

struct Shown { doc: Document, forms: Forms, page: Page }

impl Shown {
    fn new(markup: &str) -> Self {
        let (mut doc, mut forms) = loaded(markup);
        let mut page = Page::new();
        page.set_location(&address("https://forms.test/"));
        page.start(&mut doc, &mut forms, &[]);
        Self { doc, forms, page }
    }

    /// Ends the test when the script has an error.
    fn run(&mut self, script: &str) {
        let done = self.page.console_eval(&mut self.doc, &mut self.forms, &format!("{{const $=id=>document.getElementById(id),all=name=>[...document.querySelectorAll(name)];{script}}}"));
        assert_eq!(done.errors, 0, "{script}: {}", self.page.report());
    }

    fn sent(&self) -> Vec<(String, String)> { sent(&self.doc, &self.forms).unwrap() }
}

#[test]
fn a_page_with_more_than_each_former_count_sends_all_that_it_shows() {
    // More controls, options in one list, options of all lists, bytes of text.
    let options = |count: usize| (0..count).map(|at| format!("<option value=o{at}>Option {at}")).collect::<String>();
    let areas = format!("<textarea name=t>{}</textarea>", "x".repeat(4000));
    for (what, markup, count, last) in [
        ("controls", "<input name=a value=1>".repeat(3000) + "<input name=z value=2>", 3001, "2".to_owned()),
        ("a list", format!("<select name=s>{}<option selected value=end>End</select>", options(5000)), 1, "end".into()),
        ("lists", format!("<select name=s>{}<option selected value=end>End</select>", options(250)).repeat(40), 40, "end".into()),
        ("text", areas.repeat(100), 100, "x".repeat(4000)),
    ] {
        let markup = format!("<form method=post>{markup}<button>Send</button></form>");
        let (doc, forms) = loaded(&markup);
        assert!(!forms.limited, "{what}");
        let entries = sent(&doc, &forms).unwrap();
        assert_eq!((entries.len(), &entries.last().unwrap().1), (count, &last), "{what}");
        let _small = small();
        let (doc, forms) = loaded(&markup);
        assert!(sent(&doc, &forms).is_err(), "{what}: the same page was too large before");
    }
}

#[test]
fn scripts_change_every_control_of_a_large_page() {
    let list = format!("<select name=s>{}</select>", (0..250).map(|at| format!("<option value=o{at}>Option {at}")).collect::<String>());
    let mut shown = Shown::new(&format!("<form id=f method=post>{}{}</form>", "<input name=a value=1>".repeat(2000), list.repeat(20)));
    shown.run("all('input').forEach((input,at)=>{input.name='n'+at;input.value='v'+at});all('select').forEach(list=>list.value='o249')");
    let entries = shown.sent();
    assert_eq!(entries.len(), 2020);
    assert_eq!(entries[1999], ("n1999".into(), "v1999".into()));
    assert!(entries[2000..].iter().all(|entry| *entry == ("s".into(), "o249".into())));
    // New controls and options, and copies of old ones.
    shown.run("const list=document.querySelector('select');for(let i=0;i<300;i++){const o=document.createElement('option');o.value='new'+i;list.append(o)}list.value='new299';\
        const box=document.createElement('p');for(let i=0;i<50;i++){const x=document.createElement('input');x.name='more';x.value=i;box.append(x)}\
        box.append(all('input')[7].cloneNode());$('f').append(box)");
    let entries = shown.sent();
    assert_eq!(entries.len(), 2071);
    assert_eq!(entries[2000].1, "new299");
    assert_eq!(entries[2069..], [("more".into(), "49".into()), ("n7".into(), "v7".into())]);
    shown.run("$('f').reset()");
    let entries = shown.sent();
    assert_eq!((entries[1999].1.as_str(), entries[2000].1.as_str(), entries[2020].1.as_str()), ("1", "o0", ""));
}

#[test]
fn a_change_reads_all_texts_only_when_the_room_is_used_up() {
    let limits = Limits { text: 3 * STEP, ..OF_A_PAGE };
    let _lowered = lowered(limits);
    let (_, mut forms) = loaded(&"<input value=1>".repeat(2000));
    let nodes: Vec<_> = forms.controls.keys().copied().collect();
    assert_eq!(forms.default_scan_work(), forms.whole_scan_work());
    let text = "x".repeat(MAX_VALUE_UNITS);
    let mut scans = 0;
    let mut change = |forms: &mut Forms, node: usize, text: &str| {
        scans += usize::from(forms.default_scan_work() > 1);
        forms.script_set_value(node, text)
    };
    // 512 values are 2 MiB. After them, less than one step is left.
    for &node in &nodes[..512] { change(&mut forms, node, &text).unwrap(); }
    let mut full = nodes[512..].iter().take_while(|&&node| change(&mut forms, node, &text).is_ok()).count();
    assert!((250..256).contains(&full), "{full}");
    full += 512;
    assert!(forms.payload() <= limits.text && forms.payload() + text.len() > limits.text);
    assert_eq!(forms.controls[&nodes[full]].value.text(), "1");
    let error = change(&mut forms, nodes[full], &text).unwrap_err();
    assert_eq!(error, "Combined form names, values and defaults exceed 3072 KiB; no value was changed.");
    // A shorter value makes room for another one.
    change(&mut forms, nodes[0], "").unwrap();
    change(&mut forms, nodes[full], &text).unwrap();
    for &node in &nodes[1..700] { change(&mut forms, node, "").unwrap(); }
    assert_eq!(forms.default_scan_work(), 1);
    // Far from the limit the changes do not count: one count at the start,
    // and one for each change while less than a step is left.
    assert!((250..1000).contains(&scans), "{scans}");
}

#[test]
fn many_changes_of_a_large_page_need_one_count() {
    let (_, mut forms) = loaded(&"<input value=1>".repeat(5000));
    let nodes: Vec<_> = forms.controls.keys().copied().collect();
    let mut scans = 0;
    for &node in &nodes {
        scans += usize::from(forms.default_scan_work() > 1);
        forms.script_set_value(node, "changed").unwrap();
    }
    assert_eq!(scans, 1);
}

#[test]
fn the_options_of_all_lists_have_a_limit_of_their_own() {
    let _lowered = lowered(Limits { options: 600, ..OF_A_PAGE });
    let mut shown = Shown::new("<form><select id=s><option>1</select><select id=t><option>1</select></form>");
    shown.run("for(let i=0;i<598;i++)$('s').append(document.createElement('option'))");
    let node = by_id(&shown.doc, "s");
    let count = |shown: &Shown| shown.forms.controls[&node].select.as_ref().unwrap().options.len();
    assert_eq!(count(&shown), 599);
    let failed = |shown: &mut Shown| shown.run("let error='';try{$('s').append(document.createElement('option'))}catch(e){error=e.name+': '+e.message}document.title=error");
    failed(&mut shown);
    assert!(shown.doc.title.contains("limited to 600 options"), "{}", shown.doc.title);
    assert_eq!(count(&shown), 599);
    // An option that leaves makes room.
    shown.run("$('t').firstChild.remove()");
    failed(&mut shown);
    assert_eq!((shown.doc.title.as_str(), count(&shown)), ("", 600));
}

#[test]
fn a_reset_checks_the_last_default_button_of_every_group() {
    let markup = (0..2000).map(|at| format!("<input type=radio name=g{at} value=a checked><input type=radio name=g{at} value=b checked><input type=radio name=g{at} value=c>")).collect::<String>();
    let mut shown = Shown::new(&format!("<form id=f method=post>{markup}</form>"));
    shown.run("all('input').forEach((input,at)=>{if(at%3===2)input.checked=true})");
    assert!(shown.sent().iter().all(|entry| entry.1 == "c"));
    shown.run("$('f').reset()");
    let entries = shown.sent();
    assert_eq!(entries.len(), 2000);
    assert!(entries.iter().all(|entry| entry.1 == "b"));
}
