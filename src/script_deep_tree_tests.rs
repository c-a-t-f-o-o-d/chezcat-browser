//! Scripts read, copy and change trees of any depth.
use super::*;

const LEVELS: usize = 5_000;

/// Run a script on a small native stack, in a page with `LEVELS` nested
/// elements around the element `inner`.
fn run(source: &'static str) { run_with(source, |_, _, _| {}); }

fn run_with(source: &'static str, then: impl FnOnce(&mut Document, &mut Forms, &mut Page) + Send + 'static) {
    std::thread::Builder::new().stack_size(1024 * 1024).spawn(move || {
        let markup = format!("<!doctype html><body><div id=top>{}<i id=inner class=c>x</i>{}</div><p id=other></p></body>", "<div>".repeat(LEVELS - 1), "</div>".repeat(LEVELS - 1));
        let mut doc = crate::html::parse(&markup);
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::new();
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        let source = format!("(function(){{var LEVELS={LEVELS},top=document.getElementById('top'),inner=document.getElementById('inner'),other=document.getElementById('other');\
            function is(a,b,what){{if(a!==b)throw new Error(what+': '+String(a).slice(0,80)+' is not '+String(b).slice(0,80));}}\
            var tree=top.outerHTML,b='<b>'.repeat(LEVELS)+'z'+'</b>'.repeat(LEVELS),d='<div>'.repeat(LEVELS)+'</div>'.repeat(LEVELS);\n{source}\n}})();");
        assert_eq!(page.console_eval(&mut doc, &mut forms, &source).errors, 0, "{}", page.report());
        then(&mut doc, &mut forms, &mut page);
    }).unwrap().join().unwrap();
}

#[test]
fn reading_a_deep_tree() {
    run("is(tree,'<div id=\"top\">'+'<div>'.repeat(LEVELS-1)+'<i id=\"inner\" class=\"c\">x</i>'+'</div>'.repeat(LEVELS),'markup');is(top.textContent,'x','text');\
        is(document.querySelector('#top .c'),inner,'selector');is(inner.closest('#top'),top,'closest');is(top.contains(inner),true,'contains');\
        is(top.compareDocumentPosition(inner)&16,16,'position');is(top.getElementsByTagName('div').length,LEVELS-1,'collection');\
        is(inner.getRootNode(),document,'root');is(top.isEqualNode(top.cloneNode(true)),true,'equal');\
        var range=document.createRange();range.selectNodeContents(top);is(range.toString(),'x','range');");
}

#[test]
fn copying_a_deep_tree() {
    run("var copy=top.cloneNode(true);is(copy.outerHTML,tree,'clone');other.appendChild(copy);is(other.innerHTML,tree,'clone in the page');\
        var foreign=document.implementation.createHTMLDocument('');var taken=foreign.importNode(top,true);is(taken.outerHTML,tree,'import');\
        var back=document.importNode(taken,true);other.replaceChildren(back);is(other.innerHTML,tree,'import back');");
    run("var whole=document.cloneNode(true);is(whole.getElementById('top').outerHTML,tree,'copy of the document');");
}

#[test]
fn changing_a_deep_tree() {
    run("other.appendChild(top);is(other.innerHTML,tree,'move');document.body.insertBefore(top,other);is(document.body.firstChild.outerHTML,tree,'move back');\
        var fragment=document.createDocumentFragment();fragment.appendChild(top);is(inner.getRootNode(),fragment,'fragment');other.appendChild(fragment);is(other.innerHTML,tree,'splice');\
        document.body.replaceChild(top,other);is(document.body.innerHTML,tree,'replace');\
        function refused(what,action){var name='';try{action();}catch(error){name=error.name;}is(name,'HierarchyRequestError',what);is(document.body.innerHTML,tree,what);}\
        refused('cycle',function(){inner.appendChild(top);});refused('cycle of a move',function(){inner.moveBefore(top,null);});\
        inner.insertAdjacentText('beforeend','y');is(top.textContent,'xy','adjacent text');\
        inner.insertAdjacentElement('afterend',document.createElement('b'));is(inner.nextSibling.nodeName,'B','adjacent element');\
        top.normalize();is(inner.childNodes.length,1,'normalize');top.remove();is(inner.isConnected,false,'remove');");
}

#[test]
fn markup_for_and_in_a_deep_tree() {
    run("inner.innerHTML=b;is(inner.innerHTML,b,'innerHTML');inner.innerHTML='';is(top.textContent,'','emptied');\
        var template=document.createElement('template');template.innerHTML=b;is(template.innerHTML,b,'template');\
        inner.appendChild(template.content);is(inner.innerHTML,b,'template content');\
        var parsed=new DOMParser().parseFromString(b,'text/html');is(parsed.body.innerHTML,b,'parser');\
        is(new XMLSerializer().serializeToString(parsed.body.firstChild).split('<b').length,LEVELS+1,'serializer');");
}

#[test]
fn controls_in_a_deep_tree_find_their_form_and_fieldset() {
    run("var form=document.createElement('form'),set=document.createElement('fieldset'),input=document.createElement('input'),button=document.createElement('button');\
        document.body.appendChild(form);form.appendChild(set);set.appendChild(top);inner.appendChild(input);is(input.form,form,'form of an input');\
        button.appendChild(document.createTextNode('Go'));inner.appendChild(button);is(button.form,form,'form of a button');\
        set.disabled=true;is(input.matches(':disabled'),true,'disabled');\
        document.body.appendChild(top);is(input.form,null,'form after the move');is(input.matches(':disabled'),false,'enabled');");
}

#[test]
fn a_script_builds_a_deep_tree_level_by_level() {
    // Every step looks at all ancestors, so this tree is smaller.
    run("LEVELS=1000;d='<div>'.repeat(LEVELS)+'</div>'.repeat(LEVELS);var tail=other,i,next;for(i=0;i<LEVELS;i++){next=document.createElement('div');tail.appendChild(next);tail=next;}is(other.innerHTML,d,'appended');\
        var root=document.createElement('div');for(i=0;i<LEVELS-1;i++){next=document.createElement('div');next.appendChild(root);root=next;}is(root.outerHTML,d,'wrapped');");
}

#[test]
fn a_refused_change_of_a_deep_tree_leaves_it_as_it_was() {
    run_with("window.kept=top;window.tree=tree;", |doc, forms, page| {
        let limit = std::mem::replace(&mut page.state.node_limit, doc.nodes.len() + LEVELS / 2);
        let nodes = doc.nodes.len();
        for change in ["kept.cloneNode(true)", "document.importNode(kept,true)", "kept.innerHTML=tree"] {
            assert_eq!(page.console_eval(doc, forms, change).errors, 1, "{change}");
            assert!(page.report().contains("node limit"), "{change}: {}", page.report());
            assert_eq!(doc.nodes.len(), nodes, "{change}");
            assert_eq!(page.console_eval(doc, forms, "if(kept.outerHTML!==tree)throw 'changed';").errors, 0, "{change}: {}", page.report());
        }
        page.state.node_limit = limit;
        assert_eq!(page.console_eval(doc, forms, "if(kept.cloneNode(true).outerHTML!==tree)throw 'copy';").errors, 0, "{}", page.report());
    });
}
