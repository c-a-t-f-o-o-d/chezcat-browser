//! `setAttribute()` stores every valid name on every element. The names with
//! an effect in the page have it as well.
use super::*;

const ELEMENTS: &str = "a abbr address area article aside audio b base bdi bdo blockquote body br button canvas caption cite code col colgroup data datalist dd del details dfn dialog div dl dt em embed fieldset figcaption figure font footer form frame frameset h1 head header hr html i iframe img input ins kbd label legend li link main map mark marquee menu meta meter nav noscript object ol optgroup option output p param picture pre progress q s samp script section select slot small source span strong style sub summary sup table tbody td template textarea tfoot th thead time title tr track u ul var video wbr rect x-part";
const NAMES: &str = "abbr accept accept-charset accesskey action align alink allow allowfullscreen alt archive as async autocapitalize autocomplete autocorrect autofocus autoplay axis background behavior bgcolor blocking border cellpadding cellspacing char charoff charset checked cite class classid clear code codebase codetype color cols colspan compact content contenteditable controls coords crossorigin data datetime decoding declare default defer dir direction dirname disabled download draggable enctype enterkeyhint exportparts face fetchpriority for form formaction formenctype formmethod formnovalidate formtarget frame frameborder headers height hidden high href hreflang hspace http-equiv id imagesizes imagesrcset inert inputmode integrity is ismap itemid itemprop itemref itemscope itemtype kind label lang language link list loading longdesc loop low lowsrc marginheight marginwidth max maxlength media method min minlength multiple muted name nohref nomodule nonce noresize noshade novalidate nowrap object onclick onerror oninput onload onunknown open optimum part pattern ping placeholder playsinline popover popovertarget popovertargetaction poster preload profile prompt readonly referrerpolicy rel required rev reversed role rows rowspan rules sandbox scheme scope scrollamount scrolling selected shadowrootmode shape size sizes slot span spellcheck src srcdoc srclang srcset standby start step style summary tabindex target text title translate type usemap valign value valuetype version vlink vspace width wrap writingsuggestions unknown x:y _a";

pub(super) fn open(markup: &str) -> (Document, Forms, Page) { open_in(markup, Page::for_test()) }

fn open_in(markup: &str, mut page: Page) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse_loaded_document_with_scripting(&format!("<!doctype html><title>none</title>{markup}"), true, &|| Ok(())).unwrap();
    let mut forms = Forms::new(&doc);
    let outcome = page.start(&mut doc, &mut forms, &[]);
    assert_eq!(outcome.errors, 0, "{markup}: {}", page.report());
    (doc, forms, page)
}

/// Run a script in the page and return the text that it leaves in the title.
pub(super) fn title(page: &mut (Document, Forms, Page), code: &str) -> String {
    let (doc, forms, page) = page;
    doc.title = "none".into();
    page.console_eval(doc, forms, code);
    if doc.title == "none" { return page.report().lines().filter(|line| line.contains("console") || line.contains("Source")).collect::<Vec<_>>().into_iter().rev().take(2).collect::<Vec<_>>().join(" # "); }
    doc.title.clone()
}

fn node(page: &(Document, Forms, Page), id: &str) -> usize {
    (0..page.0.nodes.len()).find(|&node| page.0.attr(node, "id") == Some(id) && page.0.nodes.connected(node)).unwrap()
}

fn errors(page: &(Document, Forms, Page)) -> usize { page.2.state.errors }

/// Write every name to one element, and read all of them back in their order.
const EVERY_NAME: &str = "var wrong=[];for(var i=0;i<names.length;i++){e.setAttribute(names[i],'v'+i);if(e.getAttribute(names[i])!=='v'+i)wrong.push(names[i]);}
    var all=e.getAttributeNames();if(all.length!==names.length)wrong.push('count '+all.length);
    for(i=0;i<names.length;i++)if(all[i]!==names[i])wrong.push('place of '+names[i]);
    for(i=0;i<names.length;i++){e.removeAttribute(names[i]);if(e.hasAttribute(names[i]))wrong.push('kept '+names[i]);}
    document.title=e.localName+':'+(wrong.join(' ')||'good');";

#[test]
fn every_element_that_a_script_makes_stores_every_name_in_order() {
    let names = NAMES.split(' ').map(|name| format!("'{name}'")).collect::<Vec<_>>().join(",");
    for tags in ELEMENTS.split(' ').collect::<Vec<_>>().chunks(30) {
        let mut page = open("<body>");
        for tag in tags {
            let result = title(&mut page, &format!("var names=[{names}],e=document.createElement('{tag}');{EVERY_NAME}"));
            assert_eq!(result, format!("{tag}:good"));
        }
    }
}

#[test]
fn parsed_elements_in_the_page_store_every_name() {
    let names = NAMES.split(' ').filter(|name| *name != "id" && *name != "is").map(|name| format!("'{name}'")).collect::<Vec<_>>().join(",");
    for markup in ["<iframe id=e></iframe>", "<iframe id=e src='/a'></iframe>", "<iframe id=e srcdoc=a></iframe>", "<input id=e>", "<input id=e type=checkbox>", "<input id=e type=radio>",
        "<input id=e type=hidden>", "<input id=e type=file>", "<input id=e type=submit>", "<input id=e type=image src=a>", "<input id=e type=date>", "<input id=e type=range>", "<input id=e type=number>",
        "<select id=e><option>a</select>", "<select><option id=e>a</select>", "<select><optgroup id=e label=a><option>a</select>", "<textarea id=e>a</textarea>", "<button id=e>a</button>",
        "<form id=e><input></form>", "<fieldset id=e><input></fieldset>", "<img id=e src=a.png>", "<img id=e srcset='a.png 1x'>", "<picture><source id=e srcset=a.png><img></picture>",
        "<picture><source srcset=a.png><img id=e></picture>", "<embed id=e src=a>", "<video id=e src=a.mp4></video>", "<audio id=e src=a.mp3></audio>",
        "<meta id=e name=viewport content=a>", "<meta id=e http-equiv=refresh content=1000>", "<meta id=e name=referrer content=origin>", "<link id=e rel=stylesheet href=a.css>", "<style id=e>a{}</style>",
        "<title id=e>a</title>", "<svg id=e></svg>", "<svg><animate id=e></animate></svg>", "<math id=e></math>", "<template id=e></template>", "<details id=e open><summary>a</summary></details>",
        "<canvas id=e></canvas>", "<output id=e></output>", "<x-a id=e></x-a>", "<body id=e>", "<html id=e>"] {
        let mut page = open(markup);
        let result = title(&mut page, &format!("var names=[{names}],e=document.getElementById('e'),wrong=[];
            for(var i=0;i<names.length;i++){{e.setAttribute(names[i],'v'+i);if(e.getAttribute(names[i])!=='v'+i)wrong.push(names[i]);e.removeAttribute(names[i]);if(e.hasAttribute(names[i]))wrong.push('kept '+names[i]);}}
            document.title=wrong.join(' ')||'good';"));
        assert_eq!(result, "good", "{markup}");
    }
}

#[test]
fn names_with_and_without_a_namespace_are_apart() {
    let mut page = open("<body>");
    assert_eq!(title(&mut page, r#"var e=document.createElement('p'),n='http://www.w3.org/1999/xlink';
        e.setAttribute('href','a');e.setAttributeNS(n,'x:href','b');e.setAttributeNS('urn:q','href','c');e.setAttributeNS('urn:q','y:href','d');
        var list=[];for(var i=0;i<e.attributes.length;i++){var a=e.attributes[i];list.push([a.namespaceURI,a.prefix,a.localName,a.name,a.value].join());}
        document.title=list.join('|')+' '+e.getAttribute('href')+e.getAttributeNS(null,'href')+e.getAttributeNS(n,'href')+e.getAttributeNS('urn:q','href');"#),
        ",,href,href,a|http://www.w3.org/1999/xlink,x,href,x:href,b|urn:q,,href,href,d aabd");
    // The copy has the same attributes in the same order.
    assert_eq!(title(&mut page, r#"var c=e.cloneNode(false),list=[];for(var i=0;i<c.attributes.length;i++){var a=c.attributes[i];list.push([a.prefix,a.name,a.value].join());}document.title=list.join('|')"#), ",href,a|x,x:href,b|,href,d");
}

#[test]
fn values_keep_unpaired_units_on_every_kind_of_name() {
    let mut page = open("<body><input id=i><svg id=s></svg>");
    assert_eq!(title(&mut page, r#"var v='a\ud800z',out=[];['href','name','value','type','data-x','unknown','onclick','width','src','class','style'].forEach(function(name){
        [document.createElement('a'),document.createElement('span'),document.getElementById('i'),document.getElementById('s')].forEach(function(e){
            e.setAttribute(name,v);if(e.getAttribute(name)!==v||e.getAttributeNode(name).value!==v||(e.localName!=='input'&&e.cloneNode(false).getAttribute(name)!==v))out.push(name+' on '+e.localName);e.removeAttribute(name);});});
        document.title=out.join()||'good'"#), "good");
}

#[test]
fn a_handler_attribute_runs_in_its_place_among_the_listeners() {
    let mut page = open("<body><button id=b type=button>Go</button>");
    assert_eq!(title(&mut page, r#"var b=document.getElementById('b'),log=[];
        b.addEventListener('click',function(){log.push('first');});
        b.setAttribute('onclick','log.push("text "+(this===b)+" "+event.type)');
        b.addEventListener('click',function(){log.push('last');});
        var click=function(){b.dispatchEvent(new Event('click'));};click();b.setAttribute('onclick','log.push("changed")');click();
        b.onclick=function(){log.push('property');};click();
        b.removeAttribute('onclick');click();b.setAttribute('onclick','log.push("again")');click();document.title=log.join()"#),
        "first,text true click,last,first,changed,last,first,property,last,first,last,first,last,again");
}

#[test]
fn a_handler_attribute_can_cancel_and_answers_as_a_property() {
    let mut page = open("<body><button id=b type=button>Go</button><p id=p>");
    assert_eq!(title(&mut page, r#"var b=document.getElementById('b'),p=document.getElementById('p');
        p.setAttribute('onclick','return false');b.setAttribute('onclick','return 1');
        var e=new Event('click',{cancelable:true}),f=new Event('click',{cancelable:true});p.dispatchEvent(e);b.dispatchEvent(f);
        document.title=[e.defaultPrevented,f.defaultPrevented,typeof p.onclick,p.onclick===p.onclick,p.onclick(),document.createElement('p').onclick].join()"#),
        "true,false,function,true,false,");
    // A real click reaches it too, and so does an attribute on the way up.
    assert_eq!(title(&mut page, "var log=[];b.setAttribute('onclick','log.push(1)');document.body.setAttribute('onclick','log.push(2)');document.title='set'"), "set");
    let button = node(&page, "b");
    let (doc, forms, live) = &mut page;
    live.begin_job();
    assert_eq!(live.dispatch(doc, forms, button, "click", true).errors, 0, "{}", live.report());
    live.begin_job();
    assert_eq!(live.dispatch(doc, forms, button, "click", true).errors, 0, "{}", live.report());
    assert_eq!(title(&mut page, "document.title=log.join()"), "1,2,1,2");
}

#[test]
fn text_that_is_no_function_body_is_an_error_when_it_is_needed() {
    let mut page = open("<body><p id=p>");
    assert_eq!(title(&mut page, "var log=[],p=document.getElementById('p');p.setAttribute('onclick','this is not');p.addEventListener('click',function(){log.push('next')});document.title='set'"), "set");
    assert_eq!(errors(&page), 0);
    assert_eq!(title(&mut page, "p.dispatchEvent(new Event('click'));document.title=log.join()+p.onclick+p.getAttribute('onclick')"), "nextnullthis is not");
    assert_eq!(errors(&page), 1, "{}", page.2.report());
    // An attribute cannot leave its function.
    assert_eq!(title(&mut page, "p.setAttribute('onclick','}); log.push(\"escaped\"); (function(){');p.dispatchEvent(new Event('click'));document.title=log.join()"), "next,next");
    assert_eq!(errors(&page), 2);
    // The next text works.
    assert_eq!(title(&mut page, "p.setAttribute('onclick','log.push(\"works\")');p.dispatchEvent(new Event('click'));document.title=log.join()"), "next,next,works,next");
}

#[test]
fn a_policy_against_inline_scripts_holds_for_handler_attributes() {
    let mut page = open("<body><p id=p>");
    page.2.state.dynamic.policy.add_header("script-src 'self'");
    assert_eq!(title(&mut page, "var log=[],p=document.getElementById('p');p.onclick=function(){log.push('property')};p.setAttribute('onclick','log.push(\"text\")');p.dispatchEvent(new Event('click'));document.title=log.join()+p.getAttribute('onclick').length"), "property16");
    assert_eq!(errors(&page), 1);
    assert_eq!(title(&mut page, "var c=p.cloneNode(false);c.dispatchEvent(new Event('click'));document.title=log.join()"), "property");
}

#[test]
fn handlers_of_the_body_belong_to_the_window() {
    let mut page = open("<body>");
    assert_eq!(title(&mut page, r#"var log=[];document.body.setAttribute('onhashchange','log.push(this===window)');document.body.setAttribute('onerror','log.push(event+"/"+lineno+"/"+(typeof error))');
        window.dispatchEvent(new Event('hashchange'));window.dispatchEvent(new ErrorEvent('error',{message:'m',lineno:7}));
        document.title=log.join()+' '+(document.body.onhashchange===window.onhashchange)+' '+window.onhashchange.length+window.onerror.length"#), "true,m/7/undefined true 15");
}

#[test]
fn copied_elements_have_the_handlers_of_their_attributes() {
    let mut page = open("<body><div id=box></div><template id=t><p onclick='log.push(\"template\")'></p></template>");
    assert_eq!(title(&mut page, r#"var log=[],box=document.getElementById('box'),go=function(e){e.dispatchEvent(new Event('click'));};
        var p=document.createElement('p');p.setAttribute('onclick','log.push("copy "+(this===p))');go(p.cloneNode(false));go(p);
        box.innerHTML='<b onclick="log.push(\'markup\')">x</b>';go(box.firstChild);
        box.appendChild(document.importNode(document.getElementById('t').content,true));go(box.lastChild);
        var other=document.implementation.createHTMLDocument('x'),q=other.createElement('i');q.setAttribute('onclick','log.push("import")');go(document.importNode(q,true));
        document.title=log.join()"#), "copy false,copy true,markup,template,import");
    // An element that moves keeps the handler that it has.
    assert_eq!(title(&mut page, "log=[];var m=document.createElement('p'),t=document.createElement('template');m.setAttribute('onclick','log.push(1)');m.onclick=function(){log.push(2)};t.content.appendChild(m);box.appendChild(m);go(m);document.title=log.join()"), "2");
}

#[test]
fn replaced_handlers_are_released() {
    let mut page = open_in("<body><p id=p>", Page::new());
    assert_eq!(title(&mut page, "var n=0,p=document.getElementById('p');document.title='set'"), "set");
    let mut most = 0;
    for _ in 0..200 {
        page.2.begin_job();
        let result = title(&mut page, "for(var i=0;i<100;i++){p.setAttribute('onclick','n++;/*'+i+'*/');p.dispatchEvent(new Event('click'));}document.title='ran'");
        assert_eq!(result, "ran");
        let (owned, functions) = page.2.runtime.content_handler_counts();
        assert!(owned <= 2, "{owned}");
        most = most.max(functions);
    }
    assert_eq!(title(&mut page, "document.title=n"), "20000");
    assert!(most < 6000, "{most}");
}

#[test]
fn a_running_handler_survives_its_own_removal() {
    let mut page = open("<body><p id=p><b id=b>");
    assert_eq!(title(&mut page, r#"var log=[],p=document.getElementById('p'),b=document.getElementById('b');
        p.setAttribute('onclick','var kept={v:"alive"};p.removeAttribute("onclick");for(var i=0;i<60;i++){b.setAttribute("onclick","log.length;"+i);b.dispatchEvent(new Event("click"));}log.push(kept.v,p.onclick);');
        p.dispatchEvent(new Event('click'));p.dispatchEvent(new Event('click'));document.title=log.join()+log.length"#), "alive,2");
}

#[test]
fn an_animation_hears_its_handler_attributes() {
    let mut page = open("<body><svg><rect><animate id=a attributeName=x dur=1s></animate></rect></svg>");
    assert_eq!(title(&mut page, "var a=document.getElementById('a');a.setAttribute('onbegin','return 5');document.title=[typeof a.onbegin,a.onbegin(),a.onend].join()"), "function,5,");
}

#[test]
fn the_form_attribute_moves_a_control_to_another_form() {
    let mut page = open("<body><form id=f><input id=a name=a></form><form id=g></form><p id=h></p><input id=r type=radio name=x form=g checked><input id=s type=radio name=x checked>");
    assert_eq!(title(&mut page, r#"var ids=['f','g','h'],get=function(id){return document.getElementById(id);},a=get('a'),out=[],form=function(){out.push(a.form?a.form.id:'none');};
        form();a.setAttribute('form','g');form();a.setAttribute('form','missing');form();a.setAttribute('form','h');form();a.setAttribute('form','');form();a.removeAttribute('form');form();
        a.setAttribute('form','late');form();get('h').id='late';form();get('g').id='late';form();get('late').id='x';form();document.title=out.join()"#),
        "f,g,none,none,none,f,none,none,late,none");
    // A radio button that enters a group clears the others.
    assert_eq!(title(&mut page, "get('r').removeAttribute('form');document.title=[get('r').checked,get('s').checked].join()"), "true,false");
}

#[test]
fn an_input_changes_between_all_types() {
    let types = ["text", "password", "email", "url", "search", "tel", "hidden", "checkbox", "radio", "submit", "reset", "button", "image", "file", "date", "number", "range", "color", "time", "wrong"];
    for from in types {
        let mut page = open(&format!("<body><form id=f><input id=i type={from} name=n></form>"));
        for to in types {
            let result = title(&mut page, &format!("var i=document.getElementById('i');i.setAttribute('type','{from}');i.setAttribute('type','{to}');document.title=[i.type,i.getAttribute('type'),i.form.id,i.name].join()"));
            let kind = if to == "wrong" { "text" } else { to };
            assert_eq!(result, format!("{kind},{to},f,n"), "from {from}");
        }
    }
}

#[test]
fn a_new_type_keeps_or_moves_the_value_as_the_modes_say() {
    let mut page = open("<body><input id=p type=file value=x><input id=i value=first>");
    assert_eq!(title(&mut page, "document.title='['+document.getElementById('p').value+']'"), "[]");
    assert_eq!(title(&mut page, r#"var i=document.getElementById('i'),out=[],show=function(){out.push(i.value+'/'+i.getAttribute('value'));};
        i.value='typed';i.setAttribute('type','submit');show();i.value='56';show();i.setAttribute('type','number');show();
        i.setAttribute('value','12');show();i.setAttribute('type','text');show();i.value='34';i.setAttribute('type','number');show();
        i.setAttribute('type','file');show();document.title=out.join()"#), "typed/typed,56/56,56/56,12/12,12/12,34/12,/12");
}

#[test]
fn names_that_a_frame_a_pragma_or_a_sheet_reads_are_only_data_later() {
    let mut page = open("<head><meta id=m http-equiv=refresh content='9000;url=/later'><style id=s>p{color:red}</style></head><body><iframe id=f></iframe><p id=p>");
    assert_eq!(title(&mut page, r#"var get=function(id){return document.getElementById(id);},f=get('f'),m=get('m'),w=f.contentWindow;f.setAttribute('src','/other');f.setAttribute('sandbox','');f.setAttribute('srcdoc','<p>x');f.setAttribute('name','n');
        m.setAttribute('content','0;url=/now');m.setAttribute('http-equiv','content-security-policy');get('s').setAttribute('media','(unknown: x)');
        document.title=[f.contentWindow===w,f.getAttribute('src'),f.getAttribute('srcdoc'),m.content,get('s').getAttribute('media')].join()"#), "true,/other,<p>x,0;url=/now,(unknown: x)");
    assert_eq!(errors(&page), 0, "{}", page.2.report());
}

#[test]
fn an_element_with_any_attribute_goes_into_the_page() {
    // A player cannot move, and these do not go into the page from a script yet.
    let left = ["audio", "base", "embed", "fieldset", "iframe", "legend", "meta", "object", "option", "select", "source", "title", "video"];
    for tag in ELEMENTS.split(' ').filter(|tag| !left.contains(tag)) {
        for names in NAMES.split(' ').collect::<Vec<_>>().chunks(100) {
            let mut page = open("<body>");
            let names = names.iter().map(|name| format!("'{name}'")).collect::<Vec<_>>().join(",");
            if !title(&mut page, &format!("document.body.appendChild(document.createElement('{tag}'));document.title='ok'")).starts_with("ok") { continue; }
            assert_eq!(title(&mut page, &format!("[{names}].forEach(function(name){{var e=document.createElement('{tag}');e.setAttribute(name,'1');document.body.appendChild(e);document.body.insertBefore(e,document.body.firstChild);
                if(e.getAttribute(name)!=='1')throw name;document.body.removeChild(e);}});document.title='ok'")), "ok", "{tag}");
        }
    }
}

#[test]
fn a_control_with_a_form_attribute_finds_its_form_when_the_tree_changes() {
    let mut page = open("<body><form id=f></form><div id=d></div>");
    assert_eq!(title(&mut page, r#"var get=function(id){return document.getElementById(id);},d=get('d'),out=[],a=['input','button','textarea'].map(function(tag){var e=document.createElement(tag);e.setAttribute('form','f');d.appendChild(e);return e;}),
        show=function(){out.push(a.map(function(e){return e.form?e.form.id+(e.form===get('f')?'':'?'):'-';}).join(''));};
        show();var f=get('f');f.remove();show();document.body.appendChild(f);show();
        var g=document.createElement('p');g.id='f';document.body.insertBefore(g,d);show();g.remove();show();
        d.remove();show();document.body.insertBefore(d,f);show();document.title=out.join()"#), "fff,---,fff,---,fff,---,fff");
    assert_eq!(title(&mut page, r#"d.innerHTML='<input form=f id=n><select form=f id=s><option>1</select>';document.title=[get('n').form===f,get('s').form===f].join()"#), "true,true");
}

#[test]
fn elements_of_drawings_and_formulas_have_handlers() {
    let mut page = open("<body><svg id=s><rect id=r onclick='log.push(5)'></rect></svg><math id=m></math><p id=p onmousedown='log.push(6)'>");
    assert_eq!(title(&mut page, r#"var log=[],get=function(id){return document.getElementById(id);},go=function(e,type){e.dispatchEvent(new Event(type,{bubbles:true}));};
        get('s').setAttribute('onclick','log.push("svg")');get('m').setAttribute('onclick','log.push("math")');go(get('r'),'click');go(get('m'),'click');go(get('p'),'mousedown');go(get('r').cloneNode(false),'click');
        document.title=log.join()"#), "5,svg,math,6,5");
}

#[test]
fn an_input_changes_its_type_before_it_goes_into_the_page() {
    let mut page = open("<body>");
    assert_eq!(title(&mut page, r#"var out=[];['number','range','color','date','submit','button','file','checkbox','hidden','search'].forEach(function(kind){
        var e=document.createElement('input');e.type=kind;e.setAttribute('value','12');if(e.form!==null)throw kind;e.type='password';var before=e.type+e.value;document.body.appendChild(e);if(before!==e.type+e.value)throw kind;out.push(e.value);e.remove();});
        document.title=out.join()"#), "12,12,12,12,12,12,12,12,12,12");
}
