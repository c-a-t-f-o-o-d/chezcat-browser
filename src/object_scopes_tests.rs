use crate::forms::Forms;
use crate::loader::Script;
use crate::scripting::Page;

/// Run a script in a page. It throws when something is wrong.
fn run(markup: &str, source: &str) -> (crate::html::Document, Forms, Page) {
    let mut doc = crate::html::parse(markup);
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    let helper = "function is(a,b,what){if(!Object.is(a,b))throw new Error(what+': '+String(a)+' is not '+String(b))}\
        function fails(run,name,what){try{run()}catch(error){is(error.name,name,what);return}throw new Error(what+' did not fail')}\n";
    let outcome = page.start(&mut doc, &mut forms, &[Script { node: 0, source: format!("{helper}{source}\ndocument.title='done'"), label: "Scopes".into() }]);
    // Broken text of a handler is reported and does not end the script.
    assert!(outcome.errors == usize::from(source.contains("broken text")) && doc.title.starts_with("done"), "{}: {}", doc.title, page.report());
    (doc, forms, page)
}

fn check(source: &str) -> String { run("<title>t</title><body></body>", source).0.title }

#[test]
fn with_looks_names_up_in_its_object_first() {
    check(r#"
        var x='outer', own={x:'inner', f(){return this===own}, get g(){return this.x+'!'}};
        with(own){is(x,'inner','read');is(f(),true,'receiver of a call');is(g,'inner!','getter');is(typeof x,'string','typeof');is(typeof nothing,'undefined','typeof of no name')}
        is(x,'outer','the scope ends');
        with(own){x='changed';fresh=1;x+='+';var y='var',z}
        is(own.x,'changed+','assignment');is('fresh' in own,false,'a new name');is(globalThis.fresh,1,'a new global');is(globalThis.y,'var','var belongs outside');
        own.y=0;with(own){var y='property'}is(own.y,'property','var with a value finds the property');is(globalThis.y,'var','and leaves the variable');
        own.n=1;with(own){n++;--n;n**=2;is(n++,1,'update')}is(own.n,2,'updates');
        with(own){is(delete n,true,'delete');is(typeof n,'undefined','deleted')}is('n' in own,false,'gone');
        with(own){let x='let';is(x,'let','inner let');{const x='const';is(x,'const','inner const')}}
        with({a:1})with({b:2}){is(a+b,3,'nested')}
        with('text'){is(length,4,'string');is(toUpperCase(),'TEXT','method of a string')}
        with(5)is(toFixed(1),'5.0','number');
        with([1,2])is(join('-'),'1-2','array');
        with(function(a,b){})is(length,2,'function');
        fails(()=>{with(null);},'TypeError','null');fails(()=>{with(undefined);},'TypeError','undefined');
        is(eval('1;with({}){}'),undefined,'empty completion');is(eval('with({v:7})v'),7,'completion');
    "#);
}

#[test]
fn with_works_with_closures_loops_jumps_and_exceptions() {
    check(r#"
        var made,own={v:1};
        var later;with(own){made=()=>v++;function inner(){return v}later=inner}
        own.v=5;is(made(),5,'closure');is(own.v,6,'closure writes');is(later(),6,'function');
        var seen='';
        for(var i=0;i<4;i++)with({i2:i*2}){if(i===1)continue;if(i===3)break;seen+=i2}
        is(seen,'04','jumps');
        block:with({}){break block}
        function result(o){with(o){return value}}is(result({value:9}),9,'return');
        fails(()=>{with({get boom(){throw new RangeError('x')}}){boom}},'RangeError','getter that throws');
        is(typeof v,'undefined','no scope is left');
        with({k:null,list:[3,4]}){for(k of list);is(k,4,'for of');for(k in {q:1});is(k,'q','for in');[k]=[8];is(k,8,'pattern');({k}={k:9});is(k,9,'object pattern');k??=1;k&&=2;is(k,2,'logical')}
        with({e:1}){try{throw 2}catch(e){is(e,2,'catch');e=3}is(e,1,'after catch')}
        with({text:'abc',at:1}){is(text.length,3,'length');is(text.charCodeAt(at),98,'character')}
        with({arguments:4,undefined:5}){is(arguments,4,'arguments');is(undefined,5,'undefined')}
        with({p:1}){is(eval('p'),1,'direct eval');eval('p=2');is(p,2,'eval writes');eval('var q2=p');}is(globalThis.q2,2,'var of eval');
        var steps='';with({m(){steps+='m';return(...rest)=>rest.length}}){is(m()(steps+='a',2),2,'call of a result')}is(steps,'ma','order');
        with({tag(parts){return this.name+parts[0]},name:'n'}){is(tag`t`,'nt','template tag');is(tag?.(['o']),'no','optional call')}
        var many=0;with({c:0}){while(c<20000)c++;many=c}is(many,20000,'long loop');
    "#);
}

#[test]
fn unscopables_and_proxies_decide_about_names() {
    check(r#"
        var blocked='outer',own={blocked:'inner',open:'open',[Symbol.unscopables]:{blocked:true,open:false}};
        with(own){is(blocked,'outer','hidden');is(open,'open','not hidden');blocked='changed'}
        is(own.blocked,'inner','not written');is(blocked,'changed','written outside');
        own[Symbol.unscopables]=1;with(own)is(blocked,'inner','no object');
        var values='outer values';with([]){is(values,'outer values','names of arrays');is(typeof push,'function','old method')}
        var list=Array.prototype[Symbol.unscopables];
        is(Object.getPrototypeOf(list),null,'no prototype');
        is(Object.keys(list).join(),'at,copyWithin,entries,fill,find,findIndex,findLast,findLastIndex,flat,flatMap,includes,keys,toReversed,toSorted,toSpliced,values','names');
        var d=Object.getOwnPropertyDescriptor(Array.prototype,Symbol.unscopables);is([d.writable,d.enumerable,d.configurable].join(),'false,false,true','attributes');
        var log=[],target={p:1};
        var proxy=new Proxy(target,{has(t,k){log.push('has '+String(k));return k in t},get(t,k){log.push('get '+String(k));return t[k]},
            set(t,k,v){log.push('set '+String(k));t[k]=v;return true},getOwnPropertyDescriptor(t,k){log.push('own '+String(k));return Object.getOwnPropertyDescriptor(t,k)},
            defineProperty(t,k,v){log.push('define '+String(k));return Reflect.defineProperty(t,k,v)},deleteProperty(t,k){log.push('delete '+String(k));return delete t[k]}});
        function took(run){log.length=0;run();return log.filter(entry=>!/log|proxy/.test(entry)).join()}
        is(took(()=>{with(proxy)p}),'has p,get Symbol(Symbol.unscopables),has p,get p','read');
        is(took(()=>{with(proxy)p=2}).startsWith('has p,get Symbol(Symbol.unscopables),has p,set p'),true,'write');
        is(took(()=>{with(proxy)typeof p}),'has p,get Symbol(Symbol.unscopables),has p,get p','typeof');
        is(took(()=>{with(proxy)delete p}),'has p,get Symbol(Symbol.unscopables),delete p','delete');
        function outside(){return this===undefined||this===globalThis}
        is(took(()=>{with(proxy)is(outside(),true,'plain call')}),'has is,has outside','calls ask once');
        fails(()=>{with(proxy)nowhere()},'ReferenceError','missing function');
        is(took(()=>{with(proxy)Boolean(1)}),'has Boolean','global function');
        target.m=function(){return this===proxy};
        is(took(()=>{with(proxy)m()}),'has m,get Symbol(Symbol.unscopables),has m,get m','method call');
        // A name that disappears between the question and the read.
        var env={here:1};with(env){is((delete env.here,typeof here),'undefined','gone');}
        var late={get[Symbol.unscopables](){delete late.y1;return null},y1:1};
        with(late)is(y1,undefined,'sloppy read');
        late.y1=1;fails(()=>{with(late){(function(){'use strict';return y1})()}},'ReferenceError','strict read');
    "#);
}

#[test]
fn strict_code_refuses_with_and_declarations_need_a_block() {
    let title = check(r#"
        for(var source of ["'use strict';with({}){}","function f(){'use strict';with({}){}}","class A{m(){with({}){}}}","with({})let a=1","with({})function f(){}","with({})class C{}","with(){}","with({}"])
            fails(()=>eval(source),'SyntaxError',source);
        fails(()=>{'use strict';eval('with({}){}')},'SyntaxError','eval in strict code');
        is(new Function('o','with(o){return a}')({a:3}),3,'Function');
        async function one(o){with(o){return a}}
        function*two(o){with(o){var b=a}yield b}
        is(two({a:4}).next().value,4,'generator');
        // The arguments of these calls wait.
        with({n:1,add(a){return this.n+a},note(a){got=this.n+a}}){var three=(async p=>add(await p))(2);var got=0;var g=(function*(){note(yield 1)})();g.next();g.next(4);is(got,5,'yield in arguments');var later=(async p=>{let v=add(await p);return v})(3)}
        Promise.all([three,later]).then(list=>{document.title+=list.join()==='3,4'?' bound':' unbound'});
        one({a:5}).then(value=>{document.title+=value===5?' async':' wrong'});
    "#);
    assert_eq!(title, "done async bound");
}

#[test]
fn names_in_handlers_are_those_of_the_element_its_form_and_the_document() {
    let markup = r#"<title>t</title><body><form id=f title=form><input id=i name=field title=element onclick="out.push(title,id,this===document.getElementById('i'),method,field===this,form.id,typeof body,event.type)">
        <select id=s onchange="reset();value='b';tabIndex=3"><option>a<option>b</select><button id=b type=button onclick="title='set';local=1;var inner=2;method"></button>
        <label id=l onclick="out.push(typeof method)">x</label></form><button id=o form=f onclick="out.push(length)"></button><p id=p onclick="append('a');out.push(typeof method,typeof replaceWith)"></p>
        <div id=d onclick="getAttribute('id')==='d'&&out.push(getAttribute('id'));(()=>out.push(this.id,id))()"></div></body>"#;
    run(markup, r#"
        var out=[],get=id=>document.getElementById(id),fire=(id,type)=>get(id).dispatchEvent(new Event(type));
        fire('i','click');is(out.join(),'element,i,true,get,true,f,object,click','input');
        out=[];var resets=0;get('f').onreset=()=>{resets++};fire('s','change');is(resets,1,'method of the form');is(get('s').value,'b','property of the element');is(get('s').tabIndex,3,'and another');
        fire('b','click');is(get('b').title,'set','the element is first');is(get('f').title,'form','not the form');is(globalThis.local,1,'a new global');is(typeof inner,'undefined','var is local');
        fire('l','click');is(out.join(),'undefined','a label has no form owner');out=[];
        fire('o','click');is(out.join(),'4','form attribute');out=[];
        window.append=text=>out.push('window '+text);fire('p','click');is(out.join(),'window a,undefined,undefined','unscopables of nodes');out=[];
        fire('d','click');is(out.join(),'d,d,d','methods and closures');
        for(var name of ['onbeforeunload','onhashchange','onload'])is([name in document.body,name in get('d'),name in window].join(),'true,false,true',name);
    "#);
}

#[test]
fn handlers_of_the_window_and_written_ones_have_their_scopes() {
    let markup = "<title>t</title><body id=here title=body onhashchange=\"out.push(typeof title,typeof id,this===window)\" onclick=\"out.push(title,this===document.body)\"><form title=form><input id=i></form></body>";
    let (_, _, page) = run(markup, r#"
        var out=[];
        dispatchEvent(new Event('hashchange'));is(out.join(),'undefined,undefined,true','the window has no element');out=[];
        document.body.dispatchEvent(new Event('click'));is(out.join(),'body,true','the body has');out=[];
        var i=document.getElementById('i');
        i.setAttribute('onclick','out.push(title,method)');is(typeof i.onclick,'function','made for a script');
        // The form owner is that of the moment when the function is made.
        document.body.appendChild(i);i.dispatchEvent(new Event('click'));is(out.join(),',get','old form');out=[];
        i.setAttribute('onclick','out.push(typeof method)');i.dispatchEvent(new Event('click'));is(out.join(),'undefined','no form');out=[];
        i.onclick=function(){out.push(typeof title)};i.dispatchEvent(new Event('click'));is(out.join(),'undefined','a function keeps its own scope');out=[];
        for(var n=0;n<300;n++){i.setAttribute('onclick','out.push(id+'+n+')');i.dispatchEvent(new Event('click'))}is(out[299],'i299','many');
        i.setAttribute('onclick','}{');is(i.onclick,null,'broken text');
    "#);
    assert!(page.report().contains("Event handler attribute"), "{}", page.report());
}

#[test]
fn blocks_and_catch_restore_the_scope_around_them() {
    check(r#"
        let x='outer';var log=[];
        {let x='block';{const x='inner';is(x,'inner','inner')}is(x,'block','after inner')}
        is(x,'outer','after blocks');
        out:{let x='left';break out}is(x,'outer','after break');
        try{{let x='thrown';throw x}}catch(x){is(x,'thrown','parameter');{let x='shadow';is(x,'shadow','in catch')}is(x,'thrown','after shadow')}
        is(x,'outer','after catch');
        try{throw {a:1,get b(){log.push('b');return 2},c:[3]}}catch({a,b,c:[c],d=a+b}){is([a,b,c,d].join(),'1,2,3,3','pattern')}
        is([log.join(),typeof a,typeof b,typeof d].join(),'b,undefined,undefined,undefined','pattern is gone');
        // An error of the pattern leaves the statement, and finally still runs.
        fails(()=>{try{throw null}catch({x}){log.push('body')}finally{log.push(x)}},'TypeError','pattern error');
        fails(()=>{try{throw {get x(){throw new RangeError('getter')}}}catch({x}){log.push('body')}},'RangeError','getter error');
        is(log.join(),'b,outer','order');is(x,'outer','after pattern errors');
        fails(()=>{try{throw {}}catch({p=q,q}){}},'ReferenceError','later name');
        // The same with an object, a function that throws, and a getter.
        var own={x:'own',get y(){throw new RangeError('y')}};
        fails(()=>{with(own){let x='block';y}},'RangeError','getter of a scope');is(x,'outer','after with');
        with(own){try{y}catch(e){is(x,'own','catch in with')}try{throw 'e'}catch(x){is(x,'e','parameter first')}is(x,'own','after catch in with')}
        (function f(){for(var n=0;n<2;n++){with({n:7}){if(n===7)continue}}is(n,2,'continue leaves the scope');with(own){return}})();
        is(x,'outer','after return');
    "#);
}

#[test]
fn declarations_are_no_body_of_with() {
    check(r#"
        for(var text of ['with({})async function f(){}','with({})async function*f(){}','with({})function*f(){}','with({})class C{}','with({})const a=1','with({})let[a]=[1]'])
            fails(()=>Function(text),'SyntaxError',text);
        // Here let is a name, and the line break ends the statement.
        Function('if(false){with({})let\n{}}')();
        var found;with({let:5}){found=let}is(found,5,'a property named let');
        with({let:6})let
        fails(()=>Function('"use strict";return let'),'SyntaxError','strict let');
        fails(()=>Function('with({})let {}'),'SyntaxError','no line break');
    "#);
}
