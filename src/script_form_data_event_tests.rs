//! Native FormDataEvent constructor, reference ownership, and refusal.
use super::*;

fn fixture(source: &str) -> (Document, Forms, Page) {
    let mut document = crate::html::parse("<html><body><form id=owner></form></body></html>");
    document.scripting_enabled = true;
    let mut forms = Forms::new(&document);
    let mut page = Page::new();
    let location = crate::navigation::address(
        "https://form-data-event.test/source", &crate::navigation::Location::home(),
    ).unwrap();
    page.set_location(&location);
    let outcome = page.start(&mut document, &mut forms, &[Script {
        node: 0,
        label: "Original FormDataEvent".into(),
        source: source.into(),
    }]);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    (document, forms, page)
}

#[test]
fn form_data_event_preserves_native_identity_and_constructor_order() {
    fixture(r#"
var C=FormDataEvent,P=C.prototype,form=document.getElementById('owner');
var data=new FormData(),order='',calls=0;
form.addEventListener('probe',function(e){
  calls++;if(e!==event||e.formData!==data||e.isTrusted)throw 'dispatch identity';
  e.formData.append('listener','yes');
});
var type={toString:function(){order+='t';return 'probe';}};
var event=new C(type,{
  get bubbles(){order+='b';return true;},
  get cancelable(){order+='c';return true;},
  get composed(){order+='o';return true;},
  get formData(){order+='f';return data;}
});
var attr=Object.getOwnPropertyDescriptor(P,'formData');
if(C.length!==2||Object.getPrototypeOf(C)!==Event||Object.getPrototypeOf(P)!==Event.prototype
  ||!(event instanceof C)||!(event instanceof Event)||event.constructor!==C
  ||Object.prototype.toString.call(event)!=='[object FormDataEvent]'
  ||typeof attr.get!=='function'||attr.set!==undefined||!attr.enumerable||!attr.configurable
  ||Object.hasOwn(event,'formData'))throw 'canonical API';
if(order!=='tbcof'||event.formData!==data||event.target!==null||calls!==0
  ||!event.bubbles||!event.cancelable||!event.composed||event.isTrusted)throw 'native defaults or order';
event.formData=null;if(event.formData!==data)throw 'readonly identity';
if(!form.dispatchEvent(event)||calls!==1||event.target!==form||data.get('listener')!=='yes')
  throw 'synthetic dispatch is separate';
event.initEvent('again');if(event.type!=='again'||event.formData!==data)throw 'retained payload';
"#);
}

#[test]
fn form_data_event_rejects_missing_and_forged_payloads_without_allocating_events() {
    let (_, _, page) = fixture(r#"
var C=FormDataEvent,data=new FormData(),reads=0;
function rejects(operation){
  var denied=false;try{operation();}catch(e){denied=e.name==='TypeError';}
  if(!denied)throw 'expected TypeError';
}
rejects(function(){C('plain',{formData:data});});
rejects(function(){new C({toString:function(){reads++;return 'arity';}});});
if(reads!==0)throw 'required arity before conversion';
var marker={};
try{new C('x',{get bubbles(){throw marker;},get formData(){reads++;return data;}});throw 'getter ignored';}
catch(e){if(e!==marker)throw e;}
if(reads!==0)throw 'abrupt getter order';
for(var init of [undefined,null,{},1,{formData:undefined},{formData:null},
                 {formData:Object.create(FormData.prototype)},{formData:data.entries()}]){
  rejects(function(){new C('x',init);});
}
var get=Object.getOwnPropertyDescriptor(C.prototype,'formData').get;
var base=new Event('fake');
rejects(function(){get.call(base);});rejects(function(){get.call({});});
if(new C('ready',{formData:data}).formData!==data)throw 'valid retry';
"#);
    assert_eq!(page.state.created_events.len(), 2);
}

#[test]
fn form_data_event_uses_the_constructor_window_and_preserves_cross_realm_payload() {
    fixture(r#"
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);
var w=frame.contentWindow,C=w.FormDataEvent,data=new FormData();
var event=new C('cross',{formData:data});
if(C===FormDataEvent||Object.getPrototypeOf(C)!==w.Event
  ||Object.getPrototypeOf(event)!==C.prototype||!(event instanceof w.Event)
  ||event instanceof FormDataEvent||event.formData!==data)throw 'constructor window retention';
var other=new w.FormData();
if(new FormDataEvent('main',{formData:other}).formData!==other)throw 'same-origin foreign payload';
"#);
}

#[test]
fn form_data_event_storage_refusal_preserves_event_records_and_recovers() {
    let (mut document, mut forms, mut page) = fixture(
        "var C=FormDataEvent,data=new FormData();data.append('key','retained');",
    );
    page.begin_job();
    let retained = page.state.retained;
    let capacity = page.state.retained_limit;
    let next = page.state.next_event;
    let count = page.state.created_events.len();
    page.state.retained_limit = retained;
    let error = page.runtime.execute("new C('refused',{formData:data});", &mut Bridge {
        doc: &mut document,
        forms: &mut forms,
        state: &mut page.state,
    }).unwrap_err();
    assert!(error.contains("retained") || error.contains("storage"), "{error}");
    assert_eq!(page.state.retained, retained);
    assert_eq!(page.state.next_event, next);
    assert_eq!(page.state.created_events.len(), count);

    page.state.retained_limit = capacity;
    let outcome = page.console_eval(&mut document, &mut forms,
        "var event=new C('ready',{formData:data});data=null;\
         if(event.formData.get('key')!=='retained')throw 'recovery identity';");
    assert_eq!(outcome.errors, 0, "{}", page.report());
    assert_eq!(page.state.created_events.len(), count + 1);
}
