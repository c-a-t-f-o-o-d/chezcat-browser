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
p.begin_job();let mut b=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};for value in ["bad;value","url(unavailable)","\u{b}"]{assert!(b.set_style(n,"font-style",value,"").is_err(),"{value}");}assert_eq!(b.doc.attr(n,"style"),Some(before.as_str()));drop(b);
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
if(s.fontWeight!==''||getComputedStyle(t).fontWeight!=='400'||o.takeRecords().length!==1)throw 'remove explicit override and retain shorthand';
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
