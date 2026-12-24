//! Baselines of the script bindings: whether the functions that answer
//! questions about a member agree, and what a script can see of an interface.
use super::*;

/// One member of a prototype as its installation recorded it.
struct InstalledMember { name: String, operations: Vec<&'static str>, accessor: bool, length: usize }

/// Objects that stand for the interfaces they implement.
const OBJECTS: &[&str] = &[
    "document", "window", "document.implementation", "document.doctype", "document.documentElement.attributes",
    "document.createTextNode('a')", "document.createComment('a')", "document.createDocumentFragment()",
    "document.createAttribute('a')", "document.createProcessingInstruction('a','b')",
    "document.implementation.createDocument(null,'a',null)", "document.implementation.createHTMLDocument('a')",
    "document.implementation.createDocument(null,'a',null).createCDATASection('a')",
    "document.getElementsByTagName('p')", "document.querySelectorAll('p')", "document.forms", "document.images", "document.styleSheets",
    "document.styleSheets[0]", "document.styleSheets[0].cssRules", "document.styleSheets[0].cssRules[0]",
    "document.body.classList", "document.body.dataset", "document.body.style", "getComputedStyle(document.body)",
    "document.createRange()", "getSelection()", "document.getElementById('s').options", "document.getElementById('i').validity",
    "document.createTreeWalker(document.body)", "document.createNodeIterator(document.body)",
    "history", "location", "navigator", "performance", "screen", "localStorage", "crypto", "crypto.subtle", "document.fonts",
    "matchMedia('(width>1px)')", "new DOMParser()", "new XMLSerializer()", "new XMLHttpRequest()", "new XMLHttpRequest().upload",
    "new MessageChannel()", "new MessageChannel().port1", "new BroadcastChannel('a')", "new AbortController()", "new AbortController().signal",
    "new MutationObserver(function(){})", "new ResizeObserver(function(){})", "new IntersectionObserver(function(){})",
    "document.createElement('canvas').getContext('2d')", "document.createElementNS('http://www.w3.org/2000/svg','svg')",
    "document.createElementNS('http://www.w3.org/2000/svg','path')", "document.createElementNS('a','a')",
    "new Event('a')", "new UIEvent('a')", "new MouseEvent('a')", "new WheelEvent('a')", "new KeyboardEvent('a')", "new FocusEvent('a')",
    "new CustomEvent('a')", "new SubmitEvent('a')", "new ProgressEvent('a')", "new PageTransitionEvent('a')", "new PopStateEvent('a')",
    "new HashChangeEvent('a')", "new MessageEvent('a')", "new ErrorEvent('a')", "new AnimationEvent('a')", "new TransitionEvent('a')",
    "new InputEvent('a')", "new CompositionEvent('a')", "new PointerEvent('a')", "new StorageEvent('a')", "new CloseEvent('a')",
    "document.createEvent('BeforeUnloadEvent')", "new ClipboardEvent('a')", "new DragEvent('a')",
];
const TAGS: &str = "a area article audio b base blockquote body br button canvas caption col data datalist dd del details dialog dir div dl dt \
    embed fieldset font form frame frameset h1 head hr html iframe img input ins label legend li link map marquee menu meta meter object ol optgroup option \
    output p param picture pre progress q script select slot source span style table tbody td template textarea th time title tr track ul unknown video";

struct Realm { doc: Document, forms: Forms, page: Page }

impl Realm {
    fn new() -> Self {
        let mut doc = crate::html::parse("<!DOCTYPE html><html><head><title>t</title><style>p{color:red}</style></head><body data-a=b><p>a</p>\
            <form><input id=i><select id=s><option>a</select></form></body></html>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::new();
        page.set_location(&crate::navigation::address("https://example.test/page", &crate::navigation::Location::home()).unwrap());
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        Self { doc, forms, page }
    }

    fn run(&mut self, source: &str) -> bool { self.page.clear_console(); self.page.console_eval(&mut self.doc, &mut self.forms, source).errors == 0 }

    fn text(&mut self, expression: &str) -> String {
        assert!(self.run(&format!("var probeText=String({expression});")), "{expression}: {:?}", self.page.state.logs.iter().rev().take(2).collect::<Vec<_>>());
        match self.page.runtime.global_for_test("probeText") {
            Some(Value::String(text)) => text,
            Some(Value::StringUnits(units)) => String::from_utf16_lossy(&units),
            _ => panic!("no text for {expression}"),
        }
    }

    fn bridge(&mut self) -> (&mut Runtime, Bridge<'_>) {
        (&mut self.page.runtime, Bridge { doc: &mut self.doc, forms: &mut self.forms, state: &mut self.page.state })
    }

    /// Names of the global constructors that have a prototype.
    fn interfaces(&mut self) -> Vec<String> {
        let names = self.text("Object.getOwnPropertyNames(window).filter(function(n){return /^[A-Z]/.test(n)&&typeof window[n]==='function'&&window[n].prototype}).join()");
        names.split(',').map(str::to_owned).collect()
    }
}

/// Every answer that differs from the installation of one member.
fn disagreements(bridge: &mut Bridge<'_>, receiver: u32, member: &InstalledMember) -> Vec<String> {
    let mut found = Vec::new();
    let name = member.name.as_str();
    if bridge.owns_property(receiver, name) { found.push("owns_property: the object answers before its prototype".into()); }
    for (index, &operation) in member.operations.iter().enumerate() {
        let label = if !member.accessor { "method" } else if index == 0 { "getter" } else { "setter" };
        if bridge.native_method_owner(WINDOW, operation) != Some(WINDOW) { found.push(format!("native_method_owner: no owner for the {label}")); }
        if !bridge.accepts_receiver(WINDOW, operation, receiver) { found.push(format!("accepts_receiver: the {label} refuses its own object")); }
        let required = bridge.required_arguments(receiver, operation);
        if !member.accessor && required != member.length { found.push(format!("required_arguments: {required}, installed length {}", member.length)); }
        if member.accessor && index == 0 && required != 0 { found.push(format!("required_arguments: {required} for a getter")); }
        let conversions = bridge.argument_conversions(receiver, operation, &[]);
        if member.accessor && index == 0 && !conversions.is_empty() { found.push("argument_conversions: a getter converts".into()); }
        if let Some(length) = bridge.method_length(receiver, operation).filter(|&length| length != member.length) {
            found.push(format!("method_length: {length}, installed length {}", member.length));
        }
        if let Some(other) = bridge.method(receiver, name).filter(|&other| !member.accessor && other != operation) {
            found.push(format!("method: {other:?}, installed operation {operation:?}"));
        }
    }
    if member.accessor && bridge.readonly_property(receiver, name) != (member.operations.len() == 1) {
        found.push(format!("readonly_property: {}, installed setter {}", member.operations.len() > 1, member.operations.len() == 2));
    }
    found
}

/// This reports and does not fail on a disagreement. Run it with --nocapture.
#[test]
fn binding_facts_of_every_installed_member_are_reported() {
    let mut realm = Realm::new();
    assert!(realm.run("var probes=[];"));
    let mut refused = Vec::new();
    for source in OBJECTS.iter().map(|source| (*source).to_owned())
        .chain(TAGS.split_whitespace().map(|tag| format!("document.createElement('{tag}')")))
    {
        if !realm.run(&format!("probes.push({source});")) { refused.push(source); }
    }
    let interfaces = realm.interfaces();
    let (mut members, mut hosted, mut without) = (0, 0, Vec::new());
    let mut totals = std::collections::BTreeMap::<String, usize>::new();
    let mut report = String::new();
    for interface in &interfaces {
        let installed: Vec<_> = realm.page.runtime.installed_members_for_test(interface).into_iter()
            .map(|(name, operations, accessor, length)| InstalledMember { name, operations, accessor, length }).collect();
        if installed.is_empty() { continue; }
        hosted += 1;
        members += installed.len();
        assert!(realm.run("var probeObject=null,probeAt=0;"));
        // A prototype check the engine does not support ends the script. Go on
        // with the next object.
        let search = format!("for(;probeAt<probes.length&&!probeObject;probeAt++)if(probes[probeAt] instanceof window['{interface}'])probeObject=probes[probeAt];");
        while !realm.run(&search) { assert!(realm.run("probeAt++;")); }
        let Some(Value::Host(receiver)) = realm.page.runtime.global_for_test("probeObject") else { without.push(interface.as_str()); continue };
        let (_, mut bridge) = realm.bridge();
        for member in &installed {
            for line in disagreements(&mut bridge, receiver, member) {
                *totals.entry(line.split(':').next().unwrap().to_owned()).or_default() += 1;
                report.push_str(&format!("{interface}.{}: {line}\n", member.name));
            }
        }
    }
    println!("{report}\ninterfaces with a prototype {}, with host members {hosted}, members {members}\nno object for: {}\nrefused: {refused:?}\ndisagreements {totals:?}",
        interfaces.len(), without.join(" "));
    assert!(hosted > 50 && members > 500, "{hosted} {members}");
}

const SHAPE: &str = r#"(function(name){
  var out=[],C=window[name];
  function describe(owner,key,prefix){
    var d=Object.getOwnPropertyDescriptor(owner,key),flags=(d.writable?'w':'-')+(d.enumerable?'e':'-')+(d.configurable?'c':'-');
    function callable(f){return typeof f==='function'?f.name+'/'+f.length:String(f);}
    out.push(prefix+(typeof key==='symbol'?'['+String(key)+']':key)+' '+flags+' '+('value' in d?(typeof d.value==='function'?callable(d.value):typeof d.value+(typeof d.value==='object'?'':' '+String(d.value))):'get '+callable(d.get)+' set '+callable(d.set)));
  }
  var parent=Object.getPrototypeOf(C.prototype);
  out.push(name+' inherits '+(parent&&parent.constructor?parent.constructor.name:'null'));
  Object.getOwnPropertyNames(C).forEach(function(key){if(key!=='prototype')describe(C,key,name+'.');});
  Object.getOwnPropertyNames(C.prototype).forEach(function(key){describe(C.prototype,key,'  ');});
  Object.getOwnPropertySymbols(C.prototype).forEach(function(key){describe(C.prototype,key,'  ');});
  return out.join('\n');
})"#;

#[test]
fn binding_shape_of_three_interfaces_matches_the_reference() {
    let mut realm = Realm::new();
    let mut shape = String::new();
    for interface in ["Element", "Headers", "Range"] {
        shape.push_str(&realm.text(&format!("{SHAPE}('{interface}')")));
        shape.push('\n');
    }
    let reference = include_str!("script_binding_shape_reference.txt").replace("\r\n", "\n");
    if shape != reference { println!("{shape}"); }
    assert!(shape == reference, "The visible shape changed. The new shape is printed above.");
}

/// A measurement, not a check. The probes configuration of build.rs adds it.
#[cfg(chezcat_probes)]
#[test]
fn binding_time_of_one_million_attribute_reads() {
    let mut realm = Realm::new();
    assert!(realm.run("var probeNode=document.getElementById('i'),probeHeaders=new Headers([['a','b']]);"));
    for (name, call) in [("empty loop", "0"), ("getAttribute", "probeNode.getAttribute('id')"), ("hasAttribute", "probeNode.hasAttribute('id')"), ("tagName", "probeNode.tagName"), ("Headers.get", "probeHeaders.get('a')")] {
        let mut best = Duration::MAX;
        for _ in 0..3 {
            let start = Instant::now();
            for _ in 0..100 { assert!(realm.run(&format!("for(var i=0;i<10000;i++){call};")), "{}", realm.page.report()); }
            best = best.min(start.elapsed());
        }
        println!("PROBE one million {name}: {best:?}");
    }
}
