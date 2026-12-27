//! Native inline font-longhand invalid-value preservation.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body><div id=target style='opacity:0.5;font-size:20px;--Tone:red;--tone:blue'></div></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);p.set_geometry(crate::script_geometry::Geometry::new(640,480,1.0,&HashMap::new(),HashMap::new(),&crate::fonts::Book::empty()));assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn css_font_mutation_original_style(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('font-style','italic','');if(s.fontStyle!=='italic')throw 'native font style positive';var before=t.getAttribute('style');s.setProperty('font-style','nonsense','');if(t.getAttribute('style')!==before||s.fontStyle!=='italic')throw 'invalid font style replaced declaration';");}
#[test]
fn css_font_mutation_original_weight(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.fontWeight='600';if(s.fontWeight!=='600')throw 'native font weight positive';var before=t.getAttribute('style');s.fontWeight='1001';if(t.getAttribute('style')!==before||s.fontWeight!=='600')throw 'invalid font weight replaced declaration';");}
#[test]
fn css_font_mutation_original_line_height(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;s.setProperty('line-height','1.5','important');if(s.lineHeight!=='1.5'||s.getPropertyPriority('line-height')!=='important')throw 'native line height positive';var before=t.getAttribute('style');s.setProperty('line-height','-1','important');if(t.getAttribute('style')!==before||s.lineHeight!=='1.5')throw 'negative line height replaced declaration';");}

#[test]
fn css_font_mutation_invalid_matrix_preserves_priorities_indices_and_observers(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,cases=[['font-family','serif',['12',"'One' 'Two'"]],['font-style','italic',['nonsense','italic normal']],['font-weight','600',['1001','-1','normal bold']],['font-size','20px',['nonsense','-1px','10 px','1px 2px']],['line-height','1.5',['nonsense','-1','10 px','1px 2px']]];for(var row of cases)s.setProperty(row[0],row[1],'important');var observer=new MutationObserver(function(){});observer.observe(t,{attributes:true});var before=t.getAttribute('style'),length=s.length,first=s[0];
for(var row of cases){for(var value of row[2]){s.setProperty(row[0],value,'');s[row[0]]=value;}if(s.getPropertyValue(row[0])!==row[1]||s.getPropertyPriority(row[0])!=='important')throw 'invalid font mutated';}
if(t.getAttribute('style')!==before||s.length!==length||s[0]!==first||observer.takeRecords().length)throw 'invalid font observation';s.setProperty('font-weight','','urgent');if(s.fontWeight!==''||observer.takeRecords().length!==1)throw 'exact empty removal';
"#);}
#[test]
fn css_font_mutation_existing_valid_grammar_conversions_and_custom_controls(){let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,cases=[['font-family',['serif',"'MiXeD, Face',serif","'var(--missing)'",'Case Sensitive Face,monospace']],['font-style',['normal','italic','oblique']],['font-weight',['1','99','600','1000','normal','bold','bolder','lighter']],['font-size',['12px','1.5em','80%','medium','larger','smaller','0']],['line-height',['normal','0','1.5','20px','150%','1.2em']]];
for(var row of cases){for(var value of row[1]){s.setProperty(row[0],value,'important');if(s.getPropertyValue(row[0])!==value||s.getPropertyPriority(row[0])!=='important')throw 'supported font grammar';}for(var value of ['initial','inherit','unset','revert','revert-layer','var(--Font)']){s.setProperty(row[0],value,'');if(s.getPropertyValue(row[0])!==value)throw 'font variable/wide positive';}}
s.setProperty('--Font','20px','');if(s.getPropertyValue('--Font').trim()!=='20px')throw 'case-sensitive custom positive';s.fontStyle='/* Face */italic';if(s.fontStyle!=='italic')throw 'ordinary comment positive';
var events=[],name={toString:function(){events.push('name');return 'font-style';}},value={toString:function(){events.push('value');return 'nonsense';}},priority={toString:function(){events.push('priority');return '';}};var before=t.getAttribute('style');s.setProperty(name,value,priority);if(events.join(',')!=='name,value,priority'||t.getAttribute('style')!==before)throw 'conversion order';events=[];s.fontStyle=value;if(events.join(',')!=='value'||t.getAttribute('style')!==before)throw 'attribute conversion';
var marker={},abrupt={toString:function(){throw marker;}};try{s.fontWeight=abrupt;throw 'missing abrupt';}catch(e){if(e!==marker)throw e;}var failed=false;try{s.fontSize=Symbol('value');}catch(e){failed=e instanceof TypeError;}if(!failed||t.getAttribute('style')!==before)throw 'abrupt/Symbol mutation';
"#);}
#[test]
fn css_font_mutation_real_source_budget_refusal_other_guards_and_recovery(){let(mut d,mut f,mut p)=fixture();let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();let before=d.attr(n,"style").unwrap().to_owned();
for copies in [false,true]{p.begin_job();let value="20px";if copies{p.state.copy_work=0}else{p.state.host_work=value.len()*4};let commits=p.state.dom_commits;let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};assert!(b.set_style(n,"font-size",value,"").is_err());assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(b.state.dom_commits,commits);}
p.begin_job();let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};for value in ["bad;value","url(unavailable)","\u{b}"]{assert!(b.set_style(n,"font-style",value,"").is_ok(),"{value}");}assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));drop(b);
run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;s.fontWeight='700';s.fontWeight='1001';if(s.fontWeight!=='700')throw 'fresh invalid recovery';s.setProperty('font-family',\"'Recovered Face',serif\",'important');if(s.fontFamily!==\"'Recovered Face',serif\"||s.getPropertyPriority('font-family')!=='important')throw 'valid write recovery';");}

#[test]
fn css_font_mutation_longhands_move_only_the_target_after_retained_shorthand() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var t=document.getElementById('target'),s=t.style;
for(var row of [['font-family','serif','monospace'],['font-style','normal','italic'],['font-weight','400','700'],['font-size','20px','24px'],['line-height','1','2']]){
 t.setAttribute('style','--Tone:red;'+row[0]+':'+row[1]+'; /* retained */font:16px serif;--tone:blue;opacity:0.5');
 s.setProperty(row[0],row[2],'important');
 var raw=t.getAttribute('style'),target=row[0]+':'+row[2]+' !important;';
 if(raw!=='--Tone:red; /* retained */font:16px serif;'+target+'--tone:blue;opacity:0.5')throw 'non-target declaration preservation';
 if(s.getPropertyValue(row[0])!==row[2])throw 'target value and priority';
 if(row[0]==='font-weight'&&getComputedStyle(t).fontWeight!=='700')throw 'weight update';
 if(row[0]==='font-size'&&getComputedStyle(t).fontSize!=='24px')throw 'size update';
 if(row[0]==='line-height'&&getComputedStyle(t).lineHeight!=='32px')throw 'leading update';
}
t.setAttribute('style','font-weight:400;font:12px serif;opacity:0.5;font:16px serif');
s.fontWeight='700';if(t.getAttribute('style')!=='font:12px serif;opacity:0.5;font:16px serif;font-weight:700;')throw 'last retained shorthand without separator';
if(getComputedStyle(t).fontWeight!=='700'||getComputedStyle(t).fontSize!=='16px')throw 'coupled components retained';
"#);
}

#[test]
fn css_font_mutation_same_value_after_shorthand_then_noop_and_invalid_controls() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var t=document.getElementById('target'),s=t.style;
t.setAttribute('style','font-weight:700;font:16px serif;--Tone:red;--tone:blue');
var o=new MutationObserver(function(){});o.observe(t,{attributes:true});
s.fontWeight='700';if(getComputedStyle(t).fontWeight!=='700'||o.takeRecords().length!==1)throw 'same authored value must override later shorthand';
var before=t.getAttribute('style');s.fontWeight='700';if(t.getAttribute('style')!==before||o.takeRecords().length)throw 'effective same-value no-op';
s.setProperty('font-weight','400','urgent');s.fontWeight='1001';s.setProperty('font-weight','nonsense','important');
if(t.getAttribute('style')!==before||o.takeRecords().length)throw 'invalid admission';
s.setProperty('--font-weight','900','');if(s.getPropertyValue('--font-weight').trim()!=='900'||getComputedStyle(t).fontWeight!=='700')throw 'custom property must not affect family';
o.takeRecords();s.setProperty('font-weight','','urgent');
if(s.fontWeight!==''||getComputedStyle(t).fontWeight!=='400'||o.takeRecords().length!==1)throw 'remove explicit override and shorthand component';
"#);
}

#[test]
fn css_font_mutation_retained_shorthand_priority_and_detached_handle() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var t=document.getElementById('target'),s=t.style;
t.setAttribute('style','font-weight:400 !important;font:16px serif !important;color:red');
s.setProperty('font-weight','700','important');
if(getComputedStyle(t).fontWeight!=='700'||t.getAttribute('style').indexOf('font-weight:700 !important;')<0||getComputedStyle(t).fontSize!=='16px')throw 'equal important update and other component';
t.remove();s.setProperty('font-size','24px','important');
if(s.fontSize!=='24px'||t.getAttribute('style').indexOf('color:red')<0)throw 'retained detached style handle';
document.body.appendChild(t);if(getComputedStyle(t).fontSize!=='24px'||getComputedStyle(t).fontWeight!=='700')throw 'reattached updates';
"#);
}

#[test]
fn css_font_mutation_ordering_refusal_keeps_attribute_and_commit_count() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d,&mut f,&mut p,"var t=document.getElementById('target');t.setAttribute('style','font-weight:400;font:16px serif;opacity:0.5;--Tone:red');");
    let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();
    let before=d.attr(n,"style").unwrap().to_owned();
    for copies in [false,true] {
        p.begin_job();if copies {p.state.copy_work=0;} else {p.state.host_work=0;}
        let commits=p.state.dom_commits;
        let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};
        assert!(b.set_style(n,"font-weight","700","").is_err());
        assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));
        assert_eq!(b.state.dom_commits,commits);
    }
    p.begin_job();
    assert!(replace(&before,"font-weight","700","",4,&mut p.state).is_err());
    assert_eq!(d.attr(n,"style"),Some(before.as_str()));
    run(&mut d,&mut f,&mut p,"s=t.style;s.fontWeight='700';if(getComputedStyle(t).fontWeight!=='700'||s.opacity!=='0.5'||s.getPropertyValue('--Tone').trim()!=='red')throw 'funded recovery after refusal';");
}

#[test]
fn css_font_readback_shorthand_components_preserve_specified_tokens_and_defaults() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var t=document.getElementById('target'),s=t.style;
t.setAttribute('style',"font:ObLiQuE bolder 24px/1.5 'MiXeD, Face',serif !important;--Tone:kept");
for(var row of [['font-family','fontFamily',"'MiXeD, Face',serif"],['font-style','fontStyle','oblique'],['font-weight','fontWeight','bolder'],['font-size','fontSize','24px'],['line-height','lineHeight','1.5']]){
 if(s.getPropertyValue(row[0])!==row[2]||s[row[1]]!==row[2]||s.getPropertyPriority(row[0])!=='important')throw 'specified shorthand component';
}
t.setAttribute('style','font:16px serif');
if(s.fontStyle!=='normal'||s.fontWeight!=='normal'||s.lineHeight!=='normal'||s.fontFamily!=='serif'||s.fontSize!=='16px')throw 'omitted component resets';
t.setAttribute('style',"font:italic 600 calc(10px + 2px)/calc(1 + 0.5) 'Quoted var(--Face)'");
if(s.fontWeight!=='600'||s.fontFamily!=="'Quoted var(--Face)'"||s.fontSize!=='calc(10px + 2px)'||s.lineHeight!=='calc(1 + 0.5)')throw 'grouped arithmetic or quoted variable';
"#);
}

#[test]
fn css_font_readback_source_order_priority_invalid_and_pending_substitution() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var t=document.getElementById('target'),s=t.style;
for(var row of [
 ['font-weight:300;font:700 24px serif','700',''],
 ['font:700 24px serif;font-weight:300','300',''],
 ['font-weight:300 !important;font:700 24px serif','300','important'],
 ['font-weight:300;font:700 24px serif !important','700','important'],
 ['font:700 24px serif !important;font-weight:300','700','important'],
 ['font:700 24px serif !important;font-weight:300 !important','300','important'],
 ['font-weight:300 !important;font:700 24px serif !important','700','important'],
 ['font-weight:300;font:bad !important;font-weight:1001','300',''],
 ['font:700 24px serif;font:bad !important','700',''],
 ['font-weight:300;/* reset */FONT:italic /*weight*/700 24px serif','700',''],
 ['font-weight:300;font:var(--Missing) !important','','important']
]){
 t.setAttribute('style',row[0]);
 if(s.fontWeight!==row[1]||s.getPropertyValue('FONT-WEIGHT')!==row[1]||s.getPropertyPriority('font-weight')!==row[2])throw 'ordered component value/priority';
}
for(var value of ['inherit','initial','unset','revert','revert-layer']){
 t.setAttribute('style','font-weight:300;font:'+value+' !important');
 for(var name of ['font-weight','font-style','font-size','font-family','line-height'])if(s.getPropertyValue(name)!==value||s.getPropertyPriority(name)!=='important')throw 'wide component reset';
}
"#);
}

#[test]
fn css_font_readback_reads_are_live_readonly_and_preserve_full_inventory_refusal() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var t=document.getElementById('target'),s=t.style;
t.setAttribute('style','font:italic 700 24px/32px serif;--Tone:red;--tone:blue');
var o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});var before=t.getAttribute('style');
for(var name of ['font-weight','font-style','font-family','font-size','line-height']){s.getPropertyValue(name);s.getPropertyPriority(name);}
if(t.getAttribute('style')!==before||o.takeRecords().length||s.getPropertyValue('--Tone').trim()!=='red'||s.getPropertyValue('--tone').trim()!=='blue')throw 'read mutated source';
t.remove();if(s.fontWeight!=='700')throw 'detached live read';t.setAttribute('style','font:16px monospace');if(s.fontWeight!=='normal'||s.fontFamily!=='monospace')throw 'raw mutation live read';
document.body.appendChild(t);s.fontWeight='600';if(s.fontWeight!=='600'||getComputedStyle(t).fontWeight!=='600')throw 'subsequent mutation and rendering';
"#);
}

#[test]
fn css_font_readback_real_budget_refusal_is_readonly_and_fresh_queries_recover() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p,"document.getElementById('target').setAttribute('style','font:italic 700 24px/32px serif !important;--Tone:red');");
    let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();
    let before=d.attr(n,"style").unwrap().to_owned();
    for priority in [false,true] { for copies in [false,true] {
        p.begin_job(); if copies {p.state.copy_work=0;} else {p.state.host_work=0;}
        let commits=p.state.dom_commits;
        let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};
        let result=if priority {b.inline_priority(n,"font-weight")} else {b.get_style(n,"font-weight")};
        assert!(result.is_err(),"priority={priority} copies={copies}");
        assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(b.state.dom_commits,commits);
    }}
    // Isolate the new parser's own funding after the declaration scan, rather
    // than merely exhausting the bridge's earlier name/string-copy guard.
    for copies in [false,true] {
        p.begin_job();if copies {p.state.copy_work=0;} else {p.state.host_work=before.len().saturating_mul(4).saturating_add(1);}
        let commits=p.state.dom_commits;
        assert!(font_declaration(&before,"font-weight",&mut p.state).is_err());
        assert_eq!(d.attr(n,"style"),Some(before.as_str()));assert_eq!(p.state.dom_commits,commits);
    }
    run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;if(s.fontWeight!=='700'||s.getPropertyPriority('font-weight')!=='important'||s.fontSize!=='24px'||s.lineHeight!=='32px')throw 'fresh readback recovery';");
}

#[test]
fn css_font_readback_inventory_and_malformed_mutation_guards_preserve_source_and_recover() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;t.setAttribute('style','font:italic 700 24px/32px serif;--Tone:kept');var o=new MutationObserver(function(){});o.observe(t,{attributes:true});");
    let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();
    let before=d.attr(n,"style").unwrap().to_owned();
    p.begin_job();let commits=p.state.dom_commits;
    let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};
    let names=b.inline_names(n).unwrap();assert_eq!((names.len(),names[0].as_str(),names[19].as_str()),(20,"font-style","--Tone"));
    assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));assert_eq!(b.state.dom_commits,commits);drop(b);
    run(&mut d,&mut f,&mut p,&format!("t.setAttribute('style','font-weight:300;font:var(--broken !important');if(s.fontWeight!=='300'||s.fontSize!=='')throw 'an unclosed function is not a font';t.setAttribute('style',{before:?});if(o.takeRecords().length!==2)throw 'stored attribute text is observed';"));
    run(&mut d,&mut f,&mut p,"if(s.fontWeight!=='700'||s.fontSize!=='24px'||s.getPropertyPriority('font-weight')!==''||o.takeRecords().length)throw 'guard recovery must preserve live readback and observers';");
}


#[test]
fn css_font_removal_all_supported_components_share_method_member_and_empty_setter() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var t=document.getElementById('target'),s=t.style;
var rows=[['font-style','fontStyle','italic'],['font-weight','fontWeight','700'],['font-size','fontSize','24px'],['line-height','lineHeight','32px'],['font-family','fontFamily',"'MiXeD, Face',serif"]];
var o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});
for(var priority of ['',' !important']){for(var route of ['method','member','empty']){for(var row of rows){
 t.setAttribute('style',"opacity:0.5;font:italic 700 24px/32px 'MiXeD, Face',serif"+priority+';--Tone:red;--tone:blue');
 var before=t.getAttribute('style');o.takeRecords();
 if(route==='method'){if(s.removeProperty(row[0].toUpperCase())!==row[2])throw 'prior specified return';}
 else if(route==='member'){s[row[1]]='';}else{s.setProperty(row[0],'','urgent');}
 if(s[row[1]]!==''||s.getPropertyValue(row[0])!==''||s.getPropertyPriority(row[0])!=='')throw 'removed component remains';
 for(var other of rows){if(other!==row&&(s[other[1]]!==other[2]||s.getPropertyPriority(other[0])!==(priority?'important':'')))throw 'other component or priority lost';}
 if(s.opacity!=='0.5'||s.getPropertyValue('--Tone').trim()!=='red'||s.getPropertyValue('--tone').trim()!=='blue')throw 'unrelated declaration changed';
 var records=o.takeRecords();if(records.length!==1||records[0].oldValue!==before)throw 'one real attribute update';
 before=t.getAttribute('style');if(s.removeProperty(row[0])!==''||t.getAttribute('style')!==before||o.takeRecords().length)throw 'absent removal no-op';
 s.setProperty(row[0],row[0]==='font-family'?'12':'nonsense','');if(t.getAttribute('style')!==before||o.takeRecords().length)throw 'invalid replacement after removal';
}}}
"#);
}

#[test]
fn css_font_removal_preserves_ordered_other_winners_and_unrelated_raw_source() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var t=document.getElementById('target'),s=t.style;
t.setAttribute('style','font-size:10px !important;/* reset */font:italic 300 12px/2 serif;FONT:700 24px/32px monospace !important;font-weight:900;/* keep */color:teal;--Tone:red;--tone:blue');
if(s.removeProperty('font-weight')!=='700'||s.fontWeight!==''||getComputedStyle(t).fontWeight!=='400')throw 'all weight resets removed';
if(s.fontSize!=='24px'||s.lineHeight!=='32px'||s.fontFamily!=='monospace'||s.fontStyle!=='normal')throw 'ordered resets changed';
if(s.getPropertyPriority('font-size')!=='important'||s.getPropertyPriority('font-style')!=='important')throw 'other important flags';
if(t.getAttribute('style').indexOf('/* keep */color:teal;--Tone:red;--tone:blue')<0)throw 'unrelated raw bytes';
t.setAttribute('style','font-weight:300 !important;font:700 24px serif;font-weight:1001;font:bad !important;--font-weight:900');
if(s.removeProperty('font-weight')!=='300'||s.fontWeight!==''||s.fontSize!=='24px'||s.getPropertyValue('--font-weight').trim()!=='900')throw 'invalid and custom controls';
if(t.getAttribute('style').indexOf('font:bad !important;')<0)throw 'unrelated invalid raw font';
"#);
}

#[test]
fn css_font_removal_wide_relative_arithmetic_defaults_and_detached_declaration() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var t=document.getElementById('target'),s=t.style;
for(var wide of ['inherit','initial','unset','revert','revert-layer']){
 t.setAttribute('style','font:'+wide+' !important');if(s.removeProperty('line-height')!==wide||s.lineHeight!=='')throw 'wide removal';
 for(var name of ['font-style','font-weight','font-size','font-family'])if(s.getPropertyValue(name)!==wide||s.getPropertyPriority(name)!=='important')throw 'wide remainder';
}
t.setAttribute('style',"font:ObLiQuE bolder calc(10px + 2px)/calc(1 + 0.5) 'Quoted var(--Face)' !important");
t.remove();if(s.removeProperty('font-size')!=='calc(10px + 2px)'||s.fontSize!==''||s.fontWeight!=='bolder'||s.fontStyle!=='oblique'||s.lineHeight!=='calc(1 + 0.5)'||s.fontFamily!=="'Quoted var(--Face)'")throw 'detached specified remainder';
document.body.appendChild(t);if(s.fontSize!==''||s.fontWeight!=='bolder')throw 'live reattached declaration';
t.setAttribute('style','font:16px serif');if(s.removeProperty('font-style')!=='normal'||s.fontStyle!==''||s.fontWeight!=='normal'||s.lineHeight!=='normal'||s.fontFamily!=='serif'||s.fontSize!=='16px')throw 'omitted defaults preserved';
"#);
}

#[test]
fn css_font_removal_refuses_unsplittable_shorthands_atomically_and_recovers() {
    let (mut d, mut f, mut p) = fixture();
    let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();
    for (raw, expected) in [
        ("font:italic 700 24px/32px serif;font:var(--Font);opacity:0.5", "Individual font removal cannot split a pending-substitution shorthand."),
    ] {
        run(&mut d,&mut f,&mut p,&format!("document.getElementById('target').setAttribute('style','{raw}');var o=new MutationObserver(function(){{}});o.observe(document.getElementById('target'),{{attributes:true}});"));
        p.begin_job();let commits=p.state.dom_commits;
        let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};
        assert_eq!(b.set_style(n,"font-weight","","").unwrap_err(),expected);
        assert_eq!(b.doc.attr(n,"style"),Some(raw));assert_eq!(b.state.dom_commits,commits);drop(b);
        run(&mut d,&mut f,&mut p,"if(o.takeRecords().length)throw 'refused split observed';");
    }
    // Small capitals are a longhand of their own.
    run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;t.setAttribute('style','font:small-caps 700 16px serif;opacity:0.5');if(s.removeProperty('font-weight')!=='700'||s.fontWeight!==''||s.fontSize!=='16px'||s.fontVariantCaps!=='small-caps'||s.opacity!=='0.5')throw 'small capitals stay';");
    run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;t.setAttribute('style','font:700 24px serif');if(s.removeProperty('font-weight')!=='700'||s.fontWeight!==''||s.fontSize!=='24px')throw 'fresh removal recovery';");
}

#[test]
fn css_font_removal_exact_native_budget_boundaries_and_output_limit_are_atomic() {
    let (mut d, mut f, mut p) = fixture();
    let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();
    let raw="font:italic 700 24px/32px serif !important;opacity:0.5;--Tone:red";
    let reset=format!("document.getElementById('target').setAttribute('style','{raw}');");
    const FUNDS:usize=usize::MAX/4;
    for copies in [false,true] {
        run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
        let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};b.set_style(n,"font-weight","","").unwrap();
        let needed=FUNDS-if copies {b.state.copy_work}else{b.state.host_work};assert!(needed>1);drop(b);
        for budget in [0,needed-1,needed] {
            run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
            if copies {p.state.copy_work=budget;}else{p.state.host_work=budget;}
            let commits=p.state.dom_commits;let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let result=b.set_style(n,"font-weight","","");
            if budget<needed {assert!(result.is_err(),"copies={copies} budget={budget}");assert_eq!(b.doc.attr(n,"style"),Some(raw));assert_eq!(b.state.dom_commits,commits);}else{assert!(result.is_ok());assert_ne!(b.doc.attr(n,"style"),Some(raw));}
        }
    }
    run(&mut d,&mut f,&mut p,&reset);p.begin_job();
    assert!(replace(raw,"font-weight","","",raw.len(),&mut p.state).is_err());
    assert_eq!(d.attr(n,"style"),Some(raw));
    run(&mut d,&mut f,&mut p,"var t=document.getElementById('target'),s=t.style;if(s.removeProperty('font-weight')!=='700'||s.fontWeight!==''||s.getPropertyPriority('font-size')!=='important')throw 'funded native recovery';");
}

#[test]
fn css_font_replacement_lowers_shorthand_priority_for_both_entry_points() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var t=document.getElementById('target'),s=t.style;
var rows=[['font-family','fontFamily','serif','monospace'],['font-style','fontStyle','italic','normal'],['font-weight','fontWeight','700','400'],['font-size','fontSize','24px','16px'],['line-height','lineHeight','48px','normal']];
for(var mode of ['method','member'])for(var row of rows){
 var raw='--Tone:red;font:italic 700 24px/48px serif!important;--tone:blue;opacity:0.5';t.setAttribute('style',raw);
 var o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});
 if(mode==='method')s.setProperty(row[0],row[3],'');else s[row[1]]=row[3];
 if(s.getPropertyValue(row[0])!==row[3]||s[row[1]]!==row[3]||s.getPropertyPriority(row[0])!=='')throw 'replacement value and priority';
 for(var other of rows)if(other!==row&&(s.getPropertyValue(other[0])!==other[2]||s.getPropertyPriority(other[0])!=='important'))throw 'other important component changed';
 if(s.getPropertyValue('--Tone').trim()!=='red'||s.getPropertyValue('--tone').trim()!=='blue'||s.opacity!=='0.5')throw 'unrelated declarations';
 var records=o.takeRecords();if(records.length!==1||records[0].oldValue!==raw)throw 'single atomic replacement observation';
 var before=t.getAttribute('style');if(mode==='method')s.setProperty(row[0],row[3],'');else s[row[1]]=row[3];
 if(t.getAttribute('style')!==before||o.takeRecords().length)throw 'replacement same-value no-op';
 s.setProperty(row[0],row[3],'urgent');if(t.getAttribute('style')!==before||o.takeRecords().length)throw 'invalid priority changed replacement';o.disconnect();
}
"#);
}

#[test]
fn css_font_replacement_preserves_multiple_resets_overrides_comments_and_invalid_source() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var t=document.getElementById('target'),s=t.style;
t.setAttribute('style','font-weight:900!important;font:italic 700 24px/48px serif!important;--Tone:MiXeD;font:oblique 600 20px/2 monospace;font-size:30px!important;font-weight:800!important; /* kept */font:nonsense;opacity:0.5');
s.fontWeight='400';
if(s.fontWeight!=='400'||s.getPropertyPriority('font-weight')!==''||s.fontStyle!=='italic'||s.fontSize!=='30px'||s.lineHeight!=='48px'||s.fontFamily!=='serif')throw 'multiple resets and explicit overrides';
for(var key of ['font-style','font-size','line-height','font-family'])if(s.getPropertyPriority(key)!=='important')throw 'other winning priorities';
if(t.getAttribute('style').indexOf(' /* kept */font:nonsense;')<0||s.getPropertyValue('--Tone').trim()!=='MiXeD'||s.opacity!=='0.5')throw 'raw invalid and unrelated source preservation';
var before=t.getAttribute('style');s.fontWeight='1001';s.setProperty('font-weight','400','urgent');if(t.getAttribute('style')!==before)throw 'invalid target admission';
t.setAttribute('style','font:italic 700 24px/48px serif!important;opacity:0.5   ');s.fontWeight='400';if(s.fontWeight!=='400'||s.getPropertyPriority('font-weight')!==''||s.opacity!=='0.5'||s.fontSize!=='24px')throw 'trailing whitespace separator';
s.setProperty('font-weight','700','important');if(s.fontWeight!=='700'||s.getPropertyPriority('font-weight')!=='important')throw 'priority recovery';s.fontWeight='400';if(s.fontWeight!=='400'||s.getPropertyPriority('font-weight')!=='')throw 'explicit priority lowering';
"#);
}

#[test]
fn css_font_replacement_supported_tokens_detachment_and_unsplit_paths() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var t=document.getElementById('target'),s=t.style;
for(var value of ['initial','inherit','unset','revert','revert-layer']){
 t.setAttribute('style','font:'+value+'!important;opacity:0.5');s.fontWeight='400';
 if(s.fontWeight!=='400'||s.getPropertyPriority('font-weight')!==''||s.fontSize!==value||s.fontFamily!==value||s.getPropertyPriority('font-size')!=='important')throw 'CSS-wide preservation';
}
t.setAttribute('style',"font:ObLiQuE bolder calc(10px + 2px)/calc(1 + 0.5) 'MiXeD, Face',serif!important");
t.remove();s.fontWeight='400';
if(s.fontWeight!=='400'||s.fontStyle!=='oblique'||s.fontSize!=='calc(10px + 2px)'||s.lineHeight!=='calc(1 + 0.5)'||s.fontFamily!=="'MiXeD, Face',serif")throw 'supported tokens and detached handle';
document.body.appendChild(t);if(getComputedStyle(t).fontWeight!=='400')throw 'reattached component';
for(var raw of ['font:var(--Font)','font:small-caps 16px serif']){
 t.setAttribute('style',raw);s.fontWeight='400';if(s.fontWeight!=='400')throw 'normal unsplit path regression';
 t.setAttribute('style',raw+'!important');s.setProperty('font-weight','400','important');if(s.fontWeight!=='400'||s.getPropertyPriority('font-weight')!=='important')throw 'important unsplit path regression';
}
"#);
}

#[test]
fn css_font_replacement_unsplittable_important_reset_is_atomic_and_recovers() {
    let (mut d, mut f, mut p) = fixture();
    let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();
    for (raw,expected) in [
        ("font:var(--Font)!important;opacity:0.5","Individual font removal cannot split a pending-substitution shorthand."),
    ] {
        run(&mut d,&mut f,&mut p,&format!("var t=document.getElementById('target');t.setAttribute('style','{raw}');var o=new MutationObserver(function(){{}});o.observe(t,{{attributes:true}});"));
        p.begin_job();let commits=p.state.dom_commits;
        let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};
        assert_eq!(b.set_style(n,"font-weight","400","").unwrap_err(),expected);
        assert_eq!(b.doc.attr(n,"style"),Some(raw));assert_eq!(b.state.dom_commits,commits);drop(b);
        run(&mut d,&mut f,&mut p,"if(o.takeRecords().length)throw 'refused replacement observed';o.disconnect();");
    }
    run(&mut d,&mut f,&mut p,"t.setAttribute('style','font:small-caps 16px serif!important;opacity:0.5');t.style.fontWeight='400';if(t.style.fontWeight!=='400'||t.style.fontVariantCaps!=='small-caps'||t.style.getPropertyPriority('font-variant-caps')!=='important'||t.style.getPropertyPriority('font-weight')!=='')throw 'small capitals stay';");
    run(&mut d,&mut f,&mut p,"t.setAttribute('style','font:700 24px serif!important');t.style.fontWeight='400';if(t.style.fontWeight!=='400'||t.style.fontSize!=='24px')throw 'fresh replacement recovery';");
}

#[test]
fn css_font_replacement_exact_native_budget_boundaries_and_output_limit_are_atomic() {
    let (mut d, mut f, mut p) = fixture();
    let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();
    let raw="font:italic 700 24px/32px serif !important;opacity:0.5;--Tone:red";
    let reset=format!("document.getElementById('target').setAttribute('style','{raw}');");
    const FUNDS:usize=usize::MAX/4;
    for copies in [false,true] {
        run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
        let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};b.set_style(n,"font-weight","400","").unwrap();
        let needed=FUNDS-if copies {b.state.copy_work}else{b.state.host_work};assert!(needed>1);drop(b);
        for budget in [0,needed-1,needed] {
            run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
            if copies {p.state.copy_work=budget;}else{p.state.host_work=budget;}
            let commits=p.state.dom_commits;let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let result=b.set_style(n,"font-weight","400","");
            if budget<needed {assert!(result.is_err(),"copies={copies} budget={budget}");assert_eq!(b.doc.attr(n,"style"),Some(raw));assert_eq!(b.state.dom_commits,commits);}else{assert!(result.is_ok());assert_ne!(b.doc.attr(n,"style"),Some(raw));}
        }
    }
    run(&mut d,&mut f,&mut p,&reset);p.begin_job();
    assert!(replace(raw,"font-weight","400","",raw.len(),&mut p.state).is_err());
    assert_eq!(d.attr(n,"style"),Some(raw));
    run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;s.fontWeight='400';if(s.fontWeight!=='400'||s.getPropertyPriority('font-weight')!==''||s.getPropertyPriority('font-size')!=='important')throw 'funded replacement recovery';");
}


#[test]
fn css_font_shorthand_replacement_resets_all_components_and_priorities_atomically() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;
var old='font-style:italic!important;font-weight:700!important;font-size:24px!important;line-height:48px!important;font-family:serif!important;';
var names=['font-style','font-weight','font-size','line-height','font-family'],members=['fontStyle','fontWeight','fontSize','lineHeight','fontFamily'],values=['normal','normal','16px','normal','serif'];
for(var prefix of ['', 'font:italic 700 24px/48px serif;', 'font:16px serif;', 'font:12px monospace;font:16px serif;'])for(var mode of ['method','member','important']){
 var raw='--Tone:MiXeD;--tone:blue;--quoted:plain;opacity:0.5;'+prefix+old+'--unrelated:raw   ';
 t.setAttribute('style',raw);var o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});
 var priority=mode==='important'?'important':'';
 if(mode==='member')s.font='16px serif';else s.setProperty('font','16px serif',priority);
 for(var i=0;i<names.length;i++)if(s.getPropertyValue(names[i])!==values[i]||s[members[i]]!==values[i]||s.getPropertyPriority(names[i])!==priority)throw 'shorthand did not reset component';
 if(s.getPropertyValue('--Tone').trim()!=='MiXeD'||s.getPropertyValue('--tone').trim()!=='blue'||s.opacity!=='0.5'||t.getAttribute('style').indexOf('--quoted:plain;')<0||t.getAttribute('style').indexOf('--unrelated:raw   ;')<0)throw 'unrelated source changed';
 var records=o.takeRecords();if(records.length!==1||records[0].oldValue!==raw)throw 'non-atomic shorthand record';
 var before=t.getAttribute('style');if(mode==='member')s.font='16px serif';else s.setProperty('font','16px serif',priority);
 if(t.getAttribute('style')!==before||o.takeRecords().length)throw 'repeated shorthand mutated';o.disconnect();
}
"#);
    // Existing parsed HTML can carry quoted declaration delimiters even though
    // scripted raw-attribute injection deliberately accepts a narrower grammar.
    let mut d=crate::html::parse(r#"<!doctype html><html><body><div id=target style='--quoted:"a;b";font-weight:700!important;font-size:24px!important;opacity:0.5;unrelated:raw'></div></body></html>"#);
    d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);
    assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,raw=t.getAttribute('style');var o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});s.font='16px serif';
if(t.getAttribute('style').indexOf('--quoted:"a;b";')<0||s.getPropertyValue('--quoted').trim()!=='"a;b"'||t.getAttribute('style').indexOf('unrelated:raw;')<0||s.fontWeight!=='normal'||s.fontSize!=='16px')throw 'parsed quoted declaration preservation';
var records=o.takeRecords();if(records.length!==1||records[0].oldValue!==raw)throw 'parsed quoted source observation';
"#);
}

#[test]
fn css_font_shorthand_replacement_preserves_genuine_noops_but_lowers_importance() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;
for(var raw of ['font:16px serif;opacity:0.5','font:16px serif;font-weight:normal;--Tone:red','font:16px serif!important;font-size:16px!important;opacity:0.5']){
 t.setAttribute('style',raw);var o=new MutationObserver(function(){});o.observe(t,{attributes:true});
 var priority=raw.indexOf('important')>=0?'important':'';s.setProperty('font','16px serif',priority);
 if(t.getAttribute('style')!==raw||o.takeRecords().length)throw 'genuine shorthand no-op';
 if(priority){s.font='16px serif';if(s.getPropertyPriority('font-size')!==''||s.getPropertyPriority('font-weight')!==''||o.takeRecords().length!==1)throw 'same value priority lowering';}o.disconnect();
}
"#);
}

#[test]
fn css_font_shorthand_replacement_supported_values_and_detached_handles() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;
for(var value of ['initial','inherit','unset','revert','revert-layer']){
 t.setAttribute('style','font-weight:700!important;font-size:24px!important');s.font=value;
 for(var key of ['font-style','font-weight','font-size','line-height','font-family'])if(s.getPropertyValue(key)!==value||s.getPropertyPriority(key)!=='')throw 'CSS-wide shorthand reset';
}
t.remove();t.setAttribute('style','font-weight:700!important;font-size:24px!important');
s.setProperty('font',"ObLiQuE bolder calc(10px + 2px)/calc(1 + 0.5) 'MiXeD, Face',serif",'important');
if(s.fontStyle!=='oblique'||s.fontWeight!=='bolder'||s.fontSize!=='calc(10px + 2px)'||s.lineHeight!=='calc(1 + 0.5)'||s.fontFamily!=="'MiXeD, Face',serif"||s.getPropertyPriority('font-size')!=='important')throw 'supported detached shorthand';
s.font='small-caps 16px serif';if(s.fontWeight!=='normal'||s.fontSize!=='16px'||s.getPropertyPriority('font-size')!=='')throw 'whole variant reset';
s.font='var(--Font)';if(s.fontSize!==''||s.fontWeight!==''||s.getPropertyPriority('font-size')!=='')throw 'pending whole shorthand reset';
s.font='16px serif';document.body.appendChild(t);if(s.fontSize!=='16px'||getComputedStyle(t).fontWeight!=='400')throw 'reattached shorthand recovery';
"#);
}

#[test]
fn css_font_shorthand_replacement_invalid_values_and_conversions_preserve_source() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;t.setAttribute('style','font-weight:700!important;font-size:24px!important;opacity:0.5');
var before=t.getAttribute('style'),o=new MutationObserver(function(){});o.observe(t,{attributes:true});
for(var value of ['nonsense','-1px serif','16px','italic italic 16px serif','16px/ serif']){s.font=value;s.setProperty('font',value,'important');}
s.setProperty('font','16px serif','urgent');if(t.getAttribute('style')!==before||o.takeRecords().length)throw 'invalid shorthand changed source';
var order='';s.setProperty({toString:function(){order+='n';return 'font';}},{toString:function(){order+='v';return '16px serif';}},{toString:function(){order+='p';return 'urgent';}});
if(order!=='nvp'||t.getAttribute('style')!==before||o.takeRecords().length)throw 'conversion order changed';
var caught=false;try{s.font={toString:function(){throw 'conversion';}};}catch(e){caught=true;}
if(!caught||t.getAttribute('style')!==before||o.takeRecords().length)throw 'throwing conversion changed source';
s.font='16px serif';if(s.fontSize!=='16px'||s.fontWeight!=='normal'||o.takeRecords().length!==1)throw 'valid recovery';
"#);
}

#[test]
fn css_font_shorthand_replacement_exact_native_budgets_and_output_limit_are_atomic() {
    let (mut d, mut f, mut p) = fixture();
    let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();
    let raw="font:16px serif;font-weight:700!important;font-size:24px!important;opacity:0.5;--Tone:red";
    let reset=format!("document.getElementById('target').setAttribute('style','{raw}');");
    const FUNDS:usize=usize::MAX/4;
    for copies in [false,true] {
        run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
        let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};b.set_style(n,"font","16px serif","").unwrap();
        let needed=FUNDS-if copies {b.state.copy_work}else{b.state.host_work};assert!(needed>1);drop(b);
        for budget in [0,needed-1,needed] {
            run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
            if copies {p.state.copy_work=budget;}else{p.state.host_work=budget;}
            let commits=p.state.dom_commits;let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let result=b.set_style(n,"font","16px serif","");
            if budget<needed {assert!(result.is_err(),"copies={copies} budget={budget}");assert_eq!(b.doc.attr(n,"style"),Some(raw));assert_eq!(b.state.dom_commits,commits);}else{assert!(result.is_ok());assert_ne!(b.doc.attr(n,"style"),Some(raw));}
        }
    }
    run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
    let output=replace(raw,"font","16px serif","",usize::MAX,&mut p.state).unwrap().unwrap();
    p.begin_job();assert!(replace(raw,"font","16px serif","",output.len()-1,&mut p.state).is_err());assert_eq!(d.attr(n,"style"),Some(raw));
    p.begin_job();assert_eq!(replace(raw,"font","16px serif","",output.len(),&mut p.state).unwrap(),Some(output));
    run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;s.font='16px serif';if(s.fontWeight!=='normal'||s.fontSize!=='16px'||s.getPropertyPriority('font-size')!=='')throw 'funded shorthand recovery';");
}


#[test]
fn css_font_shorthand_clearing_entry_points_components_priorities_and_noops() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style;
var old='font-style:italic!important;font-weight:700!important;font-size:24px!important;line-height:48px!important;font-family:serif!important;';
var names=['font-style','font-weight','font-size','line-height','font-family'],members=['fontStyle','fontWeight','fontSize','lineHeight','fontFamily'];
for(var prefix of ['', 'font:italic 700 24px/48px serif;', 'font:16px serif;font:12px monospace;'])for(var mode of ['method','invalid-priority','member','remove','null']){
 var raw='--Tone:MiXeD;--tone:blue;opacity:0.5;'+prefix+old+'--unrelated:raw';t.setAttribute('style',raw);
 var o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});var prior=s.getPropertyValue('font');
 if(mode==='member')s.font='';else if(mode==='remove'){if(s.removeProperty('FoNt')!==prior)throw 'prior font getter return';}else if(mode==='null')s.setProperty('font',null,'urgent');else s.setProperty('FONT','',mode==='invalid-priority'?'urgent':'');
 for(var i=0;i<names.length;i++)if(s.getPropertyValue(names[i])!==''||s[members[i]]!==''||s.getPropertyPriority(names[i])!=='')throw 'font component retained';
 if(s.getPropertyValue('--Tone').trim()!=='MiXeD'||s.getPropertyValue('--tone').trim()!=='blue'||s.opacity!=='0.5'||t.getAttribute('style').indexOf('--unrelated:raw')<0)throw 'unrelated source changed';
 var records=o.takeRecords();if(records.length!==1||records[0].oldValue!==raw)throw 'font clearing not one atomic observation';
 var before=t.getAttribute('style');s.font='';s.setProperty('font','','urgent');if(s.removeProperty('font')!==''||t.getAttribute('style')!==before||o.takeRecords().length)throw 'absent font clearing not no-op';o.disconnect();
}
"#);
}

#[test]
fn css_font_shorthand_clearing_conversion_order_invalid_admission_and_detached_handle() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,raw='font-weight:700!important;font-size:24px!important;opacity:0.5';t.setAttribute('style',raw);
var o=new MutationObserver(function(){});o.observe(t,{attributes:true});var order='',caught=false;
try{s.setProperty({toString:function(){order+='n';return 'font';}},{toString:function(){order+='v';return '';}},{toString:function(){order+='p';throw 'priority';}});}catch(e){caught=true;}
if(!caught||order!=='nvp'||t.getAttribute('style')!==raw||o.takeRecords().length)throw 'throwing conversion changed source';
s.setProperty('font','16px serif','urgent');s.font=' ';if(t.getAttribute('style')!==raw||o.takeRecords().length)throw 'invalid nonempty font changed source';
order='';s.setProperty({toString:function(){order+='n';return 'font';}},{toString:function(){order+='v';return '';}},{toString:function(){order+='p';return 'urgent';}});
if(order!=='nvp'||s.fontWeight!==''||s.fontSize!==''||o.takeRecords().length!==1)throw 'empty conversion or priority ordering';
t.setAttribute('style',raw);o.takeRecords();t.remove();s.font='';if(s.fontWeight!==''||s.fontSize!==''||o.takeRecords().length!==1)throw 'detached font clearing';document.body.appendChild(t);if(s.fontWeight!==''||getComputedStyle(t).fontWeight!=='400')throw 'reattached font clearing';o.disconnect();
"#);
}

#[test]
fn css_font_shorthand_clearing_preserves_parsed_unrelated_source_and_clears_whole_tokens() {
    let mut d=crate::html::parse(r#"<!doctype html><html><body><div id=target style='--quoted:"a;b";/* first */FoNt /**/:var(--Font)!important;FONT-WEIGHT:700!important;font-size:24px;/* keep */unrelated:raw;--font:kept;opacity:0.5'></div></body></html>"#);
    d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::with_limits(crate::javascript::limits::BROWSER);
    assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
    run(&mut d,&mut f,&mut p,r#"
var t=document.getElementById('target'),s=t.style,raw=t.getAttribute('style'),prior=s.getPropertyValue('font');var o=new MutationObserver(function(){});o.observe(t,{attributes:true,attributeOldValue:true});
if(s.removeProperty('font')!==prior)throw 'pending raw getter return';
if(t.getAttribute('style')!=='--quoted:"a;b";/* keep */unrelated:raw;--font:kept;opacity:0.5'||s.fontWeight!==''||s.fontSize!==''||s.getPropertyValue('--font').trim()!=='kept')throw 'parsed unrelated byte preservation';
var records=o.takeRecords();if(records.length!==1||records[0].oldValue!==raw)throw 'parsed clear observation';o.disconnect();
for(var value of ['initial','inherit','unset','revert','revert-layer','var(--Font)','small-caps 16px serif']){
 t.setAttribute('style','font:'+value+'!important;font-weight:700!important;opacity:0.5');s.font='';
 if(s.getPropertyValue('font')!=='')throw 'raw font token retained';for(var key of ['font-style','font-weight','font-size','line-height','font-family'])if(s.getPropertyValue(key)!==''||s.getPropertyPriority(key)!=='')throw 'whole font token retained';if(s.opacity!=='0.5')throw 'whole token unrelated value';
}
"#);
}

#[test]
fn css_font_shorthand_clearing_exact_native_budgets_output_limit_and_recovery() {
    let (mut d, mut f, mut p) = fixture();
    let n=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("target")).unwrap();
    let raw="font:16px serif;font-weight:700!important;font-size:24px!important;opacity:0.5;--Tone:red";
    let reset=format!("document.getElementById('target').setAttribute('style','{raw}');");
    const FUNDS:usize=usize::MAX/4;
    for copies in [false,true] {
        run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
        let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};b.set_style(n,"font","","").unwrap();
        let needed=FUNDS-if copies {b.state.copy_work}else{b.state.host_work};assert!(needed>1);drop(b);
        for budget in [0,needed-1,needed] {
            run(&mut d,&mut f,&mut p,&reset);p.begin_job();p.state.host_work=FUNDS;p.state.copy_work=FUNDS;
            if copies {p.state.copy_work=budget;}else{p.state.host_work=budget;}
            let commits=p.state.dom_commits;let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};let result=b.set_style(n,"font","","");
            if budget<needed {assert!(result.is_err(),"copies={copies} budget={budget}");assert_eq!(b.doc.attr(n,"style"),Some(raw));assert_eq!(b.state.dom_commits,commits);}else{assert!(result.is_ok());assert_eq!(b.doc.attr(n,"style"),Some("opacity:0.5;--Tone:red"));assert_eq!(b.state.dom_commits,commits.and_then(|v|v.checked_add(1)));}
        }
    }
    run(&mut d,&mut f,&mut p,&reset);p.begin_job();
    let output=replace(raw,"font","","",usize::MAX,&mut p.state).unwrap().unwrap();assert_eq!(output,"opacity:0.5;--Tone:red");
    p.begin_job();assert!(replace(raw,"font","","",output.len()-1,&mut p.state).is_err());assert_eq!(d.attr(n,"style"),Some(raw));
    p.begin_job();assert_eq!(replace(raw,"font","","",output.len(),&mut p.state).unwrap(),Some(output));
    p.begin_job();p.state.copy_work=0;assert_eq!(replace("opacity:0.5;--font:kept","font","","",0,&mut p.state).unwrap(),None);
    run(&mut d,&mut f,&mut p,"var s=document.getElementById('target').style;s.font='';if(s.fontWeight!==''||s.fontSize!==''||s.opacity!=='0.5')throw 'funded clear recovery';");
}
