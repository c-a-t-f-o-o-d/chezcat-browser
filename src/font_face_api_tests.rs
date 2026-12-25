//! FontFace, document.fonts and its events, with a page that has no window. The
//! tests answer the requests for fonts.
use super::super::transient_roots::COLLECT_FOR_EVERY_OBJECT;
use crate::fonts::{Book, Order};
use crate::forms::Forms;
use crate::html::Document;
use crate::scripting::Page;
use std::collections::HashMap;
use std::sync::Arc;

struct Site { doc: Document, forms: Forms, page: Page, book: Book }

/// Checks and a list of what has happened.
const HELP: &str = r#"
var log=[];function is(a,b,what){if(a!==b)throw what+': '+String(a)+' instead of '+String(b);}
function name(f){return f.family;}function list(all){return Array.from(all).map(name).join();}
function note(what){return function(e){log.push(what+(e&&e.fontfaces&&e.fontfaces.length?'('+list(e.fontfaces)+')':e&&e.name?'!'+e.name:''));};}
function hear(){['loading','loadingdone','loadingerror'].forEach(function(n){document.fonts.addEventListener(n,note(n));});}
function told(text){var all=log.join(' ');log=[];is(all,text,'log');}
function refused(f,kind,what){var e=null;try{f();}catch(x){e=x;}is(e&&e.name,kind,what);}
"#;

impl Site {
    /// Sheets are in the markup, and the text that needs fonts too.
    fn new(markup: &str) -> Self {
        let mut doc = crate::html::parse(&format!("<html><head></head><body>{markup}</body></html>"));
        doc.scripting_enabled = true;
        let mut book = Book::empty();
        let page_address = crate::navigation::Location::home();
        book.replan(crate::fonts::rules(&crate::css::sheet_faces(&doc, &HashMap::new(), None), &HashMap::new(), &page_address));
        let (mut forms, mut page) = (Forms::new(&doc), Page::new());
        page.set_page_fonts(book.page_fonts.clone());
        page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &book));
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
        let mut site = Self { doc, forms, page, book };
        site.turn();
        site.run(HELP);
        site
    }

    fn run(&mut self, source: &str) {
        let outcome = self.page.console_eval(&mut self.doc, &mut self.forms, source);
        assert_eq!(outcome.errors, 0, "{source}\n{}", self.page.report());
    }

    /// Run all tasks that are due.
    fn turn(&mut self) {
        for _ in 0..50 {
            if self.page.next_timer_deadline().is_none_or(|due| due > std::time::Instant::now()) { return; }
            if let Some(outcome) = self.page.poll_timer(&mut self.doc, &mut self.forms) { assert_eq!(outcome.errors, 0, "{}", self.page.report()); }
        }
        panic!("The page never comes to rest.");
    }

    fn orders(&mut self) -> Vec<Order> { self.page.page_fonts().take_wanted() }

    /// Answer requests. Sources that are named `bad` have no font.
    fn answer(&mut self, orders: Vec<Order>) {
        self.book.adopt(&self.page.page_fonts());
        for order in orders {
            let bytes = match &order.bytes {
                Some(bytes) => bytes.to_vec(),
                None if format!("{:?}", order.face.sources).contains("bad") => Vec::new(),
                None => crate::font::tests::fixture_font(),
            };
            match crate::font::Font::parse(&bytes) {
                Ok(font) => self.book.settle(&order, Arc::new(font)).unwrap(),
                Err(_) => self.book.page_fonts.failed(order.id),
            }
        }
        self.page.update_fonts(&self.book);
        self.page.fonts_answered();
        self.turn();
    }

    fn load(&mut self) -> usize {
        self.turn();
        let orders = self.orders();
        let count = orders.len();
        self.answer(orders);
        count
    }
}

#[test]
fn a_font_face_has_its_descriptors_and_its_first_state() {
    let mut site = Site::new("");
    site.run(r#"
is(FontFace.length,2,'length');is(FontFace.name,'FontFace','name');
var f=new FontFace('Late','url(late.ttf)');is(f instanceof FontFace,true,'instance');is(Object.prototype.toString.call(f),'[object FontFace]','tag');
is([f.family,f.style,f.weight,f.stretch,f.width,f.unicodeRange,f.display,f.status].join('|'),'Late|normal|normal|normal|normal|U+0-10FFFF|auto|unloaded','defaults');
var g=new FontFace('"Two  Words"','local("Some Font"),url("b;c.woff2") format("woff2")',{style:'italic',weight:'200 700',stretch:'75%',unicodeRange:'u+41-5a, U+30',display:'swap'});
is([g.family,g.style,g.weight,g.stretch,g.unicodeRange,g.display].join('|'),'Two  Words|italic|200 700|75%|U+41-5A, U+30|swap','given');
is(new FontFace('One Two','url(a)').family,'One Two','two words');is(new FontFace('1st','url(a)').family,'1st','no name of CSS');
is(new FontFace('a','url(a)',{weight:700}).weight,'700','number');is(new FontFace('a','url(a)',{weight:' BOLD '}).weight,'bold','keyword');
is(new FontFace('a','url(a)',{style:'oblique 10deg 20deg'}).style,'oblique 10deg 20deg','angles');is(new FontFace('a','url(a)',{width:'50%'}).stretch,'50%','width');
f.weight='bold';f.family='Other';f.style='oblique';f.stretch='condensed';f.unicodeRange='U+4??';f.display='block';
is([f.family,f.style,f.weight,f.stretch,f.unicodeRange,f.display].join('|'),'Other|oblique|bold|condensed|U+400-4FF|block','changed');
['weight','style','stretch','unicodeRange','display'].forEach(function(n){var old=f[n];refused(function(){f[n]='nonsense';},'SyntaxError',n);is(f[n],old,n+' stays');});
refused(function(){f.weight='400;color:red';},'SyntaxError','declaration');refused(function(){f.weight='400}';},'SyntaxError','brace');refused(function(){f.family='';},'SyntaxError','family');
refused(function(){FontFace('a','url(a)');},'TypeError','call');refused(function(){new FontFace('a');},'TypeError','arguments');refused(function(){new FontFace('a','url(a)',1);},'TypeError','dictionary');
refused(function(){FontFace.prototype.load.call({});},'TypeError','receiver');
"#);
    assert_eq!(site.load(), 0);
}

#[test]
fn a_font_face_has_the_measures_of_its_font() {
    let mut site = Site::new("");
    site.run(r#"
var all=['ascentOverride','descentOverride','lineGapOverride','sizeAdjust'];function values(f){return all.map(function(n){return f[n];}).join('|');}
is(values(new FontFace('a','url(a)')),'normal|normal|normal|100%','defaults');
var f=new FontFace('a','url(a)',{ascentOverride:'90%',descentOverride:' 22.50% ',lineGapOverride:'0%',sizeAdjust:'+1.0725e2%'});is(values(f),'90%|22.5%|0%|107.25%','given');
is(values(new FontFace('a','url(a)',{ascentOverride:undefined,lineGapOverride:'NORMAL',sizeAdjust:'calc(50% + 2 * 10%)'})),'normal|normal|normal|70%','keywords and calculations');
is(values(new FontFace('a','url(a)',{ascentOverride:'-0%',descentOverride:'33.3333333333%',sizeAdjust:'0%'})),'0%|33.333333%|normal|0%','digits');
all.forEach(function(n){f[n]='12%';is(f[n],'12%',n);
['nonsense','','-1%','5','5px','10% 20%','inherit','5%;color:red','5%}'].forEach(function(bad){refused(function(){f[n]=bad;},'SyntaxError',n+' '+bad);is(f[n],'12%',n+' stays');});
var wrong={};wrong[n]='-5%';is(new FontFace('a','url(a)',wrong).status,'error',n+' in the constructor');});
f.ascentOverride=f.descentOverride=f.lineGapOverride='normal';is(values(f),'normal|normal|normal|12%','normal again');refused(function(){f.sizeAdjust='normal';},'SyntaxError','size');
var order=[],watch={};['weight','width','style','stretch','unicodeRange','display','variationSettings','featureSettings'].concat(all).forEach(function(n){Object.defineProperty(watch,n,{get:function(){order.push(n);}});});
new FontFace('a','url(a)',watch);is(order.join(),'ascentOverride,descentOverride,display,featureSettings,lineGapOverride,sizeAdjust,stretch,style,unicodeRange,variationSettings,weight,width','order');
"#);
    let mut site = Site::new("<style>@font-face{font-family:One;src:url(1.ttf);ascent-override:80%;size-adjust:90%}</style>");
    site.run("var f=Array.from(document.fonts)[0];is([f.ascentOverride,f.descentOverride,f.lineGapOverride,f.sizeAdjust].join('|'),'80%|normal|normal|90%','a face of a sheet');");
    assert_eq!(site.load(), 0);
}

#[test]
fn a_font_face_has_settings_for_features_and_axes() {
    let mut site = Site::new("");
    site.run(r#"
function values(f){return f.featureSettings+'|'+f.variationSettings;}
var f=new FontFace('a','url(a)');is(values(f),'normal|normal','defaults');
f=new FontFace('a','url(a)',{featureSettings:" 'smcp' on , \"liga\" off,'smcp' 2",variationSettings:"'wght' 625.50,'XHGT' -1"});is(values(f),'"liga" 0, "smcp" 2|"XHGT" -1, "wght" 625.5','given');
f.featureSettings="'a;}!'";is(values(f),'"a;}!"|"XHGT" -1, "wght" 625.5','any printable name');
f.variationSettings="'wght' calc(2 * 100)";is(values(f),'"a;}!"|"wght" 200','calculation');
f.featureSettings='NORMAL';is(values(f),'normal|"wght" 200','each has its own');f.variationSettings='normal';is(values(f),'normal|normal','both');
var cases={featureSettings:["'smcp'",'"smcp"',["'smcp' -1","'smcp' 1.5"]],variationSettings:["'wght' 5",'"wght" 5',["'wght'","'wght' on"]]};
for(var n in cases){f[n]=cases[n][0];['','smcp',"'smcp","'abc' 1","'abcde' 1","'ab\u00e4d' 1","'wght' 1,","'wght' 1;color:red","'wght' 1}",'inherit','var(--a)'].concat(cases[n][2]).forEach(function(bad){
refused(function(){f[n]=bad;},'SyntaxError',n+' '+bad);is(f[n],cases[n][1],n+' stays');});
var wrong={};wrong[n]='smcp';var g=new FontFace('a','url(a)',wrong);is(g.status,'error',n+' in the constructor');is(g[n],'','no value');}
"#);
    let mut site = Site::new("<style>@font-face{font-family:One;src:url(1.ttf);font-feature-settings:'smcp','liga' 0;font-variation-settings:'wght' 300}</style>");
    site.run("var f=Array.from(document.fonts)[0];is(f.featureSettings+'|'+f.variationSettings,'\"liga\" 0, \"smcp\"|\"wght\" 300','a face of a sheet');");
    assert_eq!(site.load(), 0);
}

#[test]
fn an_automatic_display_of_a_script_counts_before_the_one_of_the_family() {
    use super::descriptors::{set, Descriptor};
    use crate::fonts::Display;
    let mut face = crate::css::font_faces("@font-face{font-family:A;src:url(a.ttf)}").remove(0);
    face.family_display = Some(Display::Swap);
    assert!(face.shown() == Display::Swap && set(&mut face, Descriptor::Size, "50%") && face.shown() == Display::Swap);
    assert!(set(&mut face, Descriptor::Display, "block") && face.shown() == Display::Block);
    assert!(set(&mut face, Descriptor::Display, "auto") && face.shown() == Display::Auto);
}

#[test]
fn an_object_is_charged_with_its_descriptors() {
    let text: usize = super::Descriptor::ALL.iter().map(|descriptor| descriptor.initial().len()).sum();
    assert!(size_of::<super::Data>() + text <= super::BYTES, "{} and {text}", size_of::<super::Data>());
}

#[test]
fn invalid_faces_are_errors_from_the_start() {
    let mut site = Site::new("");
    site.run(r#"
var bad=[new FontFace('a','nonsense'),new FontFace('a',''),new FontFace('a','url(a)',{weight:'x'}),new FontFace('','url(a)'),new FontFace('a','url(a);src:url(b)')];
bad.forEach(function(f,i){is(f.status,'error','status '+i);f.loaded.catch(note('loaded'+i));is(f.load(),f.loaded,'promise');});is(bad[2].weight,'','no value');
"#);
    site.turn();
    site.run("told('loaded0!SyntaxError loaded1!SyntaxError loaded2!SyntaxError loaded3!SyntaxError loaded4!SyntaxError')");
    assert_eq!(site.load(), 0);
}

#[test]
fn a_face_of_a_script_loads_once_and_settles_its_promise() {
    let mut site = Site::new("");
    site.run(r#"
var f=new FontFace('Late','url(late.ttf)'),b=new FontFace('Bad','url(bad.ttf)'),p=f.load();is(f.status,'loading','status');is(p,f.load(),'one promise');is(p,f.loaded,'loaded');
p.then(function(x){is(x,f,'value');is(f.status,'loaded','after');log.push('good');});b.load().catch(note('bad'));
"#);
    let orders = site.orders();
    assert_eq!(orders.len(), 2);
    site.turn();
    site.run("told('');is(f.status,'loading','still')");
    site.answer(orders);
    site.run("told('good bad!NetworkError');is(b.status,'error','failed');is(f.load(),p,'again')");
    assert_eq!(site.load(), 0, "a face loads once");
}

#[test]
fn bytes_are_read_without_a_call() {
    let mut site = Site::new("");
    let bytes = crate::font::tests::fixture_font().iter().map(u8::to_string).collect::<Vec<_>>().join(",");
    site.run(&format!("var bytes=new Uint8Array([{bytes}]);"));
    site.run(r#"
var all=[new FontFace('A',bytes.buffer),new FontFace('B',bytes),new FontFace('C',new DataView(bytes.buffer)),new FontFace('D',new Uint8Array([1,2,3])),new FontFace('E',new ArrayBuffer(0))];
bytes.fill(0);all.forEach(function(f){f.loaded.then(note('loaded'),note('failed'));});
"#);
    assert_eq!(site.load(), 5);
    site.run("told('loaded loaded loaded failed!SyntaxError failed!SyntaxError');is(all.map(function(f){return f.status;}).join(),'loaded,loaded,loaded,error,error','status')");
}

#[test]
fn the_set_has_the_faces_of_sheets_before_those_of_scripts() {
    let mut site = Site::new("<style>@font-face{font-family:One;src:url(1.ttf)}@font-face{font-family:Two;src:url(2.ttf);font-weight:700}</style>");
    site.run(r#"
var s=document.fonts,f=new FontFace('Three','url(3.ttf)'),g=new FontFace('Four','url(4.ttf)');
is(s,document.fonts,'one set');is(s instanceof FontFaceSet,true,'instance');is(s instanceof EventTarget,true,'target');is(Object.prototype.toString.call(s),'[object FontFaceSet]','tag');
is(s.size,2,'size');is(list(s),'One,Two','sheets');is(Array.from(s)[1].weight,'700','descriptors');is(Array.from(s)[0],s.values().next().value,'identity');
is(s.add(f),s,'add');s.add(g);s.add(f);is(s.size,4,'added');is(list(s),'One,Two,Three,Four','order');is(s.has(f),true,'has');is(s.has(new FontFace('x','url(x)')),false,'has not');
is(FontFaceSet.prototype[Symbol.iterator],FontFaceSet.prototype.values,'iterator');is(list(s.keys()),list(s),'keys');is(s.entries().next().value.map(name).join(),'One,One','entries');
var seen=[];s.forEach(function(a,b,c){is(a,b,'pair');is(c,s,'set');is(this,seen,'this');seen.push(a.family);},seen);is(seen.join(),'One,Two,Three,Four','forEach');
is(s.delete(Array.from(s)[0]),false,'a rule stays');is(s.delete(f),true,'delete');is(s.delete(f),false,'twice');is(list(s),'One,Two,Four','deleted');s.clear();is(list(s),'One,Two','cleared');
var i=s.values();i.next();s.add(f);is(list(i),'Two,Three','an iterator sees what comes');
[undefined,null,{},'One',FontFace.prototype].forEach(function(v){refused(function(){s.add(v);},'TypeError','add');refused(function(){s.has(v);},'TypeError','has');refused(function(){s.delete(v);},'TypeError','delete');});
refused(function(){s.add();},'TypeError','no face');refused(function(){s.forEach(1);},'TypeError','callback');refused(function(){new FontFaceSet();},'TypeError','constructor');
var sheet=document.createElement('style');sheet.textContent='@font-face{font-family:Later;src:url(5.ttf)}';document.head.appendChild(sheet);is(list(s),'Later,One,Two,Three','a sheet before the others');
var later=Array.from(s)[0];document.head.removeChild(sheet);is(s.has(later),false,'gone');is(list(s),'One,Two,Three','the others');s.add(later);is(list(s),'One,Two,Three,Later','its face is free');
"#);
}

#[test]
fn the_set_is_ready_when_the_fonts_of_the_text_are_there() {
    let mut site = Site::new("<style>@font-face{font-family:One;src:url(1.ttf)}@font-face{font-family:Two;src:url(bad.ttf)}@font-face{font-family:Three;src:url(3.ttf)}</style>\
        <p style='font-family:One'>text</p><p style='font-family:Two'>text</p>");
    site.run(r#"
hear();var s=document.fonts,all=Array.from(s),r=s.ready;is(r,s.ready,'one promise');r.then(function(x){is(x,s,'value');is(s.status,'loaded','status');log.push('ready');});
s.onloadingdone=function(e){is(this,s,'target');is(e.isTrusted,true,'trusted');is(e instanceof FontFaceSetLoadEvent,true,'event');is(e.bubbles||e.cancelable,false,'flags');is(Object.isFrozen(e.fontfaces),true,'frozen');is(e.fontfaces,e.fontfaces,'one array');};
"#);
    site.turn();
    site.run("is(s.status,'loading','status');is(all.map(function(f){return f.status;}).join(),'loading,loading,unloaded','faces')");
    let mut orders = site.orders();
    assert_eq!(orders.len(), 2);
    let second = orders.split_off(1);
    site.answer(orders);
    site.run("is(s.status,'loading','one of two');is(log.indexOf('ready'),-1,'not yet')");
    site.answer(second);
    site.run("told('loading ready loadingdone(One) loadingerror(Two)');is(s.ready,r,'the same promise');is(s.check('12px One'),true,'check');is(s.check('12px Two'),false,'failed')");
    // Text that needs another font begins again.
    site.run("document.querySelector('p').style.fontFamily='Three';var n=s.ready;is(n===r,false,'a new promise');is(s.status,'loading','again');n.then(note('ready again'));");
    assert_eq!(site.load(), 1);
    site.run("told('loading ready again loadingdone(Three)');is(s.status,'loaded','status')");
}

#[test]
fn a_page_without_fonts_is_ready_without_events() {
    let mut site = Site::new("<p>text</p>");
    site.run("hear();document.fonts.ready.then(note('ready'));is(document.fonts.status,'loaded','status')");
    site.turn();
    site.run("told('ready')");
}

#[test]
fn load_asks_for_the_matching_faces() {
    let mut site = Site::new("<style>@font-face{font-family:One;src:url(1.ttf);unicode-range:U+41}@font-face{font-family:One;src:url(2.ttf);unicode-range:U+61}\
        @font-face{font-family:One;src:url(3.ttf);font-weight:700}@font-face{font-family:Two;src:url(bad.ttf)}</style>");
    site.run(r#"
var s=document.fonts;hear();s.load('12px One','A').then(function(x){is(Array.isArray(x),true,'array');is(x[0],Array.from(s)[0],'face');log.push('one '+x.length);});
s.load('12px Nowhere').then(function(x){log.push('none '+x.length);});s.load('nonsense').catch(note('syntax'));s.load().catch(note('argument'));s.load('12px Two').catch(note('two'));is(s.load.length,1,'length');
is(Array.from(s).map(function(f){return f.status;}).join(),'loading,unloaded,unloaded,loading','asked');is(s.status,'loading','set');
"#);
    assert_eq!(site.load(), 2);
    let expected = "none 0 syntax!SyntaxError argument!TypeError loading one 1 two!NetworkError loadingdone(One) loadingerror(Two)";
    site.run(&format!("told({expected:?})"));
    site.run("s.load('12px One','A').then(function(x){log.push('again '+x.length);})");
    assert_eq!(site.load(), 0);
    site.run("told('again 1')");
}

#[test]
fn faces_that_are_added_change_the_text() {
    let mut site = Site::new("<span id=t style='font-family:Late'>AVAVAV</span>");
    site.run("var t=document.getElementById('t'),plain=t.getBoundingClientRect().width,f=new FontFace('Late','url(late.ttf)');hear();f.load()");
    assert_eq!(site.load(), 1);
    site.run("is(t.getBoundingClientRect().width,plain,'not in the set');told('');document.fonts.add(f);var wide=t.getBoundingClientRect().width;is(wide===plain,false,'added');\
        f.family='Else';is(t.getBoundingClientRect().width,plain,'another name');f.family='Late';is(t.getBoundingClientRect().width,wide,'and back');\
        document.fonts.delete(f);is(t.getBoundingClientRect().width,plain,'deleted')");
    // A face that is added first loads when text needs it.
    site.run("var g=new FontFace('Late','url(other.ttf)');document.fonts.add(g);is(g.status,'unloaded','status');document.fonts.ready.then(note('ready'))");
    assert_eq!(site.load(), 1);
    site.run("told('loading ready loadingdone(Late)');is(t.getBoundingClientRect().width,wide,'loaded')");
}

#[test]
fn faces_that_leave_while_they_load_are_in_no_event() {
    let mut site = Site::new("");
    site.run("var s=document.fonts,f=new FontFace('F','url(f)'),g=new FontFace('G','url(g)');hear();s.add(f);s.add(g);f.load();g.load();f.loaded.then(note('f'));s.delete(f)");
    assert_eq!(site.load(), 2);
    site.run("told('loading f loadingdone(G)');s.clear();var h=new FontFace('H','url(h)');s.add(h);h.load();h.loaded.then(note('h'));s.clear()");
    site.turn();
    site.run("is(s.status,'loaded','no face is left')");
    assert_eq!(site.load(), 1);
    site.run("told('loading loadingdone h')");
}

#[test]
fn load_events_can_be_made() {
    let mut site = Site::new("");
    site.run(r#"
var f=new FontFace('F','url(f)'),e=new FontFaceSetLoadEvent('loadingdone',{fontfaces:[f],bubbles:true});
is(FontFaceSetLoadEvent.length,1,'length');is(Object.getPrototypeOf(FontFaceSetLoadEvent),Event,'parent');is(e instanceof FontFaceSetLoadEvent&&e instanceof Event,true,'instance');is(Object.prototype.toString.call(e),'[object FontFaceSetLoadEvent]','tag');
is(e.type+e.bubbles+e.cancelable+e.isTrusted,'loadingdonetruefalsefalse','fields');is(e.fontfaces.length,1,'faces');is(e.fontfaces[0],f,'face');is(Object.isFrozen(e.fontfaces),true,'frozen');is(e.fontfaces,e.fontfaces,'one array');
is(new FontFaceSetLoadEvent('x').fontfaces.length,0,'none');is(new FontFaceSetLoadEvent('x',{fontfaces:new Set([f,new FontFace('G','url(g)')])}).fontfaces.length,2,'iterable');
[1,{},[1],[{}],null].forEach(function(v){refused(function(){new FontFaceSetLoadEvent('x',{fontfaces:v});},'TypeError','faces');});refused(function(){new FontFaceSetLoadEvent();},'TypeError','type');
hear();document.fonts.dispatchEvent(e);told('loadingdone(F)');refused(function(){Object.getOwnPropertyDescriptor(FontFaceSetLoadEvent.prototype,'fontfaces').get.call(new Event('x'));},'TypeError','receiver');
var closed=0,source={};source[Symbol.iterator]=function(){return{next:function(){return{value:1,done:false};},return:function(){closed++;return{};}};};refused(function(){new FontFaceSetLoadEvent('x',{fontfaces:source});},'TypeError','source');is(closed,1,'closed');
"#);
}

#[test]
fn handlers_of_the_set_are_attributes() {
    let mut site = Site::new("");
    site.run(r#"
var s=document.fonts,f=function(){log.push('handler');};['onloading','onloadingdone','onloadingerror'].forEach(function(n){is(s[n],null,n);s[n]=f;is(s[n],f,n);s[n]=1;is(s[n],null,n);is(n in s,true,n);});
s.onloading=f;s.dispatchEvent(new Event('loading'));told('handler');s.onloading=null;s.dispatchEvent(new Event('loading'));told('');s.own=1;is(s.own,1,'own');
"#);
}

#[test]
fn objects_of_fonts_outlive_collections_while_they_are_needed() {
    let mut site = Site::new("<style>@font-face{font-family:One;src:url(1.ttf)}</style><p style='font-family:One'>text</p>");
    COLLECT_FOR_EVERY_OBJECT.set(true);
    site.run(r#"
hear();document.fonts.ready.then(note('ready'));(function(){var f=new FontFace('Late','url(late.ttf)');f.mark=1;document.fonts.add(f);f.load().then(function(x){log.push('mark '+x.mark);});new FontFace('Bad','url(bad)').load().catch(note('bad'));})();
document.fonts.load('12px One').then(function(x){log.push('faces '+list(x));});for(var i=0;i<20;i++)({});
var source={};source[Symbol.iterator]=function*(){for(var i=0;i<3;i++)yield new FontFace('F'+i,'url(f)');};is(list(new FontFaceSetLoadEvent('x',{fontfaces:source}).fontfaces),'F0,F1,F2','sequence');
"#);
    let count = site.load();
    site.run("for(var i=0;i<20;i++)({});is(Array.from(document.fonts)[1].mark,1,'kept');log.sort();told('bad!NetworkError faces One loading loadingdone(One,Late) mark 1 ready')");
    COLLECT_FOR_EVERY_OBJECT.set(false);
    assert_eq!(count, 3);
}

#[test]
fn faces_that_nobody_holds_are_freed() {
    let mut site = Site::new("");
    site.run("for(var i=0;i<2000;i++)new FontFace('F'+i,'url(f)');");
    assert!(site.page.page_fonts().states().count() <= 512);
}

#[test]
fn the_limit_of_faces_is_an_error_that_a_script_can_catch() {
    let mut site = Site::new("");
    site.run("var all=[],e=null;try{for(var i=0;i<2000;i++)all.push(new FontFace('F','url(f)'));}catch(x){e=x;}is(e&&e.name,'QuotaExceededError','limit');is(all.length,512,'count')");
}
