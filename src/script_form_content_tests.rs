//! Changing the content of lists, options, titles and text fields.
use super::*;

fn page(body: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(&format!("<!doctype html><html><head><title>Page</title></head><body><form id=f>{body}</form></body></html>"));
    doc.scripting_enabled = true;
    let (mut forms, mut page) = (Forms::new(&doc), Page::for_test());
    page.set_location(&crate::navigation::Location::home());
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    (doc, forms, page)
}

fn run(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) -> Result<String, String> {
    page.begin_job();
    match page.runtime.execute(source, &mut Bridge { doc, forms, state: &mut page.state }) {
        Ok(Value::String(text)) => Ok(text.to_string()),
        Ok(other) => Ok(format!("{other:?}")),
        Err(error) => Err(error.to_string()),
    }
}


/// Runs the script on a new page and gives its string back.
fn text(body: &str, source: &str) -> String {
    let (mut doc, mut forms, mut page) = page(body);
    let value = run(&mut doc, &mut forms, &mut page, source).unwrap_or_else(|error| panic!("{source}\n{error}"));
    same_as_tree(&doc, &forms, source);
    value
}

/// Each control has what its element has in the tree.
fn same_as_tree(doc: &Document, forms: &Forms, source: &str) {
    for (&node, control) in &forms.controls {
        if let Some(list) = &control.select {
            let options: Vec<_> = (0..doc.nodes.len()).filter(|&at| forms::option_list(doc, at) == Some(node) && tag(doc, at) == "option").collect();
            let mut held: Vec<_> = list.options.iter().map(|option| option.node).collect();
            held.sort_unstable();
            assert_eq!(held, options, "{source}");
            let chosen = list.selected.map(|at| &list.options[at]);
            assert_eq!(control.value.text(), chosen.map_or("", |option| option.value.as_str()), "{source}");
            assert_eq!(control.caption, chosen.map_or("", |option| option.label.as_str()), "{source}");
            assert!(chosen.is_some() || list.options.iter().all(|option| option.disabled) || source.contains("selectedIndex=-1"), "{source}");
        }
    }
}

const LIST: &str = "<select id=e name=n><option id=o1>one</option><option value=2 selected>two</option><optgroup id=g1 label=g><option>three</option></optgroup></select><select id=m multiple><option id=m1 selected>1<option selected>2</select><textarea id=t name=t>text</textarea><datalist id=l><option>1</datalist>";

#[test]
fn every_method_changes_the_content_of_lists_titles_and_text_areas() {
    // The way, and the text of the element afterwards when it does not depend
    // on what was there.
    let ways = [
        ("e.textContent=''", Some("")), ("e.textContent='new'", Some("new")), ("e.innerText='new'", Some("new")), ("e.innerHTML=''", Some("")), ("e.innerHTML='new'", Some("new")),
        ("e.replaceChildren()", Some("")), ("e.replaceChildren(o)", Some("o")), ("e.replaceChildren('new',o,p)", Some("newo")),
        ("while(e.firstChild)e.removeChild(e.firstChild)", Some("")), ("while(e.lastChild)e.lastChild.remove()", Some("")),
        ("e.append(o)", None), ("e.prepend(o,p)", None), ("e.append('new')", None), ("e.appendChild(d.createTextNode('new'))", None), ("e.appendChild(g)", None), ("e.appendChild(h)", None), ("e.appendChild(b)", None),
        ("e.insertBefore(o,e.firstChild)", None), ("e.replaceChild(o,e.firstChild)", None), ("e.removeChild(e.firstChild)", None), ("e.firstChild.replaceWith(o,'x')", None), ("e.firstChild.before(o)", None), ("e.firstChild.after(o,p)", None),
        ("e.insertAdjacentText('beforeend','new')", None), ("e.insertAdjacentElement('afterbegin',o)", None),
        ("var f=d.createDocumentFragment();f.append(o,g);e.appendChild(f)", None), ("var r=d.createRange();r.selectNodeContents(e);r.deleteContents();r.insertNode(o)", Some("o")),
        ("var r=d.createRange();r.selectNodeContents(e);e.x=r.extractContents()", Some("")), ("e.append('a','b');e.normalize()", None), ("e.firstChild.textContent='new'", None), ("e.remove();d.body.appendChild(e)", None),
    ];
    for (name, find) in [
        ("select", "document.getElementById('e')"), ("option", "document.getElementById('o1')"), ("optgroup", "document.getElementById('g1')"), ("list box", "document.getElementById('m')"), ("option of a list box", "document.getElementById('m1')"),
        ("title", "document.querySelector('title')"), ("text area", "document.getElementById('t')"), ("datalist", "document.getElementById('l')"),
    ] {
        for (way, content) in ways {
            // The order of insertion decides about the second text.
            let check = content.map_or(String::new(), |content| format!("if(e.textContent!=={content:?})throw 'content '+e.textContent;"));
            let source = format!(r#"var d=document,e={find},o=d.createElement('option'),p=d.createElement('option'),g=d.createElement('optgroup'),h=d.createElement('hr'),b=d.createElement('b'),watch=new MutationObserver(function(){{}}),list=d.getElementById('e'),held=list.options;
o.textContent='o';p.value='p';g.label='added';watch.observe(d,{{childList:true,characterData:true,subtree:true}});
{way};{check}
if(!watch.takeRecords().length)throw 'no record';
if(list.options!==held)throw 'another collection';
var chosen=0;for(var i=0;i<held.length;i++)if(held[i].selected){{chosen++;if(list.selectedIndex!==i||list.selectedOptions[0]!==held[i]||list.value!==held[i].value)throw 'choice';}}
if(chosen!==(held.length?1:0)||held.length===0&&(list.selectedIndex!==-1||list.value!==''))throw 'chosen '+chosen;
if(d.querySelector('title')&&d.title!==Array.prototype.filter.call(d.querySelector('title').childNodes,function(n){{return n.nodeType===3;}}).map(function(n){{return n.data;}}).join('').trim())throw 'title '+d.title;
var area=d.getElementById('t'),direct='';for(var n=area.firstChild;n;n=n.nextSibling)if(n.nodeType===3)direct+=n.data;if(area.value!==direct)throw 'value '+area.value;
'done'"#);
            assert_eq!(text(LIST, &source), "done", "{name}: {way}");
        }
    }
}

#[test]
fn a_list_selects_as_its_options_come_and_go() {
    let two = "<select id=s><option id=a>a</option><option id=b selected>b</option><option id=c>c</option></select><select id=t><option id=x>x</option></select>";
    let start = "var d=document,s=d.getElementById('s'),t=d.getElementById('t'),a=d.getElementById('a'),b=d.getElementById('b'),c=d.getElementById('c'),x=d.getElementById('x'),n=d.createElement('option');n.value='n';";
    for (source, expected) in [
        // Without a selected option, the first that is not disabled is.
        ("s.removeChild(b);", "a"), ("a.disabled=true;b.remove();", "c"), ("a.disabled=c.disabled=true;b.remove();", ""),
        ("s.replaceChildren(n);", "n"), ("s.innerHTML='<option disabled>1<option>2<option>3';", "2"), ("s.innerHTML='<option selected>1<option selected>2<option>3';", "2"),
        ("s.textContent='';s.append(c,a);", "c"), ("s.selectedIndex=-1;s.append(n);", "a"), ("s.selectedIndex=-1;s.removeChild(c);", "a"),
        // A part that comes in later does not take the choice away.
        ("s.textContent='';s.append(a);s.prepend(n);", "a"), ("s.textContent='';c.selected=false;a.disabled=true;s.append(a);s.append(n);s.prepend(c);", "n"),
        // The options leave one after the other, so the last one was selected.
        ("s.textContent='';s.append(a,b,c);s.append(n);", "c"),
        // An option that is selected when it comes in deselects the others.
        ("n.selected=true;s.prepend(n);", "n"), ("n.defaultSelected=true;s.insertBefore(n,a);", "n"), ("c.selected=true;s.insertBefore(c,a);", "c"), ("t.appendChild(b);", "a/b"), ("t.prepend(b);", "a/b"), ("t.appendChild(a);", "b/x"),
        ("n.selected=true;n.selected=false;s.append(n);", "b"), ("n.defaultSelected=true;n.selected=false;s.append(n);", "b"),
        ("var f=d.createDocumentFragment();n.defaultSelected=true;x.selected=true;f.append(n,x);s.appendChild(f);", "x"),
        // The options of a group inside of a group, or of an option, do not count.
        ("var g=d.createElement('optgroup'),h=d.createElement('optgroup');n.selected=true;h.append(n);g.append(h);s.append(g);", "b"),
        ("var l=d.createElement('datalist');n.selected=true;l.append(n);s.append(l);", "b"), ("var h=d.createElement('div');n.selected=true;h.append(n);s.append(h);", "n"),
        // An option keeps its own state while it is in no list.
        ("b.remove();a.selected=true;s.append(b);", "b"), ("b.remove();b.selected=false;s.append(b);", "a"), ("b.remove();d.body.append(b);t.append(b);", "a/b"),
        ("s.multiple=true;c.selected=true;s.multiple=false;", "c"),
        // The text is the value when there is no attribute.
        ("b.firstChild.data='new';", "new"), ("b.textContent=' new  text ';", "new text"), ("b.append('!');", "b!"), ("b.innerHTML='<i>i</i>t';", "it"), ("b.textContent='';", ""), ("b.value='v';b.textContent='text';", "v"),
        ("s.moveBefore(b,a);", "b"), ("s.selectedIndex=-1;s.moveBefore(c,a);", ""), ("t.moveBefore(b,x);", "a/b"),
    ] {
        let both = expected.contains('/');
        let result = text(two, &format!("{start}{source}{}", if both { "s.value+'/'+t.value" } else { "s.value" }));
        assert_eq!(result, expected, "{source}");
    }
}

#[test]
fn a_reset_uses_the_attributes_of_the_new_options() {
    assert_eq!(text("<select id=s><option>a</select>", "var s=document.getElementById('s'),f=document.getElementById('f');s.innerHTML='<option>1<option selected>2<option>3';s.selectedIndex=2;var before=s.value;f.reset();before+s.value+s.options[2].selected"), "32false");
    assert_eq!(text("<select id=s name=q><option>a</select>", "var s=document.getElementById('s');s.innerHTML='<option value=1>one<option value=2 selected>two';new URLSearchParams(new FormData(document.getElementById('f'))).toString()"), "q=2");
}

#[test]
fn an_option_in_no_list_keeps_what_script_chose() {
    assert_eq!(text("", r#"var o=document.createElement('option'),out=[o.selected,o.index];o.selected=true;out.push(o.selected,o.defaultSelected);o.defaultSelected=true;o.defaultSelected=false;out.push(o.selected);
var p=document.createElement('option');p.defaultSelected=true;out.push(p.selected);p.defaultSelected=false;out.push(p.selected);
var s=document.createElement('select');s.append(p,o);out.push(s.selectedIndex);o.remove();out.push(o.selected,s.selectedIndex);out.join()"#), "false,0,true,false,true,true,false,1,true,0");
}

#[test]
fn copies_of_lists_and_titles_have_their_own_state() {
    assert_eq!(text(LIST, r#"var s=document.getElementById('e');s.selectedIndex=0;var c=s.cloneNode(true),n=s.cloneNode(false),out=[c.options.length,c.value,s.value,n.options.length,n.selectedIndex,c.name];
c.id='copy';document.getElementById('f').appendChild(c);c.selectedIndex=2;out.push(c.value,s.value,c.form===s.form);c.options[0].textContent='changed';out.push(c.options[0].value,s.options[0].value);
var g=document.getElementById('g1').cloneNode(true);s.append(g);out.push(s.options.length,s.value);var o=s.options[1].cloneNode(true);out.push(o.selected,o.value);
var t=document.querySelector('title').cloneNode(true);t.textContent='Other';out.push(document.title,t.text);out.join()"#), "3,2,one,0,-1,n,three,one,true,changed,one,4,one,true,2,Page,Other");
    // A text area keeps its value in the copy and its texts are the default.
    assert_eq!(text(LIST, "var t=document.getElementById('t');t.append(' more');t.value='typed';var c=t.cloneNode(true),out=[c.value,c.defaultValue,c.childNodes.length];c.append('!');out.push(c.value,t.defaultValue,c.textLength);out.join('|')"), "typed|text more|2|typed|text more|5");
}

#[test]
fn a_text_area_follows_its_texts_until_it_is_edited() {
    let area = "<textarea id=t>a</textarea>";
    for (source, expected) in [
        ("t.append('\\r\\nb');", "a\nb|a\r\nb"), ("t.firstChild.data='x';", "x|x"), ("t.firstChild.remove();", "|"), ("t.innerHTML='<b>x</b>';", "<b>x</b>|<b>x</b>"),
        ("var b=document.createElement('b');b.textContent='no';t.append(b,'c');", "ac|ac"), ("t.value='v';t.append('b');", "v|ab"), ("t.value='v';t.textContent='';", "v|"),
        ("t.value='v';t.append('b');t.form.reset();", "ab|ab"), ("t.firstChild.splitText(0);t.normalize();", "a|a"),
    ] {
        assert_eq!(text(area, &format!("var t=document.getElementById('t');{source}t.value+'|'+t.defaultValue")), expected, "{source}");
    }
}

#[test]
fn the_default_text_of_an_edited_text_area_changes_behind_its_text_and_cursor() {
    let (mut doc, mut forms, mut page) = page("<textarea id=t>seed</textarea>");
    run(&mut doc, &mut forms, &mut page, "var t=document.getElementById('t');t.value='dirty';").unwrap();
    let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some("t")).unwrap();
    let editor = &mut forms.controls.get_mut(&node).unwrap().value;
    (editor.cursor, editor.anchor, editor.offset) = (3, 1, 2);
    for (source, expected) in [("t.defaultValue='next\\r\\n';", "next\n"), ("t.textContent='A\\r\\n\u{1f600}\\rZ';", "A\n\u{1f600}\nZ"), ("t.append('!');", "A\n\u{1f600}\nZ!"), ("t.innerHTML='m';", "m")] {
        assert_eq!(run(&mut doc, &mut forms, &mut page, &format!("{source}var e=document.createElement('textarea');e.defaultValue=t.defaultValue;e.value")).unwrap(), expected, "{source}");
        let control = &forms.controls[&node];
        assert_eq!((control.value.text().as_str(), control.dirty_value), ("dirty", true), "{source}");
        assert_eq!((control.value.cursor, control.value.anchor, control.value.offset), (3, 1, 2), "{source}");
    }
}

#[test]
fn a_default_text_counts_for_the_limits_behind_an_edited_text() {
    let _small = crate::forms::limits::small();
    let mut body = String::from("<textarea id=t></textarea>");
    for _ in 0..30 { body.push_str(&format!("<textarea class=o>{}</textarea>", "a".repeat(4096))); }
    body.push_str(&format!("<select><option value='{}'>L</select>", "b".repeat(3900)));
    // An empty live text elsewhere does not hide its default text.
    let long = "var t=document.getElementById('t');document.querySelector('.o').value='';var name='';try{t.textContent='z'.repeat(5000);}catch(e){name='caught';}name+t.childNodes.length+t.value";
    let (mut doc, mut forms, mut page) = page(&body);
    assert_eq!(run(&mut doc, &mut forms, &mut page, long).unwrap(), "caught0");
    let error = run(&mut doc, &mut forms, &mut page, "t.textContent='z'.repeat(4096);").unwrap_err();
    assert!(error.contains("128 KiB"), "{error}");
    assert_eq!(run(&mut doc, &mut forms, &mut page, "[t.childNodes.length,t.value,t.defaultValue].join('|')").unwrap(), "0||");
    let error = run(&mut doc, &mut forms, &mut page, "t.textContent='\u{1f600}'.repeat(2049);").unwrap_err();
    assert!(error.contains("4,096") || error.contains("4096"), "{error}");
    assert_eq!(run(&mut doc, &mut forms, &mut page, "t.textContent='\u{1f600}'.repeat(10);t.value.length+','+t.defaultValue.length").unwrap(), "20,20");
}

#[test]
fn the_page_title_follows_every_change() {
    for (source, expected) in [
        ("t.append(' more');", "Page more"), ("t.firstChild.data='x';", "x"), ("t.replaceChildren('a','  b');", "a b"), ("t.remove();", ""), ("t.textContent='';", ""),
        ("var n=document.createElement('title');n.textContent='First';t.before(n);", "First"), ("var n=document.createElement('title');n.textContent='Second';t.after(n);", "Page"),
        ("var n=document.createElement('title');n.textContent='Body';document.body.append(n);t.remove();", "Body"), ("document.head.innerHTML='<title>Markup</title>';", "Markup"),
        ("t.append(document.createElement('option'));", "Page"), ("t.remove();t.textContent='Away';", ""), ("t.remove();t.textContent='Back';document.head.append(t);", "Back"),
    ] {
        let (mut doc, mut forms, mut page) = page("");
        let title = run(&mut doc, &mut forms, &mut page, &format!("var t=document.querySelector('title');{source}document.title")).unwrap_or_else(|error| panic!("{source}\n{error}"));
        assert_eq!((title.as_str(), doc.title.as_str()), (expected, expected), "{source}");
    }
}

#[test]
fn a_limit_refuses_the_change_before_anything_happens() {
    let _small = crate::forms::limits::small();
    let full = format!("<select id=s>{}</select><textarea id=t>a</textarea>", "<option>x".repeat(crate::forms::limits::SMALL.list_options));
    for (body, source, message) in [
        (full.as_str(), "s.append(document.createElement('option'))", "512 options"),
        (full.as_str(), "s.replaceChild(two(),s.firstChild)", "512 options"),
        (LIST, "s.innerHTML='<option>x'.repeat(513)", "512 options"),
        (LIST, "var f=document.createDocumentFragment();for(var i=0;i<1100;i++)f.append(document.createElement('optgroup'));s.append(f)", "1024"),
        (LIST, "s.options[0].textContent='x'.repeat(4097)", "4096"), (LIST, "s.options[0].firstChild.appendData('x'.repeat(4096))", "4096"),
        (LIST, "var o=document.createElement('option');o.value='x'.repeat(4097);s.append(o)", "4096"),
        (LIST, "t.textContent='x'.repeat(4097)", "4096"), (LIST, "t.append('x'.repeat(4000),'y'.repeat(97))", "4096"), (LIST, "t.append('\\ud800')", "UTF-16"),
        (LIST, "var f=document.createDocumentFragment();for(var i=0;i<34;i++){var o=document.createElement('option');o.value='x'.repeat(4000);f.append(o);}s.append(f)", "128 KiB"),
    ] {
        let (mut doc, mut forms, mut page) = page(body);
        page.state.node_limit = 20_000;
        let ask = "var s=document.querySelector('select'),t=document.getElementById('t'),before,caught='';function two(){var f=document.createDocumentFragment();f.append(document.createElement('option'),document.createElement('option'));return f;}before=[s.outerHTML,s.value,s.options.length,t.outerHTML,t.value].join();";
        let caught = run(&mut doc, &mut forms, &mut page, &format!("{ask}try{{{source};}}catch(error){{caught=error.name+': '+error.message;}}if([s.outerHTML,s.value,s.options.length,t.outerHTML,t.value].join()!==before)throw 'changed';caught")).unwrap_or_else(|error| panic!("{source}\n{error}"));
        assert!(caught.starts_with("NotSupportedError: ") && caught.contains(message), "{source}: {caught}");
        same_as_tree(&doc, &forms, source);
        run(&mut doc, &mut forms, &mut page, "s.textContent='';s.append(document.createElement('option'));t.textContent='later';if(s.options.length!==1||s.selectedIndex!==0||t.value!=='later')throw 'recovery';").unwrap_or_else(|error| panic!("{source}\n{error}"));
        same_as_tree(&doc, &forms, source);
    }
    // White space counts once, and a text beside a value has no limit.
    assert_eq!(text(LIST, "var s=document.getElementById('e'),o=s.options[0],p=s.options[1];o.textContent=' '.repeat(5000)+'a'+' '.repeat(5000);p.textContent='x'.repeat(5000);o.value.length+','+p.value+','+p.text.length"), "1,2,5000");
}

#[test]
fn only_the_options_count_for_the_limit_of_a_list() {
    let _small = crate::forms::limits::small();
    for between in ["\n", "<!--anchor-->"] {
        for count in [crate::forms::limits::SMALL.list_options - 1, crate::forms::limits::SMALL.list_options] {
            let (mut doc, mut forms, mut page) = page(&format!("<select id=s>\n{}</select>", format!("<option value=x>X</option>{between}").repeat(count)));
            page.state.node_limit = 20_000;
            let last = run(&mut doc, &mut forms, &mut page, "var s=document.getElementById('s'),n=document.createElement('option'),name='';n.value='new';try{s.append(n);}catch(e){name=e.name;}[name,s.options.length,s.lastChild===n].join()").unwrap();
            assert_eq!(last, if count < crate::forms::limits::SMALL.list_options { ",512,true".to_owned() } else { "NotSupportedError,512,false".into() });
            assert_eq!(run(&mut doc, &mut forms, &mut page, "s.replaceChild(n,s.options[0]);[s.options[0]===n,s.value,s.options.length<=512].join()").unwrap(), "true,x,true");
            same_as_tree(&doc, &forms, between);
        }
    }
}

#[test]
fn work_and_storage_limits_leave_the_list_as_it_was() {
    for mode in 0..3 {
        let (mut doc, mut forms, mut page) = page(LIST);
        run(&mut doc, &mut forms, &mut page, "var s=document.getElementById('e'),o=document.createElement('option');o.value='n';").unwrap();
        let (nodes, commits, limit) = (format!("{:?}", doc.nodes), page.state.dom_commits, page.state.retained_limit);
        page.begin_job();
        match mode { 0 => page.state.host_work = 0, 1 => page.state.retained_limit = page.state.retained, _ => page.state.execution_deadline = Some(Instant::now()) }
        let result = page.runtime.execute("s.replaceChildren(o);", &mut Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state });
        assert!(result.is_err(), "mode {mode}");
        assert_eq!((format!("{:?}", doc.nodes), page.state.dom_commits), (nodes, commits), "mode {mode}");
        same_as_tree(&doc, &forms, "refused");
        page.state.retained_limit = limit;
        page.state.execution_deadline = None;
        run(&mut doc, &mut forms, &mut page, "s.replaceChildren(o);if(s.value!=='n')throw 'recovery';").unwrap();
        same_as_tree(&doc, &forms, "recovery");
    }
}

#[test]
fn a_legend_decides_which_controls_stay_enabled() {
    let body = "<fieldset id=s disabled><legend id=a><input id=x></legend><legend id=b><input id=y></legend><select id=l><option>1</select></fieldset>";
    for (source, expected) in [
        ("", [false, true, true]), ("s.append(a);", [true, false, true]), ("a.remove();", [false, false, true]), ("s.prepend(document.createElement('legend'));", [true, true, true]),
        ("var f=document.createElement('fieldset');f.disabled=true;document.getElementById('f').append(f);f.append(b);", [false, false, true]), ("a.replaceWith(document.getElementById('x'));", [true, false, true]),
        ("var f=document.createElement('fieldset');s.before(f);f.append(document.getElementById('l'));", [false, true, false]), ("s.disabled=false;", [false; 3]),
    ] {
        let (mut doc, mut forms, mut page) = page(body);
        run(&mut doc, &mut forms, &mut page, &format!("var s=document.getElementById('s'),a=document.getElementById('a'),b=document.getElementById('b');{source}")).unwrap_or_else(|error| panic!("{source}\n{error}"));
        for (id, disabled) in ["x", "y", "l"].into_iter().zip(expected) {
            let node = (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
            // A control outside of the page has no fieldset.
            if doc.nodes.connected(node) { assert_eq!(forms.controls[&node].disabled, disabled, "{source} {id}"); }
        }
    }
}

#[test]
fn created_elements_come_in_leave_and_come_back() {
    for name in ["object", "embed", "fieldset", "legend", "option", "optgroup", "source", "select", "title", "datalist", "base", "param", "track", "output", "meter", "progress", "map", "area", "col", "label", "form"] {
        assert_eq!(text("", &format!("var d=document,e=d.createElement('{name}'),f=d.createDocumentFragment(),watch=new MutationObserver(function(){{}});e.id='made';watch.observe(d.body,{{childList:true}});d.body.append(e);if(d.getElementById('made')!==e||!e.isConnected)throw 'in';e.remove();if(e.isConnected||d.getElementById('made'))throw 'out';f.append(e);d.body.prepend(f);if(d.body.firstChild!==e)throw 'back';var c=e.cloneNode(true);c.id='copy';e.replaceWith(c);if(d.getElementById('copy')!==c||e.parentNode||watch.takeRecords().length!==4)throw 'copy';'done'")), "done", "{name}");
    }
    // A source does not join a picture that has its image.
    for host in ["<picture id=h><img></picture>"] {
        assert_eq!(text(host, "var h=document.getElementById('h'),before=h.childNodes.length,name='';try{h.append(document.createElement('source'));}catch(e){name=e.name;}name+(h.childNodes.length-before)"), "NotSupportedError0", "{host}");
    }
}

#[test]
fn markup_brings_lists_fieldsets_titles_and_objects() {
    assert_eq!(text("<div id=h></div>", r#"var h=document.getElementById('h');h.innerHTML='<fieldset disabled><legend>L</legend><select id=q><optgroup label=g><option>1<option selected>2</select><object id=j><p>fallback</p></object><embed></fieldset><title>Later</title><form id=k><textarea name=w>v</textarea></form>';
var q=document.getElementById('q');[q.value,q.options.length,q.matches(':disabled'),h.querySelectorAll('fieldset,legend,object,embed,title').length,document.title,document.getElementById('j').parentNode.localName].join()"#), "2,2,true,5,Page,fieldset");
}

#[test]
fn the_text_of_every_element_can_be_written_and_observed() {
    for name in ["body", "head", "form", "fieldset", "legend", "datalist", "select", "optgroup", "option", "title", "textarea", "canvas", "object", "embed", "param", "track", "area", "base", "picture", "img", "frameset", "frame", "output", "details", "dialog", "noscript", "abbr", "ruby", "mystery"] {
        for property in ["textContent", "innerText"] {
            assert_eq!(text("", &format!("var e=document.createElement('{name}'),watch=new MutationObserver(function(){{}});document.body.append(e);e.append('a','b');watch.observe(e,{{childList:true}});e.{property}='x';var first=watch.takeRecords(),made=e.firstChild;e.textContent='';var last=watch.takeRecords();[first.length,first[0].removedNodes.length,first[0].addedNodes[0]===made,made.data,last.length,last[0].removedNodes[0]===made,e.childNodes.length].join()")), "1,2,true,x,1,true,0", "{name} {property}");
        }
    }
}

#[test]
fn every_ordinary_element_can_be_copied_and_imported() {
    for name in "abbr acronym address article aside b bdi bdo big blockquote center cite code dd details dfn dialog dir div dl dt em figcaption figure font footer h1 h6 header hgroup hr i ins kbd li main map mark marquee menu meter nav nobr noembed noframes ol p plaintext pre progress q rb rp rt rtc ruby s samp search section small span strike strong sub summary sup table tbody td time tr tt u ul var wbr mystery image keygen custom-one".split(' ') {
        assert_eq!(text("", &format!("var d=document,e=d.createElement('{name}'),out=[];e.title='t';e.append('text',d.createElement('b'));for(var c of [e.cloneNode(true),d.importNode(e,true)])out.push(c!==e&&c.localName===e.localName&&c.nodeName===e.nodeName&&c.title==='t'&&c.childNodes.length===2&&c.firstChild!==e.firstChild&&c.parentNode===null);var f=e.cloneNode(false);out.push(f.childNodes.length,f.title);d.body.append(f);out.push(f.isConnected);out.join()")), "true,true,0,t,true", "{name}");
    }
}

#[test]
fn copies_of_elements_with_resources_start_like_new_ones() {
    for name in ["html", "head", "body", "frameset", "frame", "form", "button", "output", "canvas", "audio", "video", "iframe", "link", "meta", "base", "title", "object", "embed", "source", "track", "param", "area", "picture", "img", "fieldset", "legend"] {
        assert_eq!(text("", &format!("var e=document.createElement('{name}');e.setAttribute('data-a','1');var c=e.cloneNode(true);[c!==e,c.localName===e.localName,c.nodeName===e.nodeName,c.getAttribute('data-a'),c.isConnected].join()")), "true,true,true,1,false", "{name}");
    }
    // The copy of a style sheet link asks for its own file when it comes in.
    let (mut doc, mut forms, mut page) = page("");
    run(&mut doc, &mut forms, &mut page, "var e=document.createElement('link');e.rel='stylesheet';e.href='https://sheet.test/a.css';var c=e.cloneNode(true);").unwrap();
    assert!(page.take_dynamic_stylesheets().is_empty());
    run(&mut doc, &mut forms, &mut page, "document.head.append(c);").unwrap();
    assert_eq!(page.take_dynamic_stylesheets().len(), 1);
}

#[test]
fn copies_of_inputs_and_buttons_have_what_their_attributes_say() {
    for kind in ["", "text", "hidden", "checkbox", "radio", "submit", "reset", "button", "image", "file", "number", "range", "color", "date", "email"] {
        assert_eq!(text(&format!("<input id=i type='{kind}' name=n value=v>"), "var e=document.getElementById('i'),c=e.cloneNode(true),o=document.createElement('input');o.type=e.type;var p=o.cloneNode();[c!==e,c.type===e.type,c.name,c.getAttribute('value'),c.form,p.type===e.type].join()"), "true,true,n,v,,true", "{kind}");
    }
    assert_eq!(text("<button id=b name=n value=v><i>Go</i></button><input id=h type=hidden name=q value=1>", "var d=document,f=d.getElementById('f'),b=d.getElementById('b').cloneNode(true),h=d.getElementById('h').cloneNode();h.value='2';f.append(b,h);[b.textContent,b.form===f,b.value,h.form===f,d.getElementById('h').value,new URLSearchParams(new FormData(f)).toString()].join('|')"), "Go|true|v|true|1|q=1&q=2");
}
