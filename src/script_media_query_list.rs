//! Document-owned CSSOM media-query readback for the supported CSS grammar.
//! https://drafts.csswg.org/cssom-view/#dom-window-matchmedia
use super::*;
use super::script_interface_tables::{Act, Behavior, ChildDocuments, Handles};
use crate::interface_description::{Exposure, Interface, LiveProperties, Member, Parent, Type};
use crate::javascript::{MEDIA_QUERY_LIST, MEDIA_QUERY_MATCHES, MEDIA_QUERY_MEDIA};

const BASE: u32 = 0x8b00_0000;
const END: u32 = 0x8c00_0000;

/// A list that a script has made.
pub(super) struct Query {
    pub(super) text: String,
    /// Whether it matched when changes were reported the last time.
    pub(super) matched: bool,
}

pub(super) fn handle(index: usize) -> Option<u32> { BASE.checked_add(u32::try_from(index).ok()?).filter(|&handle| handle < END) }

const fn behavior(act: Act) -> Behavior { Behavior { child_documents: ChildDocuments::Refused, check: |_, _, _| Ok(()), act } }

/// The handler of the lists. Their other members are bound by name.
pub(super) static INTERFACE: Interface<Handles> = Interface {
    name: MEDIA_QUERY_LIST,
    parent: Parent::Named("EventTarget"),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |bridge, object| bridge.media_query_index(object).is_some(),
    constructor: None,
    mixins: &[],
    members: &[Member::attribute("onchange", Type::Nullable(&Type::CallbackFunction),
        behavior(Act::Native(|bridge, object, _| bridge.media_query_handler(object))),
        behavior(Act::Native(|bridge, object, args| bridge.set_media_query_handler(object, &args[0])))).converts_itself()],
    live: LiveProperties::NONE,
};

impl Bridge<'_> {
    fn media_query_handler(&mut self, object: u32) -> Result<Value, String> {
        self.state.work(self.state.listeners.len())?;
        Ok(self.state.listeners.iter().find(|listener| listener.target == object && listener.property && listener.event == "change")
            .map_or(Value::Null, |listener| listener.callback.clone()))
    }

    fn set_media_query_handler(&mut self, object: u32, value: &Value) -> Result<Value, String> {
        match value {
            Value::Function(_) => self.state.add_listener(object, "change", value.clone(), true, ListenerOptions::default())?,
            _ => self.state.retain_listeners(|listener| !(listener.target == object && listener.property && listener.event == "change"))?,
        }
        Ok(Value::Undefined)
    }

    fn media_query_index(&self, handle: u32) -> Option<usize> {
        let index = handle.checked_sub(BASE).filter(|_| handle < END)? as usize;
        (index < self.state.media_queries.len()).then_some(index)
    }

    pub(super) fn media_query_owner(&self, handle: u32) -> Option<u32> {
        self.media_query_index(handle).map(|_| WINDOW)
    }

    pub(super) fn create_media_query(&mut self, args: &[Value]) -> Result<Value, String> {
        let query = &*self.css_argument(args, "matchMedia requires a CSS media query string.")?;
        if self.event_target_count_refused(1) {
            return Err("MediaQueryList target allowance exceeded.".into());
        }
        let index = u32::try_from(self.state.media_queries.len()).map_err(|_| "MediaQueryList identity overflow.")?;
        let handle = BASE.checked_add(index).filter(|&handle| handle < END).ok_or("MediaQueryList identity overflow.")?;
        self.state.work(query.len().saturating_add(1))?;
        self.state.copies(query.len().saturating_mul(3))?;
        if query.len() > self.state.limits.host.string_bytes { return Err("Media query exceeds the host string bound.".into()); }
        let serialized = crate::css::serialize_media_query_list(query);
        if serialized.len() > self.state.limits.host.string_bytes { return Err("Serialized media query exceeds the host string bound.".into()); }
        let payload=serialized.capacity();
        let available=self.state.retained_limit.saturating_sub(self.state.retained).checked_sub(payload).ok_or("MediaQueryList retained payload allowance exhausted.")?;
        let (replacement,added)=retained_storage::grow(&self.state.media_queries,1,available)?;
        if let Some(mut queries)=replacement {
            self.state.copies(self.state.media_queries.len()*size_of::<Query>())?;
            queries.append(&mut self.state.media_queries);self.state.media_queries=queries;
        }
        let matched = crate::css::media_query_list_matches(&serialized, self.doc.media_environment);
        self.state.media_queries.push(Query { text: serialized, matched });
        self.state.retained+=payload+added;
        Ok(Value::Host(handle))
    }

    pub(super) fn media_query_get(&mut self, object: u32, method: &str) -> Result<Value, String> {
        let index = self.media_query_index(object).ok_or("MediaQueryList requires a genuine receiver.")?;
        let len = self.state.media_queries[index].text.len();
        self.state.work(len.saturating_add(1))?;
        match method {
            MEDIA_QUERY_MEDIA => {
                self.state.copies(len)?;
                Ok(Value::String(self.state.media_queries[index].text.clone()))
            }
            MEDIA_QUERY_MATCHES => Ok(Value::Bool(crate::css::media_query_list_matches(
                &self.state.media_queries[index].text, self.doc.media_environment,
            ))),
            _ => Err(format!("{MEDIA_QUERY_LIST} operation is unavailable.")),
        }
    }

    pub(super) fn validate_media_query_listener(&self, object: u32, args: &[Value]) -> Result<(), (&'static str, String)> {
        if self.media_query_index(object).is_none() {
            return Err(("TypeError", "MediaQueryList requires a genuine receiver.".into()));
        }
        match args.first() {
            Some(Value::Null | Value::Undefined | Value::Object(_) | Value::Function(_) | Value::Host(_)) => Ok(()),
            _ => Err(("TypeError", "MediaQueryList listeners require an EventListener object or null.".into())),
        }
    }

    pub(super) fn media_query_listener(&mut self, object: u32, method: &str, args: &[Value]) -> Result<Value, String> {
        self.validate_media_query_listener(object, args).map_err(|(_, message)| message)?;
        // The legacy spellings share the ordinary change listener record,
        // including capture=false, duplicate identity and callback delivery.
        let method = if method == MEDIA_QUERY_ADD_LISTENER { "addEventListener" } else { "removeEventListener" };
        self.event_listener(object, method, &[Value::String("change".into()), args[0].clone()], None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legacy_fixture(source: &str) {
        let mut doc = crate::html::parse("<html><body>Original listener fixture</body></html>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        let result = page.start(&mut doc, &mut forms, &[Script {
            node: 0, label: "original legacy media listener fixture".into(), source: source.into(),
        }]);
        assert_eq!(result.errors, 0, "{}", page.report());
    }

    #[test]
    fn media_query_legacy_listener_registry_interoperability() {
        legacy_fixture(r#"
var list=matchMedia('all'), other=matchMedia('all'), trace='', original=new Event('change');
function callback(e){if(e!==original||this!==list||e.target!==list||e.currentTarget!==list)throw 'delivery';trace+='N';}
function capture(e){if(e!==original)throw 'original event';trace+='C';}
if(list.addListener(callback)!==undefined)throw 'return';
list.addEventListener('change',callback);
list.addListener(callback);
list.addEventListener('change',capture,true);
other.addListener(function(){throw 'other target';});
list.dispatchEvent(original);if(trace!=='CN')throw 'capture and deduplication';
trace='';list.removeEventListener('change',callback);list.dispatchEvent(original);
if(trace!=='C')throw 'remove standard spelling';
trace='';list.addEventListener('change',callback);list.removeListener(callback);list.dispatchEvent(original);
if(trace!=='C')throw 'remove legacy spelling';
trace='';list.addEventListener('change',callback,true);list.removeListener(callback);list.dispatchEvent(original);
if(trace!=='CN')throw 'capture registration preserved';
list.removeEventListener('change',callback,true);list.removeEventListener('change',capture,true);
trace='';list.dispatchEvent(original);if(trace!=='')throw 'final removal';
document.title='legacy registry delivered';
"#);
    }

    #[test]
    fn media_query_legacy_listener_callback_and_receiver_contract() {
        legacy_fixture(r#"
var list=matchMedia('all'), add=MediaQueryList.prototype.addListener, remove=MediaQueryList.prototype.removeListener;
for(var name of ['addListener','removeListener']){var d=Object.getOwnPropertyDescriptor(MediaQueryList.prototype,name), f=d.value;
if(!d.enumerable||!d.writable||!d.configurable||f.length!==1||f.name!==name||Object.hasOwn(list,name))throw 'canonical descriptor';}
if(add===remove||add!==list.addListener)throw 'canonical identity';
for(var value of [null,undefined]){list.addListener(value);list.removeListener(value);}
var invalid=0;
for(var run of [function(){add.call({});},function(){add.call({matches:true},null);},function(){remove.call(new EventTarget(),null);},function(){list.addListener();},function(){list.removeListener();},function(){list.addListener(1);},function(){list.removeListener('x');},function(){new add(null);}]){
try{run();}catch(e){if(e instanceof TypeError){invalid++;continue;}throw e;}}
if(invalid!==8)throw 'required callback or receiver';
var count=0, listener={handleEvent:function(e){if(this!==listener||e.type!=='change')throw 'callback interface';count++;}};
list.addListener(listener);list.dispatchEvent(new Event('change'));list.removeListener(listener);
list.dispatchEvent(new Event('change'));if(count!==1)throw 'object callback identity';
"#);
    }

    #[test]
    fn media_query_legacy_listener_once_signal_and_mutation() {
        legacy_fixture(r#"
var list=matchMedia('all'), count=0, controller=new AbortController();
function once(e){count++;}list.addEventListener('change',once,{once:true});list.addListener(once);
list.dispatchEvent(new Event('change'));list.dispatchEvent(new Event('change'));if(count!==1)throw 'once deduplication';
function aborted(e){throw 'aborted';}list.addEventListener('change',aborted,{signal:controller.signal});list.addListener(aborted);controller.abort();list.dispatchEvent(new Event('change'));
var order='';function removed(e){throw 'removed during dispatch';}function first(e){order+='first';list.removeListener(removed);}
list.addListener(first);list.addListener(removed);list.dispatchEvent(new Event('change'));
if(order!=='first')throw 'live removal';list.removeListener(first);
"#);
    }

    #[test]
    fn media_query_list_uses_the_current_document_viewport_and_palette() {
        let mut doc = crate::html::parse("<html><body><main>Original media fixture</main></body></html>");
        doc.scripting_enabled = true;
        doc.media_environment = Some(crate::css::MediaEnvironment::desktop_viewport(1000, 600, 1.0));
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        let result = page.start(&mut doc, &mut forms, &[Script {
            node: 0, label: "original MediaQueryList fixture".into(), source: r#"
var reads=0, wide=window.matchMedia({toString(){reads++;return ' SCREEN and ( MIN-WIDTH : 900PX ) ';}});
var second=matchMedia(wide.media), colors=matchMedia('(forced-colors: active)');
if(reads!==1||wide===second||!(wide instanceof MediaQueryList)||!(wide instanceof EventTarget)||
   Object.getPrototypeOf(wide)!==MediaQueryList.prototype||wide.media!=='screen and (min-width: 900px)'||
   !wide.matches||!second.matches||colors.matches||!matchMedia('(forced-colors: none)').matches||
   matchMedia('(forced-colors)').matches)throw 'native media query result';
if(!matchMedia('').matches||matchMedia('').media!==''||matchMedia('only, screen').media!=='not all, screen'||
   !matchMedia('only, screen').matches||matchMedia('(width: invalid)').matches||
   matchMedia('(width: invalid)').media!=='not all')throw 'valid alternatives or invalid syntax';
var palette=matchMedia(' ( PREFERS-COLOR-SCHEME: LIGHT ) and (min-width: 60rem) ');
if(!palette.matches||palette.media!=='(prefers-color-scheme: light) and (min-width: 60rem)'||
   matchMedia('(prefers-color-scheme: dark)').matches||
   matchMedia('(prefers-color-scheme: sepia)').media!=='not all')throw 'web default color preference';
var getter=Object.getOwnPropertyDescriptor(MediaQueryList.prototype,'matches'), refused=0;
if(getter.set!==undefined||getter.get.call(wide)!==true||Object.hasOwn(wide,'matches'))throw 'readonly prototype';
for(var run of [function(){window.matchMedia();},function(){window.matchMedia(Symbol());},
   function(){window.matchMedia.call({},'all');},function(){getter.get.call({});},function(){new MediaQueryList();}]){
   try{run();}catch(error){if(error.name==='TypeError'){refused++;continue;}throw error;}
}
if(refused!==5)throw 'invalid receiver';
"#.into(),
        }]);
        assert_eq!(result.errors, 0, "{}", page.report());
        doc.media_environment = Some(crate::css::MediaEnvironment::desktop_viewport(1000, 600, 1.25));
        let result = page.console_eval(&mut doc, &mut forms, r#"
if(wide.matches||second.matches||palette.matches||!matchMedia('(width: 800px)').matches||
   colors.matches||wide.media!=='screen and (min-width: 900px)')throw 'live zoomed CSS viewport';
document.title='media query fixture verified';
"#);
        assert_eq!(result.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "media query fixture verified");
    }
}
